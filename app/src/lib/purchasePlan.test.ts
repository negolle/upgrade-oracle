import { test } from "node:test";
import assert from "node:assert/strict";
import { formatPurchasePlan, validatePurchase, type PurchaseSim } from "./purchasePlan.ts";
import { bestPlan, rankUpgrades, summarizePlan, type Ranked } from "./rank.ts";
import type { Upgrade } from "./types.ts";

const base = { life: 4000, energyShield: 500, chaosRes: 75 };
const goals = { life: 3900, energyShield: 450, chaosRes: 75 };

function item(slot: string, gain: number, chaosResOverCap = 0): Upgrade {
  return {
    slot, name: slot, itemText: "", priceAmount: 100, priceCurrency: "exalted", priceEx: 100,
    dpsPct: gain, ehpPct: 0, life: 0, energyShield: 0, fireRes: 0, coldRes: 0, lightningRes: 0, chaosRes: 0, chaosResOverCap,
    warnings: [], unusable: false, unsupported: [], tier: "cheap", score: 0, gain,
    tradeUrl: "", listingId: slot, whisper: null,
  };
}

function ranked(items: Upgrade[]): Ranked[] {
  return rankUpgrades(items, { divineEx: 100, budgetDiv: 10, minGain: 1, sort: "gain", targets: { base, goals } });
}

function sim(diff: Partial<PurchaseSim> = {}): PurchaseSim {
  return {
    base, dpsPct: 21, ehpPct: 12, gain: 27, life: 50, energyShield: 10, chaosRes: 0, warnings: [],
    attributeDeficits: [0, 0, 0], levelBlockedSlots: [], unusable: false, ...diff,
  };
}

test("exporta a alternativa validada com preço exato, link e mensagem do anúncio", async () => {
  const url = "https://www.pathofexile.com/trade2/search/poe2/Liga%20Teste/query";
  const whisper = "@Vendedor Hi, I'd like to buy your item for 0.05 divine.";
  const plan = summarizePlan(ranked([
    { ...item("Helmet", 5), priceAmount: 0.05, priceCurrency: "divine", priceEx: 5, tradeUrl: url, whisper },
    { ...item("Boots", 20), name: "Peça rejeitada" },
  ]));
  const outcome = await validatePurchase(plan, goals, async (picks) => picks.some((u) => u.slot === "Boots")
    ? sim({ unusable: true, levelBlockedSlots: ["Boots"] })
    : sim({ dpsPct: 3.5, ehpPct: -1.2, warnings: ["Confira os mods especiais."] }), new AbortController().signal);
  assert.ok(outcome?.validated);
  assert.equal(formatPurchasePlan(outcome.validated, "Liga Teste", 100), [
    "Plano validado no PoB · Liga Teste",
    "Total ≈ 5 ex · DPS +3,5% · Vida efetiva -1,2%",
    "Confira os mods especiais.",
    "",
    "Elmo · Helmet · 0,05 div",
    `Busca no trade ${url}`,
    whisper,
  ].join("\r\n"));
});

test("exporta o total convertido e preserva as moedas pedidas sem inventar mensagens", () => {
  const plan = summarizePlan(ranked([
    { ...item("Ring 1", 5), priceAmount: 1, priceCurrency: "divine" },
    { ...item("Ring 2", 7), priceAmount: 25, priceEx: 25, whisper: " " },
  ]));
  const text = formatPurchasePlan({ plan, result: sim() }, "Standard", 100);
  assert.match(text, /Total ≈ 1,25 div/);
  assert.match(text, /Anel 1 · Ring 1 · 1 div/);
  assert.match(text, /Anel 2 · Ring 2 · 25 ex/);
  assert.equal(text.split("\r\n").length, 6);
});

test("descarta ganho combinado nulo ou negativo e tenta uma alternativa", async () => {
  const plan = summarizePlan(ranked([item("Helmet", 10), item("Boots", 8)]));
  for (const gain of [0, -14]) {
    const outcome = await validatePurchase(plan, goals, async (picks) => picks.length === 2 ? sim({ gain }) : sim(),
      new AbortController().signal);
    assert.deepEqual(outcome?.issues, ["ganho combinado nulo ou negativo"]);
    assert.deepEqual(outcome?.validated?.plan.picks.map((pick) => pick.slot), ["Helmet"]);
  }
  const outcome = await validatePurchase(plan, goals, async () => sim({ gain: 0 }), new AbortController().signal);
  assert.equal(outcome?.validated, null);
});

