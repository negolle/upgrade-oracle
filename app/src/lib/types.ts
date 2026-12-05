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
  className?: string;
  ascendancy?: string;
  level?: number;
  mainSkill?: string;
  stats: Record<string, number>;
  items: EquippedItem[];
  /** Set when the build came from a file saved by Path of Building. */
  source?: BuildSource;
}

export interface BuildSource {
  path: string;
  name: string | null;
  /** Last save of the file when it was imported (seconds since 1970). */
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
  warnings: string[];
  score: number;
  gain: number;
  tradeUrl: string;
  listingId: string;
  whisper: string | null;
}

export type Progress =
  | { kind: "slot"; slot: string; message: string }
  | { kind: "waiting"; seconds: number }
  | { kind: "result"; upgrade: Upgrade }
  | { kind: "slotDone"; slot: string; found: number; checked: number }
  | { kind: "slotError"; slot: string; message: string }
  | { kind: "done" };

export interface AnalysisOptions {
  league: string;
  slots: string[];
  dpsWeight: number;
  ehpWeight: number;
  listingsPerSlot: number;
  rates: Record<string, number>;
}
