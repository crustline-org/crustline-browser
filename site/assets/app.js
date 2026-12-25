// Server list: loads the data, then filters and renders it.
//
// There are two sources. The monitoring data holds servers that announce
// themselves on the network, with live numbers. The directory holds projects
// that OpenTrack lists by hand, with a link to their own site and no numbers.
// The page never shows offline servers.

const API_URL = document.documentElement.dataset.api;
const DIRECTORY_URL = document.documentElement.dataset.directory;
// Player counts of listed projects, collected a few times a day.
const ONLINE_URL = document.documentElement.dataset.online;
const REFRESH_MS = 60_000;

const GAMES = [
  { id: "gta-sa", name: "GTA San Andreas" },
  { id: "gta-v", name: "GTA V" },
  { id: "gta-vi", name: "GTA VI" },
];

const state = { servers: [], game: "all", platform: "all", mode: "all", query: "" };
const $ = (id) => document.getElementById(id);
const number = new Intl.NumberFormat("en-US").format;
const SVG = "http://www.w3.org/2000/svg";

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function gameName(id) {
  return GAMES.find((game) => game.id === id)?.name ?? id;
}

function initials(name) {
  return name.split(/\s+/).filter((word) => /[\p{L}\p{N}]/u.test(word)).slice(0, 2).map((word) => word[0].toUpperCase()).join("");
}

/** Servers that pass every filter except the ones named in `skip`. */
function filtered(skip = []) {
  const query = state.query.trim().toLowerCase();
  return state.servers.filter((server) => {
    if (!skip.includes("game") && state.game !== "all" && server.game !== state.game) return false;
    if (!skip.includes("platform") && state.platform !== "all" && server.platform !== state.platform) return false;
    if (!skip.includes("mode") && state.mode !== "all" && server.mode !== state.mode) return false;
    if (query) {
      const text = [server.name, ...(server.tags ?? []), server.platform, server.mode].join(" ").toLowerCase();
      if (!text.includes(query)) return false;
    }
    return true;
  });
}

function renderTabs() {
  const box = $("game-tabs");
  box.replaceChildren();
  const tabs = [{ id: "all", name: "All games" }, ...GAMES];
  for (const tab of tabs) {
    const count = state.servers.filter((server) => tab.id === "all" || server.game === tab.id).length;
    const button = el("button", "tab", tab.name);
    button.type = "button";
    button.role = "tab";
    button.setAttribute("aria-selected", String(state.game === tab.id));
    button.append(el("span", "tab__count", String(count)));
    button.addEventListener("click", () => {
      // Platforms belong to a game, so a new game resets the platform.
      Object.assign(state, { game: tab.id, platform: "all" });
      render();
    });
    box.append(button);
  }
}

function renderChips(boxId, key, allLabel) {
  const box = $(boxId);
  box.querySelectorAll(".chip").forEach((chip) => chip.remove());
  const values = [...new Set(filtered(["platform", "mode"]).map((server) => server[key]))].sort();
  if (!values.includes(state[key])) state[key] = "all";
  for (const value of ["all", ...values]) {
    const chip = el("button", "chip", value === "all" ? allLabel : value);
    chip.type = "button";
    chip.setAttribute("aria-pressed", String(state[key] === value));
    chip.addEventListener("click", () => {
      state[key] = value;
      render();
    });
    box.append(chip);
  }
}

function serverImage(server) {
  if (server.image) {
    const image = el("img", "server__image");
    image.src = server.image;
    image.alt = "";
    image.loading = "lazy";
    image.width = image.height = 52;
    // A broken picture falls back to the initials.
    image.addEventListener("error", () => image.replaceWith(el("span", "server__image", initials(server.name))));
    return image;
  }
  const placeholder = el("span", "server__image", initials(server.name));
  placeholder.setAttribute("aria-hidden", "true");
  return placeholder;
}

