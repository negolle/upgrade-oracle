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

/** The wallet's worth in divines, at the rates in use (currency id -> exalts). */
export function walletDiv(w: Wallet, rates: Record<string, number>, divineEx: number): number {
  if (!(divineEx > 0)) return 0;
  const ex = w.divine * divineEx + w.exalted + w.chaos * (rates.chaos ?? 0);
  return ex / divineEx;
}

export interface Shortfall {
  currency: keyof Wallet;
  need: number;
  have: number;
}

/**
 * Currencies the purchase asks for beyond what the wallet holds of each, even when the wallet is
 * worth enough in total: those must be bought on the Currency Exchange first.
 */
export function shortfalls(picks: { priceAmount: number; priceCurrency: string }[], w: Wallet): Shortfall[] {
  const need: Partial<Record<keyof Wallet, number>> = {};
  for (const p of picks) {
    if (p.priceCurrency in w) {
      const c = p.priceCurrency as keyof Wallet;
      need[c] = (need[c] ?? 0) + p.priceAmount;
    }
  }
  return (Object.keys(need) as (keyof Wallet)[])
    .filter((c) => (need[c] ?? 0) > w[c] + 1e-9)
    .map((c) => ({ currency: c, need: need[c] ?? 0, have: w[c] }));
}
