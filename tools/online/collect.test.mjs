import assert from "node:assert/strict";
import { test } from "node:test";
import { countOpenMp } from "./collect.mjs";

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
