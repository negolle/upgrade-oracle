import assert from "node:assert/strict";
import { test } from "node:test";
import { betterValue, togglePin } from "./compare.ts";

test("a terceira fixação substitui a mais antiga sem alterar a lista anterior", () => {
  const a = { key: "a" };
  const b = { key: "b" };
  const c = { key: "c" };
  const pins = togglePin(togglePin([], a), b);
  assert.deepEqual(pins, [a, b]);
  assert.deepEqual(togglePin(pins, c), [b, c]);
  assert.deepEqual(pins, [a, b]);
});

test("acionar o mesmo anúncio remove a fixação, mesmo em outra linha", () => {
  const a = { key: "a", slot: "Ring 1" };
  const b = { key: "b", slot: "Gloves" };
  assert.deepEqual(togglePin([a, b], { key: "a", slot: "Ring 2" }), [b]);
  assert.deepEqual(togglePin([b], b), []);
});

test("destaca preços e requisitos menores e ganhos maiores, incluindo perdas", () => {
  assert.equal(betterValue(2, 3, "lower"), 0);
  assert.equal(betterValue(1, 0, "lower"), 1);
  assert.equal(betterValue(-4, -2, "higher"), 1);
  assert.equal(betterValue(0, -2, "higher"), 0);
});

test("empates e valores indisponíveis não têm vencedor", () => {
  assert.equal(betterValue(0, 0, "higher"), null);
  assert.equal(betterValue(null, 2, "lower"), null);
  assert.equal(betterValue(2, undefined, "higher"), null);
  assert.equal(betterValue(Infinity, 2, "lower"), null);
});
