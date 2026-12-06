// The item oracle: what the backend sends back and a tiny shared store, so the main window
// and the floating overlay show the same analysis.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface OracleAffix {
  type: "Prefix" | "Suffix" | null;
  lines: string[];
  modId?: string;
  group?: string;
  affix?: string;
  tier?: number;
  tierCount?: number;
  gameTier?: number;
  level?: number;
  roll?: number;
  value?: number;
  dpsPct?: number;
  ehpPct?: number;
  perfectRollValue?: number;
  fractured?: boolean;
  desecrated?: boolean;
  crafted?: boolean;
  diff?: Record<string, number>;
}

export interface OraclePoolMod {
  modId: string;
  type: "Prefix" | "Suffix";
  group: string;
  affix?: string;
  tier: number;
  tierCount: number;
  level: number;
  weight: number;
  text: string;
  lines?: string[];
  value?: number;
  dpsPct?: number;
  ehpPct?: number;
  blocked?: boolean;
  diff?: Record<string, number>;
}

export interface OracleEngine {
  item: {
    name: string;
    base: string;
    type: string;
    rarity: "NORMAL" | "MAGIC" | "RARE" | "UNIQUE";
    itemLevel: number;
    levelReq: number;
    baseLevelReq: number;
    corrupted: boolean;
    mirrored: boolean;
    sanctified: boolean;
    unidentified?: boolean;
    quality: number;
    advancedCopy: boolean;
  };
  charLevel?: number;
  maxPrefixes: number;
  maxSuffixes: number;
  buildLoaded: boolean;
  slot?: string;
  current?: {
    gain: number;
    dpsPct: number;
    ehpPct: number;
    diff?: Record<string, number>;
    /** Level or attribute requirements the character doesn't meet with it. */
    warnings?: string[] | Record<string, never>;
  };
  equipped?: { name: string; base: string };
  affixes: OracleAffix[] | Record<string, never>;
  pool: OraclePoolMod[] | Record<string, never>;
}

export interface Strategy {
  id: string;
  title: string;
  steps: string[];
  costEx: number;
  unpricedOmen: boolean;
  /** Zero for repeatable crafts, null when a replacement base has no quote. */
  replacementBaseEx: number | null;
  pImprove: number;
  pUpgrade: number | null;
  pExcellent: number;
  pWorse: number;
  pLevelRisk: number | null;
  maxLevelReq: number;
  expectedDelta: number;
  p10: number;
  p50: number;
  p90: number;
  /** Average currency until a try reaches "excellent". */
  costToFinishEx: number | null;
  /** Average total including the replacement base when priced. */
  totalToFinishEx: number | null;
  /** Tries for a 90% chance of one excellent. */
  triesFor90: number | null;
}

export interface Target {
  modId: string;
  orBetter: boolean;
  side: string;
  text: string;
  tier: number;
  tierCount: number;
  level: number;
  value: number;
  pExalt: number;
  pGreater: number;
  pPerfect: number;
}

export interface Tip {
  kind: "best" | "max" | "omen" | "target" | "warn" | "divine" | "level" | "skip" | string;
  title: string;
  detail: string;
}

export interface CraftReport {
  grade: number;
  verdict: string;
  verdictKind: "great" | "good" | "neutral" | "bad";
  promising: boolean;
  openPrefixes: number;
  openSuffixes: number;
  emptyScore: number;
  idealScore: number;
  currentScore: number;
  excellentScore: number;
  divineEx: number;
  chaosEx: number;
  strategies: Strategy[];
  targets: Target[];
  tips: Tip[];
  trials: number;
  weightsEstimated: boolean;
}

export interface OracleResult {
  lang: string;
  source: string;
  text: string;
  missing: string[];
  engine: OracleEngine;
  /** Absent for items currency can't improve (uniques, corrupted). */
  report: CraftReport | null;
}

export interface ListingPrice {
  amount: number;
  currency: string;
  exalted: number | null;
}

/** What the item is worth (backend `pricecheck::PriceCheck`). Prices are in exalts. */
export interface PriceCheck {
  kind: "currency" | "unique" | "item" | string;
  league: string;
  estimate: number | null;
  low: number | null;
  high: number | null;
  unit: number | null;
  stack: number | null;
  source: string;
  confidence: "alta" | "média" | "baixa" | string;
  divineInExalted: number | null;
  pricesUpdated: number | null;
  total: number | null;
  listings: ListingPrice[];
  mods: string[];
  relaxed: boolean;
  wide: boolean;
  name: string | null;
  tradeUrl: string | null;
  search: unknown;
  notes: string[];
  /** Resale tip (src-tauri/src/flip.rs `for_check`). */
  flip: FlipHint | null;
}

export interface FlipHint {
  listAtEx: number;
  resaleProfitEx: number | null;
  lines: string[];
}

export type WaystoneLevel = "grave" | "perigo" | "atencao" | "leve" | "neutro" | "bom";

export interface WaystoneMod {
  text: string;
  en: string;
  level: WaystoneLevel;
  reason: string;
}

/** Waystone check (backend `waystone::WaystoneCheck`). */
export interface WaystoneCheck {
  name: string;
  tier: number | null;
  itemLevel: number | null;
  corrupted: boolean;
  /** Magic or rare and not identified: the mods are hidden. */
  unidentified: boolean;
  properties: string[];
  mods: WaystoneMod[];
  verdict: "nao" | "cuidado" | "ok";
  verdictTitle: string;
  verdictDetail: string;
  build: string | null;
  /** Rótulo mais hash do perfil: identifica a build da triagem (`build` é só para mostrar). */
  buildId: string | null;
  avoidSearch: string | null;
  /** Grave or dangerous mods that did not fit in the search: check those by eye. */
  avoidLeftOut: string[];
}