/** A link to the project's own site. Only https addresses are accepted. */
function websiteLink(server) {
  if (!/^https:\/\//i.test(server.website ?? "")) return "";
  const link = el("a", "button button--outline", "Website");
  link.href = server.website;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  link.append(el("span", "visually-hidden", ` of ${server.name}, opens in a new tab`));
  return link;
}

function dash() {
  const mark = el("span", "dash", "–");
  mark.append(el("span", "visually-hidden", "not known"));
  return mark;
}

function connectButton(server) {
  if (server.listed) return websiteLink(server);
  const safeLink = /^[a-z][a-z0-9+.-]*:/i.test(server.connect_url ?? "") && !/^(javascript|data|vbscript):/i.test(server.connect_url);
  if (safeLink) {
    const link = el("a", "button button--solid", "Connect");
    link.href = server.connect_url;
    return link;
  }
  // Without an address there is nothing to connect to.
  if (!server.address) return "";
  const button = el("button", "button button--solid", "Connect");
  button.type = "button";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(server.address);
      toast(`Address copied: ${server.address}`);
    } catch {
      toast(`Server address: ${server.address}`);
    }
  });
  return button;
}

function row(server) {
  const tr = el("tr");

  const name = el("th");
  name.scope = "row";
  const box = el("div", "server");
  const text = el("div", "server__text");
  text.append(el("span", "server__name", server.name));
  if (server.tags?.length) text.append(el("span", "server__tags", server.tags.join(" · ")));
  box.append(serverImage(server), text);
  name.append(box);

  const game = el("td");
  const gameBox = el("div", "game");
  gameBox.append(el("span", "game__name", gameName(server.game)), el("span", "game__platform", server.platform));
  game.append(gameBox);

  const mode = el("td", "cell-mode", server.mode);

  const players = el("td", "cell-players");
  const uptime = el("td", "num uptime cell-uptime");
  if (server.listed) {
    // A listed project shows a number only when a public list reports it.
    if (Number.isInteger(server.players)) {
      const count = el("div", "players__count");
      count.append(el("strong", "", number(server.players)));
      players.append(count);
    } else {
      players.classList.add("is-empty");
      players.append(dash());
    }
    uptime.append(dash());
  } else {
    const playersBox = el("div", "players");
    const count = el("div", "players__count");
    count.append(el("strong", "", number(server.players)), el("span", "", ` / ${number(server.max_players)}`));
    const bar = el("div", "players__bar");
    const fill = el("i");
    fill.style.width = `${Math.min(100, Math.round((server.players * 100) / Math.max(1, server.max_players)))}%`;
    bar.append(fill);
    playersBox.append(count, bar);
    players.append(playersBox);
    uptime.append(el("strong", "", number(server.uptime_days)), el("span", "", server.uptime_days === 1 ? " day" : " days"));
  }

  const connect = el("td", "cell-connect");
  connect.append(connectButton(server));

  tr.append(name, game, mode, players, uptime, connect);
  return tr;
}

function renderRows() {
  // Live servers come first. Then everything with a known number, by players.
  // Projects without a number follow, by name.
  const known = (server) => Number.isInteger(server.players);
  const list = filtered().sort(
    (a, b) =>
      Number(a.listed) - Number(b.listed) ||
      Number(known(b)) - Number(known(a)) ||
      (known(a) ? b.players - a.players : a.name.localeCompare(b.name)),
  );
  $("rows").replaceChildren(...list.map(row));
  $("empty").hidden = list.length > 0;
}

function renderStats(data, online) {
  const live = state.servers.filter((server) => !server.listed);
  const counted = state.servers.filter((server) => Number.isInteger(server.players));
  // Without any number the page is a plain directory: no totals, no chart.
  document.body.classList.toggle("no-live", live.length === 0);
  document.body.classList.toggle("no-players", counted.length === 0);
  $("stat-servers-box").classList.toggle("stat--big", counted.length === 0);
  $("stat-servers-label").textContent = live.length === 0 ? (counted.length === 0 ? "Projects listed" : "Projects") : "Servers";
  for (const game of ["gta-v", "gta-sa"]) {
    $(`stat-${game}`).textContent = number(state.servers.filter((server) => server.game === game).length);
  }
  $("stat-players").textContent = number(counted.reduce((sum, server) => sum + server.players, 0));
  $("stat-servers").textContent = number(state.servers.length);

  // The chart shows what was really measured over the last 24 hours.
  const dayAgo = Date.now() - 24 * 3600_000;
  const measured = (online.history ?? []).filter((point) => Date.parse(point.at) >= dayAgo);
  const points = live.length ? (data.history_24h ?? []) : measured.map((point) => point.players);
  const peak = live.length ? data.peak_today : Math.max(0, ...points);
  $("stat-peak").textContent = peak ? number(peak) : "–";
  drawChart(points);
  const hours = live.length || measured.length < 2 ? 24 : Math.max(1, Math.round((Date.now() - Date.parse(measured[0].at)) / 3600_000));
  $("axis-start").textContent = `${hours} h ago`;
  $("axis-middle").textContent = hours >= 2 ? `${Math.round(hours / 2)} h ago` : "";
  $("chart-box").hidden = points.length < 2;
}

