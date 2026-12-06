import { parseItemText } from "./item.ts";
import type { Ranked } from "./rank";
import type { Upgrade } from "./types";

export const ECONOMY_GAIN = 0.9;

function canEquip(u: Upgrade, buildLevel?: number) {
  return !u.unusable && (!buildLevel || (u.requirements?.level ?? 0) <= buildLevel);
}

type Priced<T extends Upgrade> = T & { priceEx: number };

function hasPrice<T extends Upgrade>(u: T): u is Priced<T> {
  return u.priceEx != null && Number.isFinite(u.priceEx) && u.priceEx > 0;
}

export function economicalUpgrades(items: readonly Ranked[], completed: ReadonlySet<string>, buildLevel?: number) {
  const bySlot = new Map<string, Priced<Ranked>[]>();
  for (const u of items) {
    if (!completed.has(u.slot) || u.hidden || !canEquip(u, buildLevel) || !hasPrice(u) || !Number.isFinite(u.gain) || u.gain <= 0) continue;
    const group = bySlot.get(u.slot) ?? [];
    group.push(u);
    bySlot.set(u.slot, group);
  }
  return [...bySlot.entries()].sort(([a], [b]) => a.localeCompare(b)).flatMap(([, group]) => {
    group.sort((a, b) => b.gain - a.gain || a.priceEx - b.priceEx || a.listingId.localeCompare(b.listingId));
    const [best] = group;
    const floor = best.gain * ECONOMY_GAIN * (1 - Number.EPSILON);
    const cheaper = group.reduce((choice, u) => u.gain >= floor && u.priceEx < choice.priceEx ? u : choice, best);
    return cheaper === best ? [] : [{ best, cheaper, savingEx: best.priceEx - cheaper.priceEx }];
  });
}

const MIN_PEERS = 4;
const LOW_PRICE_RATIO = 0.4;

export function priceSampleKey({ slot, listingId }: Upgrade) {
  return JSON.stringify([slot, listingId]);
}

function similarDelta(a: number, b: number) {
  return Math.abs(a - b) <= Math.max(2, 0.2 * Math.max(Math.abs(a), Math.abs(b)));
}

export function unusuallyLowPrices(items: readonly Upgrade[], completed: ReadonlySet<string>, buildLevel?: number) {
  const groups = new Map<string, Map<string, Priced<Upgrade>>>();
  const seen = new Set<string>();
  for (const u of items) {
    if (!completed.has(u.slot) || !u.listingId) continue;
    const listing = priceSampleKey(u);
    if (seen.has(listing)) continue;
    seen.add(listing);
    if (!u.tradeUrl || !hasPrice(u) || !canEquip(u, buildLevel) || u.unsupported.length) continue;
    const { rarity, base, title } = parseItemText(u.itemText);
    if (!base || (rarity !== "rare" && rarity !== "unique")) continue;
    const flags = [...u.itemText.matchAll(/^(Corrupted|Twice Corrupted|Mirrored|Sanctified)\r?$/gm)].map((match) => match[1]).sort();
    const key = JSON.stringify([u.slot, u.tradeUrl, rarity, base, rarity === "unique" ? title : "", flags]);
    const group = groups.get(key) ?? new Map<string, Priced<Upgrade>>();
    if (!group.has(u.listingId)) group.set(u.listingId, u);
    groups.set(key, group);
  }

  const warnings = new Map<string, { medianEx: number; peers: number }>();
  for (const group of groups.values()) {
    for (const u of group.values()) {
      const prices = [...group.values()]
        .filter((p) => p !== u && similarDelta(p.dpsPct, u.dpsPct) && similarDelta(p.ehpPct, u.ehpPct))
        .map((p) => p.priceEx).sort((a, b) => a - b);
      if (prices.length < MIN_PEERS) continue;
      const medianEx = (prices[Math.floor((prices.length - 1) / 2)] + prices[Math.floor(prices.length / 2)]) / 2;
      if (u.priceEx < medianEx * LOW_PRICE_RATIO) warnings.set(priceSampleKey(u), { medianEx, peers: prices.length });
    }
  }
  return warnings;
}
