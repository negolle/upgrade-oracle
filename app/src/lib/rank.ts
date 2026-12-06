import type { Upgrade } from "./types";

/**
 * How the upgrade list is ordered and filtered. Everything here runs in the app, so moving
 * the budget or the minimum gain re-sorts at once without searching the trade again.
 *
 * Custo-benefício: gain ÷ (price in divines + a fixed cost per purchase). The fixed cost is
 * 10% of the budget (at least 0,1 div). Without it, "% per divine" always puts a +1% item
 * for 1 ex on top of a +30% item for 3 div (1 ex is a tiny fraction of a divine), and a
 * slot can hold only one of them anyway. With it, a tiny gain for almost nothing no longer
 * beats a real upgrade, while a big gain for a low price still comes first.
 */
export type SortMode = "value" | "gain" | "price";

/**
 * Why an item is out of the main list. "otherRing": the same listing shows up for both rings;
 * the list keeps the ring where it gains more, but the purchase plan can still put it in the
 * other ring.
 */
export type Hidden = "small" | "dominated" | "budget" | "otherRing" | "target";

export interface Ranked extends Upgrade {
  /** Price in divine orbs (null when the currency has no known rate). */
  priceDiv: number | null;
  /** Weighted gain per divine, plain (what the player reads: "+10% por div"). */
  perDiv: number | null;
  /** The sort key of "Custo-benefício". */
  value: number;
  /** Why it is out of the main list, if it is. */
  hidden: Hidden | null;
  /** The cheaper item of the same slot that is at least as good, when dominated. */
  beatenBy?: Ranked;
  /** Defence targets it would break, and unmet ones it moves towards. */
  breaksTargets?: string[];
  helpsTargets?: string[];
}

export interface RankOptions {
  divineEx: number;
  /** Budget per item in divines; 0 = no limit. */
  budgetDiv: number;
  /** Smallest weighted gain (in %) worth showing. */
  minGain: number;
  sort: SortMode;
  /**
   * Weights of 1% DPS and 1% effective life. Given, the gain is weighed again from each item's
   * DPS and EHP change, so moving the weights re-sorts the list without searching again.
   */
  weights?: { dps: number; ehp: number };
  /** Defence targets the player set, and where the build stands now. */
  targets?: { goals: Targets; base: TargetStats };
}

/** Minimums the build must keep (0 = no target). */
export interface Targets {
  life: number;
  energyShield: number;
  chaosRes: number;
}

export interface TargetStats {
  life: number;
  energyShield: number;
  chaosRes: number;
}

export const TARGET_LABEL: Record<keyof Targets, string> = { life: "vida", energyShield: "escudo de energia", chaosRes: "resistência a caos" };
const TARGET_KEYS = Object.keys(TARGET_LABEL) as (keyof Targets)[];

export function brokenTargets(diff: TargetStats, goals: Targets, base: TargetStats): (keyof Targets)[] {
  return TARGET_KEYS.filter((k) => goals[k] > 0 && diff[k] < 0 && base[k] + diff[k] < goals[k]);
}

/**
 * Targets an item breaks (the build meets it now and would fall below, or misses it already and
 * would fall further) and unmet targets it moves towards.
 */
export function targetEffects(u: TargetStats, goals: Targets, base: TargetStats): { breaks: string[]; helps: string[] } {
  const breaks = brokenTargets(u, goals, base).map((k) => TARGET_LABEL[k]);
  const helps = TARGET_KEYS.filter((k) => goals[k] > 0 && base[k] < goals[k] && u[k] > 0).map((k) => TARGET_LABEL[k]);
  return { breaks, helps };
}

export function weightedGains(u: Upgrade, w: { dps: number; ehp: number }) {
  return { dps: u.dpsPct * w.dps, ehp: u.ehpPct * w.ehp };
}

/** The weighted gain of an item under other weights. */
export function reweigh(u: Upgrade, w: { dps: number; ehp: number }) {
  const { dps, ehp } = weightedGains(u, w);
  return dps + ehp;
}

export function overheadDiv(budgetDiv: number) {
  return budgetDiv > 0 ? Math.max(0.1, budgetDiv * 0.1) : 1;
}

const compareValue = (a: Ranked, b: Ranked) => b.value - a.value || b.gain - a.gain;