function drawChart(points) {
  const chart = $("chart");
  chart.replaceChildren();
  if (points.length < 2) return;
  const [width, height] = [520, 150];
  const max = Math.max(...points) || 1;
  const coords = points.map((value, index) => [
    (index * width) / (points.length - 1),
    height - 6 - (value / max) * (height - 22),
  ]);
  const line = coords.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  const add = (tag, attributes) => {
    const node = document.createElementNS(SVG, tag);
    for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
    chart.append(node);
  };
  add("path", { d: `M0,50H${width}M0,100H${width}`, stroke: "#323232", "stroke-width": 1 });
  add("polygon", { points: `0,${height} ${line} ${width},${height}`, fill: "#B07A3C", "fill-opacity": 0.22 });
  add("polyline", { points: line, fill: "none", stroke: "#D09A57", "stroke-width": 2.5, "stroke-linejoin": "round", "vector-effect": "non-scaling-stroke" });
}

function render() {
  renderTabs();
  renderChips("platform-filter", "platform", "All");
  renderChips("mode-filter", "mode", "Any");
  renderRows();
}

let toastTimer;
function toast(message) {
  const box = $("toast");
  box.textContent = message;
  box.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (box.hidden = true), 3000);
}

async function fetchJson(url) {
  const response = await fetch(url, { cache: "no-store" });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.json();
}

async function load() {
  // Either source may be missing or fail. The page shows what it could read.
  const [liveResult, directoryResult, onlineResult] = await Promise.allSettled([
    API_URL ? fetchJson(API_URL) : Promise.resolve({}),
    DIRECTORY_URL ? fetchJson(DIRECTORY_URL) : Promise.resolve({}),
    ONLINE_URL ? fetchJson(ONLINE_URL) : Promise.resolve({}),
  ]);
  if (liveResult.status === "rejected" && directoryResult.status === "rejected") {
    $("status").textContent = "The server list could not be loaded. It will be tried again in a minute.";
    console.error(liveResult.reason, directoryResult.reason);
    return;
  }
  const data = liveResult.value ?? {};
  const directory = directoryResult.value ?? {};
  const live = (data.servers ?? []).filter((server) => server.online !== false).map((server) => ({ ...server, listed: false }));
  const online = onlineResult.value ?? {};
  const everyListed = (directory.projects ?? []).map((project) => {
    const count = online.counts?.[project.id];
    return { ...project, listed: true, players: count?.players };
  });
  // Only projects with a known number of players are shown. Should no number
  // be known at all, the whole directory is shown instead of an empty page.
  const withNumber = everyListed.filter((project) => Number.isInteger(project.players));
  const listed = withNumber.length ? withNumber : everyListed;
  state.servers = [...live, ...listed];
  renderStats(data, online);
  render();

  const notes = [];
  if (live.length) {
    const time = new Date(data.updated_at ?? Date.now()).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
    notes.push(`${data.sample ? "Sample data. " : ""}Updated at ${time}. Uptime is the number of days in a row a server has stayed online.`);
  }
  if (listed.length) {
    const checked = directory.checked_on
      ? ` Links were checked on ${new Date(`${directory.checked_on}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" })}.`
      : "";
    notes.push(
      `Projects with a Website button are listed by OpenTrack. They are independent and are not connected to OpenTrack.${checked}`,
    );
    if (online.updated_at && listed.some((project) => Number.isInteger(project.players))) {
      const taken = new Date(online.updated_at).toLocaleString("en-GB", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
      notes.push(
        `Player numbers come from public server lists and were taken on ${taken}. They are refreshed every hour. When a source does not answer, the last number is kept for up to two days. Projects without a public number are not shown.`,
      );
    }
  }
  $("status").textContent = notes.join(" ");
}

$("search").addEventListener("input", (event) => {
  state.query = event.target.value;
  render();
});
$("search-form").addEventListener("submit", (event) => {
  event.preventDefault();
  $("servers").scrollIntoView({ behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
});

load();
setInterval(load, REFRESH_MS);
