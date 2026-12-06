import { test } from "node:test";
import assert from "node:assert/strict";
import { rankUpgrades } from "./rank.ts";
import { economicalUpgrades, priceSampleKey, unusuallyLowPrices } from "./upgradeChoices.ts";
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
