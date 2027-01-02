// Server list: loads the data, then filters, sorts and renders it in the
// visitor's language.
//
// There are three sources. The panel gives the servers that the launcher shows,
// with live numbers, and players join them through the launcher. The directory holds projects
// that OpenTrack lists by hand, with a link to their own site. The online file
// holds the player counts of listed projects, collected every hour.
// The page never shows offline servers.

import { flag } from "./flags.js";
import { LOCALES, languageRank, pickLocale, preferredLanguages, translator } from "./i18n.js";

const { api: API_URL, directory: DIRECTORY_URL, online: ONLINE_URL } = document.documentElement.dataset;
const REFRESH_MS = 60_000;
const SVG = "http://www.w3.org/2000/svg";

const GAMES = [
  { id: "gta-sa", name: "GTA San Andreas", short: "SA", picture: "assets/games/gta-sa.png" },
  { id: "gta-v", name: "GTA V", short: "V", picture: "assets/games/gta-v.png" },
  { id: "gta-vi", name: "GTA VI", short: "VI", picture: "assets/games/gta-vi.png" },
];

// Languages with translated project descriptions, in data/projects.<code>.json.
const DESCRIPTION_LOCALES = ["ru"];

// What the visitor chose stays in the browser and is sent nowhere.
const saved = {
  get(key) {
    try {
      return localStorage.getItem(`opentrack.${key}`);
    } catch {
      return null;
    }
  },
  set(key, value) {
    try {
      localStorage.setItem(`opentrack.${key}`, value);
    } catch {
      // Private browsing may refuse storage. The choice then lasts for the visit.
    }
  },
};

const state = {
  servers: [],
  loaded: null,
  game: "all",
  platform: "all",
  mode: "all",
  language: "all",
  // "all", "some" or "none".
  players: "all",
  // By players unless the visitor chose another order.
  sort: ["recommended", "players", "name"].includes(saved.get("sort")) ? saved.get("sort") : "players",
  query: "",
  locale: pickLocale([saved.get("locale"), ...navigator.languages]),
};

let t = translator(state.locale);
let number = new Intl.NumberFormat(state.locale).format;
let languageNames = new Intl.DisplayNames([state.locale], { type: "language" });
let preferred = preferredLanguages(navigator.languages, saved.get("locale"));

// The largest number of players among the rows on the page.
let largest = 0;

const $ = (id) => document.getElementById(id);

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function gameName(id) {
  return GAMES.find((game) => game.id === id)?.name ?? id;
}

/** The picture of a game, or its short name for a game without one. */
function gamePicture(id, className) {
  const game = GAMES.find((item) => item.id === id);
  if (!game?.picture) return el("span", className, game?.short ?? "?");
  const picture = el("img", className);
  picture.src = game.picture;
  picture.alt = "";
  return picture;
}

function languageName(code) {
  try {
    const name = languageNames.of(code) ?? code;
    return name.charAt(0).toLocaleUpperCase(state.locale) + name.slice(1);
  } catch {
    return code;
  }
}

function initials(name) {
  return name.split(/\s+/).flatMap((word) => word.match(/[\p{L}\p{N}]/u) ?? []).slice(0, 2).join("").toUpperCase();
}

/** Servers without a node say nothing about their uptime, and the panel does not measure it. */
const hasUptime = (server) => Number.isInteger(server.uptime_days);
const hasNumber = (server) => Number.isInteger(server.players);

/** Puts the texts of the chosen language into the page. */
function applyLocale() {
  t = translator(state.locale);
  number = new Intl.NumberFormat(state.locale).format;
  languageNames = new Intl.DisplayNames([state.locale], { type: "language" });
  preferred = preferredLanguages(navigator.languages, saved.get("locale"));
  document.documentElement.lang = state.locale;
  document.title = t("title");
  document.querySelector('meta[name="description"]').content = t("description");
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = t(node.dataset.i18n);
  for (const node of document.querySelectorAll("[data-i18n-placeholder]")) node.placeholder = t(node.dataset.i18nPlaceholder);
  for (const node of document.querySelectorAll("[data-i18n-aria]")) node.setAttribute("aria-label", t(node.dataset.i18nAria));
  fillSelect($("sort"), [["players", t("sort_players")], ["recommended", t("sort_recommended")], ["name", t("sort_name")]], state.sort);
}

