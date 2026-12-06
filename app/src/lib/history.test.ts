// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { addPoints, snapshot, trends, type SlotItem } from "./history.ts";

const item = (slot: string, gain: number, priceDiv: number, hidden: string | null = null): SlotItem => ({
  slot, gain, priceDiv, hidden, unusable: false,
});

test("prices of each slot are followed from search to search", () => {
  const day = 24 * 3600 * 1000;
  const t0 = 1_000 * day;
  const first = snapshot([item("Boots", 8, 3), item("Boots", 20, 12), item("Boots", 5, 0.5, "small")], t0);
  assert.deepEqual(first, [{ at: t0, slot: "Boots", cheapestDiv: 3, cheapestGain: 8, bestGain: 20, bestDiv: 12, setup: "" }]);
  let h = addPoints([], first, t0);
  // Searched again ten minutes later: too soon to call it a trend.
  h = addPoints(h, snapshot([item("Boots", 8, 2.5)], t0 + 600_000), t0 + 600_000);
  assert.equal(trends(h).length, 0);
  // Two days later the cheapest upgrade costs 2 div: 20% less than at the last search.
  h = addPoints(h, snapshot([item("Boots", 9, 2)], t0 + 2 * day), t0 + 2 * day);
  const [t] = trends(h);
  assert.equal(t.slot, "Boots");
  assert.equal(t.then.cheapestDiv, 2.5);
  assert.ok(Math.abs((t.cheapestChangePct ?? 0) + 20) < 1e-9);
  // A later search with another budget saw other listings: it is no trend.
  h = addPoints(h, snapshot([item("Boots", 9, 6)], t0 + 3 * day, "pob|50|1|0.5"), t0 + 3 * day);
  assert.equal(trends(h).length, 0);
  // Points older than 30 days go away.
  h = addPoints(h, [], t0 + 40 * day);
  assert.equal(h.length, 0);
});
