import { test } from "node:test";
import assert from "node:assert/strict";
import { rankUpgrades } from "./rank.ts";
import { announcementRank, economicalUpgrades, includeListingQuery, lowestPriceWithoutLoss, priceSampleKey, unusuallyLowPrices } from "./upgradeChoices.ts";
import type { Upgrade } from "./types.ts";

const completed = new Set(["Boots"]);

function up(id: string, gain: number, priceEx: number, extra: Partial<Upgrade> = {}): Upgrade {
  return {
    slot: "Boots", name: id, itemText: `Rarity: Rare\n${id}\nSteeltoe Boots`,
    priceEx, priceAmount: priceEx, priceCurrency: "exalted", dpsPct: gain, ehpPct: 0,
    life: 0, energyShield: 0, fireRes: 0, coldRes: 0, lightningRes: 0, chaosRes: 0,
    warnings: [], unusable: false, unsupported: [], tier: "cheap", score: 0, gain,
    tradeUrl: "https://example.test/search/1", listingId: id, whisper: null, ...extra,
  };
}

test("alternativa preserva DPS e EHP no mesmo espaço e compara preços em ex", () => {
  const swapStats = { DPS: [100, 110], TotalEHP: [100, 100] } as const;
  const safe = (id: string, priceEx: number, extra: Partial<Upgrade> = {}) => up(id, 10, priceEx, { swapStats, ...extra });
  const items = rankUpgrades([
    up("líder", 30, 20, { ehpPct: -10 }),
    safe("barata", 50), safe("em div", 200, { priceAmount: 1, priceCurrency: "divine" }),
    safe("outro espaço", 2, { slot: "Ring 1" }),
    safe("sem cotação", 2, { priceEx: null }),
    safe("acima do nível", 2, { itemText: "Rarity: Rare\nNome\nSteeltoe Boots\nLevelReq: 90" }),
    safe("requisito quebrado", 2, { unusable: true }),
    safe("mod ignorado", 2, { unsupported: ["mod"] }),
    safe("EHP indisponível", 2, { swapStats: { DPS: [100, 110] } }),
    safe("perda pequena", 2, { swapStats: { ...swapStats, TotalEHP: [100, 99.99] } }),
    safe("abaixo da meta de vida", 2, { life: -50 }),
  ], { divineEx: 200, budgetDiv: 1, minGain: 5, sort: "value", weights: { dps: 1, ehp: 1 },
    targets: { goals: { life: 100, energyShield: 0, chaosRes: 0 }, base: { life: 100, energyShield: 0, chaosRes: 0 } } });
  const leader = items.find((u) => u.listingId === "líder")!;
  const cheapest = lowestPriceWithoutLoss(leader, items, completed, 80);
  assert.equal(cheapest?.listingId, "barata");
  assert.equal(cheapest?.hidden, "dominated");
  assert.equal(lowestPriceWithoutLoss(leader, items, new Set(), 80), undefined);
  assert.equal(lowestPriceWithoutLoss({ ...leader, ehpPct: 0 }, items, completed, 80), undefined);
});

test("opção econômica usa o ganho atual e o preço convertido de um espaço concluído", () => {
  const options = { divineEx: 200, budgetDiv: 2, minGain: 0, sort: "gain" } as const;
  const items = [
    up("maior ganho", 20, 200, { priceAmount: 1, priceCurrency: "divine" }),
    up("mais barato perto", 18, 30), up("quase no piso", 17.99, 15),
    up("mais caro no empate", 20, 300), up("sem cotação", 30, 2, { priceEx: null }),
    up("inutilizável", 30, 1, { unusable: true }), up("nível alto", 35, 400, { requirements: { level: 90, str: 0, dex: 0, int: 0 } }),
    up("defesa", 10, 31, { ehpPct: 12 }),
  ];
  const ranked = rankUpgrades(items, options);
  const [result] = economicalUpgrades(ranked, completed, 80);
  assert.equal(result.best.listingId, "maior ganho");
  assert.equal(result.cheaper.listingId, "mais barato perto");
  assert.equal(result.savingEx, 170);
  assert.deepEqual(economicalUpgrades(ranked, new Set(), 80), []);
  const defensive = rankUpgrades(items, { ...options, weights: { dps: 1, ehp: 2 } });
  assert.deepEqual(economicalUpgrades(defensive, completed, 80), []);
});

