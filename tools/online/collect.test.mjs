import assert from "node:assert/strict";
import { test } from "node:test";
import { countFivem, countMta, countOpenMp, countOwn, merge, parseMtaList, readSiteNumber, sumStatus, countServers } from "./collect.mjs";

const project = (id, addresses) => ({ id, online: { source: "open.mp", addresses } });

test("sums the servers of a project", () => {
  const list = [{ ip: "1.1.1.1:7777", hn: "A | One", pc: 40 }, { ip: "1.1.1.2:7777", hn: "A | Two", pc: 2 }];
  assert.deepEqual(countOpenMp([project("a", ["1.1.1.1:7777", "1.1.1.2:7777"])], list), { a: { players: 42, servers: 2 } });
});

test("counts mirrors of one server once", () => {
  const list = [{ ip: "1.1.1.1:7777", hn: "W 2", pc: 249 }, { ip: "1.1.1.9:7777", hn: "W 2", pc: 249 }];
  assert.deepEqual(countOpenMp([project("w", ["1.1.1.1:7777", "1.1.1.9:7777"])], list), { w: { players: 249, servers: 1 } });
});

test("ignores a server that only carries the name", () => {
  const list = [{ ip: "9.9.9.9:7777", hn: "A | One", pc: 900 }];
  assert.deepEqual(countOpenMp([project("a", ["1.1.1.1:7777"])], list), {});
});

test("leaves out projects without a source and broken numbers", () => {
  const list = [{ ip: "1.1.1.1:7777", hn: "A", pc: "many" }];
  assert.deepEqual(countOpenMp([{ id: "x" }, project("a", ["1.1.1.1:7777"])], list), {});
});

function mtaList(servers) {
  const flags = 0x4 | 0x8 | 0x10 | 0x20;
  const parts = [Buffer.from([0, 0, 0, 2]), Buffer.alloc(12)];
  parts[1].writeUInt32BE(flags, 0);
  parts[1].writeUInt32BE(servers.length, 8);
  for (const [ip, port, players, name] of servers) {
    const text = Buffer.from(name);
    const entry = Buffer.alloc(2 + 4 + 2 + 2 + 2 + 1 + 3 + 1 + text.length + 1);
    entry.writeUInt16BE(entry.length, 0);
    Buffer.from(ip.split(".").map(Number).reverse()).copy(entry, 2);
    entry.writeUInt16BE(port, 6);
    entry.writeUInt16BE(players, 8);
    entry.writeUInt16BE(100, 10);
    entry[12] = 3;
    entry.write("mta", 13);
    entry[16] = text.length;
    text.copy(entry, 17);
    parts.push(entry);
  }
  parts.push(Buffer.from([0x12, 0x34, 0x56, 0x79]));
  return Buffer.concat(parts);
}

test("reads the MTA list", () => {
  const list = parseMtaList(mtaList([["10.20.30.40", 22003, 532, "Province #1"], ["10.20.30.41", 22003, 7, "Провинция #2"]]));
  assert.deepEqual(list, [{ ip: "10.20.30.40:22003", hn: "Province #1", pc: 532 }, { ip: "10.20.30.41:22003", hn: "Провинция #2", pc: 7 }]);
  const mta = { id: "p", online: { source: "mta", addresses: ["10.20.30.40:22003", "10.20.30.41:22003"] } };
  assert.deepEqual(countMta([mta, project("a", ["10.20.30.40:22003"])], list), { p: { players: 539, servers: 2 } });
});

test("refuses an MTA list without its end marker", () => {
  assert.throws(() => parseMtaList(Buffer.alloc(40)));
});

test("counts FiveM servers whose name matches and skips the rest", async () => {
  const answers = { one: { hostname: "Grand Roleplay US 1", clients: 700 }, two: { hostname: "^1grand roleplay DE", clients: 50 }, moved: { hostname: "Somebody else", clients: 999 } };
  const ask = async (code) => {
    if (!answers[code]) throw new Error("no answer");
    return answers[code];
  };
  const fivem = { id: "g", online: { source: "fivem", codes: ["one", "two", "moved", "down"], match: "Grand Roleplay" } };
  assert.deepEqual(await countFivem([fivem, { id: "x" }], ask), { g: { players: 750, servers: 2 } });
  assert.deepEqual(await countFivem([{ id: "n", online: { source: "fivem", codes: ["one"] } }], ask), {});
});

