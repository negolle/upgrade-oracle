// Item art from the game's own files, as published by RePoE (repoe-fork.github.io), the
// community data export that tools like PoB and poe2db build on. Nothing is bundled: the
// index of base and unique art paths is fetched once and cached for a week, and each image
// loads from the same site when shown.
import { createContext, createElement, useContext, useEffect, useState, type ReactNode } from "react";
import type { Rarity } from "./item";

const ROOT = "https://repoe-fork.github.io/poe2/";
const CACHE_KEY = "uo.art-index.v1";
const MAX_AGE = 7 * 24 * 3600 * 1000;

export interface ArtIndex {
  base: Record<string, string>;
  unique: Record<string, string>;
}

interface RepoeEntry {
  name?: string;
  release_state?: string;
  is_alternate_art?: boolean;
  visual_identity?: { dds_file?: string };
}

const strip = (p: string) => p.replace(/^Art\/2DItems\//, "").replace(/\.dds$/, "");

async function download(): Promise<ArtIndex> {
  const [bases, uniques] = await Promise.all([
    fetch(`${ROOT}base_items.min.json`).then((r) => r.json() as Promise<Record<string, RepoeEntry>>),
    fetch(`${ROOT}uniques.min.json`).then((r) => r.json() as Promise<Record<string, RepoeEntry>>),
  ]);
  const base: Record<string, string> = {};
  for (const v of Object.values(bases)) {
    const dds = v.visual_identity?.dds_file;
    if (!v.name || !dds?.startsWith("Art/2DItems/")) continue;
    // Prefer the released version when an old copy shares the name.
    if (base[v.name] && v.release_state !== "released") continue;
    base[v.name] = strip(dds);
  }
  const unique: Record<string, string> = {};
  for (const v of Object.values(uniques)) {
    const dds = v.visual_identity?.dds_file;
    if (!v.name || !dds || v.is_alternate_art) continue;
    unique[v.name] = strip(dds);
  }
  return { base, unique };
}

async function loadIndex(): Promise<ArtIndex | null> {
  try {
    const cached = JSON.parse(localStorage.getItem(CACHE_KEY) ?? "null") as { at: number; index: ArtIndex } | null;
    if (cached && Date.now() - cached.at < MAX_AGE) return cached.index;
    const index = await download();
    localStorage.setItem(CACHE_KEY, JSON.stringify({ at: Date.now(), index }));
    return index;
  } catch {
    // Offline or the site changed: fall back to an old copy, or to drawn silhouettes.
    const stale = JSON.parse(localStorage.getItem(CACHE_KEY) ?? "null") as { index: ArtIndex } | null;
    return stale?.index ?? null;
  }
}

const Ctx = createContext<ArtIndex | null>(null);

export function ArtProvider({ children }: { children: ReactNode }) {
  const [index, setIndex] = useState<ArtIndex | null>(null);
  useEffect(() => {
    loadIndex().then(setIndex);
  }, []);
  return createElement(Ctx.Provider, { value: index }, children);
}

/** URL of an item's inventory art, or null when it isn't known (yet). */
export function useArt(opts: { name?: string; base?: string; rarity?: Rarity }): string | null {
  const index = useContext(Ctx);
  if (!index) return null;
  const { name = "", base = "", rarity } = opts;
  let path: string | undefined;
  if (rarity === "unique") path = index.unique[name] ?? index.unique[name.split(", ")[0]];
  path ??= index.base[base];
  if (!path && (base || name)) {
    // Magic items carry affixes around the base name ("Serrated Broadhead Quiver of the Hunt").
    const text = `${base} ${name}`;
    let best = "";
    for (const k of Object.keys(index.base)) if (k.length > best.length && text.includes(k)) best = k;
    if (best) path = index.base[best];
  }
  return path ? `${ROOT}Art/2DItems/${path}.png` : null;
}

const CURRENCY_ART: Record<string, string> = {
  exalted: "Currency/CurrencyAddModToRare",
  divine: "Currency/CurrencyModValues",
  chaos: "Currency/CurrencyRerollRare",
  regal: "Currency/CurrencyUpgradeMagicToRare",
  alch: "Currency/CurrencyUpgradeToRare",
  aug: "Currency/CurrencyAddModToMagic",
  transmute: "Currency/CurrencyUpgradeToMagic",
  vaal: "Currency/CurrencyVaal",
  annul: "Currency/AnnullOrb",
  mirror: "Currency/CurrencyDuplicate",
};

export function currencyArt(id: string): string | null {
  const p = CURRENCY_ART[id];
  return p ? `${ROOT}Art/2DItems/${p}.png` : null;
}

/** URL of an art path under RePoE's `Art/2DItems/` ("Currency/Essence/ManaEssence"). */
export function artUrl(path: string | null | undefined): string | null {
  return path ? `${ROOT}Art/2DItems/${path}.png` : null;
}
