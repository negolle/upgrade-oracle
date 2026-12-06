// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { shortfalls, walletDiv } from "./wallet.ts";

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
