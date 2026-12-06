import { targetEffects, type Targets } from "./rank.ts";
import type { Upgrade } from "./types";

type Stats = Partial<Record<string, number>>;
type Candidate = Pick<Upgrade, "slot" | "itemText">;

export interface MilestoneSimulation {
  base: Stats;
  results: (Stats | null)[];
}

export function milestoneKey({ slot, itemText }: Candidate) {
  return JSON.stringify([slot, itemText]);
}

export function milestoneSwaps(upgrades: readonly Candidate[]) {
  return new Map(upgrades.map((u) => [milestoneKey(u), { slot: u.slot, item: u.itemText }]));
}

const RESISTANCES = [["Fire", "fogo"], ["Cold", "frio"], ["Lightning", "raio"], ["Chaos", "caos"]] as const;

export function milestoneDefence(stats: Stats) {
  const resistances = RESISTANCES.flatMap(([element, label]) => {
    const value = stats[`${element}Resist`];
    return value == null ? [] : [{ label, value, missing: stats[`Missing${element}Resist`] ?? 0 }];
  });
  return { resistances, ehp: stats.TotalEHP };
}

export function milestoneUpgrade(stats: Stats, base: Stats, goals: Targets) {
  const defence = milestoneDefence(stats);
  const negative = defence.resistances.filter((r) => r.value < 0).map((r) => r.label);
  const current = { life: base.Life ?? 0, energyShield: base.EnergyShield ?? 0, chaosRes: base.ChaosResist ?? 0 };
  const diff = {
    life: (stats.Life ?? current.life) - current.life,
    energyShield: (stats.EnergyShield ?? current.energyShield) - current.energyShield,
    chaosRes: (stats.ChaosResist ?? current.chaosRes) - current.chaosRes,
  };
  const ehpPct = defence.ehp != null && base.TotalEHP != null && base.TotalEHP > 0
    ? 100 * (defence.ehp / base.TotalEHP - 1)
    : undefined;
  return { ...defence, ehpPct, negative, breaks: targetEffects(diff, goals, current).breaks };
}