function fillSelect(select, options, value) {
  select.replaceChildren(
    ...options.map(([id, label]) => {
      const option = el("option", "", label);
      option.value = id;
      return option;
    }),
  );
  select.value = value;
}

/** Servers that pass every filter except the ones named in `skip`. */
function filtered(skip = []) {
  const query = state.query.trim().toLowerCase();
  return state.servers.filter((server) => {
    if (!skip.includes("game") && state.game !== "all" && server.game !== state.game) return false;
    if (!skip.includes("platform") && state.platform !== "all" && server.platform !== state.platform) return false;
    if (!skip.includes("mode") && state.mode !== "all" && !server.modes.includes(state.mode)) return false;
    if (!skip.includes("language") && state.language !== "all" && !server.languages.includes(state.language)) return false;
    // A project without a number is neither empty nor in use, as far as anybody knows.
    if (state.players !== "all" && !(hasNumber(server) && server.players > 0 === (state.players === "some"))) return false;
    if (query) {
      const languages = server.languages.flatMap((code) => [code, languageName(code)]);
      const text = [server.name, server.description, ...(server.tags ?? []), ...languages, server.platform, ...server.modes, gameName(server.game)].join(" ").toLowerCase();
      if (!text.includes(query)) return false;
    }
    return true;
  });
}

function renderTabs() {
  // No game is chosen at first, and every game is shown. A game button
  // narrows the list to that game, and a second press shows all again.
  const box = $("game-tabs");
  box.replaceChildren();
  for (const game of GAMES) {
    const count = state.servers.filter((server) => server.game === game.id).length;
    const button = el("button", "tab", game.name);
    button.type = "button";
    button.setAttribute("aria-pressed", String(state.game === game.id));
    button.prepend(gamePicture(game.id, "tab__mark"));
    button.append(el("span", "tab__count", String(count)));
    button.addEventListener("click", () => {
      // Platforms belong to a game, so another game resets the platform.
      Object.assign(state, { game: state.game === game.id ? "all" : game.id, platform: "all" });
      render();
    });
    box.append(button);
  }
}

function renderChips(boxId, key, options) {
  const box = $(boxId);
  box.querySelectorAll(".chip").forEach((chip) => chip.remove());
  for (const [value, label] of options) {
    const chip = el("button", "chip", label);
    chip.type = "button";
    chip.setAttribute("aria-pressed", String(state[key] === value));
    chip.addEventListener("click", () => {
      state[key] = value;
      render();
    });
    box.append(chip);
  }
}

/** Chips for the platforms or modes that the servers have. */
function renderValues(boxId, key, allLabel) {
  const values = [...new Set(filtered(["platform", "mode"]).flatMap((server) => (key === "mode" ? server.modes : [server.platform])))].sort();
  if (!values.includes(state[key])) state[key] = "all";
  renderChips(boxId, key, [["all", allLabel], ...values.map((value) => [value, value])]);
}

function renderLanguages() {
  const counts = new Map();
  for (const server of filtered(["language"])) for (const code of server.languages) counts.set(code, (counts.get(code) ?? 0) + 1);
  const mine = preferred;
  if (state.language !== "all" && !counts.has(state.language)) state.language = "all";
  // The visitor's own languages come first in the menu, then the rest by name.
  const codes = [...counts.keys()].sort(
    (a, b) => Number(mine.includes(b)) - Number(mine.includes(a)) || languageName(a).localeCompare(languageName(b), state.locale),
  );
  fillSelect($("language"), [["all", t("all_languages")], ...codes.map((code) => [code, `${languageName(code)} (${counts.get(code)})`])], state.language);
}

/** A tile with the project's initials, in a color of its own taken from the name. */
function initialsTile(name) {
  const tile = el("span", "server__image", initials(name));
  let hue = 0;
  for (const letter of name) hue = (hue * 31 + letter.codePointAt(0)) % 360;
  tile.style.background = `hsl(${hue} 32% 22%)`;
  tile.style.color = `hsl(${hue} 55% 78%)`;
  tile.setAttribute("aria-hidden", "true");
  return tile;
}

