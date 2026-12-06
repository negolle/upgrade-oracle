// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { addToTriage, entryOf, TRIAGE_TTL_MS, type TriageEntry } from "./waystones.ts";
import type { WaystoneCheck, WaystoneMod } from "./oracle.ts";

function ws(name: string, tier: number, verdict: WaystoneCheck["verdict"], levels: WaystoneMod["level"][]): WaystoneCheck {
  return {
    name, tier, itemLevel: null, corrupted: false, unidentified: false, properties: [],
    mods: levels.map((level, i) => ({ text: `${name} mod ${i}`, en: "", level, reason: "" })),
    verdict, verdictTitle: verdict, verdictDetail: "", build: null, buildId: null, avoidSearch: null, avoidLeftOut: [],
  };
}

test("waystones read one after another come out safest first", () => {
  let list: TriageEntry[] = [];
  const now = 1_000_000;
  list = addToTriage(list, entryOf(ws("A", 15, "nao", ["grave"]), now), now);
  list = addToTriage(list, entryOf(ws("B", 12, "ok", ["bom"]), now + 1), now + 1);
  list = addToTriage(list, entryOf(ws("C", 15, "ok", ["bom", "bom"]), now + 2), now + 2);
  list = addToTriage(list, entryOf(ws("D", 16, "cuidado", ["perigo"]), now + 3), now + 3);
  assert.deepEqual(list.map((e) => e.name), ["C", "B", "D", "A"]);
  // Reading the same waystone again does not add a second line.
  list = addToTriage(list, entryOf(ws("B", 12, "ok", ["bom"]), now + 4), now + 4);
  assert.equal(list.filter((e) => e.name === "B").length, 1);
  // Old readings go away.
  list = addToTriage(list, entryOf(ws("E", 1, "ok", []), now + TRIAGE_TTL_MS + 10), now + TRIAGE_TTL_MS + 10);
  assert.deepEqual(list.map((e) => e.name), ["E"]);
});

test("the triage keeps the latest readings of the current build", () => {
  const now = 1_000_000;
  let list: TriageEntry[] = [];
  // 30 safe waystones, then a dangerous one: the newest reading stays, the oldest goes.
  for (let i = 0; i < 30; i++) list = addToTriage(list, entryOf(ws(`S${i}`, 15, "ok", []), now + i), now + i);
  list = addToTriage(list, entryOf(ws("Bad", 15, "nao", ["grave"]), now + 30), now + 30);
  assert.equal(list.length, 30);
  assert.ok(list.some((e) => e.name === "Bad"));
  assert.ok(!list.some((e) => e.name === "S0"));
  // Another build: the verdicts made for the first one no longer apply.
  const other = { ...ws("X", 15, "ok", []), build: "Monk", buildId: "Monk#1" };
  list = addToTriage(list, entryOf(other, now + 31), now + 31);
  assert.deepEqual(list.map((e) => e.name), ["X"]);
  // Same label, another profile: also another build.
  const sameLabel = { ...ws("Y", 15, "ok", []), build: "Monk", buildId: "Monk#2" };
  list = addToTriage(list, entryOf(sameLabel, now + 32), now + 32);
  assert.deepEqual(list.map((e) => e.name), ["Y"]);
});
