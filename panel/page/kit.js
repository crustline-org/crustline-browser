// What every view of the panel uses: texts, building the page, asking the server
// and signing in.
//
// Names of players and servers are written by others, so they enter the page
// only as text, never as HTML.

import { DEFAULT_LOCALE, LOCALES, pickLocale } from "./i18n.js";

export const $ = (id) => document.getElementById(id);
export const main = $("main");
export const DAY = 24 * 60 * 60_000;
export const MODES = ["Roleplay", "Racing", "Survival", "Freeroam", "Heists"];
export const LANGUAGES = ["en", "ru", "uk", "de", "pl", "es", "pt", "fr", "tr", "ro", "cs"];
export const MAX = { summary: 45, mode: 24, languages: 8, pictureBytes: 96 * 1024, pictureSide: 640, pictureFile: 10 * 1024 * 1024 };
export const GAMES = { "app.fastermp": "FasterMP", "tech.americasm": "AmericasM", "app.vimp": "VI:MP", "mp.revive": "ReVIved-MP", "mp.sawgrass": "Sawgrass" };


export const saved = {
  get: (key) => { try { return localStorage.getItem(key); } catch { return null; } },
  set: (key, value) => { try { localStorage.setItem(key, value); } catch { /* Private windows may refuse. */ } },
};

export let locale = pickLocale([saved.get("locale"), ...navigator.languages]);

export function setLocale(code) {
  locale = code;
  saved.set("locale", code);
}

export function t(key, values = {}) {
  const text = LOCALES[locale][key] ?? LOCALES[DEFAULT_LOCALE][key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, name) => values[name] ?? "");
}

/** Texts that differ when servers are shown without waiting for a check. */
export const tOpen = (isOpen, key, values) => t(isOpen ? `open_${key}` : key, values);

// Building the page

/** An element with attributes, listeners (`onclick`) and children. */
export function el(name, attributes = {}, ...children) {
  const node = document.createElement(name);
  for (const [key, value] of Object.entries(attributes)) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else if (key === "value") node.value = value;
    else node.setAttribute(key, value === true ? "" : value);
  }
  node.append(...children.flat().filter((child) => child !== null && child !== undefined));
  return node;
}

export const p = (text, look = "") => el("p", { class: look || null }, text);
export const head = (title, text) => el("div", { class: "head" }, el("h1", {}, title), text ? p(text, "lead") : null);
export const panel = (...children) => el("section", { class: "panel" }, ...children);
export const row = (...children) => el("div", { class: "row" }, ...children);

/** A button that cannot be pressed twice. A failure is told beside it. */
export function button(label, look, action) {
  const node = el("button", { class: `button button--${look}`, type: "button" }, label);
  node.addEventListener("click", async () => {
    node.disabled = true;
    try {
      await action(node);
    } catch (error) {
      tell(explain(error), false);
    } finally {
      node.disabled = false;
    }
  });
  return node;
}

export function field(label, attributes, hint) {
  const input = el("input", { class: "input", id: `f-${Math.random().toString(36).slice(2)}`, autocomplete: "off", ...attributes });
  const box = el("div", { class: "field" }, el("label", { class: "label", for: input.id }, label), input, hint ? p(hint, "hint") : null);
  return { box, input };
}

/** Buttons of which one, or several, are chosen. */
export function chips(label, options, isChosen, choose) {
  const box = el("div", { class: "chips", role: "group", "aria-label": label });
  const nodes = options.map(([value, name]) =>
    el("button", { class: "chip", type: "button", onclick: () => { choose(value); mark(); } }, name));
  const mark = () => nodes.forEach((node, at) => node.setAttribute("aria-pressed", String(isChosen(options[at][0]))));
  mark();
  box.append(...nodes);
  return { box: el("div", {}, el("span", { class: "label" }, label), box), mark };
}

