// Trial: fetch the icon each FiveM server publishes about itself, and the
// icons of a few official Discord servers.
import { readFile, writeFile, mkdir } from "node:fs/promises";
const UA = "OpenTrack/1.0 (+https://opentrack.online)";
const out = "tools/trial/out";
await mkdir(out, { recursive: true });
const { projects } = JSON.parse(await readFile("site/data/projects.json", "utf8"));
const get = (url, o = {}) => fetch(url, { headers: { "user-agent": UA }, signal: AbortSignal.timeout(15000), ...o });
const report = {};
for (const p of projects) {
  if (p.online?.source !== "fivem") continue;
  for (const code of p.online.codes) {
    try {
      const join = await get(`https://cfx.re/join/${code}`);
      const base = join.headers.get("x-citizenfx-url");
      if (!base) throw new Error(`no address, HTTP ${join.status}`);
      const info = await (await get(new URL("info.json", base))).json();
      if (!info.icon) throw new Error("no icon");
      await writeFile(`${out}/${p.id}.png`, Buffer.from(info.icon, "base64"));
      report[p.id] = `fivem ${code} ok`;
      break;
    } catch (e) { report[p.id] = `fivem ${code}: ${e.message}`; }
  }
}
const invites = { "listed-samp-rp-ru": "samprp" };
for (const [id, code] of Object.entries(invites)) {
  try {
    const r = await get(`https://discord.com/api/v10/invites/${code}`);
    const { guild } = await r.json();
    if (!guild?.icon) throw new Error(`HTTP ${r.status}`);
    const img = await get(`https://cdn.discordapp.com/icons/${guild.id}/${guild.icon}.png?size=128`);
    await writeFile(`${out}/${id}.png`, Buffer.from(await img.arrayBuffer()));
    report[id] = `discord invite ok: ${guild.name}`;
  } catch (e) { report[id] = `discord: ${e.message}`; }
}
const pages = { "listed-cit": "https://discord.com/servers/cit-807136111008284703", "listed-ffs-gaming": "https://discord.com/servers/ffs-gaming-460922713100255253" };
for (const [id, url] of Object.entries(pages)) {
  try {
    const r = await get(url);
    const html = await r.text();
    const m = html.match(/https:\/\/cdn\.discordapp\.com\/icons\/\d+\/[a-z0-9_]+\.(?:png|webp|jpg)/i);
    if (!m) throw new Error(`no icon, HTTP ${r.status}`);
    const img = await get(`${m[0].replace(/\.\w+$/, ".png")}?size=128`);
    await writeFile(`${out}/${id}.png`, Buffer.from(await img.arrayBuffer()));
    report[id] = `discord page ok ${m[0]}`;
  } catch (e) { report[id] = `discord page: ${e.message}`; }
}
console.log(JSON.stringify(report, null, 1));
