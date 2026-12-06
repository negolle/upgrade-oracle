// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { bestPlan, overheadDiv, rankUpgrades, upgradeListState, valueLeaders, weightedGains } from "./rank.ts";
import type { Upgrade } from "./types.ts";

test("a troca de foco mantém o painel sem aviso de filtro até chegarem candidatos", () => {
  assert.equal(upgradeListState(0, 0), "idle");
  assert.equal(upgradeListState(2, 0), "filtered");
  assert.equal(upgradeListState(2, 1), "results");
});

function up(slot: string, id: string, gain: number, priceEx: number): Upgrade {
  return {
    slot, name: id, itemText: "", priceAmount: priceEx, priceCurrency: "exalted", priceEx,
    dpsPct: gain, ehpPct: 0, life: 0, energyShield: 0, fireRes: 0, coldRes: 0, lightningRes: 0, chaosRes: 0,
    warnings: [], unusable: false, unsupported: [], tier: "cheap", score: 0, gain,
    tradeUrl: "", listingId: id, whisper: null,
  };
}

test("explica a nota com os pesos atuais, preço em div e desempate por ganho", () => {
  const leader = { ...up("Helmet", "líder", 15, 400), ehpPct: -3 };
  const next = up("Boots", "segundo", 10, 300);
  const items = [next, leader];
  const opts = { divineEx: 200, budgetDiv: 10, minGain: 1, sort: "price", weights: { dps: 1, ehp: 1 } } as const;
  const ranked = rankUpgrades(items, opts);
  assert.equal(ranked[0].listingId, next.listingId);
  const [a, b] = valueLeaders(ranked);
  assert.deepEqual([a.listingId, b.listingId], [leader.listingId, next.listingId]);
  const weighted = weightedGains(a, opts.weights);
  assert.deepEqual(weighted, { dps: 15, ehp: -3 });
  assert.equal(a.priceDiv, 2);
  assert.equal(a.value, (weighted.dps + weighted.ehp) / (2 + overheadDiv(opts.budgetDiv)));
  assert.equal(a.value, b.value);
  const defensive = rankUpgrades(items, { ...opts, weights: { dps: 1, ehp: 2 } });
  assert.equal(valueLeaders(defensive)[0].listingId, next.listingId);
});

test("a liderança ignora anúncios ocultos, inutilizáveis e sem cotação", () => {
  const ranked = rankUpgrades([
    { ...up("Helmet", "sem cotação", 25, 1), priceEx: null },
    { ...up("Boots", "inutilizável", 99, 1), unusable: true },
    up("Amulet", "fora do orçamento", 99, 200),
    up("Gloves", "dentro do orçamento", 5, 5),
  ], { divineEx: 200, budgetDiv: 0.05, minGain: 1, sort: "value" });
  assert.deepEqual(valueLeaders(ranked).map((u) => u.listingId), ["dentro do orçamento"]);
  assert.deepEqual(valueLeaders(ranked.filter((u) => u.slot !== "Gloves")), []);
});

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

test("a wallet of a few exalts still buys what it can pay", () => {
  const divineEx = 400;
  // 10 ex of budget (0.025 div) and a 5 ex upgrade.
  const ranked = rankUpgrades([up("Boots", "cheap", 3, 5)], { divineEx, budgetDiv: 0, minGain: 0, sort: "value" });
  const plan = bestPlan(ranked, 10 / divineEx);
  assert.deepEqual(plan?.picks.map((p) => p.listingId), ["cheap"]);
});

