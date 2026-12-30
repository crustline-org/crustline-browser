// The page on which somebody adds servers: one command, one card, one button.
// It keeps asking what the command does on the machine of the server.

import { $, Failure, ask, button, copyButton, el, explain, gameName, locale, main, p, register, row, saved, show, signIn, t, tOpen } from "./kit.js";
import { cardsWith, editor, sendCards } from "./card.js";

const PAUSE = 2_000;
/** An installation can be quiet for a while, but not for so long. In seconds. */
const SILENCE = 150;
const DRAFT = "add-draft";
const SOURCE = "https://github.com/crustline-org/crustline-core";
const SITE_SOURCE = "https://github.com/crustline-org/crustline-browser";

/** `servers` are those of the person, or `null` if nobody has signed in.
    Returns a function that ends the view. */
export function showAdd(servers, restart) {
  let isEnded = false;
  let state = null;
  let timer;
  let isSending = false;
  let isSent = false;
  let problem = "";
  /** Projects and servers to which the new ones can be added. */
  let groups = null;
  let target = "";
  let shownLive = "";

  const live = el("div", { class: "live", "aria-live": "polite" });
  const command = el("div", { class: "stack" });
  const source = el("div", {}, el("span", { class: "label" }, t("add_source")),
    el("ul", { class: "links" },
      el("li", {}, el("a", { href: SOURCE, target: "_blank", rel: "noopener" }, t("add_source_program")), el("span", { class: "small" }, "GitHub, Apache 2.0")),
      el("li", {}, el("a", { href: SITE_SOURCE, target: "_blank", rel: "noopener" }, t("add_source_site")), el("span", { class: "small" }, "GitHub, Apache 2.0")),
      el("li", {}, el("a", { href: `${SOURCE}/releases`, target: "_blank", rel: "noopener" }, t("add_source_files")), el("span", { class: "small" }, "GitHub"))));
  const into = el("div", { hidden: true });
  const shownCard = el("div");
  const why = el("span", { class: "small", role: "status" });
  const warning = p("");
  const finish = el("div", { class: "stack" });
  const draft = (() => { try { return JSON.parse(saved.get(DRAFT)); } catch { return null; } })();
  const formBox = el("div");
  let form;
  const makeForm = (options) => {
    form = editor({ isEarly: true, ...options, onChange: () => { if (form) changed(); } });
    formBox.replaceChildren(form.node);
  };

  const step = (number, title, ...body) => el("section", { class: "way" },
    el("div", { class: "way__rail" }, el("span", { class: "way__dot" }, number), el("i")),
    el("div", { class: "way__body" }, el("h2", {}, title), ...body));
  const steps = [
    step("1", t("add_step_command"), command, live, source),
    step("2", t("add_step_card"), into, formBox),
    step("3", t("add_step_send"), finish),
  ];
  const mark = (at, isDone, isNow) => {
    steps[at].className = `way${isDone ? " way--done" : isNow ? " way--now" : ""}`;
    steps[at].querySelector(".way__dot").textContent = isDone ? "✓" : String(at + 1);
  };

  /** The list of the launcher decides whether servers wait for a check. */
  const drawTexts = () => {
    steps[2].querySelector("h2").textContent = tOpen(state?.is_open, "add_step_send");
    send.textContent = tOpen(state?.is_open, "card_send");
  };

  const send = button(t("card_send"), "solid", async () => {
    problem = "";
    isSending = true;
    try {
      // Sending needs an owner. The browser asks for the PIN here.
      if (!servers) await register(undefined, "");
      else if (!state.is_claimed) await ask("/add/claim", "POST");
      servers ??= [];
      await sendCards(form.value());
      isSent = true;
      saved.set(DRAFT, "null");
    } catch (error) {
      problem = explain(error);
    } finally {
      isSending = false;
    }
    await poll();
  });
  const known = button(t("sign_in"), "outline", async () => {
    await signIn();
    await ask("/add/claim", "POST");
    await restart();
  });
  const form3 = el("div", { class: "stack" }, warning, row(send, why), servers ? null : row(p(t("add_known"), "small"), known));

  // What the command does

  const line = (kind, text, more) => el("li", {}, el("span", { class: `mark mark--${kind}`, "aria-hidden": "true" }, { yes: "✓", no: "!", wait: "" }[kind]),
    el("div", {}, text, more ? el("div", { class: "small" }, more) : null));
  const question = (title, text, ...body) => el("div", { class: "ask" }, el("h3", {}, title), text ? p(text) : null, ...body);
  const names = (list) => new Intl.ListFormat(locale, { type: "conjunction" }).format(list);
  const when = (time) => new Intl.DateTimeFormat(locale, { weekday: "long", hour: "2-digit", minute: "2-digit" }).format(time);
  const say = (run, value) => async () => {
    await ask("/add/answer", "POST", { run: run.run, question: run.question, answer: value() });
    await poll();
  };

  const chooseServers = (run) => {
    const boxes = run.servers.map(() => el("input", { type: "checkbox", checked: true }));
    return question(t("add_choose"), t("add_choose_text"),
      ...run.servers.map((server, at) => el("label", { class: "tick" }, boxes[at], el("span", {}, server.name, el("span", { class: "small" }, ` ${server.directory}, ${server.port}`)))),
      row(button(t("add_chosen"), "solid", async () => {
        const chosen = boxes.flatMap((box, at) => (box.checked ? [at] : []));
        if (chosen.length) await say(run, () => chosen)();
      })));
  };

  const chooseTime = (run) => {
    const isMany = run.servers.length > 1;
    const night = new Date();
    night.setHours(5, 0, 0, 0);
    if (night <= new Date()) night.setDate(night.getDate() + 1);
    const local = (date) => new Date(date - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
    const input = el("input", { class: "input", type: "datetime-local", value: local(night), min: local(new Date()), max: local(new Date(Date.now() + 7 * 24 * 60 * 60_000)), "aria-label": t("add_restart_other") });
    const other = el("div", { class: "row", hidden: true }, input, button(t("add_restart_set"), "solid", async () => {
      const time = new Date(input.value).getTime();
      if (!(time > Date.now()) || !input.checkValidity()) {
        input.reportValidity();
        input.focus();
        return;
      }
      await say(run, () => ({ at: time }))();
    }));
    return question(t(isMany ? "add_restart_many" : "add_restart"), t("add_restart_text"),
      row(button(t("add_restart_now"), "solid", say(run, () => "now")),
        button(t("add_restart_night", { time: new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(night) }), "outline", say(run, () => ({ at: night.getTime() }))),
        button(t("add_restart_other"), "outline", async () => { other.hidden = false; input.focus(); }),
        button(t("add_restart_self"), "outline", say(run, () => "never"))), other);
  };

  const drawRun = (run) => {
    const lines = [];
    let asks = null;
    const isMany = run.servers.length > 1;
    const found = () => line("yes", t(isMany ? "add_found_many" : "add_found", { name: names(run.servers.map((server) => server.name)) }), `FasterMP, ${t("add_port")} ${run.servers.map((server) => server.port).join(", ")}`);
    switch (run.step) {
      case "searching": lines.push(line("wait", t("add_searching"))); break;
      case "no_game": lines.push(line("no", t("add_no_game"), t("add_no_game_text"))); break;
      case "choose":
        lines.push(line("yes", t("add_found_several", { count: run.servers.length })));
        if (run.question) asks = chooseServers(run);
        break;
      case "failed": lines.push(line("no", t("add_failed"), run.error)); break;
      default: lines.push(found());
    }
    if (run.step === "installing") lines.push(line("wait", t("add_installing")));
    if (["restart", "restarting", "restart_yourself", "done"].includes(run.step)) lines.push(line("yes", t("add_installed")));
    if (run.step === "restart" && run.question) asks = chooseTime(run);
    if (run.step === "restarting" || (run.step === "restart" && !run.question)) lines.push(line("wait", t("add_restarting")));
    if (run.step === "restart_yourself") lines.push(line("no", t("add_restart_later"), t("add_restart_later_text")));
    if (run.step === "done" && run.restart_at) lines.push(line("yes", t(run.restart_at > Date.now() ? "add_restart_at" : "add_restarted", { time: when(run.restart_at) })));
    if (run.silent > SILENCE && !["done", "failed", "restart_yourself"].includes(run.step)) lines.push(line("no", t("add_silent"), t("add_silent_text")));
    return [el("ul", { class: "lines" }, lines), asks];
  };

  const drawLive = () => {
    // Only what has changed, so that nobody loses what they are typing.
    const known = JSON.stringify([state.runs.map(({ silent, ...run }) => [run, silent > SILENCE, run.restart_at > Date.now()]), state.servers.map((server) => [server.id, server.name, server.is_here, server.is_reachable])]);
    if (known === shownLive) return;
    shownLive = known;
    const rows = state.runs.flatMap(drawRun);
    if (!state.runs.length && !state.servers.length) rows.push(el("ul", { class: "lines" }, line("wait", t("add_waiting"))));
    if (state.servers.length) {
      rows.push(el("ul", { class: "lines" }, state.servers.map((server) => {
        const name = { name: server.name || t("your_server") };
        if (!server.is_here) return line("wait", t("add_joining", name));
        if (server.is_reachable === false) return line("no", t("add_closed", { ...name, port: server.port }), t("add_closed_again"));
        return line("yes", t("add_open", name));
      })));
      const closed = [...new Set(state.servers.filter((server) => server.is_here && server.is_reachable === false).map((server) => server.port))];
      if (closed.length) rows.push(question(t("add_port_title", { port: closed.join(", ") }), t("add_port_text")));
    }
    live.replaceChildren(...rows.filter(Boolean));
  };

  const drawCommand = () => {
    const isBusy = state.runs.some((run) => !["done", "failed", "restart_yourself"].includes(run.step) && run.silent <= SILENCE);
    const text = `curl -fsSL https://opentrack.online/install.sh | sh -s ${state.code}`;
    if (command.dataset.text === `${isBusy}${text}${state.servers.length > 0}`) return;
    command.dataset.text = `${isBusy}${text}${state.servers.length > 0}`;
    command.hidden = isBusy;
    source.hidden = isBusy || state.servers.length > 0;
    command.replaceChildren(el("div", { class: "command" }, el("code", {}, text), copyButton(text)), p(t(state.servers.length ? "add_more" : "add_needs"), "small"));
    command.querySelector("button").className = `button button--${state.servers.length ? "outline" : "solid"}`;
  };

  // The card

  /** The servers of this person that a new one could join, by project. */
  const loadGroups = async () => {
    const isNew = new Set(state.servers.filter((server) => !server.is_public).map((server) => server.id));
    const found = new Map();
    // Those that were just sent are among them, and may have been away.
    ({ servers } = await ask("/me"));
    for (const server of servers.filter((other) => other.is_here && other.role !== "bans" && !isNew.has(other.id))) {
      const group = await cardsWith(server.id, servers).catch(() => null);
      if (group) found.set(group.cards[0].id, group);
    }
    groups = found;
    // Those that were added here before belong together.
    const before = state.servers.find((server) => server.is_public);
    const group = before && [...found.values()].find((other) => other.cards.some((card) => card.id === before.id));
    if (group) choose(group.cards[0].id);
    const options = [["", t("add_alone")], ...[...found].map(([id, other]) => [id, other.project?.name ?? other.cards[0].name])];
    into.hidden = options.length < 2 || !isNew.size;
    const nodes = options.map(([id, name]) => el("button", { class: "chip", type: "button", "aria-pressed": String(id === target), onclick: () => {
      choose(id);
      nodes.forEach((node, at) => node.setAttribute("aria-pressed", String(options[at][0] === target)));
      drawCards();
    } }, name));
    into.replaceChildren(el("span", { class: "label" }, t("add_into")), el("div", { class: "chips", role: "group", "aria-label": t("add_into") }, nodes));
  };

  const choose = (id) => {
    target = id;
    const group = groups.get(id);
    makeForm(group ? { look: group.look, project: group.project } : {});
  };

  const drawCards = () => {
    const present = groups?.get(target)?.cards ?? [];
    const added = state.servers.filter((server) => server.name && !server.is_public && !present.some((card) => card.id === server.id));
    form.setCards([...present, ...added.map((server) => ({ ...server, given: server.name }))]);
  };

  const fresh = () => state?.servers.filter((server) => !server.is_public) ?? [];

  const changed = () => {
    shownCard.replaceChildren(form.preview());
    if (!state) return;
    const { title, common, cards } = form.value();
    if (!isSent && !target) saved.set(DRAFT, JSON.stringify(common));
    const isBusy = state.runs.some((run) => ["searching", "no_game", "choose", "installing"].includes(run.step) && run.silent <= SILENCE);
    const isReady = fresh().length > 0 && !isBusy && fresh().every((server) => server.is_here && server.is_reachable !== false);
    const isFilled = Boolean(title && common.summary && !form.problem());
    const missing = isSending ? "" : problem || (!state.servers.length ? t("add_first_command") : !isReady ? t("add_first_connect") : form.problem() ? t(form.problem()) : !common.summary ? t("add_first_line") : "");
    if (!isSending) send.disabled = !isReady || !isFilled;
    if (why.textContent !== missing) why.textContent = missing;
    warning.textContent = t(cards.length > 1 ? "card_warning_many" : "card_warning");
    const isAllSent = state.servers.length > 0 && !fresh().length;
    mark(0, state.servers.length > 0 && !isBusy && state.servers.every((server) => server.is_here && server.is_reachable !== false), true);
    mark(1, isAllSent || isFilled, state.runs.length > 0 || state.servers.length > 0);
    mark(2, isAllSent, isReady && isFilled);
    steps[1].hidden = isAllSent;
    const kind = isAllSent ? "sent" : "form";
    if (finish.dataset.kind === kind) return;
    finish.dataset.kind = kind;
    finish.replaceChildren(...(isAllSent ? [el("div", { class: "panel panel--good", role: "status" },
      el("h3", {}, tOpen(state.is_open, state.servers.length > 1 ? "add_sent_many" : "add_sent")), p(tOpen(state.is_open, "add_sent_text")),
      row(el("a", { class: "button button--outline", href: "/" }, t("take"))))] : [form3]));
  };

  async function poll() {
    clearTimeout(timer);
    if (isEnded) return;
    try {
      if (!document.hidden && !isSending) {
        const next = state ? await ask("/add") : await ask("/add", "POST", {});
        if (isEnded || isSending) return;
        const before = fresh().length;
        state = next;
        $("person").hidden = !servers;
        if (!groups && servers) await loadGroups();
        else if (groups && before === 0 && fresh().length) await loadGroups();
        drawTexts();
        drawLive();
        drawCommand();
        drawCards();
        changed();
      }
    } catch (error) {
      if (error instanceof Failure && error.word === "not_found") state = null;
      problem = explain(error);
      changed();
      problem = "";
    }
    clearTimeout(timer);
    if (!isEnded) timer = setTimeout(poll, PAUSE);
  }

  makeForm(draft ? { look: { summary: "", mode: "", languages: [], picture: "", ...draft } } : { look: { summary: "", mode: "", languages: [locale], picture: "" } });
  document.title = `${t("add_server")} · OpenTrack`;
  show(el("div", { class: "head" }, el("h1", {}, t("add_title")), p(t("add_lead"), "lead")),
    el("div", { class: "add" }, el("div", {}, steps), el("aside", { class: "stack" }, el("span", { class: "label" }, t("card_preview")), shownCard)));
  changed();
  main.focus({ preventScroll: true });
  poll();
  return () => { isEnded = true; clearTimeout(timer); };
}
