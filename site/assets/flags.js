// Small flags for the languages of the listed projects, drawn here because
// Windows shows no flag emoji. Each is a simplified 20 by 14 drawing.

const stripes = (colors, vertical = false) =>
  colors.map((color, index) => (vertical
    ? `<rect x="${(index * 20) / colors.length}" width="${20 / colors.length}" height="14" fill="${color}"/>`
    : `<rect y="${(index * 14) / colors.length}" width="20" height="${14 / colors.length}" fill="${color}"/>`)).join("");

const FLAGS = {
  en: `<rect width="20" height="14" fill="#1f3b8f"/><path d="M0 0 20 14M20 0 0 14" stroke="#fff" stroke-width="2.8"/><path d="M0 0 20 14M20 0 0 14" stroke="#c8102e" stroke-width="1"/><path d="M10 0v14M0 7h20" stroke="#fff" stroke-width="4.4"/><path d="M10 0v14M0 7h20" stroke="#c8102e" stroke-width="2.4"/>`,
  ru: stripes(["#fff", "#1c3f94", "#d52b1e"]),
  uk: stripes(["#0057b7", "#ffd700"]),
  de: stripes(["#111", "#dd0000", "#ffce00"]),
  fr: stripes(["#0055a4", "#fff", "#ef4135"], true),
  ro: stripes(["#002b7f", "#fcd116", "#ce1126"], true),
  lt: stripes(["#fdb913", "#006a44", "#c1272d"]),
  pl: stripes(["#fff", "#dc143c"]),
  sr: stripes(["#c6363c", "#0c4076", "#fff"]),
  fa: stripes(["#239f40", "#fff", "#da0000"]),
  es: `<rect width="20" height="14" fill="#aa151b"/><rect y="3.5" width="20" height="7" fill="#f1bf00"/>`,
  th: `<rect width="20" height="14" fill="#a51931"/><rect y="2.33" width="20" height="9.34" fill="#fff"/><rect y="4.67" width="20" height="4.66" fill="#2d2a4a"/>`,
  cs: `<rect width="20" height="7" fill="#fff"/><rect y="7" width="20" height="7" fill="#d7141a"/><path d="M0 0 10 7 0 14z" fill="#11457e"/>`,
  ja: `<rect width="20" height="14" fill="#fff"/><circle cx="10" cy="7" r="4" fill="#bc002d"/>`,
  pt: `<rect width="20" height="14" fill="#009c3b"/><path d="M10 1.8 18 7 10 12.2 2 7z" fill="#ffdf00"/><circle cx="10" cy="7" r="2.9" fill="#002776"/>`,
  tr: `<rect width="20" height="14" fill="#e30a17"/><circle cx="7.5" cy="7" r="3.5" fill="#fff"/><circle cx="8.4" cy="7" r="2.8" fill="#e30a17"/><path d="m12.6 7 2.6-.85-1.6 2.2V5.65l1.6 2.2z" fill="#fff"/>`,
};

/** The flag for a language code, or nothing when there is no drawing for it. */
export function flag(code) {
  if (!FLAGS[code]) return null;
  const box = document.createElement("span");
  box.className = "flag";
  box.setAttribute("aria-hidden", "true");
  box.innerHTML = `<svg viewBox="0 0 20 14" width="20" height="14">${FLAGS[code]}</svg>`;
  return box;
}
