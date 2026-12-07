// Run with: npm test (Node 22.6+ strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { fmtCountdown, waitMessage, WAIT_HINT } from "./wait.ts";

test("contagem regressiva em minutos:segundos", () => {
  assert.equal(fmtCountdown(520), "8:40");
  assert.equal(fmtCountdown(65), "1:05");
  assert.equal(fmtCountdown(9), "0:09");
  assert.equal(fmtCountdown(0), "0:00");
});

test("a mensagem explica que o limite é do IP e mostra o tempo", () => {
  const text = waitMessage(520);
  assert.match(text, /IP, com ou sem login/);
  assert.match(text, /Volta em 8:40\.$/);
  assert.match(WAIT_HINT, /navegador/);
});