test("opção econômica respeita o limite de ganho fracionário e ignora itens ocultos", () => {
  const ranked = rankUpgrades([up("líder", 0.1, 40), up("90%", 0.09, 20), up("abaixo", 0.089, 5)],
    { divineEx: 200, budgetDiv: 1, minGain: 0, sort: "price" });
  assert.equal(economicalUpgrades(ranked, completed)[0].cheaper.listingId, "90%");
  ranked.find((u) => u.listingId === "90%")!.hidden = "target";
  assert.deepEqual(economicalUpgrades(ranked, completed), []);
});

test("alerta usa a mediana dos comparáveis sem incluir o próprio anúncio", () => {
  const low = up("barato", 20, 20);
  const peers = [up("a", 20, 80), up("b", 21, 90), up("c", 19, 110), up("d", 20, 400, { priceAmount: 2, priceCurrency: "divine" })];
  assert.deepEqual([...unusuallyLowPrices([low, ...peers], completed)], [[priceSampleKey(low), { medianEx: 100, peers: 4 }]]);
  assert.equal(unusuallyLowPrices([{ ...low, priceEx: 40 }, ...peers], completed).size, 0);
  assert.equal(unusuallyLowPrices([low, ...peers], new Set()).size, 0);
});

test("alerta exige quatro anúncios distintos da mesma consulta, base e desempenho", () => {
  const low = up("barato", 20, 1);
  const peers = [up("a", 20, 100), up("b", 20, 100), up("c", 20, 100)];
  const unrelated = [
    { ...peers[0] }, up("rei", 20, 100, { slot: "Ring 1" }), up("outra consulta", 20, 100, { tradeUrl: "outra" }),
    up("outra base", 20, 100, { itemText: "Rarity: Rare\nNome\nFur Boots" }),
    up("corrompido", 20, 100, { itemText: "Rarity: Rare\r\nNome\r\nSteeltoe Boots\r\nCorrupted\r\n" }),
    up("duas vezes corrompido", 20, 100, { itemText: "Rarity: Rare\nNome\nSteeltoe Boots\nTwice Corrupted" }),
    up("só dano muito maior", 40, 100), up("mais defesa", 20, 100, { ehpPct: 20 }),
    up("sem preço", 20, 0), up("mod não lido", 20, 100, { unsupported: ["mod"] }),
  ];
  assert.equal(unusuallyLowPrices([low, ...peers, ...unrelated], new Set([...completed, "Ring 1"])).size, 0);
});

test("opção econômica compara as duas simulações no espaço em que serão usadas", () => {
  const items = [
    up("líder", 20, 100, { slot: "Ring 1" }), up("barato", 18, 30, { slot: "Ring 1" }),
    up("líder", 22, 100, { slot: "Ring 2" }), up("barato", 19, 30, { slot: "Ring 2" }),
  ];
  const ranked = rankUpgrades(items, { divineEx: 200, budgetDiv: 1, minGain: 0, sort: "value" });
  assert.ok(ranked.filter((u) => u.slot === "Ring 1").every((u) => u.hidden === "otherRing"));
  const [choice] = economicalUpgrades(ranked, new Set(["Ring 1"]));
  assert.equal(choice.cheaper.slot, "Ring 1");
  assert.equal(choice.cheaper.listingId, "barato");
  assert.equal(choice.savingEx, 70);
});

test("alerta reutiliza comparáveis presentes na segunda faixa sem duplicar anúncios", () => {
  const peers = ["a", "b", "c", "d"].map((id) => up(id, 20, 100));
  const tradeUrl = "https://example.test/search/2";
  const low = up("barato", 20, 20, { tradeUrl });
  assert.equal(unusuallyLowPrices([...peers, low], completed).size, 0);
  const withMembership = includeListingQuery(peers, ["Boots"], ["a", "b", "c", "d", "d"], tradeUrl);
  assert.equal(withMembership.length, peers.length);
  const otherSlot = up("a", 20, 100, { slot: "Ring 2" });
  assert.equal(includeListingQuery([otherSlot], ["Ring 1"], ["a"], tradeUrl)[0], otherSlot);
  assert.equal(withMembership[0].tradeUrl, peers[0].tradeUrl);
  assert.deepEqual([...unusuallyLowPrices([...withMembership, low], completed)],
    [[priceSampleKey(low), { medianEx: 100, peers: 4 }]]);
});

test("numeração considera o destaque apenas na ordem de custo-benefício", () => {
  assert.deepEqual([0, 1].map((i) => announcementRank(i, "value", true)), [1, 2]);
  assert.equal(announcementRank(0, "value", false), 0);
  assert.equal(announcementRank(-1, "value", true), -1);
  assert.equal(announcementRank(0, "gain", true), -1);
  assert.equal(announcementRank(0, "price", true), -1);
  assert.equal(announcementRank(0, "price", false), 0);
});