export function valueLeaders(items: Ranked[]) {
  return items.filter((u) => !u.hidden && !u.unusable && Number.isFinite(u.value) && u.value > 0)
    .sort(compareValue).slice(0, 2);
}

export function rankUpgrades(ups: Upgrade[], o: RankOptions): Ranked[] {
  const over = overheadDiv(o.budgetDiv);
  const list: Ranked[] = ups.map((u) => {
    const priceDiv = u.priceEx != null && o.divineEx > 0 ? u.priceEx / o.divineEx : null;
    const gain = o.weights ? reweigh(u, o.weights) : u.gain;
    return {
      ...u,
      gain,
      priceDiv,
      perDiv: priceDiv != null ? gain / Math.max(priceDiv, 0.01) : null,
      value: priceDiv != null ? gain / (priceDiv + over) : 0,
      hidden: null,
    };
  });
  // The same listing twice in one slot (an older search's copy): keep one.
  const seen = new Set<string>();
  const unique = list.filter((u) => {
    const k = `${u.slot}|${u.listingId}`;
    if (!u.listingId || !seen.has(k)) {
      seen.add(k);
      return true;
    }
    return false;
  });
  if (o.targets) {
    for (const u of unique) {
      const t = targetEffects(u, o.targets.goals, o.targets.base);
      u.breaksTargets = t.breaks;
      u.helpsTargets = t.helps;
    }
  }
  for (const u of unique) {
    // An item that takes the build below a target it meets is not an upgrade for this player.
    if (u.breaksTargets?.length) u.hidden = "target";
    else if (u.gain < o.minGain || u.gain <= 0) u.hidden = "small";
    else if (o.budgetDiv > 0 && u.priceDiv != null && u.priceDiv > o.budgetDiv * 1.0001) u.hidden = "budget";
  }
  // In one slot, an item is pointless when another costs the same or less and gains the
  // same or more (one of the two strictly). An item that breaks an attribute requirement
  // never hides one that doesn't.
  for (const u of unique) {
    const price = u.priceDiv;
    if (u.hidden || price == null) continue;
    const better = unique.find(
      (v) =>
        v !== u &&
        v.slot === u.slot &&
        v.hidden == null &&
        (!v.unusable || u.unusable) &&
        v.priceDiv != null &&
        v.gain >= u.gain &&
        v.priceDiv <= price &&
        (v.gain > u.gain || v.priceDiv < price) &&
        // One that moves the build towards an unmet target is not beaten by one that doesn't.
        (u.helpsTargets ?? []).every((t) => v.helpsTargets?.includes(t)),
    );
    if (better) {
      u.hidden = "dominated";
      u.beatenBy = better;
    }
  }
  // Both rings search the trade separately and usually get the same listings back. One item
  // can only be bought once: the list shows it in the ring where it gains more (the weaker
  // ring), and the copy for the other ring stays available to the purchase plan only.
  // A copy that works as it is beats one that breaks an attribute requirement.
  const preferred = (v: Ranked, u: Ranked) =>
    v.unusable !== u.unusable ? !v.unusable : v.gain > u.gain || (v.gain === u.gain && v.slot < u.slot);
  for (const u of unique) {
    if (u.hidden || !u.listingId) continue;
    const twin = unique.find((v) => v !== u && v.hidden == null && v.listingId === u.listingId && v.slot !== u.slot && preferred(v, u));
    if (twin) {
      u.hidden = "otherRing";
      u.beatenBy = twin;
    }
  }
  const cmp: Record<SortMode, (a: Ranked, b: Ranked) => number> = {
    value: compareValue,
    gain: (a, b) => b.gain - a.gain || (a.priceDiv ?? Infinity) - (b.priceDiv ?? Infinity),
    price: (a, b) => (a.priceDiv ?? Infinity) - (b.priceDiv ?? Infinity) || b.gain - a.gain,
  };
  // Items that need an attribute from somewhere else go after the ones that work as they are.
  return unique.sort((a, b) => Number(a.unusable) - Number(b.unusable) || cmp[o.sort](a, b));
}

export interface Plan {
  picks: Ranked[];
  costDiv: number;
  gain: number;
  dpsPct: number;
  ehpPct: number;
}