/** What has just happened, at the top of the page. */
export function tell(text, isGood = true) {
  main.querySelector("[data-told]")?.remove();
  const told = el("div", { class: `panel panel--${isGood ? "good" : "bad"}`, role: isGood ? "status" : "alert", "data-told": true }, text);
  const first = main.querySelector(".head");
  if (first) first.after(told);
  else main.prepend(told);
  told.scrollIntoView({ block: "nearest" });
}

export function show(...nodes) {
  main.replaceChildren(...nodes.flat().filter(Boolean));
}

export function copyButton(text) {
  return button(t("copy"), "outline", async (node) => {
    await navigator.clipboard.writeText(text);
    node.textContent = t("copied");
    setTimeout(() => { node.textContent = t("copy"); }, 2000);
  });
}

// Time and numbers

export const date = (time) => new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(time);
export const days = (count) => new Intl.NumberFormat(locale, { style: "unit", unit: "day", unitDisplay: "long" }).format(count);

export function ago(time) {
  const format = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const minutes = Math.round((time - Date.now()) / 60_000);
  if (minutes > -60) return format.format(Math.min(0, minutes), "minute");
  if (minutes > -24 * 60) return format.format(Math.round(minutes / 60), "hour");
  return format.format(Math.round(minutes / (24 * 60)), "day");
}

// Talking to the server

export class Failure extends Error {
  constructor(word, text) {
    super(text ?? word);
    this.word = word;
    this.text = text;
  }
}

export async function ask(path, method = "GET", body) {
  let answer;
  try {
    answer = await fetch(`/api${path}`, {
      method,
      headers: method === "GET" ? {} : { "x-panel": "1", ...(body === undefined ? {} : { "content-type": "application/json" }) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new Failure("offline");
  }
  const content = await answer.json().catch(() => null);
  if (answer.ok) return content;
  throw new Failure(content?.error ?? "internal", content?.text);
}

export function explain(error) {
  if (error.name === "NotAllowedError") return t("error_cancelled");
  if (!(error instanceof Failure)) {
    console.error(error);
    return t("error_internal");
  }
  if (error.word === "refused" && error.text) return t("error_refused", { text: error.text });
  const key = `error_${error.word}`;
  return LOCALES[DEFAULT_LOCALE][key] ? t(key) : t("error_internal");
}

// Passkeys

const toBytes = (text) => Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (letter) => letter.charCodeAt(0));
const toText = (buffer) => btoa(String.fromCharCode(...new Uint8Array(buffer))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

function credentialJson(credential, response) {
  const texts = Object.entries(response).map(([key, value]) => [key, value ? toText(value) : null]);
  return { id: credential.id, rawId: toText(credential.rawId), type: credential.type, response: Object.fromEntries(texts), extensions: {} };
}

function needPasskeys() {
  if (!window.PublicKeyCredential) throw new Failure("no_passkeys");
}

export async function register(code, name) {
  needPasskeys();
  const { id, options } = await ask("/register/begin", "POST", { code, name });
  const publicKey = { ...options, challenge: toBytes(options.challenge), user: { ...options.user, id: toBytes(options.user.id) }, excludeCredentials: [] };
  const credential = await navigator.credentials.create({ publicKey });
  const { attestationObject, clientDataJSON } = credential.response;
  return ask("/register/finish", "POST", { id, credential: credentialJson(credential, { attestationObject, clientDataJSON }) });
}

export async function signIn() {
  needPasskeys();
  const { id, options } = await ask("/sign-in/begin", "POST");
  const publicKey = { ...options, challenge: toBytes(options.challenge), allowCredentials: [] };
  const credential = await navigator.credentials.get({ publicKey });
  const { authenticatorData, clientDataJSON, signature, userHandle } = credential.response;
  return ask("/sign-in/finish", "POST", { id, credential: credentialJson(credential, { authenticatorData, clientDataJSON, signature, userHandle }) });
}

export const gameName = (id) => GAMES[id] ?? id;
