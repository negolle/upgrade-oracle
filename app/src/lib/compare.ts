import type { Upgrade } from "./types";

export function listingKey(u: Upgrade): string {
  return u.listingId || JSON.stringify([u.slot, u.tradeUrl, u.itemText, u.priceCurrency, u.priceAmount]);
}

export function togglePin<T extends { key: string }>(pins: readonly T[], next: T): T[] {
  if (pins.some((pin) => pin.key === next.key)) return pins.filter((pin) => pin.key !== next.key);
  return [...pins.slice(-1), next];
}

export function betterValue(left: number | null | undefined, right: number | null | undefined, prefer: "higher" | "lower"): 0 | 1 | null {
  if (left == null || right == null || !Number.isFinite(left) || !Number.isFinite(right) || left === right) return null;
  return (prefer === "higher" ? left > right : left < right) ? 0 : 1;
}
