// The page of the panel. The server decides what somebody may do; this file
// only leaves out what would be refused anyway.

import { LOCALES } from "./i18n.js";
import {
  $, Failure, ago, ask, button, chips, copyButton, date, days, el, explain, field, gameName, head, locale, main, p, panel, register, row, saved,
  setLocale, show, signIn, t, tOpen, tell,
} from "./kit.js";
import { showAdd } from "./add.js";
import { cardsWith, editor, sendCards } from "./card.js";

const REFRESH = 20_000;
/** Games whose servers tell nothing about their players. */
const NEEDS_NO_RESTART = ["mp.revive"];

let servers = [];
/** Ends what the present view does in the background. */
let leave = () => {};

// Without a server

function showSignIn() {
  const command = "sudo crustline-setup panel";
  show(el("div", { class: "narrow" },
    head(t("sign_in_title")),
    panel(el("h2", {}, t("known_title")), p(t("known_text")), row(button(t("sign_in"), "solid", async () => { await signIn(); await start(); }))),
    panel(el("h2", {}, t("new_title")), p(t("new_text")), el("p", {}, t("no_server"), " ", el("a", { href: "/add" }, t("connect_it")))),
    panel(el("h2", {}, t("lost_title")), p(t("lost_text")), el("pre", { class: "code" }, command), row(copyButton(command)))));
}

function showNoServers() {
  show(head(t("none_title"), t("none_text")), row(el("a", { class: "button button--solid", href: "/add" }, t("add_server"))));
}

/** Somebody has opened a link from the machine of a server or from its owner. */
async function showLink(code, isSignedIn) {
  let link;
  try {
    link = await ask(`/links/${code}`);
  } catch (error) {
    if (error.word !== "link") throw error;
    show(el("div", { class: "narrow" }, head(t("used_title"), t("used_text")),
      row(el("a", { class: "button button--solid", href: "/" }, t("to_panel")))));
    return;
  }
  const isOwner = link.role === "owner";
  const name = link.name || t("your_server");
  const done = async ({ server }) => {
    history.replaceState(null, "", `/#/${server}/home`);
    await start();
  };
  const follow = async () => done(await ask(`/links/${code}`, "POST"));
  const title = head(isOwner ? t("claim_title", { name }) : t("invited_title", { name }), t(`role_text_${link.role}`));
  if (isSignedIn) {
    show(el("div", { class: "narrow" }, title, row(button(t("take"), "solid", follow))));
    return;
  }
  // The owner sees this name in the list of those who manage the server.
  const who = isOwner ? null : field(t("your_name"), { maxlength: 32 }, t("your_name_hint"));
  show(el("div", { class: "narrow" }, title,
    panel(el("h2", {}, t("passkey_title")), p(t("passkey_text")), who?.box,
      row(button(t("passkey_make"), "solid", async () => {
        const typed = who?.input.value.trim() ?? "";
        if (who && !typed) {
          who.input.focus();
          throw new Failure("name");
        }
        await done(await register(code, typed));
      }))),
    panel(el("h2", {}, t("have_title")), p(t("have_text")), row(button(t("sign_in"), "outline", async () => { await signIn(); await follow(); })))));
}

// Overview

// 0.2.0, the first release with this panel, does not know its own number.
const versionOf = ({ version }) => (version === "0.0.0" ? "0.2.0" : version);

