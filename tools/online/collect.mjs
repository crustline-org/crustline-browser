// Counts the players of listed projects from public server lists and writes
// site/data/online.json. Run from the repository root: node tools/online/collect.mjs
//
// A project is counted only when site/data/projects.json names its servers:
//
//   "online": { "source": "open.mp", "addresses": ["203.0.113.10:7777"] }
//
// Servers are matched by address, never by name, because anyone can give a
// server the name of a known project.
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const USER_AGENT = "OpenTrack/1.0 (+https://opentrack.online)";
const OPEN_MP_LIST = "https://api.open.mp/servers";
const PUBLISHED = "https://opentrack.online/data/online.json";

/**
 * Sums the players of each project over its servers in the open.mp list.
 * Mirrors of one server share its name and its players, so a name counts once.
 */
export function countOpenMp(projects, list) {
  const byAddress = new Map(list.map((server) => [server.ip, server]));
  const counts = {};
  for (const project of projects) {
    if (project.online?.source !== "open.mp") continue;
    const seen = new Map();
    for (const address of project.online.addresses ?? []) {
      const server = byAddress.get(address);
      if (!server || !Number.isInteger(server.pc) || server.pc < 0) continue;
      const name = String(server.hn ?? address).trim();
      seen.set(name, Math.max(seen.get(name) ?? 0, server.pc));
    }
    if (seen.size === 0) continue;
    counts[project.id] = { players: [...seen.values()].reduce((sum, value) => sum + value, 0), servers: seen.size };
  }
  return counts;
}

async function getJson(url) {
  const response = await fetch(url, { headers: { "user-agent": USER_AGENT, accept: "application/json" }, signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  return response.json();
}

async function main() {
  const { projects } = JSON.parse(await readFile("site/data/projects.json", "utf8"));
  let result;
  try {
    const counts = countOpenMp(projects, await getJson(OPEN_MP_LIST));
    result = { updated_at: new Date().toISOString(), sources: ["open.mp server list"], counts };
    console.log(`Counted ${Object.keys(counts).length} projects.`);
    for (const [id, count] of Object.entries(counts)) console.log(`${id}: ${count.players} players on ${count.servers} servers`);
  } catch (error) {
    // The list could not be read. The numbers that are already published stay,
    // with their own time, so the page never shows a made-up moment.
    console.log(`The list could not be read: ${error.message}`);
    try {
      result = await getJson(PUBLISHED);
      console.log("Kept the numbers that are already published.");
    } catch {
      result = { updated_at: null, sources: [], counts: {} };
      console.log("Nothing is published yet either. The page will show no numbers.");
    }
  }
  await writeFile("site/data/online.json", `${JSON.stringify(result, null, 2)}\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();
