// The pages for server owners: the language, the command and the links to one
// question of the help page.

import { LOCALES, pickLocale } from "./i18n.js";
import { OWNER_TEXTS } from "./i18n-owners.js";

const KEY = "opentrack.locale";

// Private browsing may refuse storage. The choice then lasts for the page.
function savedLocale() {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

function saveLocale(value) {
  try {
    localStorage.setItem(KEY, value);
  } catch {
    // See above.
  }
}

let locale = pickLocale([savedLocale(), ...navigator.languages]);

function text(key) {
  return OWNER_TEXTS[locale]?.[key] ?? LOCALES[locale][key] ?? OWNER_TEXTS.en[key] ?? LOCALES.en[key] ?? key;
}

function applyLocale() {
  document.documentElement.lang = locale;
  document.title = `${text(document.body.dataset.title)} · OpenTrack`;
  document.querySelector('meta[name="description"]').content = text(document.body.dataset.description);
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = text(node.dataset.i18n);
}

const menu = document.getElementById("locale");
menu.append(...Object.entries(LOCALES).map(([code, { name }]) => new Option(name, code, false, code === locale)));
menu.addEventListener("change", () => {
  locale = menu.value;
  saveLocale(locale);
  applyLocale();
});
applyLocale();

const copy = document.getElementById("copy");
let timer;
copy?.addEventListener("click", async () => {
  const command = document.getElementById("command");
  let result = "copied";
  try {
    await navigator.clipboard.writeText(command.textContent);
  } catch {
    getSelection().selectAllChildren(command);
    result = "copy_failed";
  }
  copy.textContent = text(result);
  clearTimeout(timer);
  timer = setTimeout(() => (copy.textContent = text("copy")), 3000);
});

// The panel links to one answer, which has to be open then.
function openAnswer() {
  const answer = location.hash && document.getElementById(location.hash.slice(1));
  if (answer?.matches?.("details")) {
    answer.open = true;
    answer.scrollIntoView();
  }
}
addEventListener("hashchange", openAnswer);
openAnswer();