function situation({ is_here, overview, is_reachable, is_approved, is_open, is_refused, seen }, base) {
  if (!overview) return { title: t("wait_title"), text: t("wait_text"), rows: ["now", "later", "later", "later"] };
  const isPublic = overview.visibility === "public";
  const door = is_reachable === false ? "no" : is_reachable === null ? "now" : "yes";
  const card = is_refused ? "no" : is_approved && isPublic ? "yes" : "now";
  const game = overview.addresses.find((address) => address.purpose === "game");
  if (!is_here) {
    return { title: t("away_title"), text: t("away_text", { ago: ago(seen) }), rows: ["no", "later", is_approved && isPublic ? "yes" : "later", "later"], action: [t("away_action"), "https://opentrack.online/help.html#away"] };
  }
  if (is_reachable === false) {
    const port = overview.addresses.find((address) => address.purpose === "sign_in")?.port ?? 7443;
    return { title: t("port_title", { port }), text: t("port_text"), rows: ["yes", "no", card, "later"], action: [t("port_action"), "https://opentrack.online/help.html#port"] };
  }
  if (!isPublic) {
    const address = game ? `${game.host}:${game.port}` : "";
    return { title: t("fresh_title"), text: tOpen(is_open, "fresh_text", { game: gameName(overview.game), address }), rows: ["yes", door, "now", "later"], action: [t("fresh_action"), `${base}/card`] };
  }
  if (is_refused) return { title: t("refused_title"), text: t("refused_text"), rows: ["yes", door, "no", "no"] };
  if (!is_approved) return { title: t("review_title"), text: t("review_text"), rows: ["yes", door, "now", "later"], action: [t("review_action"), `${base}/card`] };
  if (overview.game_state === "silent") return { title: t("silent_title"), text: t("silent_text"), rows: ["yes", door, "yes", "no"] };
  return { title: t("listed_title"), text: t("listed_text"), rows: ["yes", door, "yes", "yes"], action: [t("listed_action"), `${base}/players`] };
}

const MARKS = { yes: "✓", no: "!", now: "…", later: "" };

function step(name, state) {
  return el("li", { class: `step step--${state}` },
    el("span", { class: "step__mark", "aria-hidden": "true" }, MARKS[state]),
    el("span", {}, name, el("span", { class: "visually-hidden" }, `: ${t(`step_${state}`)}`)));
}

function figure(label, value, link, href) {
  return el("section", { class: "panel" }, el("span", { class: "small" }, label), el("span", { class: "figure" }, value), el("a", { href }, link));
}

async function showHome(server, isCurrent) {
  const base = `#/${server.id}`;
  const draw = async () => {
    const state = await ask(`/servers/${server.id}`);
    const card = state.is_open && state.is_here && server.role !== "bans" ? await ask(`/servers/${server.id}/card`).catch(() => null) : null;
    const rejected = card && pictureChecks([card]).find((line) => line.className === "bad");
    if (!isCurrent()) return;
    const { overview } = state;
    const now = situation(state, base);
    const canChange = server.role !== "bans";
    const action = now.action && (canChange || !now.action[1].endsWith("/card")) ? now.action : null;
    const names = ["step_here", "step_port", "step_card", "step_listed"];
    show(
      el("section", { class: "panel", "aria-live": "polite" },
        el("div", { class: "head" }, el("h1", {}, now.title), p(now.text)),
        action ? row(el("a", { class: "button button--solid", href: action[1] }, action[0])) : null,
        el("ol", { class: "steps" }, names.map((name, at) => step(name === "step_card" ? tOpen(state.is_open, name) : t(name), now.rows[at])))),
      overview && state.is_here && overview.game_state !== "answers" && !NEEDS_NO_RESTART.includes(overview.game)
        ? el("section", { class: "panel" }, el("h2", {}, t("restart_title")), p(t("restart_text"))) : null,
      overview ? el("div", { class: "grid" },
        figure(t("now_playing"), state.is_here && overview.players !== null ? `${overview.players} / ${overview.max_players}` : t("unknown"), t("show_players"), `${base}/players`),
        figure(t("active_bans"), overview.active_bans, t("show_bans"), `${base}/bans`),
        canChange ? figure(t("program"), versionOf(overview), t("updates_itself"), `${base}/settings`) : null) : null,
      rejected ? el("section", { class: "panel panel--warm" }, el("h2", {}, t("card_picture")), rejected, row(el("a", { class: "button button--outline", href: `${base}/card` }, t("review_action")))) : null,
      server.role === "owner" && !state.is_phrase_saved ? el("section", { class: "panel panel--warm" },
        el("h2", {}, t("words_title")), p(t("words_text")),
        row(button(t("words_done"), "outline", async () => { await ask(`/servers/${server.id}/phrase-saved`, "POST"); await draw(); }))) : null);
  };
  await draw();
  return draw;
}

