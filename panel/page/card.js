// The card of a server, or the common one of a project with several.

import { MAX, MODES, LANGUAGES, Failure, ask, button, chips, el, explain, field, gameName, p, row, t, tell } from "./kit.js";

const FORMATS = ["image/png", "image/jpeg", "image/webp"];

/** Makes any picture small enough for the list. */
async function shrink(file) {
  if (!FORMATS.includes(file.type)) throw new Failure("picture");
  if (file.size > MAX.pictureFile) throw new Failure("picture_size");
  const picture = await createImageBitmap(file).catch(() => { throw new Failure("picture"); });
  for (let side = MAX.pictureSide; side >= 160; side = Math.round(side * 0.8)) {
    const scale = Math.min(1, side / Math.max(picture.width, picture.height));
    const canvas = el("canvas", { width: Math.max(1, Math.round(picture.width * scale)), height: Math.max(1, Math.round(picture.height * scale)) });
    const context = canvas.getContext("2d");
    context.fillStyle = "#1e1e1e";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(picture, 0, 0, canvas.width, canvas.height);
    for (const quality of [0.88, 0.75, 0.6]) {
      const blob = await new Promise((done) => { canvas.toBlob(done, "image/jpeg", quality); });
      if (blob && blob.size <= MAX.pictureBytes) return toBase64(await blob.arrayBuffer());
    }
  }
  throw new Failure("picture");
}

function toBase64(buffer) {
  let text = "";
  for (const byte of new Uint8Array(buffer)) text += String.fromCharCode(byte);
  return btoa(text);
}

const pictureUrl = (base64) => `data:image/${base64.startsWith("iVBOR") ? "png" : "jpeg"};base64,${base64}`;
const image = (picture, name, look) => (picture ? el("img", { class: look, src: pictureUrl(picture), alt: "" }) : el("div", { class: look, "aria-hidden": "true" }, initials(name)));
const initials = (name) => name.split(/\s+/).filter(Boolean).slice(0, 2).map((word) => [...word][0].toUpperCase()).join("");

function ownName(code) {
  try {
    const name = new Intl.DisplayNames([code], { type: "language" }).of(code);
    return name[0].toLocaleUpperCase(code) + name.slice(1);
  } catch {
    return code;
  }
}

const EMPTY = { summary: "", mode: "", languages: [], picture: "" };

/** The card of a server and those of its project that this person manages. */
export async function cardsWith(id, servers) {
  const mayChange = servers.filter((server) => server.role !== "bans").map((server) => server.id);
  const read = async (server) => {
    const [card, state] = await Promise.all([ask(`/servers/${server}/card`), ask(`/servers/${server}`)]);
    // A name that the game gives itself is not in the settings.
    const name = card.name || state.overview?.name || "";
    return { ...card, id: server, name, given: name, game: state.overview?.game ?? "" };
  };
  const own = await read(id);
  const leaderId = own.project?.id ?? id;
  if (!own.project || (leaderId !== id && !mayChange.includes(leaderId))) return { cards: [own], look: own, project: null };
  const leader = leaderId === id ? own : await read(leaderId);
  const others = (leader.project?.servers ?? []).filter((other) => mayChange.includes(other));
  const cards = [leader, ...await Promise.all(others.map((other) => (other === id ? own : read(other))))];
  return { cards, look: leader.project ?? own, project: leader.project ?? null };
}

