// Types and helpers for the profit finder ("Oportunidades"), mirroring src-tauri/src/flip.rs.

export type FlipKind = "buyLow" | "sellHigh" | "cross" | "unique";

export interface Deal {
  payAmount: number;
  payCurrency: string;
  getAmount: number;
  getCurrency: string;
  seller: string;
  status: "online" | "afk" | "offline" | string;
  indexed: string;
  whisper: string | null;
}

export interface Opportunity {
  key: string;
  kind: FlipKind;
  itemId: string;
  name: string;
  baseType: string | null;
  category: string;
  art: string | null;
  units: number;
  unitCostEx: number;
  unitSellEx: number;
  costEx: number;
  profitEx: number;
  marginPct: number;
  buy: Deal | null;
  sell: Deal | null;
  referenceEx: number | null;
  referenceSource: string;
  warnings: string[];
  tradeUrl: string;
}

export interface BulkItem {
  id: string;
  name: string;
  nameEn: string;
  category: string;
  art: string | null;
}

export interface FlipOptions {
  league: string;
  minProfitEx: number;
  minMarginPct: number;
  budgetEx: number;
  categories: string[];
  pinned: string[];
  uniques: boolean;
  maxItems: number;
  maxUniques: number;
  repeatMinutes: number;
}

export type FlipEvent =
  | { kind: "started"; source: string; divineEx: number | null; items: number; uniques: number }
  | { kind: "status"; message: string; checked: number; total: number }
  | { kind: "waiting"; seconds: number }
  | { kind: "found"; opportunity: Opportunity }
  | { kind: "error"; message: string }
  | { kind: "roundDone"; checked: number; found: number; nextIn: number | null }
  | { kind: "done" };

/** Trade-site bulk categories, in the order shown. */
export const CATEGORIES: [string, string][] = [
  ["Essences", "Essências"],
  ["Ritual", "Presságios e ídolos"],
  ["Breach", "Catalisadores"],
  ["Abyss", "Abismo"],
  ["Delirium", "Delírio"],
  ["Vaal", "Núcleos de alma"],
  ["Runes", "Runas"],
  ["Fragments", "Fragmentos"],
  ["Expedition", "Expedição"],
  ["Verisium", "Verísio"],
  ["LineageSupportGems", "Gemas de linhagem"],
  ["UncutGems", "Gemas não lapidadas"],
  ["Waystones", "Pedras-guia"],
  ["Currency", "Moedas"],
];

export const DEFAULT_OPTIONS: Omit<FlipOptions, "league"> = {
  minProfitEx: 20,
  minMarginPct: 15,
  budgetEx: 0,
  categories: ["Essences", "Ritual", "Breach", "Abyss", "Delirium", "Vaal", "Fragments", "LineageSupportGems"],
  pinned: [],
  uniques: true,
  maxItems: 15,
  maxUniques: 20,
  repeatMinutes: 5,
};

export const KIND_LABEL: Record<FlipKind, string> = {
  buyLow: "Compre no trade, venda na Casa de Câmbio",
  sellHigh: "Compre na Casa de Câmbio, venda no trade",
  cross: "Compre de um jogador, venda para outro",
  unique: "Único abaixo do preço",
};

export const KIND_SHORT: Record<FlipKind, string> = {
  buyLow: "Comprar barato",
  sellHigh: "Vender caro",
  cross: "Entre jogadores",
  unique: "Únicos",
};

const OPTIONS_KEY = "uo.flip.options.v1";

export function loadOptions(): Omit<FlipOptions, "league"> {
  try {
    const saved = JSON.parse(localStorage.getItem(OPTIONS_KEY) ?? "null");
    return saved ? { ...DEFAULT_OPTIONS, ...saved } : DEFAULT_OPTIONS;
  } catch {
    return DEFAULT_OPTIONS;
  }
}

export function saveOptions(o: Omit<FlipOptions, "league">) {
  localStorage.setItem(OPTIONS_KEY, JSON.stringify(o));
}

/** Exalted amounts the way players read them: "1.240 ex", or "2,3 div" past one divine. */
export function fmtEx(v: number, divineEx?: number | null): { amount: string; cur: "exalted" | "divine" } {
  if (divineEx && Math.abs(v) >= divineEx) {
    return { amount: num(v / divineEx, 1), cur: "divine" };
  }
  return { amount: num(v, Math.abs(v) < 10 ? 1 : 0), cur: "exalted" };
}

export function num(v: number, digits = 0): string {
  const r = Number(v.toFixed(digits));
  return r.toLocaleString("pt-BR", { maximumFractionDigits: digits, minimumFractionDigits: 0 });
}