// Players and bans

const shortId = (player) => `${player.slice(0, 8)}…`;

function banForm(server, player, close) {
  const name = player.nickname || shortId(player.player);
  const reason = field(t("reason"), { maxlength: 200, placeholder: t("reason_example") });
  let term = 7;
  const terms = [1, 7, 30, null].map((count) => [count, count === null ? t("forever") : days(count)]);
  const form = el("section", { class: "panel panel--open" },
    el("h2", {}, t("ban_title", { name })), reason.box,
    chips(t("how_long"), terms, (value) => value === term, (value) => { term = value; }).box,
    row(
      button(t("ban"), "solid", async () => {
        const text = reason.input.value.trim();
        if (!text) {
          reason.input.focus();
          throw new Failure("reason");
        }
        const { is_waiting } = await ask(`/servers/${server.id}/bans`, "POST", { player: player.player, nickname: player.nickname, reason: text, days: term });
        close(t(is_waiting ? "banned_later" : "banned", { name }));
      }),
      button(t("cancel"), "outline", () => close())));
  return { form, focus: () => reason.input.focus() };
}

async function lift(server, player) {
  const nickname = player.nickname ? `?nickname=${encodeURIComponent(player.nickname)}` : "";
  const { is_waiting } = await ask(`/servers/${server.id}/bans/${player.player}${nickname}`, "DELETE");
  return t(is_waiting ? "lifted_later" : "lifted", { name: player.nickname || shortId(player.player) });
}

async function showPlayers(server, isCurrent) {
  let find = "";
  let page = 0;
  let people = [];
  let asked = 0;
  const box = el("div");
  const place = el("div", { hidden: true });
  const more = button(t("more"), "outline", async () => { page += 1; await load(); });
  more.hidden = true;
  const load = async () => {
    const mine = ++asked;
    const found = await ask(`/servers/${server.id}/players?find=${encodeURIComponent(find)}&page=${page}`);
    // Somebody has typed on in the meantime.
    if (mine !== asked || !isCurrent()) return;
    people = page === 0 ? found.items : [...people, ...found.items];
    more.hidden = !found.has_more;
    draw();
  };
  const refresh = async () => { page = 0; await load(); };
  const act = async (player) => {
    if (player.ban) {
      const told = await lift(server, player);
      await refresh();
      tell(told);
      return;
    }
    const { form, focus } = banForm(server, player, async (told) => {
      place.hidden = true;
      place.replaceChildren();
      if (!told) return;
      await refresh();
      tell(told);
    });
    place.replaceChildren(form);
    place.hidden = false;
    focus();
    form.scrollIntoView({ block: "nearest" });
  };
  const draw = () => {
    if (!people.length) {
      box.replaceChildren(p(t(find ? "nobody_found" : "nobody_yet")));
      return;
    }
    box.replaceChildren(el("ul", { class: "list" }, people.map((player) => {
      const name = player.nickname || shortId(player.player);
      const state = player.ban ? el("span", { class: "list__cell bad" }, t("is_banned"))
        : player.is_inside ? el("span", { class: "list__cell good" }, t("playing"))
          : el("span", { class: "list__cell" }, t("last_seen", { ago: ago(player.last_seen) }));
      const press = button(t(player.ban ? "lift" : "ban"), "quiet", () => act(player));
      press.setAttribute("aria-label", `${press.textContent}: ${name}`);
      return el("li", {}, el("span", { class: "list__name" }, name), state,
        el("span", { class: "list__cell" }, t("first_seen", { date: date(player.first_seen) })), press);
    })));
  };
  const search = field(t("find_player"), { type: "search", placeholder: t("name") });
  let timer;
  search.input.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => { find = search.input.value.trim(); refresh().catch((error) => tell(explain(error), false)); }, 250);
  });
  show(head(t("players"), t("players_text")), place, search.box, box, row(more));
  search.box.style.maxWidth = "420px";
  await load();
  // Pages that were opened stay open.
  return async () => { if (page === 0) await load(); };
}

