// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { bestPlan, rankUpgrades } from "./rank.ts";
import type { Upgrade } from "./types.ts";

function up(slot: string, id: string, gain: number, priceEx: number): Upgrade {
  return {
    slot, name: id, itemText: "", priceAmount: priceEx, priceCurrency: "exalted", priceEx,
    dpsPct: gain, ehpPct: 0, life: 0, energyShield: 0, fireRes: 0, coldRes: 0, lightningRes: 0, chaosRes: 0,
    warnings: [], unusable: false, unsupported: [], tier: "cheap", score: 0, gain,
    tradeUrl: "", listingId: id, whisper: null,
  };
}

test("a budget above 200 div is used whole", () => {
  const divineEx = 400;
  // Two items of 150 div each: both fit a 400 div budget.
  const ranked = rankUpgrades([up("Boots", "a", 400, 150 * divineEx), up("Helmet", "b", 400, 150 * divineEx)], {
    divineEx, budgetDiv: 0, minGain: 0, sort: "value",
  });
  const plan = bestPlan(ranked, 400);
  assert.ok(plan);
  assert.equal(plan.picks.length, 2);
  assert.equal(plan.costDiv, 300);
});

test("one item per slot and cheaper equal items win", () => {
  const ranked = rankUpgrades([up("Boots", "a", 10, 100), up("Boots", "b", 10, 50), up("Boots", "c", 5, 400)], {
    divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value",
  });
  const a = ranked.find((u) => u.listingId === "a");
  assert.equal(a?.hidden, "dominated");
  const plan = bestPlan(ranked, 10);
  assert.deepEqual(plan?.picks.map((p) => p.listingId), ["b"]);
});