function serverImage(server) {
  if (server.image) {
    const image = el("img", "server__image");
    image.src = server.image;
    image.alt = "";
    image.loading = "lazy";
    image.width = image.height = 52;
    // A broken picture falls back to the initials.
    image.addEventListener("error", () => image.replaceWith(initialsTile(server.name)));
    return image;
  }
  return initialsTile(server.name);
}

/** A link to the project's own site. Only https addresses are accepted. */
function websiteLink(server) {
  if (!/^https:\/\//i.test(server.website ?? "")) return "";
  const link = el("a", "button button--outline", t("website"));
  link.href = server.website;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  link.append(el("span", "visually-hidden", ` ${t("website_hint", { name: server.name })}`));
  return link;
}

function dash() {
  const mark = el("span", "dash", "–");
  mark.append(el("span", "visually-hidden", t("not_known")));
  return mark;
}

function connectButton(server) {
  if (server.listed) return websiteLink(server);
  const safeLink = /^[a-z][a-z0-9+.-]*:/i.test(server.connect_url ?? "") && !/^(javascript|data|vbscript):/i.test(server.connect_url);
  if (safeLink) {
    const link = el("a", "button button--solid", t("join"));
    link.href = server.connect_url;
    link.append(el("span", "visually-hidden", ` ${t("join_hint", { name: server.name })}`));
    link.addEventListener("click", (event) => {
      event.preventDefault();
      openLauncher(server);
    });
    return link;
  }
  // Without an address there is nothing to connect to.
  if (!server.address) return "";
  const button = el("button", "button button--solid", t("connect"));
  button.type = "button";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(server.address);
      toast(t("copied", { address: server.address }));
    } catch {
      toast(t("address", { address: server.address }));
    }
  });
  return button;
}

/**
 * A page cannot learn whether the launcher is there, so the dialog says what to
 * do without it. Some browsers would leave the page for an unknown link, which
 * the frame prevents.
 */
function openLauncher(server) {
  const frame = el("iframe");
  frame.hidden = true;
  frame.src = server.connect_url;
  document.body.append(frame);
  setTimeout(() => frame.remove(), 5000);
  $("join-title").textContent = t("join_title", { name: server.name });
  $("join").showModal();
}

/** The languages of a project: a flag each, and the name when there is room for it. */
function languageList(server) {
  const box = el("div", "languages");
  const names = server.languages.map(languageName);
  box.title = names.join(", ");
  for (const code of server.languages) {
    const item = el("span", "language");
    const picture = flag(code);
    if (picture) item.append(picture);
    // One or two languages are written out. More are shown as flags with short codes.
    item.append(el("span", "language__name", server.languages.length > 2 ? code.toUpperCase() : languageName(code)));
    box.append(item);
  }
  box.append(el("span", "visually-hidden", names.join(", ")));
  return box;
}