/** The fields. With more than one card, they are about the project. */
export function editor({ look = EMPTY, project = null, onChange, isEarly = false }) {
  let cards = [];
  let dropped = [];
  const name = field(t("card_name"), { maxlength: 64, value: project?.name ?? "", placeholder: isEarly ? t("add_from_server") : null });
  const slots = field(t("card_slots"), { type: "number", min: 1, max: 100000 });
  const summary = field(t("card_summary"), { maxlength: MAX.summary, value: look.summary });
  const left = p("", "hint");
  summary.box.append(left);
  const isOwn = look.mode && !MODES.includes(look.mode);
  const own = field(t("card_own_mode"), { maxlength: MAX.mode, value: isOwn ? look.mode : "", placeholder: t("card_own_example") });
  let mode = isOwn ? "" : look.mode;
  let languages = [...look.languages];
  let picture = look.picture;
  const modes = chips(t("card_mode"), MODES.map((value) => [value, value]), (value) => !own.input.value.trim() && value === mode, (value) => {
    mode = value === mode && !own.input.value.trim() ? "" : value;
    own.input.value = "";
    changed();
  });
  const known = [...new Set([...LANGUAGES, ...languages])];
  const spoken = chips(t("card_languages"), known.map((code) => [code, ownName(code)]), (code) => languages.includes(code), (code) => {
    if (languages.includes(code)) languages = languages.filter((other) => other !== code);
    else if (languages.length < MAX.languages) languages.push(code);
    changed();
  });
  const file = field(t("card_picture"), { type: "file", accept: FORMATS.join() }, t("card_picture_hint"));
  file.input.className = "";
  const drop = button(t("card_no_picture"), "quiet", () => { picture = ""; file.input.value = ""; changed(); });
  file.box.append(row(drop));
  const onPicture = (input, use) => input.addEventListener("change", async () => {
    if (!input.files[0]) return;
    try {
      use(await shrink(input.files[0]));
      changed();
    } catch (error) {
      input.value = "";
      tell(explain(error), false);
    }
  });
  onPicture(file.input, (chosen) => { picture = chosen; });
  const list = el("div", { class: "servers" });
  const listBox = el("div", {}, el("span", { class: "label" }, t("project_servers")), list);
  const isMany = () => cards.length > 1;

  const drawList = () => {
    listBox.hidden = !isMany();
    slots.box.hidden = isMany();
    name.box.querySelector("label").textContent = t(isMany() ? "project_name" : "card_name");
    file.box.querySelector("label").textContent = t(isMany() ? "project_picture" : "card_picture");
    if (!isMany()) return;
    list.replaceChildren(...cards.map((card, at) => {
      const own = { class: "input", autocomplete: "off" };
      const title = el("input", { ...own, value: card.name, maxlength: 64, "aria-label": `${t("card_name")} ${at + 1}` });
      const count = el("input", { ...own, value: card.max_players, type: "number", min: 1, max: 100000, "aria-label": `${t("card_slots")} ${at + 1}` });
      title.addEventListener("input", () => { card.name = title.value; changed(); });
      count.addEventListener("input", () => { card.max_players = Number(count.value) || 0; changed(); });
      const remove = el("button", { class: "button button--quiet", type: "button", "aria-label": `${t("remove")}: ${card.name}` }, "×");
      remove.addEventListener("click", () => {
        dropped.push(card);
        const rest = cards.filter((other) => other !== card);
        if (rest.length === 1) {
          name.input.value = rest[0].name;
          picture = rest[0].picture || picture;
        }
        cards = rest;
        drawList();
        changed();
      });
      const input = el("input", { class: "visually-hidden", type: "file", accept: FORMATS.join(), "aria-label": `${t("server_picture")}: ${card.name}` });
      onPicture(input, (chosen) => { card.picture = chosen; });
      const same = el("button", { class: "link", type: "button" }, t("server_picture_same"));
      same.addEventListener("click", () => { card.picture = ""; input.value = ""; changed(); input.focus(); });
      const shown = el("span", { class: "servers__shown" });
      const told = el("span", { class: "small" });
      card.drawPicture = () => {
        shown.replaceChildren(image(card.picture || picture, card.name, "servers__picture"));
        told.textContent = t(card.picture ? "server_picture_own" : "server_picture_common");
        same.hidden = !card.picture;
      };
      return el("div", { class: "servers__row" }, title, count, remove,
        el("div", { class: "servers__about" }, el("label", { class: "servers__choose" }, input, shown, el("span", { class: "link" }, t("server_picture_choose"))), told, same));
    }));
  };

  /** Keeps what the person has written already. */
  const setCards = (next) => {
    const present = new Map(cards.map((card) => [card.id, card]));
    const had = cards.length;
    const before = cards.map((card) => card.id).join();
    const gone = new Set(dropped.map((card) => card.id));
    cards = next.filter((card) => !gone.has(card.id))
      // Only a picture that differs from that of the project is one of its own.
      .map((card) => present.get(card.id) ?? { ...card, picture: card.picture === look.picture ? "" : card.picture });
    if (cards.length === 1) {
      if (!name.input.value) name.input.value = cards[0].name;
      if (!slots.input.value) slots.input.value = cards[0].max_players;
    } else if (cards.length > 1 && (!name.input.value || (had === 1 && name.input.value === cards[0].name))) {
      name.input.value = project?.name ?? commonName(cards.map((card) => card.name));
    }
    // Drawing them again would take away what the person is typing or choosing.
    if (cards.map((card) => card.id).join() !== before) drawList();
    changed();
  };

  const value = () => {
    const common = { summary: summary.input.value.trim(), mode: own.input.value.trim() || mode, languages, picture };
    const title = name.input.value.trim();
    const single = { ...cards[0], picture, name: title, max_players: Number(slots.input.value) || 0 };
    return { title, common, cards: isMany() ? cards : cards.length ? [single] : [], dropped };
  };

  const preview = () => {
    const { title, common, cards: shown } = value();
    const name = title || t("your_server");
    const total = shown.reduce((sum, card) => sum + (Number(card.max_players) || 0), 0);
    const line = [common.mode, shown[0] ? gameName(shown[0].game) : "", languages.map(ownName).join(", ")].filter(Boolean).join(" · ");
    return el("div", { class: "card" },
      image(picture, name, "card__picture"),
      el("div", { class: "card__text" }, el("div", { class: "card__title" }, el("span", {}, name), total ? el("span", {}, `0 / ${total}`) : ""),
        common.summary ? el("span", {}, common.summary) : "", el("span", { class: "small" }, line)),
      isMany() ? el("ul", { class: "card__servers" }, shown.map((card) => el("li", {}, image(card.picture || picture, card.name, "servers__picture"), el("span", {}, card.name), el("span", {}, `0 / ${card.max_players}`)))) : "");
  };

  function changed() {
    left.textContent = t("card_left", { count: MAX.summary - [...summary.input.value].length });
    drop.hidden = !picture;
    if (isMany()) for (const card of cards) card.drawPicture?.();
    modes.mark();
    onChange();
  }

  /** What is missing, or nothing. */
  const problem = () => {
    const { title, cards: present } = value();
    if (!title || present.some((card) => !card.name.trim())) return "error_server_name";
    return null;
  };

  for (const { input } of [name, slots, summary, own]) input.addEventListener("input", changed);
  drawList();
  left.textContent = t("card_left", { count: MAX.summary - [...summary.input.value].length });
  drop.hidden = !picture;
  const node = el("div", { class: "stack stack--wide" }, el("div", { class: "fields" }, name.box, slots.box), listBox, summary.box, modes.box, own.box, spoken.box, file.box);
  return { node, setCards, value, preview, problem, focus: () => name.input.focus() };
}