test("prioriza retirar quem causa o déficit de destreza entre seis peças", async () => {
  const plan = summarizePlan(ranked([
    { ...item("Helmet", 20), attributeMarginDelta: [0, -15, 0] },
    { ...item("Boots", 15), attributeMarginDelta: [0, -15, 0] },
    ...["Gloves", "Belt", "Ring 1", "Amulet"].map((slot) => item(slot, 5)),
  ]));
  const outcome = await validatePurchase(plan, goals, async (picks) =>
    picks.length === 6 ? sim({ unusable: true, attributeDeficits: [0, 10, 0] }) : sim(),
  new AbortController().signal);
  assert.deepEqual(outcome?.issues, ["requisitos de atributos"]);
  assert.equal(outcome?.validated?.plan.picks.length, 5);
  assert.ok(outcome?.validated?.plan.picks.every((pick) => pick.slot !== "Boots"));
});

test("retira a peça acima do nível antes de aprovar o plano", async () => {
  const plan = summarizePlan(ranked([item("Helmet", 5), item("Boots", 20)]));
  const outcome = await validatePurchase(plan, goals, async (picks) =>
    picks.some((pick) => pick.slot === "Boots") ? sim({ unusable: true, levelBlockedSlots: ["Boots"] }) : sim(),
  new AbortController().signal);
  assert.deepEqual(outcome?.issues, ["requisitos de nível"]);
  assert.deepEqual(outcome?.validated?.plan.picks.map((pick) => pick.slot), ["Helmet"]);
});

test("valida os ganhos combinados e aceita uma build que melhora rumo a uma meta ainda não atingida", async () => {
  const plan = summarizePlan(ranked([item("Helmet", 10), item("Boots", 10)]));
  const result = sim({ base: { ...base, chaosRes: 50 }, chaosRes: 5 });
  const outcome = await validatePurchase(plan, goals, async (picks) => {
    assert.deepEqual(picks, plan.picks);
    return result;
  }, new AbortController().signal);
  assert.deepEqual(outcome, { validated: { plan, result }, issues: [] });
  assert.equal(outcome?.validated?.result.dpsPct, 21);
  assert.equal(outcome?.validated?.result.ehpPct, 12);
});

test("detecta perda de caos escondida pelo teto e testa sem a peça que mais consome a sobra", async () => {
  const plan = bestPlan(ranked([item("Helmet", 20, -16), item("Boots", 12, -14), item("Gloves", 5)]), 10, { base, goals });
  assert.ok(plan);
  assert.equal(plan.picks.length, 3);
  const tries: string[][] = [];
  const alternative = sim({ dpsPct: 17.6, ehpPct: 3, chaosRes: 0 });
  const outcome = await validatePurchase(plan, goals, async (picks) => {
    tries.push(picks.map((u) => u.slot));
    return picks.length === 3 ? sim({ chaosRes: -10 }) : alternative;
  }, new AbortController().signal);
  assert.deepEqual(tries, [["Helmet", "Boots", "Gloves"], ["Boots", "Gloves"]]);
  assert.deepEqual(outcome?.issues, ["resistência a caos"]);
  assert.equal(outcome?.validated?.plan.costDiv, 2);
  assert.equal(outcome?.validated?.result, alternative);
});

test("usa a defesa de referência do PoB e limita a quatro tentativas sem aprovar um conjunto inválido", async () => {
  const plan = summarizePlan(ranked(["Helmet", "Boots", "Gloves", "Belt", "Ring 1"].map((slot) => item(slot, 10))));
  const counts: number[] = [];
  const outcome = await validatePurchase(plan, goals, async (picks) => {
    counts.push(picks.length);
    return sim({ base: { ...base, life: 3910 }, life: -20, energyShield: -60 });
  }, new AbortController().signal);
  assert.deepEqual(counts, [5, 4, 3, 2]);
  assert.deepEqual(outcome, { validated: null, issues: ["vida", "escudo de energia"] });
});

test("cancela a validação antiga mesmo quando o PoB devolve um resultado depois", async () => {
  const plan = summarizePlan(ranked([item("Helmet", 10), item("Boots", 10)]));
  const controller = new AbortController();
  let calls = 0;
  const outcome = await validatePurchase(plan, goals, async () => {
    calls++;
    controller.abort();
    return sim({ chaosRes: -10 });
  }, controller.signal);
  assert.equal(outcome, null);
  assert.equal(calls, 1);
});
