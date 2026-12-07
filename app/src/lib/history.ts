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
  /** Custo-benefício para esta build e seus filtros, ou zero se nenhum upgrade passou. */
  priority?: { setup: string; value: number };
}

export interface SlotItem {
  slot: string;
  gain: number;
  priceDiv: number | null;
  hidden: string | null;
  unusable: boolean;
  requirements?: { level: number } | null;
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

export function searchHistorySetup(setup: readonly (string | number)[], listingsPerSlot: number) {
  const sampleSize = Math.min(100, Math.max(1, Math.trunc(listingsPerSlot)));
  return { label: [...setup, sampleSize].join("|"), sampleSize };
}

export function searchPriorityKey(setup: readonly unknown[], rates: Record<string, number>, maxPriceEx: number) {
  return JSON.stringify([...setup, Object.entries(rates).sort(([a], [b]) => a.localeCompare(b)), maxPriceEx]);
}

export function withSearchPriority(
  points: PricePoint[],
  slots: string[],
  items: (SlotItem & { value: number })[],
  at: number,
  setup: string,
  prioritySetup: string,
  buildLevel?: number,
): PricePoint[] {
  const bySlot = new Map(points.map((p) => [p.slot, p]));
  return slots.map((slot) => {
    let value = 0;
    for (const u of items) {
      if (u.slot !== slot || u.unusable || u.priceDiv == null || u.priceDiv <= 0) continue;
      if (buildLevel != null && (u.requirements?.level ?? 0) > buildLevel) continue;
      if (u.hidden && u.hidden !== "otherRing") continue;
      value = Math.max(value, u.value);
    }
    const point = bySlot.get(slot) ?? { at, slot, cheapestDiv: null, cheapestGain: 0, bestGain: 0, bestDiv: null, setup };
    return { ...point, priority: { setup: prioritySetup, value } };
  });
}

const PRIORITY_MS = 7 * 24 * 3600 * 1000;

export function recommendedSlot(history: PricePoint[], slots: string[], setup: string, now: number): string | null {
  const latest = new Map<string, PricePoint>();
  const candidates = new Set(slots);
  for (const p of history) {
    if (!candidates.has(p.slot) || p.priority?.setup !== setup || p.at > now || now - p.at >= PRIORITY_MS) continue;
    if (p.at >= (latest.get(p.slot)?.at ?? -Infinity)) latest.set(p.slot, p);
  }
  if (latest.size < 2) return null;
  let slot: string | null = null;
  let best = 0;
  for (const s of slots) {
    const value = latest.get(s)?.priority?.value ?? 0;
    if (value > best) {
      best = value;
      slot = s;
    }
  }
  return slot;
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
    const list = history.filter((p) => p.slot === slot && p.cheapestDiv != null).sort((a, b) => a.at - b.at);
    const now = list[list.length - 1];
    if (!now) continue;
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