export function summarizePlan(picks: Ranked[]): Plan {
  const sum = (f: (u: Ranked) => number) => picks.reduce((s, u) => s + f(u), 0);
  return {
    picks,
    costDiv: sum((u) => u.priceDiv ?? 0),
    gain: sum((u) => u.gain),
    dpsPct: sum((u) => u.dpsPct),
    ehpPct: sum((u) => u.ehpPct),
  };
}

/**
 * The best purchase for a total budget: at most one item per slot, the largest total gain
 * whose prices add up to the budget (a small knapsack over 1/20 div steps). Gains are added,
 * which is close to the real total for gains of a few percent each (the real total, with
 * multipliers stacking, is a little higher).
 */
/** Gain (in % of the build) that each div in the plan must buy, at least. */
export const PLAN_MIN_PER_DIV = 1;

const RINGS = ["Ring 1", "Ring 2"];

/**
 * Com metas, a soma dos deltas individuais ajuda a escolher o candidato inicial.
 * O conjunto final passa pela simulação no PoB.
 */
export function bestPlan(ranked: Ranked[], totalDiv: number, targets?: { goals: Targets; base: TargetStats }): Plan | null {
  if (!(totalDiv > 0)) return null;
  // 4000 steps whatever the budget: a fixed 4000-cell cap once cut every budget above 200 div
  // down to 200, and a fixed 1/20 div step left a wallet of a few exalts with no room at all.
  const step = totalDiv / 4000;
  const cap = Math.floor(totalDiv / step + 1e-9);
  const realCost = (items: Ranked[]) => items.reduce((s, u) => s + (u.priceDiv ?? 0), 0);
  const fits = (items: Ranked[]) => realCost(items) <= totalDiv * (1 + 1e-9);
  const worthOf = (items: Ranked[]) => items.reduce((s, u) => s + u.gain - PLAN_MIN_PER_DIV * (u.priceDiv ?? 0), 0);
  // Um passo da busca: o melhor conjunto de `pool` que cabe no orçamento.
  const solve = (pool: Ranked[]): Ranked[] => {
  const bySlot = new Map<string, Ranked[]>();
  for (const u of pool) {
    // Items that break an attribute requirement need another change first: not in the plan.
    // The other ring's copy of a listing is still a real option for that ring.
    if ((u.hidden && u.hidden !== "otherRing") || u.priceDiv == null || u.unusable) continue;
    // Mais caro que a carteira inteira: nunca cabe, e na célula arredondada poderia tomar o lugar de um que cabe.
    if (u.priceDiv > totalDiv * (1 + 1e-9)) continue;
    bySlot.set(u.slot, [...(bySlot.get(u.slot) ?? []), u]);
  }
  // Each group offers a few ways to spend: one item per slot, and for the rings also a pair
  // (one per ring). Both rings usually get the same listings back, and one listing can only be
  // bought once, so the two rings are chosen together: picking them one after the other kept
  // only the best single choice per budget step, and when both rings wanted the same listing
  // the plan bought one ring instead of the best pair.
  const options: Ranked[][][] = [];
  const rings = [...(bySlot.get(RINGS[0]) ?? []), ...(bySlot.get(RINGS[1]) ?? [])];
  for (const [slot, items] of bySlot) {
    if (!RINGS.includes(slot)) options.push(items.map((u) => [u]));
  }
  if (rings.length) {
    const group = rings.map((u) => [u]);
    for (const a of bySlot.get(RINGS[0]) ?? []) {
      for (const b of bySlot.get(RINGS[1]) ?? []) {
        if (!a.listingId || a.listingId !== b.listingId) {
          if (fits([a, b])) group.push([a, b]);
        }
      }
    }
    options.push(group);
  }
  let best = new Array<number>(cap + 1).fill(0);
  let choice: Ranked[][] = new Array(cap + 1).fill(null).map(() => []);
  for (const group of options) {
    const next = [...best];
    const nextChoice = [...choice];
    for (const items of group) {
      // Células arredondadas para baixo: nenhuma combinação que cabe de verdade é rejeitada
      // pelo arredondamento. O custo real é conferido depois (a soma pode passar por poucas células).
      const cost = items.reduce((s, u) => s + Math.floor((u.priceDiv as number) / step + 1e-9), 0);
      // Each div spent has to buy at least PLAN_MIN_PER_DIV % of gain, so the plan does not pay
      // 2 div for an item that is only 0.6% better than one costing 0.1 div.
      const worth = items.reduce((s, u) => s + u.gain - PLAN_MIN_PER_DIV * (u.priceDiv as number), 0);
      for (let w = cost; w <= cap; w++) {
        const g = best[w - cost] + worth;
        if (g > next[w] + 1e-9) {
          // O custo real da combinação tem de caber: um item que só cabe pelo arredondamento
          // não pode tomar a célula de um conjunto que cabe de verdade.
          const combo = [...choice[w - cost], ...items];
          if (!fits(combo)) continue;
          next[w] = g;
          nextChoice[w] = combo;
        }
      }
    }
    best = next;
    choice = nextChoice;
  }
    // Com células para baixo, o ótimo pode passar do orçamento real por poucas células:
    // desce até o primeiro conjunto que cabe (com `cap - n` sempre cabe).
    for (let w = cap; w >= 0; w--) {
      if (fits(choice[w])) return choice[w];
    }
    return [];
  };
  // Metas: as peças juntas precisam manter a build nas metas de defesa (duas que tiram 150 de vida
  // de uma build 200 acima da meta passam sozinhas, não juntas).
  const brokenBy = (items: Ranked[]) => {
    if (!targets) return null;
    const together = {
      life: items.reduce((s, u) => s + u.life, 0),
      energyShield: items.reduce((s, u) => s + u.energyShield, 0),
      chaosRes: items.reduce((s, u) => s + u.chaosRes, 0),
    };
    return brokenTargets(together, targets.goals, targets.base);
  };
  // Busca limitada: parte do melhor sem restrição e, se quebra uma meta, tenta de novo sem cada
  // peça que tira daquele atributo; fica com o melhor conjunto válido entre todos os testados.
  let picks: Ranked[] = [];
  let bestWorth = -Infinity;
  const seen = new Set<string>();
  const queue: { pool: Ranked[]; removed: number[] }[] = [{ pool: ranked, removed: [] }];
  let solves = 0;
  let brokenBest: Ranked[] = [];
  let brokenWorth = -Infinity;
  while (queue.length && solves < 24) {
    const { pool, removed } = queue.shift() as { pool: Ranked[]; removed: number[] };
    solves++;
    const cand = solve(pool);
    if (!cand.length) continue;
    const broken = brokenBy(cand);
    if (!broken || !broken.length) {
      const w = worthOf(cand);
      if (w > bestWorth) {
        bestWorth = w;
        picks = cand;
      }
      continue;
    }
    const cw = worthOf(cand);
    if (cw > brokenWorth) {
      brokenWorth = cw;
      brokenBest = cand;
    }
    // Um conjunto que quebra meta vale no máximo o que vale; se já há válido melhor, não ramifica.
    if (cw <= bestWorth) continue;
    for (const u of cand) {
      if (!broken.some((k) => u[k] < 0)) continue;
      const idx = ranked.indexOf(u);
      const rem = [...removed, idx].sort((a, b) => a - b);
      const key = rem.join(",");
      if (seen.has(key)) continue;
      seen.add(key);
      queue.push({ pool: pool.filter((v) => v !== u), removed: rem });
    }
  }
  // A busca estourou o limite sem achar conjunto válido: parte do melhor que quebrava meta e tira,
  // uma a uma, a peça que mais agride a meta quebrada (empate: a de menor ganho) até ficar válido.
  if (!picks.length && brokenBest.length) {
    let set = [...brokenBest];
    for (;;) {
      const broken = brokenBy(set);
      if (!broken || !broken.length) break;
      let victim = -1;
      let vHurt = Infinity;
      set.forEach((u, i) => {
        const hurt = broken.reduce((s, k) => s + u[k], 0); // mais negativo = agride mais
        if (hurt < vHurt || (hurt === vHurt && victim >= 0 && u.gain < set[victim].gain)) {
          vHurt = hurt;
          victim = i;
        }
      });
      if (victim < 0) break;
      set = set.filter((_, i) => i !== victim);
    }
    if (set.length && !brokenBy(set)?.length) picks = set;
  }
  return picks.length ? summarizePlan(picks) : null;
}
export function upgradeListState(candidateCount: number, visibleCount: number) {
  if (candidateCount === 0) return "idle";
  return visibleCount === 0 ? "filtered" : "results";
}