async function showBans(server, isCurrent) {
  let page = 0;
  let items = [];
  let waiting = [];
  const box = el("div", { class: "stack" });
  const load = async () => {
    const found = await ask(`/servers/${server.id}/bans?page=${page}`);
    if (!isCurrent()) return;
    items = page === 0 ? found.items : [...items, ...found.items];
    waiting = found.waiting;
    draw(found.has_more);
  };
  const press = (player) => {
    const node = button(t("lift"), "quiet", async () => {
      const told = await lift(server, player);
      page = 0;
      await load();
      tell(told);
    });
    node.setAttribute("aria-label", `${t("lift")}: ${player.nickname || shortId(player.player)}`);
    return node;
  };
  const line = (player, reason, until, end) => el("li", {},
    el("span", { class: "list__name" }, player.nickname || shortId(player.player)),
    el("span", { class: "list__cell" }, reason), el("span", { class: "list__cell" }, until), end);
  const draw = (hasMore) => {
    const isPending = new Set(waiting.map((ban) => ban.player));
    const active = items.filter((ban) => ban.is_active && !isPending.has(ban.player));
    const past = items.filter((ban) => !ban.is_active);
    const until = (ban) => (ban.expires ? t("until", { date: date(ban.expires) }) : t("forever"));
    box.replaceChildren(...[
      waiting.length ? el("div", { class: "stack" }, el("h2", {}, t("waiting_title")), p(t("waiting_text")),
        el("ul", { class: "list" }, waiting.map((ban) => line(ban, ban.ban ? ban.ban.reason : t("lift"), ban.ban ? (ban.ban.days ? days(ban.ban.days) : t("forever")) : "", ban.ban ? press(ban) : null)))) : null,
      active.length ? el("ul", { class: "list" }, active.map((ban) => line(ban, ban.reason, until(ban), press(ban)))) : p(t("no_bans")),
      past.length ? el("div", { class: "stack" }, el("h2", {}, t("past_bans")),
        el("ul", { class: "list" }, past.map((ban) => line(ban, ban.reason, ban.lifted ? t("lifted_on", { date: date(ban.lifted) }) : t("ended_on", { date: date(ban.expires) }), null)))) : null,
      hasMore ? row(button(t("more"), "outline", async () => { page += 1; await load(); })) : null,
    ].filter(Boolean));
  };
  show(head(t("bans"), t("bans_text")), box,
    el("div", { class: "grid grid--wide" },
      panel(el("h2", {}, t("where_title")), p(t("where_text"))),
      panel(el("h2", {}, t("around_title")), p(t("around_text"))),
      panel(el("h2", {}, t("without_title")), p(t("without_text")))));
  await load();
  return async () => { if (page === 0) await load(); };
}

// Card

/** Says which pictures players do not see yet, or will not see. */
function pictureChecks(cards) {
  const told = new Set();
  const lines = cards.flatMap((card) => [[card.project?.name, card.project?.picture, card.review.pictures.project], [card.name, card.picture, card.review.pictures.own]]);
  return lines.filter(([, picture, state]) => {
    if (!["waiting", "rejected"].includes(state) || told.has(picture)) return false;
    return told.add(picture);
  }).map(([name, , state]) => p(`${name}: ${t(`picture_${state}`)}`, state === "rejected" ? "bad" : "small"));
}

async function showCard(server) {
  const { cards, look, project } = await cardsWith(server.id, servers);
  const form = editor({ look, project, onChange: () => preview() });
  const isPublic = cards.every((card) => card.is_public);
  const isOpen = cards[0].review.is_open;
  const checks = isOpen && isPublic ? pictureChecks(cards) : [];
  const preview = () => { shown.replaceChildren(form.preview()); };
  const shown = el("div", { class: "stack" });
  const send = button(tOpen(isOpen, isPublic ? "card_send_again" : "card_send"), "solid", async () => {
    await sendCards(form.value());
    await render(true);
    tell(tOpen(isOpen, "card_sent"));
  });
  show(head(t("card")),
    el("section", { class: "panel" },
      el("div", { class: "editor" }, form.node, el("div", { class: "stack" }, el("span", { class: "label" }, t("card_preview")), shown, checks)),
      el("div", { class: "end stack" }, isPublic ? null : p(t(cards.length > 1 ? "card_warning_many" : "card_warning")), row(send))),
    p(tOpen(isOpen, "card_later")));
  form.setCards(cards);
}

