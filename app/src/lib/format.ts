import type { Upgrade } from "./types";

export const SLOT_LABELS: Record<string, string> = {
  "Weapon 1": "Arma",
  "Weapon 2": "Arma secundária",
  Helmet: "Elmo",
  "Body Armour": "Peitoral",
  Gloves: "Luvas",
  Boots: "Botas",
  Amulet: "Amuleto",
  "Ring 1": "Anel 1",
  "Ring 2": "Anel 2",
  Belt: "Cinto",
};

/** Slots the trade search supports (no flasks, charms or jewels yet). */
export const SEARCHABLE = Object.keys(SLOT_LABELS);

export const CURRENCY_LABELS: Record<string, string> = {
  exalted: "ex",
  divine: "div",
  chaos: "chaos",
  regal: "regal",
  alch: "alch",
  aug: "aug",
  transmute: "transmute",
  vaal: "vaal",
  annul: "annul",
  mirror: "mirror",
};

/**
 * A number for the player: fewer decimals as it grows, no trailing zeros after the comma.
 * Only decimals lose their zeros: "100" stays "100" (stripping them from the whole number
 * once showed 100 ex as "1 ex").
 */
export function fmtNum(v: number, max = 2) {
  const d = Math.abs(v) >= 100 ? 0 : Math.abs(v) >= 10 ? Math.min(1, max) : max;
  let s = v.toFixed(d);
  if (s.includes(".")) s = s.replace(/0+$/, "").replace(/\.$/, "");
  return s.replace(".", ",");
}

const signed =(v: number, digits = 0, suffix = "") =>
  `${v > 0 ? "+" : ""}${v.toFixed(digits)}${suffix}`;

/** "+8% de DPS, +250 de vida, +12% fogo" — only what changed in a meaningful way. */
export function describeGains(u: Upgrade): string[] {
  const parts: string[] = [];
  if (Math.abs(u.dpsPct) >= 0.1) parts.push(`${signed(u.dpsPct, 1, "%")} DPS`);
  if (Math.abs(u.life) >= 1) parts.push(`${signed(u.life)} vida`);
  if (Math.abs(u.energyShield) >= 1) parts.push(`${signed(u.energyShield)} ES`);
  if (Math.abs(u.ehpPct) >= 0.1) parts.push(`${signed(u.ehpPct, 1, "%")} EHP`);
  const res: [number, string][] = [
    [u.fireRes, "fogo"],
    [u.coldRes, "frio"],
    [u.lightningRes, "raio"],
    [u.chaosRes, "caos"],
  ];
  for (const [v, label] of res) if (Math.abs(v) >= 1) parts.push(`${signed(v, 0, "%")} ${label}`);
  return parts;
}

export function formatPriceAmount(amount: number): string {
  return String(amount).replace(".", ",");
}

export function formatPrice(u: Upgrade): string {
  const cur = CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency;
  return `${formatPriceAmount(u.priceAmount)} ${cur}`;
}

export function fmtDiv(div: number, divineEx: number): string {
  return div >= 1 ? `${fmtNum(div)} div` : `${fmtNum(div * divineEx)} ex`;
}