export type PriceState =
  | { status: "loading" }
  | { status: "skipped" }
  | { status: "waiting"; seconds: number }
  | { status: "done"; price: PriceCheck }
  | { status: "error"; message: string };

/** One reading of an item: the analysis and the price arrive separately. */
export type OracleState =
  | { status: "idle" }
  | {
      status: "reading" | "done" | "error";
      id: number;
      result?: OracleResult;
      /** Set instead of `result` when the item is a waystone. */
      waystone?: WaystoneCheck;
      message?: string;
      /** The copied item, sent with an analysis error. */
      source?: string;
      price: PriceState;
    };

type OracleEvent =
  | { kind: "reading"; id: number }
  | { kind: "reset"; id: number }
  | { kind: "result"; id: number; result: OracleResult }
  | { kind: "error"; id: number; message: string; source?: string }
  | { kind: "waystone"; id: number; check: WaystoneCheck };

type PriceEvent =
  | { kind: "waiting"; id: number; seconds: number }
  | { kind: "result"; id: number; price: PriceCheck }
  | { kind: "error"; id: number; message: string };

let state: OracleState = { status: "idle" };
const subs = new Set<(s: OracleState) => void>();
function set(s: OracleState) {
  state = s;
  subs.forEach((f) => f(s));
}
// Readings at or below this id belong to a build that was replaced.
let voidUpTo = 0;
const currentId = () => Math.max(voidUpTo, state.status === "idle" ? 0 : state.id);

let listening = false;
function ensureListening() {
  if (listening) return;
  listening = true;
  listen<OracleEvent>("oracle", ({ payload: p }) => {
    if (p.kind === "reset") {
      if (p.id > currentId()) {
        voidUpTo = p.id;
        set({ status: "idle" });
      }
      return;
    }
    if (p.kind === "reading") {
      if (p.id > voidUpTo && p.id >= currentId()) set({ status: "reading", id: p.id, price: { status: "loading" } });
      return;
    }
    if (state.status === "idle" || p.id !== state.id) return;
    if (p.kind === "waystone") set({ status: "done", id: p.id, waystone: p.check, price: { status: "skipped" } });
    else if (p.kind === "result") set({ ...state, status: "done", result: p.result, message: undefined });
    else set({ ...state, status: "error", message: p.message, source: p.source });
  }).catch(() => {
    listening = false;
  });
  listen<PriceEvent>("price", ({ payload: p }) => {
    if (state.status === "idle" || p.id !== state.id) return;
    if (p.kind === "waiting") set({ ...state, price: { status: "waiting", seconds: p.seconds } });
    else if (p.kind === "result") set({ ...state, price: { status: "done", price: p.price } });
    else set({ ...state, price: { status: "error", message: p.message } });
  }).catch(() => {});
}

export function useOracle(): OracleState {
  const [s, setS] = useState(state);
  useEffect(() => {
    ensureListening();
    subs.add(setS);
    setS(state);
    return () => {
      subs.delete(setS);
    };
  }, []);
  return s;
}

/** Reads pasted item text the same way the hotkey does; results arrive as events. */
export async function analyzeText(text: string) {
  ensureListening();
  try {
    const id = await invoke<number>("read_item", { text });
    if (id > currentId()) set({ status: "reading", id, price: { status: "loading" } });
  } catch (e) {
    set({ status: "error", id: currentId() + 1, message: String(e), price: { status: "error", message: String(e) } });
  }
}

export function resetOracle() {
  set({ status: "idle" });
}

export const list = <T,>(v: T[] | Record<string, never> | undefined): T[] => (Array.isArray(v) ? v : []);

export function pct(p: number | null | undefined): string {
  if (p == null) return "–";
  const v = p * 100;
  if (v > 0 && v < 1) return "<1%";
  if (v > 99 && v < 100) return ">99%";
  return `${v.toFixed(0)}%`;
}

/** Currency icon for a step label (labels are in Portuguese, from the backend). */
export function currencyOfStep(label: string): string[] {
  const out: string[] = [];
  const l = label.toLowerCase();
  if (l.includes("presságio")) out.push("omen");
  if (l.includes("essence") || l.includes("essência")) out.push("essence");
  if (l.includes("exaltado")) out.push("exalted");
  if (l.includes("caos")) out.push("chaos");
  if (l.includes("régio")) out.push("regal");
  if (l.includes("aumento")) out.push("aug");
  if (l.includes("transmuta")) out.push("transmute");
  if (l.includes("anulação")) out.push("annul");
  if (l.includes("divino")) out.push("divine");
  return out.length ? out : ["exalted"];
}

export const SIDE_PT: Record<string, string> = { Prefix: "Prefixo", Suffix: "Sufixo" };
export const SLOT_PT: Record<string, string> = {
  "Weapon 1": "Arma", "Weapon 2": "Mão secundária", Helmet: "Elmo", "Body Armour": "Peitoral",
  Gloves: "Luvas", Boots: "Botas", Belt: "Cinto", Amulet: "Amuleto", "Ring 1": "Anel 1", "Ring 2": "Anel 2",
};
