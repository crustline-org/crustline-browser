// Server list: loads the monitoring data, then filters and renders it.
// The page never shows offline servers.

const API_URL = document.documentElement.dataset.api;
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

function connectButton(server) {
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
  const playersBox = el("div", "players");
  const count = el("div", "players__count");
  count.append(el("strong", "", number(server.players)), el("span", "", ` / ${number(server.max_players)}`));
  const bar = el("div", "players__bar");
  const fill = el("i");
  fill.style.width = `${Math.min(100, Math.round((server.players * 100) / Math.max(1, server.max_players)))}%`;
  bar.append(fill);
  playersBox.append(count, bar);
  players.append(playersBox);

  const uptime = el("td", "num uptime cell-uptime");
  uptime.append(el("strong", "", number(server.uptime_days)), el("span", "", server.uptime_days === 1 ? " day" : " days"));

  const connect = el("td", "cell-connect");
  connect.append(connectButton(server));

  tr.append(name, game, mode, players, uptime, connect);
  return tr;
}

function renderRows() {
  const list = filtered().sort((a, b) => b.players - a.players);
  $("rows").replaceChildren(...list.map(row));
  $("empty").hidden = list.length > 0;
}

function renderStats(data) {
  $("stat-players").textContent = number(state.servers.reduce((sum, server) => sum + server.players, 0));
  $("stat-servers").textContent = number(state.servers.length);
  $("stat-peak").textContent = data.peak_today ? number(data.peak_today) : "–";
  drawChart(data.history_24h ?? []);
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

async function load() {
  try {
    const response = await fetch(API_URL, { cache: "no-store" });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const data = await response.json();
    state.servers = (data.servers ?? []).filter((server) => server.online !== false);
    renderStats(data);
    render();
    const time = new Date(data.updated_at ?? Date.now()).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
    $("status").textContent = `${data.sample ? "Sample data. " : ""}Updated at ${time}. Uptime is the number of days in a row a server has stayed online.`;
  } catch (error) {
    $("status").textContent = "The server list could not be loaded. It will be tried again in a minute.";
    console.error(error);
  }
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
