import type { WaystoneCheck } from "./oracle";

/**
 * Waystone triage: every waystone read with Alt+D in the last hours, best to run first. The
 * player hovers over a stack of waystones pressing Alt+D on each, then sees which to run and
 * which to sell, without keeping them in their head. Kept in localStorage so the overlay and the
 * main window share it.
 */
export interface TriageEntry {
  key: string;
  name: string;
  tier: number | null;
  verdict: WaystoneCheck["verdict"];
  title: string;
  /** Grave or dangerous mods for the build. */
  bad: number;
  /** Mods good for the player (more rarity, more waystones...). */
  good: number;
  corrupted: boolean;
  /** Build the verdict was made for (null: no build imported). */
  build?: string | null;
  /** Identifier of the profile used (label + hash): the triage compares this one. */
  buildId?: string | null;
  at: number;
}

const KEY = "uo.waystones";
const KEEP = 30;
export const TRIAGE_TTL_MS = 6 * 3600 * 1000;

const VERDICT_ORDER: Record<WaystoneCheck["verdict"], number> = { ok: 0, cuidado: 1, nao: 2 };

/** One waystone as the triage keeps it. Two copies of the same waystone share the key. */
export function entryOf(c: WaystoneCheck, at: number): TriageEntry {
  return {
    key: `${c.name}|${c.tier ?? ""}|${c.mods.map((m) => m.text).join("|")}`,
    name: c.name,
    tier: c.tier,
    verdict: c.verdict,
    title: c.verdictTitle,
    bad: c.mods.filter((m) => m.level === "grave" || m.level === "perigo").length,
    good: c.mods.filter((m) => m.level === "bom").length,
    corrupted: c.corrupted,
    build: c.build,
    buildId: c.buildId,
    at,
  };
}

/**
 * Adds a reading and returns the list in triage order: safe first, then higher tier, more good mods.
 * Verdicts depend on the build, so readings made for another build go away. The list keeps the
 * most recent readings (keeping the first 30 in triage order dropped the newest dangerous one).
 */
export function addToTriage(list: TriageEntry[], e: TriageEntry, now: number): TriageEntry[] {
  const fresh = list.filter((x) => x.key !== e.key && now - x.at < TRIAGE_TTL_MS && (x.buildId ?? null) === (e.buildId ?? null));
  const recent = [e, ...fresh].sort((a, b) => b.at - a.at).slice(0, KEEP);
  return sortTriage(recent);
}

export function sortTriage(list: TriageEntry[]): TriageEntry[] {
  return [...list].sort(
    (a, b) =>
      VERDICT_ORDER[a.verdict] - VERDICT_ORDER[b.verdict] ||
      a.bad - b.bad ||
      (b.tier ?? 0) - (a.tier ?? 0) ||
      b.good - a.good ||
      b.at - a.at,
  );
}

export function loadTriage(now = Date.now()): TriageEntry[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]") as TriageEntry[];
    return sortTriage(list.filter((x) => now - x.at < TRIAGE_TTL_MS));
  } catch {
    return [];
  }
}

export function rememberWaystone(c: WaystoneCheck, now = Date.now()): TriageEntry[] {
  // An unidentified waystone tells nothing yet: not worth a line.
  if (c.unidentified) return loadTriage(now).filter((x) => (x.buildId ?? null) === (c.buildId ?? null));
  const list = addToTriage(loadTriage(now), entryOf(c, now), now);
  localStorage.setItem(KEY, JSON.stringify(list));
  return list;
}

export function clearTriage() {
  localStorage.removeItem(KEY);
}