// Settings

const WHOLE_DAY = "00:00-00:00";
const TIMES = {
  now: { window: WHOLE_DAY, with_players: "allowed" },
  night: { window: "02:00-05:00", with_players: "allowed" },
  empty: { window: WHOLE_DAY, with_players: "never" },
};

function updatePanel(server, updates) {
  const present = updates.choice;
  let time = Object.keys(TIMES).find((key) => present && present.mode !== "manual" && present.window === TIMES[key].window && present.with_players === TIMES[key].with_players);
  let { revision } = updates;
  const options = [["now", t("time_now")], ["night", t("time_night")]];
  if (updates.sees_players) options.push(["empty", t("time_empty")]);
  const told = p("", "good");
  const choose = async (key) => {
    const before = time;
    time = key;
    try {
      await ask(`/servers/${server.id}/updates`, "PUT", { revision, choice: { ...present, mode: "auto-delayed", ...TIMES[key] } });
      ({ revision } = await ask(`/servers/${server.id}/updates`));
      told.textContent = t("saved");
    } catch (error) {
      time = before;
      tell(explain(error), false);
    }
    picker.mark();
  };
  const picker = chips(t("when_update"), options, (key) => key === time, choose);
  return panel(el("h2", {}, t("updates_title")), p(t("updates_text")), picker.box, told);
}

async function membersPanel(server) {
  const place = el("div", { class: "stack" });
  const { items } = await ask(`/servers/${server.id}/members`);
  const others = items.filter((member) => !member.is_you);
  const invite = (isFull) => async () => {
    const { link } = await ask(`/servers/${server.id}/members`, "POST", { is_full: isFull });
    place.replaceChildren(p(t("invite_text")), el("pre", { class: "code" }, link), row(copyButton(link)));
  };
  return panel(el("h2", {}, t("members_title")),
    others.length ? el("ul", { class: "list list--plain" }, others.map((member) => {
      const name = member.name || t("role_owner");
      const remove = button(t("remove"), "quiet", async () => { await ask(`/servers/${server.id}/members/${member.id}`, "DELETE"); await render(true); });
      remove.setAttribute("aria-label", `${t("remove")}: ${name}`);
      return el("li", {}, el("span", { class: "list__name" }, name), el("span", { class: "list__cell" }, member.name ? t(`role_${member.role}`) : ""), remove);
    })) : p(t("members_none")),
    row(button(t("invite_bans"), "outline", invite(false)), button(t("invite_full"), "outline", invite(true))), place);
}

async function showSettings(server) {
  const [card, updates, members] = await Promise.all([
    ask(`/servers/${server.id}/card`),
    // A server in a container is updated by whoever runs the container.
    ask(`/servers/${server.id}/updates`).catch(() => null),
    server.role === "owner" ? membersPanel(server) : null,
  ]);
  const address = field(t("address_label"), { value: card.address, spellcheck: "false" });
  const { review, ...present } = card;
  let sure = false;
  show(head(t("settings")),
    el("div", { class: "grid grid--wide" },
      panel(el("h2", {}, t("address_title")), p(t("address_text")), address.box, row(button(t("save"), "solid", async () => {
        await ask(`/servers/${server.id}/card`, "PUT", { ...present, address: address.input.value.trim() });
        await render(true);
        tell(t("address_saved"));
      }))),
      members,
      updates?.revision ? updatePanel(server, updates) : null,
      server.role === "owner" ? panel(el("h2", {}, t("part_title")), p(t("part_text")), row(button(t("part"), "danger", async (node) => {
        if (!sure) {
          sure = true;
          node.textContent = t("part_sure");
          return;
        }
        await ask(`/servers/${server.id}`, "DELETE");
        history.replaceState(null, "", "/");
        await start();
        tell(t("parted"));
      }))) : null));
}

