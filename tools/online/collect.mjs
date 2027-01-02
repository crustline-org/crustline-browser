// Counts the players of listed projects from public server lists and writes
// site/data/online.json. Run from the repository root: node tools/online/collect.mjs
//
// A project is counted only when site/data/projects.json names its servers:
//
//   "online": { "source": "open.mp", "addresses": ["203.0.113.10:7777"] }
//   "online": { "source": "mta", "addresses": ["203.0.113.10:22003"] }
//   "online": { "source": "fivem", "codes": ["abc123"], "match": "Project name" }
//
// Servers are matched by address or by join code, never by name alone,
// because anyone can give a server the name of a known project.
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const USER_AGENT = "OpenTrack/1.0 (+https://opentrack.online)";
const OPEN_MP_LIST = "https://api.open.mp/servers";
const MTA_LIST = "https://master.mtasa.com/ase/mta/";
const FIVEM_JOIN = "https://cfx.re/join/";
const SERVERS = "https://panel.opentrack.online/servers.json";
/** All servers that the launcher shows, beside the ids of the listed projects. */
const OWN = "opentrack";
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

/**
 * Reads the server list of the MTA master server. The layout follows the
 * reader in the MTA client: big-endian numbers, strings with a length byte.
 */
export function parseMtaList(data) {
  if (data.length < 20 || data.readUInt32BE(data.length - 4) !== 0x12345679) throw new Error("the MTA list has no end marker");
  let at = 4;
  const flags = data.readUInt32BE(at);
  at += 8; // the flags and a sequence number
  let count = data.readUInt32BE(at);
  at += 4;
  if (!(flags & 0x4)) throw new Error("the MTA list carries no player counts");
  const servers = [];
  while (at + 8 <= data.length - 4 && count-- > 0) {
    const next = at + data.readUInt16BE(at);
    // The four bytes of the address come in reverse order.
    const ip = `${data[at + 5]}.${data[at + 4]}.${data[at + 3]}.${data[at + 2]}:${data.readUInt16BE(at + 6)}`;
    let field = at + 8;
    const pc = data.readUInt16BE(field);
    field += 2;
    if (flags & 0x8) field += 2; // the player limit
    if (flags & 0x10) field += 1 + data[field]; // the game name
    const hn = flags & 0x20 ? data.toString("utf8", field + 1, field + 1 + data[field]) : ip;
    servers.push({ ip, hn, pc });
    if (next <= at) break;
    at = next;
  }
  return servers;
}

/** Sums the players of each project over its servers in the MTA list. */
export function countMta(projects, list) {
  const asOpenMp = projects.map((project) => (project.online?.source === "mta" ? { ...project, online: { ...project.online, source: "open.mp" } } : { id: project.id }));
  return countOpenMp(asOpenMp, list);
}

/**
 * Asks each FiveM server of a project for its own public status. The join
 * code is resolved by the Cfx.re registry. A server is counted only when its
 * name carries the text given in `match`, so a code that has moved to another
 * server adds nothing.
 */
export async function countFivem(projects, ask = askFivemServer) {
  const counts = {};
  for (const project of projects) {
    if (project.online?.source !== "fivem") continue;
    const match = String(project.online.match ?? "").toLowerCase();
    let players = 0;
    let servers = 0;
    for (const code of project.online.codes ?? []) {
      try {
        const status = await ask(code);
        if (!match || !String(status.hostname ?? "").toLowerCase().includes(match)) continue;
        if (!Number.isInteger(status.clients) || status.clients < 0) continue;
        players += status.clients;
        servers += 1;
      } catch {
        // A server that does not answer is left out of the sum.
      }
    }
    if (servers > 0) counts[project.id] = { players, servers };
  }
  return counts;
}

/**
 * The number a project shows on its own page. `pattern` is a regular
 * expression with one group around the number, tried on the page's visible
 * text. Spaces inside the number, as in "15 573", are allowed.
 */
export function readSiteNumber(html, pattern) {
  const text = html.replace(/<script[\s\S]*?<\/script>|<style[\s\S]*?<\/style>/gi, " ").replace(/<[^>]+>/g, " ").replace(/&nbsp;|\s+/g, " ");
  const found = text.match(new RegExp(pattern, "i"));
  if (!found) return null;
  const players = Number(found[1].replace(/\D/g, ""));
  return found[1].trim() !== "" && Number.isInteger(players) ? players : null;
}

/** The sum over a status file of the form `{ query: [{ online }] }`, which a project publishes for its launcher. */
export function sumStatus(status) {
  const servers = (status?.query ?? []).filter((server) => Number.isInteger(server.online) && server.online >= 0);
  if (servers.length === 0) return null;
  return { players: servers.reduce((sum, server) => sum + server.online, 0), servers: servers.length };
}