test("a listing found for both rings is listed once, in the ring where it gains more", () => {
  // The same ring (listing "r") comes back for both ring searches: it gains more replacing
  // the weaker ring 2. Listing "s" only came back for ring 1.
  const ranked = rankUpgrades(
    [up("Ring 1", "r", 4, 100), up("Ring 2", "r", 9, 100), up("Ring 1", "s", 6, 200)],
    { divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value" },
  );
  const visible = ranked.filter((u) => !u.hidden);
  assert.deepEqual(visible.map((u) => `${u.slot}:${u.listingId}`).sort(), ["Ring 1:s", "Ring 2:r"]);
  const twin = ranked.find((u) => u.slot === "Ring 1" && u.listingId === "r");
  assert.equal(twin?.hidden, "otherRing");
  assert.equal(twin?.beatenBy?.slot, "Ring 2");
  // The plan still buys one item per ring and never the same listing twice.
  const plan = bestPlan(ranked, 10);
  assert.deepEqual(plan?.picks.map((p) => `${p.slot}:${p.listingId}`).sort(), ["Ring 1:s", "Ring 2:r"]);
});

test("the other ring's copy of a listing can still fill that ring in the plan", () => {
  // "r" is listed under ring 2, but buying it for ring 1 and "t" for ring 2 adds the most:
  // the plan must still see "r" as an option for ring 1.
  const ranked = rankUpgrades(
    [up("Ring 1", "r", 10, 100), up("Ring 2", "r", 12, 100), up("Ring 2", "t", 11.5, 80)],
    { divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value" },
  );
  assert.equal(ranked.find((u) => u.slot === "Ring 1" && u.listingId === "r")?.hidden, "otherRing");
  const plan = bestPlan(ranked, 10);
  assert.deepEqual(plan?.picks.map((p) => `${p.slot}:${p.listingId}`).sort(), ["Ring 1:r", "Ring 2:t"]);
});

test("moving the weights re-sorts the list without searching again", () => {
  const tanky = { ...up("Boots", "tank", 0, 100), dpsPct: -2, ehpPct: 20 };
  const fast = { ...up("Boots", "fast", 0, 100), dpsPct: 12, ehpPct: -1 };
  const opts = { divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value" as const };
  const damage = rankUpgrades([tanky, fast], { ...opts, weights: { dps: 1, ehp: 0.25 } });
  assert.equal(damage[0].listingId, "fast");
  assert.equal(damage.find((u) => u.listingId === "tank")?.gain, 3);
  const defence = rankUpgrades([tanky, fast], { ...opts, weights: { dps: 0.25, ehp: 1 } });
  assert.equal(defence[0].listingId, "tank");
  // Damage only: the tanky boots lose DPS, so they gain nothing and leave the list.
  const only = rankUpgrades([tanky, fast], { ...opts, minGain: 0, weights: { dps: 1, ehp: 0 } });
  assert.equal(only.find((u) => u.listingId === "tank")?.hidden, "small");
});

test("an item that drops the build below a defence target leaves the list", () => {
  // Build at 5200 life and 40% chaos; the player wants 5000 life and 75% chaos.
  const glass = { ...up("Helmet", "glass", 20, 100), life: -300 };
  const chaos = { ...up("Helmet", "chaos", 6, 100), chaosRes: 20 };
  const plain = up("Helmet", "plain", 8, 100);
  const ranked = rankUpgrades([glass, chaos, plain], {
    divineEx: 400, budgetDiv: 10, minGain: 1, sort: "gain",
    targets: { goals: { life: 5000, energyShield: 0, chaosRes: 75 }, base: { life: 5200, energyShield: 0, chaosRes: 40 } },
  });
  const g = ranked.find((u) => u.listingId === "glass");
  assert.equal(g?.hidden, "target");
  assert.deepEqual(g?.breaksTargets, ["vida"]);
  assert.deepEqual(ranked.find((u) => u.listingId === "chaos")?.helpsTargets, ["resistência a caos"]);
  // Out of the plan too.
  assert.ok(!bestPlan(ranked, 10)?.picks.some((p) => p.listingId === "glass"));
});

test("the plan keeps the defence targets with every item in place", () => {
  // 5200 life, target 5000: helmet and boots take 150 each. Alone each is fine, together not.
  const targets = { goals: { life: 5000, energyShield: 0, chaosRes: 0 }, base: { life: 5200, energyShield: 0, chaosRes: 0 } };
  const helm = { ...up("Helmet", "h", 10, 100), life: -150 };
  const boots = { ...up("Boots", "b", 9, 100), life: -150 };
  const gloves = up("Gloves", "g", 4, 100);
  const ranked = rankUpgrades([helm, boots, gloves], { divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value", targets });
  const plan = bestPlan(ranked, 10, targets);
  const ids = plan?.picks.map((p) => p.listingId).sort();
  assert.deepEqual(ids, ["g", "h"]);
});

test("the plan keeps the best valid item instead of dropping it for a worse one", () => {
  // 5200 life, target 5000: helmet +30% (-180 life) and boots +3% (-50 life), 1 div each.
  // Together they break the target; the helmet alone does not and is far better.
  const targets = { goals: { life: 5000, energyShield: 0, chaosRes: 0 }, base: { life: 5200, energyShield: 0, chaosRes: 0 } };
  const helm = { ...up("Helmet", "h", 30, 400), life: -180 };
  const boots = { ...up("Boots", "b", 3, 400), life: -50 };
  const ranked = rankUpgrades([helm, boots], { divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value", targets });
  const plan = bestPlan(ranked, 10, targets);
  assert.deepEqual(plan?.picks.map((p) => p.listingId), ["h"]);
});

test("a purchase that costs exactly the budget is not lost to rounding", () => {
  // 3 div of budget; upgrades in two slots cost 1 and 2 div.
  const ranked = rankUpgrades([up("Boots", "a", 20, 400), up("Helmet", "b", 40, 800)], {
    divineEx: 400, budgetDiv: 0, minGain: 0, sort: "value",
  });
  const plan = bestPlan(ranked, 3);
  assert.deepEqual(plan?.picks.map((p) => p.listingId).sort(), ["a", "b"]);
  assert.equal(plan?.costDiv, 3);
});

test("an item that helps an unmet target is not hidden by one that doesn't", () => {
  // 4900 life, target 5000: boots with +100 life gain 5%; cheaper boots gain 6% and no life.
  const targets = { goals: { life: 5000, energyShield: 0, chaosRes: 0 }, base: { life: 4900, energyShield: 0, chaosRes: 0 } };
  const life = { ...up("Boots", "life", 5, 400), life: 100 };
  const plain = up("Boots", "plain", 6, 200);
  const worse = { ...up("Boots", "worse", 8, 100), life: -50 };
  const ranked = rankUpgrades([life, plain, worse], { divineEx: 400, budgetDiv: 10, minGain: 1, sort: "value", targets });
  assert.equal(ranked.find((u) => u.listingId === "life")?.hidden, null);
  // Already under the target: taking more life away leaves the list.
  assert.equal(ranked.find((u) => u.listingId === "worse")?.hidden, "target");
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

test("the plan falls back to a greedy set when the bounded search ends without a valid one", () => {
  // 5050 life, target 5000: six slots, each +10% for 1 div and -20 life. Two fit, three break.
  const targets = { goals: { life: 5000, energyShield: 0, chaosRes: 0 }, base: { life: 5050, energyShield: 0, chaosRes: 0 } };
  const slots = ["Helmet", "Body Armour", "Gloves", "Boots", "Belt", "Amulet"];
  const ups = slots.map((s) => ({ ...up(s, s, 10, 400), life: -20 }));
  const ranked = rankUpgrades(ups, { divineEx: 400, budgetDiv: 0, minGain: 1, sort: "value", targets });
  const plan = bestPlan(ranked, 10, targets);
  assert.ok(plan);
  assert.equal(plan.picks.length, 2);
});

test("an item pricier than the whole wallet cannot take the cell of one that fits", () => {
  const ranked = rankUpgrades([up("Boots", "A", 50, 10002), up("Boots", "B", 40, 10000)], {
    divineEx: 1000, budgetDiv: 0, minGain: 0, sort: "value",
  });
  const plan = bestPlan(ranked, 10);
  assert.deepEqual(plan?.picks.map((p) => p.listingId), ["B"]);
});
