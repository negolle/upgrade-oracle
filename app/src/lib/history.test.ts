// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { addPoints, recommendedSlot, searchHistorySetup, searchPriorityKey, snapshot, trends, withSearchPriority, type SlotItem } from "./history.ts";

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

test("the next slot uses the best comparable recent value from completed searches", () => {
  const day = 24 * 3600 * 1000;
  const at = 10 * day;
  const slots = ["Helmet", "Boots", "Ring 2"];
  const ranked = [
    { ...item("Boots", 5, 1), value: 4 },
    { ...item("Helmet", 12, 2), value: 5 },
    { ...item("Boots", 20, 1), value: 20, unusable: true },
    { ...item("Ring 2", 30, 1, "target"), value: 30 },
    { ...item("Gloves", 40, 1), value: 40 },
  ];
  const first = withSearchPriority(snapshot(ranked, at), slots, ranked, at, "setup", "buildA");
  assert.equal(recommendedSlot(first, slots, "buildA", at), "Helmet");
  assert.equal(recommendedSlot(first, ["Boots", "Ring 2"], "buildA", at), "Boots");
  assert.equal(recommendedSlot(first, ["Ring 2", "Gloves"], "buildA", at), null);
  assert.equal(recommendedSlot(first, slots, "buildB", at), null);
  assert.equal(recommendedSlot(first, slots, "buildA", at + 7 * day), null);

  const empty = withSearchPriority([], ["Helmet"], [], at + day, "setup", "buildA");
  assert.equal(recommendedSlot([...first, ...empty], slots, "buildA", at + day), "Boots");
  assert.deepEqual(trends(empty), []);
});

test("a sugestão exige dois espaços recentes da mesma build e dos mesmos filtros", () => {
  const at = Date.now();
  const slots = ["Helmet", "Boots"];
  const helmet = withSearchPriority([], ["Helmet"], [{ ...item("Helmet", 5, 1), value: 4 }], at, "", "build A");
  const boots = (setup: string) => withSearchPriority([], ["Boots"], [], at, "", setup);
  assert.equal(recommendedSlot([...helmet, ...helmet, ...boots("build B")], slots, "build A", at), null);
  assert.equal(recommendedSlot([...helmet, ...boots("build A")], ["Helmet"], "build A", at), null);
  assert.equal(recommendedSlot([...helmet, ...boots("build A")], slots, "build A", at), "Helmet");
});

test("a sugestão compara apenas notas com a mesma cotação e teto em exalts", () => {
  const at = Date.now();
  const slots = ["Helmet", "Boots"];
  const setup = ["build A", "2 div"];
  const before = searchPriorityKey(setup, { divine: 400, exalted: 1 }, 800);
  const current = searchPriorityKey(setup, { divine: 200, exalted: 1 }, 400);
  assert.notEqual(current, searchPriorityKey(setup, { divine: 200, exalted: 1 }, 500));
  assert.equal(current, searchPriorityKey(setup, { exalted: 1, divine: 200 }, 400));
  const helmet = withSearchPriority([], ["Helmet"], [{ ...item("Helmet", 10, 0.25), value: 22.22 }], at, "", before);
  const boots = withSearchPriority([], ["Boots"], [{ ...item("Boots", 20, 1), value: 16.67 }], at, "", current);
  assert.equal(recommendedSlot([...helmet, ...boots], slots, current, at), null);
  const refreshed = withSearchPriority([], ["Helmet"], [{ ...item("Helmet", 10, 0.5), value: 14.29 }], at + 1, "", current);
  assert.equal(recommendedSlot([...helmet, ...boots, ...refreshed], slots, current, at + 1), "Boots");
});

test("a prioridade ignora anúncios acima do nível da build", () => {
  const slots = ["Helmet", "Boots"];
  const ranked = [
    { ...item("Helmet", 20, 1), value: 20, requirements: { level: 85 } },
    { ...item("Boots", 5, 1), value: 5, requirements: { level: 80 } },
  ];
  const points = withSearchPriority([], slots, ranked, 100, "", "build A", 80);
  assert.equal(recommendedSlot(points, slots, "build A", 100), "Boots");
});

test("amostras de tamanhos diferentes não compartilham tendências nem prioridade", () => {
  const first = searchHistorySetup(["preset"], 0);
  const later = searchHistorySetup(["preset"], 40);
  assert.deepEqual(first, searchHistorySetup(["preset"], 1.9));
  assert.equal(searchHistorySetup(["preset"], 120).sampleSize, 100);
  const priority = (label: string) => searchPriorityKey([label], {}, 0);
  const now = 3_600_000;
  const small = [{ ...item("Boots", 10, 4), value: 4 }];
  const large = [{ ...item("Boots", 10, 1), value: 10 }];
  const before = withSearchPriority(snapshot(small, 0, first.label), ["Boots", "Helmet"], small,
    0, first.label, priority(first.label));
  const after = withSearchPriority(snapshot(large, now, later.label), ["Boots"], large,
    now, later.label, priority(later.label));
  const history = [...before, ...after];
  assert.deepEqual(trends(history), []);
  assert.equal(recommendedSlot(history, ["Boots", "Helmet"], priority(later.label), now), null);
});
