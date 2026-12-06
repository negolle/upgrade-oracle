import { brokenTargets, summarizePlan, TARGET_LABEL, type Plan, type Ranked, type Targets, type TargetStats } from "./rank.ts";
import { fmtNum, formatPrice, SLOT_LABELS } from "./format.ts";
import { parseItemText } from "./item.ts";

export interface PurchaseSim extends TargetStats {
  base: TargetStats;
  dpsPct: number;
  ehpPct: number;
  gain: number;
  warnings: string[];
  attributeDeficits: [number, number, number];
  levelBlockedSlots: string[];
  unusable: boolean;
}

export interface PurchaseValidation {
  validated: { plan: Plan; result: PurchaseSim } | null;
  issues: string[];
  error?: string;
}

export function formatPurchasePlan({ plan, result }: NonNullable<PurchaseValidation["validated"]>, league: string, divineEx: number) {
  const total = plan.costDiv >= 1 ? `${fmtNum(plan.costDiv)} div` : `${fmtNum(plan.costDiv * divineEx)} ex`;
  const signedPercent = (v: number) => `${v > 0 ? "+" : ""}${fmtNum(v, 1)}%`;
  const heading = [
    `Plano validado no PoB · ${league}`,
    `Total ≈ ${total} · DPS ${signedPercent(result.dpsPct)} · Vida efetiva ${signedPercent(result.ehpPct)}`,
    ...result.warnings,
  ];
  const items = plan.picks.map((u) => {
    const title = parseItemText(u.itemText, u.name).title || u.name;
    return [
      `${SLOT_LABELS[u.slot] ?? u.slot} · ${title} · ${formatPrice(u)}`,
      u.tradeUrl && `Busca no trade ${u.tradeUrl}`,
      u.whisper?.trim() ? u.whisper : null,
    ].filter(Boolean).join("\r\n");
  });
  return [heading.join("\r\n"), ...items].join("\r\n\r\n");
}

const MAX_SIMULATIONS = 4;

function mostHarmful(picks: Ranked[], broken: (keyof Targets)[], goals: Targets, result: PurchaseSim): Ranked {
  const blocked = picks.filter((pick) => result.levelBlockedSlots.includes(pick.slot));
  if (blocked.length) picks = blocked;
  const harm = (pick: Ranked) => {
    const defence = broken.reduce((score, stat) => {
      // Uma perda de caos pode consumir só a sobra quando a peça é testada sozinha.
      const delta = stat === "chaosRes" ? Math.min(pick.chaosRes, pick.chaosRes + (pick.chaosResOverCap ?? 0)) : pick[stat];
      return score + Math.max(0, -delta) / goals[stat];
    }, 0);
    return result.attributeDeficits.reduce((score, deficit, i) => {
      const loss = Math.max(0, -(pick.attributeMarginDelta?.[i] ?? 0));
      return deficit > 0 ? score + loss / deficit : score;
    }, defence);
  };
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
      if (!broken.length && !result.unusable && result.gain > 0) {
        return { validated: { plan: summarizePlan(picks), result }, issues: [...issues] };
      }
      for (const stat of broken) issues.add(TARGET_LABEL[stat]);
      if (result.attributeDeficits.some((deficit) => deficit > 0)) issues.add("requisitos de atributos");
      if (result.levelBlockedSlots.length) issues.add("requisitos de nível");
      if (result.gain <= 0) issues.add("ganho combinado nulo ou negativo");
      const removed = mostHarmful(picks, broken, goals, result);
      picks = picks.filter((pick) => pick !== removed);
    } catch (error) {
      return signal.aborted ? null : { validated: null, issues: [...issues], error: String(error) };
    }
  }
  return signal.aborted ? null : { validated: null, issues: [...issues] };
}