/** Projects that publish their own number, on their site or in a status file. */
export async function countOwn(projects, read = getText) {
  const counts = {};
  for (const project of projects) {
    const rule = project.online;
    if (rule?.source !== "site" && rule?.source !== "status") continue;
    try {
      const body = await read(rule.url);
      if (rule.source === "status") {
        const sum = sumStatus(JSON.parse(body));
        if (sum) counts[project.id] = sum;
      } else {
        const players = readSiteNumber(body, rule.pattern);
        if (players !== null) counts[project.id] = { players, servers: 1 };
      }
    } catch {
      // A project whose page does not answer keeps its last number.
    }
  }
  return counts;
}

/** The servers that players join through the launcher, as one number for the chart. */
export function countServers({ servers }) {
  const players = servers.map((server) => server.players).filter((count) => Number.isInteger(count) && count >= 0);
  return { [OWN]: { players: players.reduce((sum, count) => sum + count, 0), servers: players.length } };
}

async function getText(url) {
  const response = await fetch(url, { headers: { "user-agent": USER_AGENT }, signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.text();
}

async function askFivemServer(code) {
  const join = await fetch(FIVEM_JOIN + code, { headers: { "user-agent": USER_AGENT }, redirect: "manual", signal: AbortSignal.timeout(15_000) });
  await join.body?.cancel();
  const home = join.headers.get("x-citizenfx-url");
  if (!home) throw new Error(`no address for ${code}`);
  const base = home.startsWith("http") ? home : `http://${home}`;
  return getJson(new URL("dynamic.json", base.endsWith("/") ? base : `${base}/`), 15_000);
}

async function getJson(url, wait = 30_000) {
  const response = await fetch(url, { headers: { "user-agent": USER_AGENT, accept: "application/json" }, signal: AbortSignal.timeout(wait) });
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  return response.json();
}

async function getBuffer(url) {
  const response = await fetch(url, { headers: { "user-agent": USER_AGENT }, signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

const KEEP_MS = 48 * 3600_000;
const HISTORY_MS = 48 * 3600_000;

/**
 * Joins the fresh counts with what is already published. A project whose
 * source did not answer keeps its last number, with the time it was taken,
 * for up to two days. The total of each run is added to the history.
 */
export function merge(previous, fresh, sources, now) {
  const counts = {};
  for (const [id, count] of Object.entries(previous?.counts ?? {})) {
    const at = Date.parse(count.at ?? previous.updated_at ?? "");
    if (Number.isFinite(at) && now - at <= KEEP_MS) counts[id] = { ...count, at: new Date(at).toISOString() };
  }
  const stamp = new Date(now).toISOString();
  for (const [id, count] of Object.entries(fresh)) counts[id] = { ...count, at: stamp };
  const history = (previous?.history ?? []).filter((point) => now - Date.parse(point.at) <= HISTORY_MS && Number.isInteger(point.players));
  if (sources.length > 0) history.push({ at: stamp, players: Object.values(counts).reduce((sum, count) => sum + count.players, 0) });
  return { updated_at: sources.length > 0 ? stamp : previous?.updated_at ?? null, sources, counts, history };
}

async function main() {
  const { projects } = JSON.parse(await readFile("site/data/projects.json", "utf8"));
  const readers = [
    ["open.mp server list", async () => countOpenMp(projects, await getJson(OPEN_MP_LIST))],
    ["MTA master server list", async () => countMta(projects, parseMtaList(await getBuffer(MTA_LIST)))],
    ["FiveM servers, asked one by one", async () => countFivem(projects)],
    ["Numbers the projects publish themselves", async () => countOwn(projects)],
    ["Servers of the launcher", async () => countServers(await getJson(SERVERS))],
  ];
  const fresh = {};
  const sources = [];
  for (const [name, read] of readers) {
    try {
      const found = await read();
      Object.assign(fresh, found);
      sources.push(name);
      console.log(`${name}: ${Object.keys(found).length} projects`);
      for (const [id, count] of Object.entries(found)) console.log(`  ${id}: ${count.players} players on ${count.servers} servers`);
    } catch (error) {
      console.log(`${name}: could not be read (${error.message})`);
    }
  }
  let previous = null;
  try {
    previous = await getJson(PUBLISHED);
  } catch (error) {
    console.log(`Nothing published could be read (${error.message}). The history starts again.`);
  }
  const listed = new Set([OWN, ...projects.map((project) => project.id)]);
  const result = merge(previous, fresh, sources, Date.now());
  for (const id of Object.keys(result.counts)) if (!listed.has(id)) delete result.counts[id];
  console.log(`Published: ${Object.keys(result.counts).length} projects, ${result.history.length} points of history.`);
  await writeFile("site/data/online.json", `${JSON.stringify(result, null, 2)}\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();
