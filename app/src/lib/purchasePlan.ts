import { brokenTargets, summarizePlan, TARGET_LABEL, type Plan, type Ranked, type Targets, type TargetStats } from "./rank.ts";

export interface PurchaseSim extends TargetStats {
  base: TargetStats;
  dpsPct: number;
  ehpPct: number;
  gain: number;
  warnings: string[];
  unusable: boolean;
}

export interface PurchaseValidation {
  validated: { plan: Plan; result: PurchaseSim } | null;
  issues: string[];
  error?: string;
}

const MAX_SIMULATIONS = 4;

function mostHarmful(picks: Ranked[], broken: (keyof Targets)[], goals: Targets): Ranked {
  const harm = (pick: Ranked) => broken.reduce((score, stat) => {
    // Uma perda de caos pode consumir só a sobra quando a peça é testada sozinha.
    const delta = stat === "chaosRes" ? Math.min(pick.chaosRes, pick.chaosRes + (pick.chaosResOverCap ?? 0)) : pick[stat];
    return score + Math.max(0, -delta) / goals[stat];
  }, 0);
  // Sem uma perda individual visível, testa sem a peça de menor ganho.
  return picks.reduce((worst, pick) => {
    const difference = harm(pick) - harm(worst);
    return difference > 0 || (difference === 0 && pick.gain < worst.gain) ? pick : worst;
  });
}

export async function validatePurchase(
  plan: Plan,
  goals: Targets,
  simulate: (picks: Ranked[]) => Promise<PurchaseSim>,
  signal: AbortSignal,
): Promise<PurchaseValidation | null> {
  let picks = plan.picks;
  const issues = new Set<string>();
  for (let attempt = 0; attempt < MAX_SIMULATIONS && picks.length && !signal.aborted; attempt++) {
    try {
      const result = await simulate(picks);
      if (signal.aborted) return null;
      const broken = brokenTargets(result, goals, result.base);
      if (!broken.length && !result.unusable) {
        return { validated: { plan: summarizePlan(picks), result }, issues: [...issues] };
      }
      for (const stat of broken) issues.add(TARGET_LABEL[stat]);
      if (result.unusable) issues.add("requisitos de atributos");
      const removed = mostHarmful(picks, broken, goals);
      picks = picks.filter((pick) => pick !== removed);
    } catch (error) {
      return signal.aborted ? null : { validated: null, issues: [...issues], error: String(error) };
    }
  }
  return signal.aborted ? null : { validated: null, issues: [...issues] };
}
