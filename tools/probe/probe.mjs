// Trial run: shows what the public server lists hold for the listed projects
// and fetches the picture each project publishes on its own site.
import { readFile, writeFile, mkdir } from "node:fs/promises";

const UA = "OpenTrackBot/1.0 (+https://opentrack.online)";
const projects = JSON.parse(await readFile("site/data/projects.json", "utf8")).projects;
const words = /gta5rp|majestic|eclipse|rmrp|redage|quant|grand|nova|gta\.?world|arizona|evolve|advance|rodina|radmir|amazing|b-zone|bzone|bugged|gta-mp|wtls|welcome to los|red county|rcrp|italy mafia|lawless|crazybob|cops and robbers|uif|united islands|convoy|fenix|samp-rp|gambit|brasil roleplay|brp|arsacia|ag:rpg|unique/i;

async function get(url, type = "text") {
  const response = await fetch(url, { headers: { "user-agent": UA }, signal: AbortSignal.timeout(20000), redirect: "follow" });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return type === "json" ? response.json() : type === "buffer" ? { buffer: Buffer.from(await response.arrayBuffer()), type: response.headers.get("content-type"), url: response.url } : { text: await response.text(), url: response.url };
}

console.log("## RAGE MP");
try {
  const list = await get("https://cdn.rage.mp/master/", "json");
  console.log("entries", Object.keys(list).length);
  for (const [address, s] of Object.entries(list)) if (words.test(s.name) || words.test(address)) console.log([address, s.players, s.name, s.url].join(" | "));
} catch (error) { console.log("failed", error.message); }

console.log("## open.mp");
try {
  const list = await get("https://api.open.mp/servers", "json");
  console.log("entries", list.length);
  for (const s of list) if (words.test(s.hn) && s.pc > 0) console.log([s.ip, s.pc, s.hn].join(" | "));
} catch (error) { console.log("failed", error.message); }

console.log("## FiveM and MTA reachability");
for (const url of ["https://servers-frontend.fivem.net/api/servers/single/6mmdj97", "https://master.mtasa.com/ase/mta/", "https://servers-frontend.fivem.net/api/servers/streamRedir/"]) {
  try {
    const r = await fetch(url, { headers: { "user-agent": UA }, signal: AbortSignal.timeout(20000) });
    console.log(url, r.status, r.headers.get("content-type"), r.headers.get("content-length"));
    await r.body?.cancel();
  } catch (error) { console.log(url, "failed", error.message); }
}

console.log("## Pictures");
await mkdir("out/raw", { recursive: true });
const manifest = {};
function attr(tag, name) { return new RegExp(`${name}\\s*=\\s*["']([^"']+)["']`, "i").exec(tag)?.[1]; }
for (const project of projects) {
  const found = [];
  try {
    const page = await get(project.website);
    const tags = page.text.match(/<(?:link|meta)\b[^>]*>/gi) ?? [];
    for (const tag of tags) {
      const rel = (attr(tag, "rel") ?? "").toLowerCase();
      const prop = (attr(tag, "property") ?? attr(tag, "name") ?? "").toLowerCase();
      if (rel.includes("apple-touch-icon")) found.push([1, attr(tag, "href")]);
      else if (rel.split(/\s+/).includes("icon")) found.push([/svg|192|180|152|144|128|96/.test(tag) ? 2 : 4, attr(tag, "href")]);
      else if (prop === "og:image" || prop === "twitter:image") found.push([3, attr(tag, "content")]);
    }
    found.push([5, "/favicon.ico"]);
    found.sort((a, b) => a[0] - b[0]);
    let saved = false;
    for (const [rank, href] of found) {
      if (!href) continue;
      try {
        const source = new URL(href.replaceAll("&amp;", "&"), page.url).href;
        const file = await get(source, "buffer");
        if (!/^image\//.test(file.type ?? "") || file.buffer.length < 300) continue;
        const ext = file.type.includes("svg") ? "svg" : file.type.includes("png") ? "png" : file.type.includes("icon") ? "ico" : file.type.includes("webp") ? "webp" : file.type.includes("gif") ? "gif" : "jpg";
        await writeFile(`out/raw/${project.id}.${ext}`, file.buffer);
        manifest[project.id] = { source, kind: rank === 3 ? "preview" : "icon", bytes: file.buffer.length };
        console.log(project.id, "ok", rank, source);
        saved = true;
        break;
      } catch { /* try the next candidate */ }
    }
    if (!saved) console.log(project.id, "no picture");
  } catch (error) { console.log(project.id, "site not read:", error.message); }
}
await writeFile("out/manifest.json", JSON.stringify(manifest, null, 2));
