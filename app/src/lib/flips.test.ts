import { test } from "node:test";
import assert from "node:assert/strict";
import { FLIPS_PAGE_SIZE, flipDateInput, loadFlips, markSold, markUnsold, registerFlip, saveFlips, summarizeMarkets, type FlipDraft } from "./flips.ts";

const draft: FlipDraft = {
  opportunityKey: "buy:listing-1", itemId: "rune", name: "Runa", kind: "buyLow", league: "Liga",
  units: 5, costEx: 20, expectedEx: 35,
};

test("registra compras do mesmo anúncio separadamente e preserva negócios antigos", () => {
  const first = registerFlip([], draft, "first", 100);
  assert.deepEqual(first, [{ ...draft, id: "first", boughtAt: 100, status: "pending" }]);

  let history = first;
  for (let i = 0; i < FLIPS_PAGE_SIZE; i++) {
    history = registerFlip(history, draft, `flip-${i}`, 101 + i);
  }
  assert.equal(first.length, 1);
  assert.equal(history.length, FLIPS_PAGE_SIZE + 1);
  assert.equal(history[0].id, `flip-${FLIPS_PAGE_SIZE - 1}`);
  assert.equal(history.at(-1)?.id, "first");
});

test("calcula o tempo de revenda pelas datas informadas e rejeita venda anterior à compra", () => {
  const bought = new Date("2026-12-06T14:00").getTime();
  const sold = new Date("2026-12-06T18:00").getTime();
  assert.equal(flipDateInput(bought), "2026-12-06T14:00");
  assert.equal(flipDateInput(sold), "2026-12-06T18:00");
  const history = registerFlip([], draft, "first", bought);
  assert.equal(markSold(history, "first", 35, bought - 60_000), history);
  assert.equal(summarizeMarkets(markSold(history, "first", 35, sold))[0].averageTimeMs, 4 * 60 * 60_000);
});

test("guarda o valor e a data da venda e encerra negócios sem sobrescrever desfechos", () => {
  const first = registerFlip([], draft, "first", 100);
  const pending = registerFlip(first, draft, "second", 200);
  const sold = markSold(pending, "first", 0, 250);
  const closed = markUnsold(sold, "second");

  assert.equal(pending[1].status, "pending");
  assert.deepEqual(closed, [
    { ...pending[0], status: "unsold" },
    { ...pending[1], status: "sold", receivedEx: 0, soldAt: 250 },
  ]);
  assert.deepEqual(markUnsold(closed, "first"), closed);
  assert.deepEqual(markSold(closed, "second", 10, 300), closed);
  assert.deepEqual(markSold(closed, "missing", 10, 300), closed);
});

test("agrupa anúncios do mesmo item e ordena mercados pelo lucro efetivo", () => {
  let history = registerFlip([], draft, "profit", 0);
  history = registerFlip(history, { ...draft, opportunityKey: "sell:listing-2", kind: "sellHigh" }, "loss", 0);
  history = registerFlip(history, draft, "pending", 0);
  history = registerFlip(history, draft, "unsold", 0);
  history = registerFlip(history, { ...draft, itemId: "gem", name: "Gema" }, "gem", 0);
  history = registerFlip(history, { ...draft, itemId: "essence", name: "Essência" }, "essence", 0);
  history = markSold(history, "profit", 38, 60_000);
  history = markSold(history, "loss", 12, 180_000);
  history = markUnsold(history, "unsold");
  history = markSold(history, "gem", 16, 60_000);

  assert.deepEqual(summarizeMarkets(history), [
    { itemId: "rune", name: "Runa", profitEx: 10, sold: 2, unsold: 1, averageProfitEx: 5, averageTimeMs: 120_000 },
    { itemId: "essence", name: "Essência", profitEx: 0, sold: 0, unsold: 0, averageProfitEx: null, averageTimeMs: null },
    { itemId: "gem", name: "Gema", profitEx: -4, sold: 1, unsold: 0, averageProfitEx: -4, averageTimeMs: 60_000 },
  ]);
});

test("persiste por liga e aceita um histórico vazio ou inválido", () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  const storage = new Map<string, string>();
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: { getItem: (key: string) => storage.get(key), setItem: (key: string, value: string) => storage.set(key, value) },
  });
  try {
    const history = Array.from({ length: FLIPS_PAGE_SIZE + 2 }, (_, i) => registerFlip([], draft, `flip-${i}`, i)[0]);
    const sold = markSold(history, `flip-${FLIPS_PAGE_SIZE}`, 35, 500);
    const other = registerFlip([], { ...draft, league: "Outra liga" }, "second", 200);
    saveFlips(draft.league, [...sold, ...other]);
    assert.deepEqual(loadFlips("Outra liga"), []);
    saveFlips("Outra liga", other);
    const loaded = loadFlips(draft.league);
    assert.deepEqual(loaded, sold);
    assert.equal(summarizeMarkets(loaded)[0].profitEx, 15);
    assert.equal(markSold(loaded, `flip-${FLIPS_PAGE_SIZE + 1}`, 40, 600).at(-1)?.status, "sold");
    assert.deepEqual(loadFlips("Outra liga"), other);
    for (const key of storage.keys()) storage.set(key, "{");
    assert.deepEqual(loadFlips(draft.league), []);
  } finally {
    if (original) Object.defineProperty(globalThis, "localStorage", original);
    else Reflect.deleteProperty(globalThis, "localStorage");
  }
});
