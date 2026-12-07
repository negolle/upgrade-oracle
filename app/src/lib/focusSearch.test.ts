import { test } from "node:test";
import assert from "node:assert/strict";
import { chooseFocusedSlots, FOCUS_COUNT_KEY, loadSearchPreferences, scoreSlot, SEARCH_MODE_KEY } from "./focusSearch.ts";
import type { EquippedItem } from "./types";

const item = (slot: string, rarity = "RARE"): EquippedItem => ({ slot, rarity, name: "", base: "", raw: "" });
const typical = { equippedValue: 50, typicalValue: 100, usefulMods: 3 };

test("prioriza vazios e mede o valor equipado relativamente às rolagens típicas", () => {
  assert.deepEqual(scoreSlot(undefined, undefined), { score: -Infinity, reason: "vazio" });
  const gloves = item("Gloves");
  assert.deepEqual(scoreSlot(gloves, typical), { score: 50, reason: "fraco para a build" });
  assert.ok(scoreSlot(gloves, { ...typical, equippedValue: 100 }).score > 50);
  assert.ok(scoreSlot(gloves, { ...typical, typicalValue: 200 }).score < 50);
});

test("considera raridade, nível de item, requisito e mods úteis", () => {
  assert.deepEqual(scoreSlot(item("Ring 1", "MAGIC"), typical), { score: 20, reason: "mágico" });
  assert.deepEqual(scoreSlot(item("Ring 1", "NORMAL"), typical), { score: 5, reason: "normal" });
  const boots = item("Boots");
  assert.deepEqual(scoreSlot(boots, { ...typical, itemLevel: 25 }, 60), { score: 35, reason: "nível baixo" });
  assert.equal(scoreSlot(boots, { ...typical, requiredLevel: 25 }, 60).score, 35);
  assert.deepEqual(scoreSlot(boots, { ...typical, itemLevel: 80, requiredLevel: 12 }, 85),
    { score: 50, reason: "fraco para a build" });
  assert.deepEqual(scoreSlot(boots, { ...typical, usefulMods: 1 }), { score: 40, reason: "poucos mods úteis" });
  assert.equal(scoreSlot(boots, { ...typical, usefulMods: 1, equippedValue: 100 }).score, 100);
});

test("preenche K com os mais fracos, usando o histórico só nos empates", () => {
  const items = [item("Ring 1"), item("Ring 2"), item("Helmet", "MAGIC"), item("Gloves")];
  const eligible = ["Ring 1", "Ring 2", "Helmet", "Boots", "Gloves"];
  const strengths = { "Ring 1": typical, "Ring 2": typical, Helmet: typical, Gloves: typical };
  assert.deepEqual(chooseFocusedSlots(eligible, items, strengths, 3, 60, "Ring 2").map(({ slot }) => slot),
    ["Boots", "Helmet", "Ring 2"]);
});

test("respeita espaços desmarcados, inclusive quando indicados pelo histórico ou pela seleção manual", () => {
  const items = [item("Ring 1"), item("Gloves")];
  const selected = chooseFocusedSlots(["Gloves", "Ring 1"], items, { Gloves: typical }, 1, 60, "Boots", ["Boots", "Ring 1"]);
  assert.deepEqual(selected, [{ slot: "Ring 1", reason: "selecionado" }]);
  assert.deepEqual(chooseFocusedSlots([], items, {}, 3), []);
});

test("carrega configs antigas como focadas em três espaços e recupera as opções salvas", () => {
  const existing = new Map([["uo.budgetDiv", "10"], ["uo.listingsPerSlot", "40"]]);
  const storage = { getItem: (key: string) => existing.get(key) ?? null };
  assert.deepEqual(loadSearchPreferences(storage), { mode: "focused", count: 3 });
  existing.set(SEARCH_MODE_KEY, "all");
  existing.set(FOCUS_COUNT_KEY, "5");
  assert.deepEqual(loadSearchPreferences(storage), { mode: "all", count: 5 });
  existing.set(FOCUS_COUNT_KEY, "inválido");
  assert.equal(loadSearchPreferences(storage).count, 3);
});
