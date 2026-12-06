// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { searchPriceLimit, shortfalls, walletDiv, walletEx, walletSearchLimit } from "./wallet.ts";

test("the wallet sets the purchase budget and says what to exchange", () => {
  const rates = { exalted: 1, chaos: 30, divine: 400 };
  // 2 div + 200 ex + 20 chaos (600 ex) = 1600 ex = 4 div.
  const w = { divine: 2, exalted: 200, chaos: 20 };
  assert.equal(walletDiv(w, rates, 400), 4);
  // The plan asks 3 div and 150 ex: enough in total, but one divine short.
  const s = shortfalls([
    { priceAmount: 2, priceCurrency: "divine" },
    { priceAmount: 1, priceCurrency: "divine" },
    { priceAmount: 150, priceCurrency: "exalted" },
  ], w);
  assert.deepEqual(s, [{ currency: "divine", need: 3, have: 2 }]);
  // A seller asking for regals: the wallet holds none of them.
  assert.deepEqual(shortfalls([{ priceAmount: 20, priceCurrency: "regal" }], w), [{ currency: "regal", need: 20, have: 0 }]);
});

test("trade uses the smaller configured item limit, even for an exalt-only wallet", () => {
  const balance = walletEx({ divine: 0, exalted: 3, chaos: 0 }, {}, 400);
  assert.equal(searchPriceLimit(4000, balance), 3);
  assert.equal(searchPriceLimit(0, balance), 3);
  assert.equal(searchPriceLimit(1, 4), 1);
  assert.equal(searchPriceLimit(10, 0), 10);
  assert.equal(searchPriceLimit(0, 0), 0);
});

test("carteiras em chaos e em moedas mistas limitam cada anúncio em exalts", () => {
  const rates = { chaos: 31.5, divine: 383 };
  const chaos = { divine: 0, exalted: 0, chaos: 3 };
  assert.equal(searchPriceLimit(rates.divine, walletEx(chaos, rates, rates.divine)), 94.5);
  const misturada = { divine: 1, exalted: 2, chaos: 3 };
  assert.equal(searchPriceLimit(2 * rates.divine, walletEx(misturada, rates, rates.divine)), 479.5);
});

test("a carteira só define o filtro remoto quando limita o teto", () => {
  const divine = { divine: 1, exalted: 0, chaos: 0 };
  const mixed = { divine: 1, exalted: 1, chaos: 0 };
  assert.deepEqual(walletSearchLimit(divine, 0, 383), { native: { currency: "divine", amount: 1 } });
  assert.deepEqual(walletSearchLimit(divine, 383, 383), { native: { currency: "divine", amount: 1 } });
  assert.deepEqual(walletSearchLimit(mixed, 0, 384), {});
  assert.equal(walletSearchLimit(divine, 100, 383), undefined);
});
