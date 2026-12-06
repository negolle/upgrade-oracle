import type { FlipKind } from "./flip.ts";

export interface FlipDraft {
  opportunityKey: string;
  itemId: string;
  name: string;
  kind: FlipKind;
  league: string;
  units: number;
  costEx: number;
  expectedEx: number;
}

export type Flip = FlipDraft & { id: string; boughtAt: number } & (
  | { status: "pending" | "unsold" }
  | { status: "sold"; receivedEx: number; soldAt: number }
);

export const FLIPS_PAGE_SIZE = 200;

export function flipDateInput(timestamp = Date.now()): string {
  const date = new Date(timestamp);
  return new Date(timestamp - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

export function registerFlip(history: Flip[], draft: FlipDraft, id: string, boughtAt: number): Flip[] {
  const flip: Flip = { ...draft, id, boughtAt, status: "pending" };
  return [flip, ...history];
}

export function markSold(history: Flip[], id: string, receivedEx: number, soldAt: number): Flip[] {
  const flip = history.find((entry) => entry.id === id);
  if (flip?.status !== "pending" || !Number.isFinite(soldAt) || soldAt < flip.boughtAt) return history;
  return history.map((flip) => flip.id === id && flip.status === "pending"
    ? { ...flip, status: "sold", receivedEx, soldAt }
    : flip);
}

export function markUnsold(history: Flip[], id: string): Flip[] {
  return history.map((flip) => flip.id === id && flip.status === "pending" ? { ...flip, status: "unsold" } : flip);
}

export function summarizeMarkets(history: Flip[]) {
  const markets = new Map<string, { itemId: string; name: string; profitEx: number; sold: number; unsold: number; timeMs: number }>();
  for (const flip of history) {
    let market = markets.get(flip.itemId);
    if (!market) {
      market = { itemId: flip.itemId, name: flip.name, profitEx: 0, sold: 0, unsold: 0, timeMs: 0 };
      markets.set(flip.itemId, market);
    }
    if (flip.status === "sold") {
      market.profitEx += flip.receivedEx - flip.costEx;
      market.sold++;
      market.timeMs += Math.max(0, flip.soldAt - flip.boughtAt);
    } else if (flip.status === "unsold") {
      market.unsold++;
    }
  }
  return [...markets.values()].sort((a, b) => b.profitEx - a.profitEx).map(({ timeMs, ...market }) => ({
    ...market,
    averageProfitEx: market.sold ? market.profitEx / market.sold : null,
    averageTimeMs: market.sold ? timeMs / market.sold : null,
  }));
}

function flipsKey(league: string) {
  return `uo.flips.v1.${league}`;
}

export function loadFlips(league: string): Flip[] {
  try {
    const saved = JSON.parse(localStorage.getItem(flipsKey(league)) ?? "[]");
    return Array.isArray(saved) ? saved.filter((flip) => flip?.league === league) : [];
  } catch {
    return [];
  }
}

export function saveFlips(league: string, history: Flip[]) {
  localStorage.setItem(flipsKey(league), JSON.stringify(history.filter((flip) => flip.league === league)));
}
