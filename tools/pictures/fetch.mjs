// Fetches the picture each listed project publishes on its own site: its
// touch icon, its icon, or its preview picture. Run from the repository root.
// A site that refuses the request is left alone and keeps the neutral tile.
import { readFile, writeFile, mkdir } from "node:fs/promises";

const USER_AGENT = "OpenTrack/1.0 (+https://opentrack.online)";
const projects = JSON.parse(await readFile("site/data/projects.json", "utf8")).projects;

async function get(url, binary = false) {
  const response = await fetch(url, { headers: { "user-agent": USER_AGENT }, signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return binary
    ? { buffer: Buffer.from(await response.arrayBuffer()), type: response.headers.get("content-type") ?? "" }
    : { text: await response.text(), url: response.url };
}

const attribute = (tag, name) => new RegExp(`${name}\\s*=\\s*["']([^"']+)["']`, "i").exec(tag)?.[1];

await mkdir("out/raw", { recursive: true });
const sources = {};
for (const project of projects) {
  try {
    const page = await get(project.website);
    const found = [];
    for (const tag of page.text.match(/<(?:link|meta)\b[^>]*>/gi) ?? []) {
      const rel = (attribute(tag, "rel") ?? "").toLowerCase();
      const property = (attribute(tag, "property") ?? attribute(tag, "name") ?? "").toLowerCase();
      if (rel.includes("apple-touch-icon")) found.push([1, attribute(tag, "href")]);
      else if (rel.split(/\s+/).includes("icon")) found.push([2, attribute(tag, "href")]);
      else if (property === "og:image" || property === "twitter:image") found.push([3, attribute(tag, "content")]);
    }
    found.push([4, "/favicon.ico"]);
    found.sort((a, b) => a[0] - b[0]);
    let saved = false;
    for (const [rank, href] of found) {
      if (!href || saved) continue;
      try {
        const source = new URL(href.replaceAll("&amp;", "&"), page.url).href;
        const file = await get(source, true);
        if (!file.type.startsWith("image/") || file.buffer.length < 300) continue;
        const extension = file.type.includes("svg") ? "svg" : file.type.includes("png") ? "png" : file.type.includes("icon") ? "ico" : file.type.includes("webp") ? "webp" : "jpg";
        await writeFile(`out/raw/${project.id}.${extension}`, file.buffer);
        sources[project.id] = { source, kind: rank === 3 ? "preview" : "icon" };
        console.log(project.id, "saved", source);
        saved = true;
      } catch { /* try the next candidate */ }
    }
    if (!saved) console.log(project.id, "no picture found");
  } catch (error) {
    console.log(project.id, "site not read:", error.message);
  }
}
await writeFile("out/sources.json", `${JSON.stringify(sources, null, 2)}\n`);
