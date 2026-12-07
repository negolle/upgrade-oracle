export interface EquippedItem {
  slot: string;
  name: string;
  base: string;
  rarity: string;
  /** PoB item type, e.g. "Bow", "Quiver", "Shield". */
  type?: string;
  raw: string;
}

export interface BuildSummary {
  pobVersion: string;
  buildId: string;
  className?: string;
  ascendancy?: string;
  level?: number;
  mainSkill?: string;
  stats: Record<string, number>;
  items: EquippedItem[];
  /** Set when the build came from a file saved by Path of Building. */
  source?: BuildSource;
  /** Where the character is in the game and what the numbers are calculated against. */
  assumptions?: BuildAssumptions;
}

export interface BuildAssumptions {
  /** Campaign act (1 to 6) or "endgame"; missing when the level is unknown. */
  act?: number | "endgame";
  /** Elemental resistance penalty in use (0, -10 ... -60). */
  resistancePenalty: number;
  nextResistancePenalty?: number;
  /** PoB's enemy: "None" (a normal monster), "Boss", "Pinnacle" or "Uber". */
  enemy: string;
  enemyLevel?: number;
  /** Settings the app chose because the build left them at PoB's endgame defaults. */
  adjusted: string[];
}

export interface BuildSource {
  path: string;
  name: string | null;
  /** Last save of the file when it was imported (milliseconds since 1970). */
  modified: number | null;
}

/** A build that Path of Building saved on this computer. */
export interface PobBuild {
  path: string;
  name: string;
  folder: string;
  modified: number;
  className: string | null;
  ascendancy: string | null;
  level: number | null;
}

export interface PobFolder {
  dir: string | null;
  builds: PobBuild[];
}

export interface Upgrade {
  slot: string;
  name: string;
  itemText: string;
  priceAmount: number;
  priceCurrency: string;
  priceEx: number | null;
  dpsPct: number;
  ehpPct: number;
  life: number;
  energyShield: number;
  fireRes: number;
  coldRes: number;
  lightningRes: number;
  chaosRes: number;
  movementSpeed?: number | null;
  /** Valores do PoB antes e depois da troca, no cenário da busca. */
  swapStats?: Record<string, readonly [number, number]>;
  requirements?: { level: number; str: number; dex: number; int: number } | null;
  /** Variação da sobra de caos acima do teto, em pontos percentuais. */
  chaosResOverCap?: number;
  /** Variação da sobra de força, destreza e inteligência acima dos requisitos. */
  attributeMarginDelta?: [number, number, number];
  warnings: string[];
  /** Breaks an attribute requirement: in the game that item or gem stops working. */
  unusable: boolean;
  /** Mod lines PoB could not read (their effect is not in the numbers). */
  unsupported: string[];
  /** Which search found it: cheapest upgrades, strong items or excellent items. */
  tier: "cheap" | "strong" | "top";
  score: number;
  gain: number;
  tradeUrl: string;
  otherTradeUrls?: string[];
  listingId: string;
  whisper: string | null;
}

export type Progress =
  | { kind: "slot"; slot: string; message: string }
  | { kind: "restartSlots"; slots: string[] }
  | { kind: "waiting"; seconds: number }
  | { kind: "result"; upgrade: Upgrade }
  | { kind: "listingQuery"; slots: string[]; listingIds: string[]; tradeUrl: string }
  | { kind: "slotDone"; slot: string; found: number; checked: number; message: string; cached: boolean }
  | { kind: "slotError"; slot: string; message: string }
  | { kind: "sessionLost" }
  | { kind: "done" };

export interface AnalysisOptions {
  league: string;
  slots: string[];
  dpsWeight: number;
  ehpWeight: number;
  listingsPerSlot: number;
  rates: Record<string, number>;
  /** Teto por anúncio em exalts, aplicado antes da simulação. */
  maxPriceEx?: number | null;
  walletLimit?: { native?: { currency: string; amount: number } };
  defenseTargets?: import("./rank").RankOptions["targets"];
  minGain?: number;
  /** Search tiers per slot (1 to 3). */
  tiers?: number;
}