// Around the views

const VIEWS = { home: showHome, players: showPlayers, bans: showBans, card: showCard, settings: showSettings };

function place() {
  const [, id, view] = location.hash.split("/");
  const server = servers.find((other) => other.id === id) ?? servers.find((other) => other.id === saved.get("server")) ?? servers[0];
  return { server, view: VIEWS[view] ? view : "home" };
}

function drawFrame(server, view) {
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = t(node.dataset.i18n);
  for (const node of document.querySelectorAll("[data-i18n-aria]")) node.setAttribute("aria-label", t(node.dataset.i18nAria));
  document.documentElement.lang = locale;
  $("tabs").hidden = !server;
  $("server-box").hidden = !server;
  document.title = server ? `${t(view === "home" ? "overview" : view)} · ${server.name || t("your_server")} · OpenTrack` : t("page_title");
  if (!server) return;
  $("server").replaceChildren(...servers.map((other) => el("option", { value: other.id, selected: other.id === server.id }, other.name || shortId(other.id))));
  $("server").value = server.id;
  const views = server.role === "bans" ? ["home", "players", "bans"] : Object.keys(VIEWS);
  $("tabs-row").replaceChildren(...views.map((name) =>
    el("a", { class: "tab", href: `#/${server.id}/${name}`, "aria-current": name === view ? "page" : null }, t(name === "home" ? "overview" : name))));
}

let shown = 0;

/** Shows what the address asks for. */
async function render(isQuiet = false) {
  leave();
  const mine = ++shown;
  const isCurrent = () => mine === shown;
  const { server, view } = place();
  drawFrame(server, view);
  if (!server) {
    showNoServers();
    return;
  }
  saved.set("server", server.id);
  if (!isQuiet) show(p(t("loading")));
  try {
    const again = await VIEWS[view](server, isCurrent);
    if (!isCurrent()) return;
    const timer = setInterval(() => {
      if (!document.hidden && again) again().catch(() => { /* The next try may work. */ });
    }, REFRESH);
    leave = () => clearInterval(timer);
  } catch (error) {
    if (!isCurrent()) return;
    if (error.word === "sign_in") {
      await start();
      return;
    }
    const retry = button(t("try_again"), "outline", () => render());
    show(head(t(view === "home" ? "overview" : view)), el("div", { class: "panel panel--bad", role: "alert" }, explain(error)), row(retry));
  }
}

async function start() {
  leave();
  shown += 1;
  let isSignedIn = true;
  try {
    ({ servers } = await ask("/me"));
  } catch (error) {
    servers = [];
    isSignedIn = false;
    if (error.word !== "sign_in") {
      drawFrame();
      show(head(t("page_title")), el("div", { class: "panel panel--bad", role: "alert" }, explain(error)), row(button(t("try_again"), "outline", start)));
      return;
    }
  }
  $("person").hidden = !isSignedIn;
  const code = location.pathname.slice(1);
  if (code === "add") {
    drawFrame();
    leave = showAdd(isSignedIn ? servers : null, start);
    return;
  }
  if (!code && isSignedIn) {
    await render();
    return;
  }
  drawFrame();
  if (code) {
    try {
      await showLink(code, isSignedIn);
    } catch (error) {
      show(head(t("page_title")), el("div", { class: "panel panel--bad", role: "alert" }, explain(error)), row(button(t("try_again"), "outline", start)));
    }
  } else showSignIn();
}

$("locale").replaceChildren(...Object.entries(LOCALES).map(([code, texts]) => el("option", { value: code }, texts.language_name)));
$("locale").value = locale;
$("locale").addEventListener("change", (event) => {
  setLocale(event.target.value);
  start();
});
$("server").addEventListener("change", (event) => { location.hash = `#/${event.target.value}/${place().view}`; });
$("sign-out").addEventListener("click", async () => {
  await ask("/sign-out", "POST").catch(() => null);
  history.replaceState(null, "", "/");
  await start();
});
window.addEventListener("hashchange", async () => { await render(); main.focus(); });
start();
