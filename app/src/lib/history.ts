/**
 * What an upgrade cost, search after search, for each slot of a build: the player sees whether
 * prices in a slot are falling (wait) or rising (buy now). Kept in localStorage per league and
 * build.
 */
export interface PricePoint {
  at: number;
  slot: string;
  /** Cheapest upgrade in the list (divines) and what it gains. */
  cheapestDiv: number | null;
  cheapestGain: number;
  /** Biggest gain in the list and its price. */
  bestGain: number;
  bestDiv: number | null;
  /** What shaped the search (focus, budget, weights): only points of the same setup compare. */
  setup?: string;
}

export interface SlotItem {
  slot: string;
  gain: number;
  priceDiv: number | null;
  hidden: string | null;
  unusable: boolean;
}

const KEEP_PER_SLOT = 30;
const KEEP_MS = 30 * 24 * 3600 * 1000;

/** One point per slot from the list as it stands (only what the list shows and works as is). */
export function snapshot(items: SlotItem[], at: number, setup = ""): PricePoint[] {
  const bySlot = new Map<string, SlotItem[]>();
  for (const u of items) {
    // "otherRing" só esconde a cópia do anel que ganha menos: neste espaço o anúncio é real.
    if ((u.hidden && u.hidden !== "otherRing") || u.unusable || u.priceDiv == null || !(u.gain > 0)) continue;
    bySlot.set(u.slot, [...(bySlot.get(u.slot) ?? []), u]);
  }
  return [...bySlot].map(([slot, list]) => {
    const cheapest = list.reduce((a, u) => ((u.priceDiv ?? Infinity) < (a.priceDiv ?? Infinity) ? u : a));
    const best = list.reduce((a, u) => (u.gain > a.gain ? u : a));
    return { at, slot, cheapestDiv: cheapest.priceDiv, cheapestGain: cheapest.gain, bestGain: best.gain, bestDiv: best.priceDiv, setup };
  });
}

export function addPoints(history: PricePoint[], points: PricePoint[], now: number): PricePoint[] {
  const all = [...history, ...points].filter((p) => now - p.at < KEEP_MS);
  const out: PricePoint[] = [];
  for (const slot of new Set(all.map((p) => p.slot))) {
    out.push(...all.filter((p) => p.slot === slot).sort((a, b) => a.at - b.at).slice(-KEEP_PER_SLOT));
  }
  return out;
}

export interface Trend {
  slot: string;
  then: PricePoint;
  now: PricePoint;
  /** Change of the cheapest upgrade's price, in percent (negative: cheaper now). */
  cheapestChangePct: number | null;
}

/**
 * Latest point of each slot against the one before it (at least an hour earlier) made with the
 * same setup: a search with another budget or other weights sees other listings.
 */
export function trends(history: PricePoint[]): Trend[] {
  const out: Trend[] = [];
  for (const slot of new Set(history.map((p) => p.slot))) {
    const list = history.filter((p) => p.slot === slot).sort((a, b) => a.at - b.at);
    const now = list[list.length - 1];
    const then = [...list].reverse().find((p) => now.at - p.at >= 3600 * 1000 && (p.setup ?? "") === (now.setup ?? ""));
    if (!then) continue;
    const change =
      then.cheapestDiv && now.cheapestDiv != null ? (100 * (now.cheapestDiv - then.cheapestDiv)) / then.cheapestDiv : null;
    out.push({ slot, then, now, cheapestChangePct: change });
  }
  return out;
}

export function historyKey(league: string, build: { className?: string; ascendancy?: string; mainSkill?: string }) {
  return `uo.history.${league}.${build.className ?? ""}.${build.ascendancy ?? ""}.${build.mainSkill ?? ""}`;
}

export function loadHistory(key: string): PricePoint[] {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "[]") as PricePoint[];
  } catch {
    return [];
  }
}

export function saveHistory(key: string, h: PricePoint[]) {
  localStorage.setItem(key, JSON.stringify(h));
}
