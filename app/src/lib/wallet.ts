/**
 * The player's wallet: the currency they actually have. It sets the budget of the whole
 * purchase, and says which currency to exchange first, since each seller asks for a currency of
 * their own (a listing in divines can't be paid with exalts without a trip to the exchange).
 */
export interface Wallet {
  divine: number;
  exalted: number;
  chaos: number;
}

export const EMPTY_WALLET: Wallet = { divine: 0, exalted: 0, chaos: 0 };

export function walletEx(w: Wallet, rates: Record<string, number>, divineEx: number): number {
  return w.divine * divineEx + w.exalted + w.chaos * (rates.chaos ?? 0);
}

/** The wallet's worth in divines, at the rates in use (currency id -> exalts). */
export function walletDiv(w: Wallet, rates: Record<string, number>, divineEx: number): number {
  return divineEx > 0 ? walletEx(w, rates, divineEx) / divineEx : 0;
}

/** Both limits apply to each listing. Zero means that limit was left unset. */
export function searchPriceLimit(budget: number, walletTotal: number): number {
  if (budget > 0 && walletTotal > 0) return Math.min(budget, walletTotal);
  return budget > 0 ? budget : Math.max(0, walletTotal);
}

export function walletSearchLimit(wallet: Wallet, budgetEx: number, walletTotalEx: number) {
  if (!(walletTotalEx > 0) || (budgetEx > 0 && budgetEx < walletTotalEx)) return undefined;
  const held = Object.entries(wallet).filter(([, amount]) => amount > 0);
  if (held.length !== 1) return {};
  const [[currency, amount]] = held;
  return { native: { currency, amount } };
}

export interface Shortfall {
  currency: string;
  need: number;
  have: number;
}

/**
 * Currencies the purchase asks for beyond what the wallet holds of each, even when the wallet is
 * worth enough in total: those must be bought on the Currency Exchange first. A currency the
 * wallet has no field for (regal, alch...) counts as none held.
 */
export function shortfalls(picks: { priceAmount: number; priceCurrency: string }[], w: Wallet): Shortfall[] {
  const need = new Map<string, number>();
  for (const p of picks) need.set(p.priceCurrency, (need.get(p.priceCurrency) ?? 0) + p.priceAmount);
  const held = (c: string) => (c in w ? w[c as keyof Wallet] : 0);
  return [...need]
    .filter(([c, n]) => n > held(c) + 1e-9)
    .map(([c, n]) => ({ currency: c, need: n, have: held(c) }));
}
