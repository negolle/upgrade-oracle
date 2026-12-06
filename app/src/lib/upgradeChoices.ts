import { parseItemText } from "./item.ts";
import type { Ranked, SortMode } from "./rank";
import type { Upgrade } from "./types";

export const ECONOMY_GAIN = 0.9;

export function blockedUpgradeLevel(u: Upgrade, buildLevel?: number) {
  if (buildLevel == null) return undefined;
  const level = u.requirements?.level ?? parseItemText(u.itemText, u.name).levelReq;
  return level != null && level > buildLevel ? level : undefined;
}

function canEquip(u: Upgrade, buildLevel?: number) {
  return !u.unusable && blockedUpgradeLevel(u, buildLevel) == null;
}

type Priced<T extends Upgrade> = T & { priceEx: number };

function hasPrice<T extends Upgrade>(u: T): u is Priced<T> {
  return u.priceEx != null && Number.isFinite(u.priceEx) && u.priceEx > 0;
}

export function lowestPriceWithoutLoss(leader: Ranked, items: readonly Ranked[], completed: ReadonlySet<string>, buildLevel?: number) {
  if (!completed.has(leader.slot) || (leader.dpsPct >= 0 && leader.ehpPct >= 0)) return undefined;
  let cheapest: Priced<Ranked> | undefined;
  for (const u of items) {
    if (u.slot !== leader.slot || u === leader || (leader.listingId && u.listingId === leader.listingId)) continue;
    if (u.hidden && u.hidden !== "dominated" && u.hidden !== "otherRing") continue;
    if (!hasPrice(u) || !canEquip(u, buildLevel) || u.unsupported.length || !(u.gain > 0)) continue;
    const dps = u.swapStats?.DPS;
    const ehp = u.swapStats?.TotalEHP;
    if (!dps || !ehp || !dps.every(Number.isFinite) || !ehp.every(Number.isFinite) || dps[1] < dps[0] || ehp[1] < ehp[0]) continue;
    if (!cheapest || u.priceEx < cheapest.priceEx || (u.priceEx === cheapest.priceEx && u.value > cheapest.value)) cheapest = u;
  }
  return cheapest;
}

export function economicalUpgrades(items: readonly Ranked[], completed: ReadonlySet<string>, buildLevel?: number) {
  const bySlot = new Map<string, Priced<Ranked>[]>();
  for (const u of items) {
    if (!completed.has(u.slot) || (u.hidden && u.hidden !== "otherRing") || !canEquip(u, buildLevel) || !hasPrice(u) || !Number.isFinite(u.gain) || u.gain <= 0) continue;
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

export function announcementRank(index: number, sort: SortMode, hasLeader: boolean) {
  if (!hasLeader || index < 0) return index;
  return sort === "value" ? index + 1 : -1;
}

export function includeListingQuery(items: Upgrade[], slots: string[], listingIds: string[], tradeUrl: string) {
  const ids = new Set(listingIds);
  return items.map((u) => slots.includes(u.slot) && ids.has(u.listingId) && u.tradeUrl !== tradeUrl && !u.otherTradeUrls?.includes(tradeUrl)
    ? { ...u, otherTradeUrls: [...(u.otherTradeUrls ?? []), tradeUrl] }
    : u);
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
  for (const u of items) {
    if (!completed.has(u.slot) || !u.listingId || !hasPrice(u) || !canEquip(u, buildLevel) || u.unsupported.length) continue;
    const { rarity, base, title } = parseItemText(u.itemText);
    if (!base || (rarity !== "rare" && rarity !== "unique")) continue;
    const flags = [...u.itemText.matchAll(/^(Corrupted|Twice Corrupted|Mirrored|Sanctified)\r?$/gm)].map((match) => match[1]).sort();
    for (const url of [u.tradeUrl, ...(u.otherTradeUrls ?? [])]) {
      if (!url) continue;
      const key = JSON.stringify([u.slot, url, rarity, base, rarity === "unique" ? title : "", flags]);
      const group = groups.get(key) ?? new Map<string, Priced<Upgrade>>();
      if (!group.has(u.listingId)) group.set(u.listingId, u);
      groups.set(key, group);
    }
  }

  const warnings = new Map<string, { medianEx: number; peers: number }>();
  for (const group of groups.values()) {
    for (const u of group.values()) {
      const prices = [...group.values()]
        .filter((p) => p !== u && similarDelta(p.dpsPct, u.dpsPct) && similarDelta(p.ehpPct, u.ehpPct))
        .map((p) => p.priceEx).sort((a, b) => a - b);
      if (prices.length < MIN_PEERS) continue;
      const medianEx = (prices[Math.floor((prices.length - 1) / 2)] + prices[Math.floor(prices.length / 2)]) / 2;
      const key = priceSampleKey(u);
      if (u.priceEx < medianEx * LOW_PRICE_RATIO && prices.length > (warnings.get(key)?.peers ?? 0)) {
        warnings.set(key, { medianEx, peers: prices.length });
      }
    }
  }
  return warnings;
}
