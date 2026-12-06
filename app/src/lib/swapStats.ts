import { fmtNum } from "./format.ts";
import type { Upgrade } from "./types";

const STATS = [
  ["DPS", "DPS"],
  ["TotalEHP", "Vida efetiva"],
  ["Life", "Vida"],
  ["EnergyShield", "Escudo de energia"],
  ["Spirit", "Espírito"],
  ["EffectiveMovementSpeedMod", "Vel. de movimento", "%"],
  ["FireResist", "Res. fogo", "%"],
  ["ColdResist", "Res. frio", "%"],
  ["LightningResist", "Res. raio", "%"],
  ["ChaosResist", "Res. caos", "%"],
  ["FireResistOverCap", "Fogo acima do teto", "%"],
  ["ColdResistOverCap", "Frio acima do teto", "%"],
  ["LightningResistOverCap", "Raio acima do teto", "%"],
  ["ChaosResistOverCap", "Caos acima do teto", "%"],
] as const;

const formatPercent = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 2, useGrouping: false });

export function changedSwapStats(stats: Upgrade["swapStats"]) {
  return STATS.flatMap(([key, label, unit = ""]) => {
    const pair = stats?.[key];
    if (!pair || !pair.every(Number.isFinite)) return [];
    const format = (value: number) => {
      // O PoB usa 1 como velocidade normal de movimento.
      const display = key === "EffectiveMovementSpeedMod" ? value * 100 : value;
      return unit ? `${formatPercent.format(display)}%` : fmtNum(display);
    };
    const [before, after] = pair.map(format);
    return before === after ? [] : [{ key, label, before, after, increased: pair[1] > pair[0] }];
  });
}
