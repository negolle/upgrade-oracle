import { SEARCHABLE } from "./format.ts";
import type { EquippedItem } from "./types";

export type SearchMode = "focused" | "all";
export type SlotStrength = {
  itemLevel?: number;
  requiredLevel?: number;
  equippedValue?: number;
  typicalValue?: number;
  usefulMods?: number;
};

export const SEARCH_MODE_KEY = "uo.searchMode";
export const FOCUS_COUNT_KEY = "uo.focusCount";

export function focusCount(count: number): number {
  return Number.isFinite(count) ? Math.min(SEARCHABLE.length, Math.max(1, Math.trunc(count))) : 3;
}

export function loadSearchPreferences(storage: Pick<Storage, "getItem">): { mode: SearchMode; count: number } {
  return {
    mode: storage.getItem(SEARCH_MODE_KEY) === "all" ? "all" : "focused",
    count: focusCount(Number(storage.getItem(FOCUS_COUNT_KEY) || 3)),
  };
}

export function scoreSlot(item: EquippedItem | undefined, strength: SlotStrength | undefined, level?: number) {
  if (!item) return { score: -Infinity, reason: "vazio" };
  const { equippedValue, typicalValue, itemLevel, requiredLevel, usefulMods } = strength ?? {};
  const ratio = typicalValue && typicalValue > 0 && equippedValue != null
    ? Math.max(0, equippedValue / typicalValue)
    : 1;
  const rarity = item.rarity.toUpperCase();
  const rarityPenalty = rarity === "NORMAL" ? 0.45 : rarity === "MAGIC" ? 0.3 : 0;
  const lowLevel = !!level && (
    (!!itemLevel && level - itemLevel >= 15) || (!!requiredLevel && level - requiredLevel >= 25)
  );
  const fewMods = usefulMods != null && usefulMods < 2 && ratio < 0.75;
  const score = Math.round((ratio - rarityPenalty - (lowLevel ? 0.15 : 0) - (fewMods ? 0.1 : 0)) * 100);
  const reason = rarityPenalty ? (rarity === "NORMAL" ? "normal" : "mágico")
    : lowLevel ? "nível baixo"
      : fewMods ? "poucos mods úteis"
        : ratio < 0.75 ? "fraco para a build"
          : typicalValue ? "menor valor relativo" : "sem estimativa do PoB";
  return { score, reason };
}

export function chooseFocusedSlots(
  eligible: readonly string[], items: readonly EquippedItem[], strengths: Record<string, SlotStrength>,
  count: number, level?: number, suggested?: string | null, preferred: readonly string[] = [],
) {
  return eligible.map((slot) => ({
    slot,
    ...scoreSlot(items.find((item) => item.slot === slot), strengths[slot], level),
    preference: preferred.indexOf(slot),
  })).sort((a, b) => {
    if (a.preference !== b.preference) {
      if (a.preference < 0) return 1;
      if (b.preference < 0) return -1;
      return a.preference - b.preference;
    }
    if (a.score !== b.score) return a.score - b.score;
    return Number(b.slot === suggested) - Number(a.slot === suggested);
  }).slice(0, focusCount(count))
    .map(({ slot, reason, preference }) => ({ slot, reason: preference >= 0 ? "selecionado" : reason }));
}
