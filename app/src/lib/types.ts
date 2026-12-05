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
  /** Set when the build came from a character on the player's account. */
  source?: { character: string; league?: string };
}

/** The player's Path of Exile account (GGG's official login). */
export interface AccountState {
  /** GGG approved the app; until then the account import can't be used. */
  available: boolean;
  loggedIn: boolean;
  account?: string | null;
}

export interface CharacterInfo {
  name: string;
  /** Ascendancy when there is one, else the class. */
  class: string;
  league: string;
  level: number;
  current: boolean;
  expired: boolean;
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
