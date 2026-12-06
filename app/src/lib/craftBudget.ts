import type { CraftReport, Strategy } from "./oracle";
import type { Wallet } from "./wallet";

export function craftWalletEx(wallet: Wallet, rates: Pick<CraftReport, "divineEx" | "chaosEx">): number {
  return wallet.exalted + wallet.divine * rates.divineEx + wallet.chaos * rates.chaosEx;
}

export function craftBudget(
  walletEx: number,
  { costEx, replacementBaseEx, pExcellent }: Pick<Strategy, "costEx" | "replacementBaseEx" | "pExcellent">,
) {
  // A primeira tentativa usa o item que o jogador já tem.
  const attempts = costEx > 0 && walletEx >= costEx
    ? replacementBaseEx == null ? 1 : Math.floor((walletEx + replacementBaseEx) / (costEx + replacementBaseEx))
    : 0;
  const chance = attempts === 1 ? pExcellent : attempts > 0 ? -Math.expm1(attempts * Math.log1p(-pExcellent)) : 0;
  return { attempts, chance, unpricedBase: replacementBaseEx == null };
}

type CraftValue = Pick<Strategy, "expectedDelta" | "costEx" | "unpricedOmen">;

export function compareCraftValue(a: CraftValue, b: CraftValue): number {
  const unpriced = Number(a.unpricedOmen) - Number(b.unpricedOmen);
  if (unpriced) return unpriced;
  if (a.unpricedOmen) return b.expectedDelta - a.expectedDelta;
  return b.expectedDelta / Math.max(0.1, b.costEx) - a.expectedDelta / Math.max(0.1, a.costEx);
}
