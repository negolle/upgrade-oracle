import { test } from "node:test";
import assert from "node:assert/strict";
import { compareCraftValue, craftBudget, craftWalletEx } from "./craftBudget.ts";

const strategy = { costEx: 10, replacementBaseEx: 0, pExcellent: 0.25 };

test("the wallet uses the same exalted rates as the craft report", () => {
  const wallet = { divine: 2, exalted: 3, chaos: 4 };
  assert.equal(craftWalletEx(wallet, { divineEx: 300, chaosEx: 12.5 }), 653);
});

test("a repeatable craft spends only currency and rounds down to whole attempts", () => {
  assert.deepEqual(craftBudget(39, strategy), { attempts: 3, chance: 0.578125, unpricedBase: false });
  assert.deepEqual(craftBudget(40, strategy), { attempts: 4, chance: 0.68359375, unpricedBase: false });
  assert.equal(craftBudget(5, { ...strategy, costEx: 0.2 }).attempts, 25);
});

test("a priced replacement is charged for each attempt after the original item", () => {
  const withBase = { ...strategy, replacementBaseEx: 15 };
  assert.equal(craftBudget(10, withBase).attempts, 1);
  assert.equal(craftBudget(34, withBase).attempts, 1);
  assert.deepEqual(craftBudget(35, withBase), { attempts: 2, chance: 0.4375, unpricedBase: false });
  assert.equal(craftBudget(60, withBase).attempts, 3);
});

test("conta apenas a primeira tentativa quando falta a cotação da reposição", () => {
  assert.deepEqual(craftBudget(20, { ...strategy, replacementBaseEx: null }), {
    attempts: 1, chance: 0.25, unpricedBase: true,
  });
  assert.equal(craftBudget(9, { ...strategy, replacementBaseEx: null }).attempts, 0);
});

test("custo-benefício ordena custos completos antes de presságios sem cotação", () => {
  const exalted = { expectedDelta: 2, costEx: 1, unpricedOmen: false };
  const priced = { expectedDelta: 20, costEx: 100, unpricedOmen: false };
  const greater = { expectedDelta: 19, costEx: 15, unpricedOmen: true };
  const whittling = { expectedDelta: 10, costEx: 1, unpricedOmen: true };
  assert.deepEqual([whittling, priced, greater, exalted].sort(compareCraftValue), [exalted, priced, greater, whittling]);
});

test("zero attempts, impossible results and certain results have the correct odds", () => {
  assert.equal(craftBudget(0, strategy).attempts, 0);
  assert.equal(craftBudget(9, { ...strategy, pExcellent: 1 }).chance, 0);
  assert.equal(craftBudget(10, { ...strategy, pExcellent: 0 }).chance, 0);
  assert.equal(craftBudget(10, { ...strategy, pExcellent: 1 }).chance, 1);
});