/** "Night City #1" and "Night City #2" make "Night City". */
function commonName(names) {
  let common = names[0];
  while (!names.every((name) => name.startsWith(common))) common = common.slice(0, -1);
  return common.replace(/[\s#№\-–|:.([]+$/, "") || names[0];
}

/** Sends all cards. Doing it again after a failure does no harm. */
export async function sendCards({ title, common, cards, dropped }) {
  if (!title || cards.some((card) => !card.name.trim())) throw new Failure("server_name");
  const put = async (id, change) => {
    const { is_approved, ...present } = await ask(`/servers/${id}/card`);
    await ask(`/servers/${id}/card`, "PUT", { ...present, ...change(present) });
  };
  const ids = cards.map((card) => card.id);
  const present = cards.length > 1 ? await Promise.all(ids.map((id) => ask(`/servers/${id}/card`))) : [];
  const at = Math.max(0, present.findIndex((card) => card.project?.servers));
  const leader = ids[at];
  const gone = dropped.map((card) => card.id);
  // Those of the project that somebody else manages stay in it.
  const others = [...new Set([...(present[at]?.project?.servers ?? []), ...ids])].filter((id) => id !== leader && !gone.includes(id));
  await Promise.all(cards.map((card) => put(card.id, (known) => ({
    ...common,
    // A list that shows only the server needs a picture too.
    picture: card.picture || common.picture,
    // Without a change, the game goes on giving the name.
    name: !known.name && known.asks_game && card.name.trim() === card.given ? "" : card.name.trim(),
    max_players: Number(card.max_players) || 0,
    is_public: true,
    project: cards.length < 2 ? null : card.id === leader ? { name: title, servers: others, ...common } : { id: leader },
  }))));
  await Promise.all(gone.map((id) => put(id, (known) => (known.project ? { project: null } : {}))));
}
