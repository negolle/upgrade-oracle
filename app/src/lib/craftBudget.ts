import type { CraftReport, Strategy } from "./oracle";
import type { Wallet } from "./wallet";

export function craftWalletEx(wallet: Wallet, rates: Pick<CraftReport, "divineEx" | "chaosEx">): number {
  return wallet.exalted + wallet.divine * rates.divineEx + wallet.chaos * rates.chaosEx;
}

export function craftBudget(
  walletEx: number,
  { costEx, replacementBaseEx, pExcellent }: Pick<Strategy, "costEx" | "replacementBaseEx" | "pExcellent">,
) {
  const baseEx = replacementBaseEx ?? 0;
  // The player already has the first item. Only subsequent attempts pay for a replacement.
  const attempts = costEx > 0 && walletEx >= costEx
    ? Math.floor((walletEx + baseEx) / (costEx + baseEx))
    : 0;
  const chance = attempts > 0 ? -Math.expm1(attempts * Math.log1p(-pExcellent)) : 0;
  return { attempts, chance, unpricedBase: replacementBaseEx == null };
}