function row(server) {
  const tr = el("tr");
  tr.dataset.game = server.game;

  const name = el("th");
  name.scope = "row";
  const box = el("div", "server");
  const text = el("div", "server__text");
  text.append(el("span", "server__name", server.name));
  const about = server.description || (server.is_outside ? t("outside") : "");
  if (about) text.append(el("span", "server__about", about));
  box.append(serverImage(server), text);
  name.append(box);

  // The game badge has its own color, so a mixed list reads at a glance.
  const game = el("td", "cell-game");
  const gameBox = el("div", "game");
  const badge = gamePicture(server.game, "game__badge");
  const gameText = el("div", "game__text");
  gameText.append(el("span", "game__name", gameName(server.game)), el("span", "game__platform", server.platform));
  gameBox.append(badge, gameText);
  game.append(gameBox);

  const mode = el("td", "cell-mode");
  const modeBox = el("div", "pills");
  if (server.is_locked) modeBox.append(el("span", "pill pill--quiet", t("locked")));
  for (const value of server.modes) modeBox.append(el("span", "pill", value));
  for (const tag of server.tags ?? []) modeBox.append(el("span", "pill pill--quiet", tag));
  mode.append(modeBox.childElementCount ? modeBox : dash());

  const language = el("td", "cell-language");
  language.append(server.languages.length ? languageList(server) : dash());

  const players = el("td", "cell-players");
  const uptime = el("td", "num uptime cell-uptime");
  if (server.listed) {
    // A listed project shows a number only when a public list reports it.
    if (hasNumber(server)) {
      // The bar compares the project with the largest one in the list.
      const playersBox = el("div", "players");
      const count = el("div", "players__count");
      count.append(el("strong", "", number(server.players)));
      const bar = el("div", "players__bar");
      bar.setAttribute("aria-hidden", "true");
      const fill = el("i");
      fill.style.width = `${Math.max(2, Math.round((server.players * 100) / Math.max(1, largest)))}%`;
      bar.append(fill);
      playersBox.append(count, bar);
      players.append(playersBox);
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
    uptime.append(hasUptime(server) ? el("strong", "", t("days", { n: number(server.uptime_days) })) : dash());
  }

  const connect = el("td", "cell-connect");
  connect.append(connectButton(server));

  tr.append(name, game, mode, language, players, uptime, connect);
  return tr;
}

function renderRows() {
  const byPlayers = (a, b) => Number(hasNumber(b)) - Number(hasNumber(a)) || (hasNumber(a) ? b.players - a.players : 0);
  const byName = (a, b) => a.name.localeCompare(b.name, state.locale);
  const orders = {
    // Servers in the visitor's languages first, then English ones, then the rest.
    recommended: (a, b) => languageRank(a.languages, preferred) - languageRank(b.languages, preferred) || byPlayers(a, b) || byName(a, b),
    players: (a, b) => byPlayers(a, b) || byName(a, b),
    name: byName,
  };
  const list = filtered().sort(orders[state.sort]);
  largest = Math.max(0, ...list.filter(hasNumber).map((server) => server.players));
  $("rows").replaceChildren(...list.map(row));
  $("empty").hidden = list.length > 0;
}

function renderStats() {
  const { data, online } = state.loaded;
  const live = state.servers.filter((server) => !server.listed);
  const counted = state.servers.filter(hasNumber);
  // Without any number the page is a plain directory: no totals, no chart.
  document.body.classList.toggle("no-uptime", !live.some(hasUptime));
  document.body.classList.toggle("no-players", counted.length === 0);
  $("stat-servers-box").classList.toggle("stat--big", counted.length === 0);
  $("stat-servers-label").textContent = t(live.length ? "stat_servers" : counted.length ? "stat_projects" : "stat_projects_listed");
  for (const game of ["gta-v", "gta-sa"]) {
    $(`stat-${game}`).textContent = number(state.servers.filter((server) => server.game === game).length);
  }
  const players = counted.reduce((sum, server) => sum + server.players, 0);
  $("stat-players").textContent = number(players);
  $("stat-servers").textContent = number(state.servers.length);

  // The chart shows what was really measured over the last 24 hours.
  const dayAgo = Date.now() - 24 * 3600_000;
  const measured = (online.history ?? []).filter((point) => Date.parse(point.at) >= dayAgo);
  const points = data.history_24h ?? measured.map((point) => point.players);
  // The last point of the hourly count can be lower than the numbers of now.
  const peak = data.peak_today ?? (points.length ? Math.max(players, ...points) : 0);
  $("stat-peak").textContent = peak ? number(peak) : "–";
  drawChart(points);
  const hours = data.history_24h || measured.length < 2 ? 24 : Math.max(1, Math.round((Date.now() - Date.parse(measured[0].at)) / 3600_000));
  $("axis-start").textContent = t("hours_ago", { n: hours });
  $("axis-middle").textContent = hours >= 2 ? t("hours_ago", { n: Math.round(hours / 2) }) : "";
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

function renderStatus() {
  const { data, directory, online, live, listed } = state.loaded;
  const notes = [];
  if (live.length) {
    const time = new Date(data.updated_at ?? Date.now()).toLocaleTimeString(state.locale, { hour: "2-digit", minute: "2-digit" });
    notes.push(`${data.sample ? `${t("note_sample")} ` : ""}${t(live.some(hasUptime) ? "note_live" : "note_join", { time })}`);
  }
  if (listed.length) {
    notes.push(t("note_listed"));
    if (directory.checked_on) {
      const date = new Date(`${directory.checked_on}T00:00:00Z`).toLocaleDateString(state.locale, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
      notes.push(t("note_checked", { date }));
    }
    if (online.updated_at && listed.some(hasNumber)) {
      const time = new Date(online.updated_at).toLocaleString(state.locale, { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
      notes.push(t("note_numbers", { time }));
    }
  }
  $("status").textContent = notes.join(" ");
}

function render() {
  renderTabs();
  renderChips("players-filter", "players", [["all", t("players_all")], ["some", t("players_some")], ["none", t("players_none")]]);
  renderValues("platform-filter", "platform", t("all"));
  renderValues("mode-filter", "mode", t("any"));
  renderLanguages();
  renderRows();
}

function renderAll() {
  applyLocale();
  if (!state.loaded) return;
  renderStats();
  render();
  renderStatus();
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
  // Any source may be missing or fail. The page shows what it could read.
  const translated = DIRECTORY_URL && DESCRIPTION_LOCALES.includes(state.locale) ? DIRECTORY_URL.replace(/\.json$/, `.${state.locale}.json`) : "";
  const [liveResult, directoryResult, onlineResult, translatedResult] = await Promise.allSettled([
    API_URL ? fetchJson(API_URL) : Promise.resolve({}),
    DIRECTORY_URL ? fetchJson(DIRECTORY_URL) : Promise.resolve({}),
    ONLINE_URL ? fetchJson(ONLINE_URL) : Promise.resolve({}),
    translated ? fetchJson(translated) : Promise.resolve({}),
  ]);
  if (liveResult.status === "rejected" && directoryResult.status === "rejected") {
    if (!state.loaded) $("status").textContent = t("load_failed");
    console.error(liveResult.reason, directoryResult.reason);
    return;
  }
  // A short failure of the panel does not take its servers away.
  const data = liveResult.value ?? state.loaded?.data ?? {};
  const directory = directoryResult.value ?? {};
  const online = onlineResult.value ?? {};
  const descriptions = translatedResult.value?.descriptions ?? {};
  // Every server gets a list of modes and of languages, whatever its source gives.
  const shape = (server) => ({ ...server, modes: server.modes ?? [server.mode].filter(Boolean), languages: server.languages ?? [] });
  const live = (data.servers ?? []).filter((server) => server.online !== false).map((server) => ({ ...shape(server), listed: false }));
  const everyListed = (directory.projects ?? []).map((project) => ({
    ...shape(project),
    listed: true,
    description: descriptions[project.id] ?? project.description,
    players: online.counts?.[project.id]?.players,
  }));
  // Only projects with a known number of players are shown. Should no number
  // be known at all, the whole directory is shown instead of an empty page.
  const withNumber = everyListed.filter(hasNumber);
  const listed = withNumber.length ? withNumber : everyListed;
  state.servers = [...live, ...listed];
  state.loaded = { data, directory, online, live, listed };
  renderAll();
}

fillSelect($("locale"), Object.entries(LOCALES).map(([code, locale]) => [code, locale.name]), state.locale);
$("locale").addEventListener("change", (event) => {
  state.locale = event.target.value;
  saved.set("locale", state.locale);
  renderAll();
  // Descriptions may exist in the new language.
  load();
});
$("language").addEventListener("change", (event) => {
  state.language = event.target.value;
  render();
});
$("sort").addEventListener("change", (event) => {
  state.sort = event.target.value;
  saved.set("sort", state.sort);
  renderRows();
});
$("search").addEventListener("input", (event) => {
  state.query = event.target.value;
  render();
});
$("search-form").addEventListener("submit", (event) => {
  event.preventDefault();
  $("servers").scrollIntoView({ behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
});
$("reset").addEventListener("click", () => {
  Object.assign(state, { game: "all", platform: "all", mode: "all", language: "all", players: "all", query: "" });
  $("search").value = "";
  render();
});

applyLocale();
load();
setInterval(load, REFRESH_MS);