test("keeps a last number for two days and adds the total to the history", () => {
  const now = Date.parse("2026-12-26T12:00:00Z");
  const previous = {
    updated_at: "2026-12-26T11:00:00Z",
    counts: { old: { players: 5, servers: 1, at: "2026-12-23T11:00:00Z" }, quiet: { players: 40, servers: 1, at: "2026-12-26T11:00:00Z" }, a: { players: 1, servers: 1, at: "2026-12-26T11:00:00Z" } },
    history: [{ at: "2026-12-20T11:00:00Z", players: 9 }, { at: "2026-12-26T11:00:00Z", players: 46 }],
  };
  const result = merge(previous, { a: { players: 60, servers: 2 } }, ["list"], now);
  assert.deepEqual(result.counts, { quiet: { players: 40, servers: 1, at: "2026-12-26T11:00:00.000Z" }, a: { players: 60, servers: 2, at: "2026-12-26T12:00:00.000Z" } });
  assert.deepEqual(result.history, [{ at: "2026-12-26T11:00:00Z", players: 46 }, { at: "2026-12-26T12:00:00.000Z", players: 100 }]);
  assert.equal(result.updated_at, "2026-12-26T12:00:00.000Z");
});

test("adds no point and keeps the old time when no source answers", () => {
  const now = Date.parse("2026-12-26T12:00:00Z");
  const previous = { updated_at: "2026-12-26T11:00:00Z", counts: { a: { players: 1, servers: 1, at: "2026-12-26T11:00:00Z" } }, history: [{ at: "2026-12-26T11:00:00Z", players: 1 }] };
  const result = merge(previous, {}, [], now);
  assert.equal(result.updated_at, "2026-12-26T11:00:00Z");
  assert.equal(result.history.length, 1);
  assert.equal(result.counts.a.players, 1);
  assert.deepEqual(merge(null, {}, [], now), { updated_at: null, sources: [], counts: {}, history: [] });
});

test("a number on a project's own page is read from its visible text", () => {
  const page = "<p>Сейчас играют</p><b>15&nbsp;573</b><script>var online = 1;</script>";
  assert.equal(readSiteNumber(page, "Сейчас играют ([\\d ]+)"), 15573);
  assert.equal(readSiteNumber("<p>1466 / 2500 players</p>", "(\\d+) / \\d+ players"), 1466);
  assert.equal(readSiteNumber("<p>Nothing here</p>", "(\\d+) online"), null);
});

test("a status file is summed over its servers", () => {
  assert.deepEqual(sumStatus({ query: [{ online: 413 }, { online: 87 }, { online: null }] }), { players: 500, servers: 2 });
  assert.equal(sumStatus({ query: [] }), null);
});

test("projects with their own number are counted, and a page that fails is left out", async () => {
  const projects = [
    { id: "a", online: { source: "site", url: "https://a.example/", pattern: "(\\d+) now online" } },
    { id: "b", online: { source: "status", url: "https://b.example/ping.json" } },
    { id: "c", online: { source: "site", url: "https://c.example/", pattern: "(\\d+) online" } },
    { id: "d", online: { source: "fivem", codes: ["x"] } },
  ];
  const read = async (url) => {
    if (url.includes("a.example")) return "<b>3491 now online</b>";
    if (url.includes("b.example")) return JSON.stringify({ query: [{ online: 10 }, { online: 5 }] });
    throw new Error("HTTP 503");
  };
  assert.deepEqual(await countOwn(projects, read), { a: { players: 3491, servers: 1 }, b: { players: 15, servers: 2 } });
});

test("the servers of the launcher are one number", () => {
  const servers = [{ players: 142 }, { players: 20 }, { players: null }];
  assert.deepEqual(countServers({ servers }), { opentrack: { players: 162, servers: 2 } });
});
