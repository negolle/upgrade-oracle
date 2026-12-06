// Downloads the poe.ninja PoE2 overviews once and writes one compact snapshot per league,
// in the format app/src-tauri/src/prices.rs reads. Run hourly by .github/workflows/prices.yml,
// so players' machines don't each call poe.ninja (its API docs ask desktop apps for this).
//
// Usage: node scripts/prices-snapshot.mjs <out-dir>
import fs from "node:fs";
import path from "node:path";

const NINJA = "https://poe.ninja/poe2/api/economy";
const UA = "UpgradeOracle-prices/1 (contact: github.com/negolle/upgrade-oracle)";
const EXCHANGE = [
  "Currency", "Fragments", "Abyss", "UncutGems", "LineageSupportGems", "Essences", "SoulCores", "Idols",
  "Runes", "Ritual", "Expedition", "Delirium", "Breach", "Verisium",
];
const UNIQUES = [
  "UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueFlasks", "UniqueCharms", "UniqueJewels",
  "UniqueSanctumRelics", "UniqueTablets", "PrecursorTablets",
];

const out = process.argv[2] ?? "prices-out";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const slug = (league) => league.replace(/[^A-Za-z0-9]/g, "").toLowerCase();

async function get(url) {
  for (let attempt = 0; attempt < 3; attempt++) {
    const r = await fetch(url, { headers: { "User-Agent": UA, Accept: "application/json" } });
    if (r.ok) return r.json();
    if (r.status === 404) return null;
    if (r.status === 429 || r.status >= 500) {
      await sleep(5000 * (attempt + 1));
      continue;
    }
    throw new Error(`HTTP ${r.status} em ${url}`);
  }
  throw new Error(`poe.ninja não respondeu: ${url}`);
}

/** Divines per unit of an overview's primary currency; null when it can't be told. */
function toDivine(v) {
  const primary = v.core?.primary;
  if (!primary || primary === "divine") return 1;
  const d = v.core?.rates?.divine;
  return d > 0 ? d : null;
}

async function snapshot(league) {
  const l = encodeURIComponent(league);
  let divineInExalted = 0, divineInChaos = 0;
  const currency = [];
  for (const type of EXCHANGE) {
    const v = await get(`${NINJA}/exchange/current/overview?league=${l}&type=${type}`);
    await sleep(400);
    if (!v) continue;
    if (v.core?.primary === "divine" && v.core.rates) {
      divineInExalted = v.core.rates.exalted ?? divineInExalted;
      divineInChaos = v.core.rates.chaos ?? divineInChaos;
    } else if (v.core?.primary === "exalted" && !(divineInExalted > 0) && v.core.rates?.divine > 0) {
      // Como em prices.rs: cotação em exalted, o divine vale 1 / taxa.
      divineInExalted = 1 / v.core.rates.divine;
    }
    // primaryValue is in the overview's primary currency; core.rates.divine converts it.
    const k = toDivine(v);
    if (k == null) continue;
    const names = Object.fromEntries((v.items ?? []).map((i) => [i.id, i.name]));
    for (const line of v.lines ?? []) {
      if (!(line.primaryValue > 0)) continue;
      currency.push({
        id: line.id, name: names[line.id] ?? line.id, category: type,
        divine: line.primaryValue * k, volume: (line.volumePrimaryValue ?? 0) * k,
      });
    }
  }
  if (!(divineInExalted > 0)) {
    const ex = currency.find((c) => c.id === "exalted");
    if (ex) divineInExalted = 1 / ex.divine;
  }
  const uniques = [];
  for (const type of UNIQUES) {
    const v = await get(`${NINJA}/stash/current/item/overview?league=${l}&type=${type}`);
    await sleep(400);
    const k = v ? toDivine(v) : null;
    if (k == null) continue;
    for (const line of v?.lines ?? []) {
      if (!(line.primaryValue > 0) || line.corrupted) continue;
      uniques.push({
        name: line.name, baseType: line.baseType ?? "", category: line.category ?? type, divine: line.primaryValue * k,
        listings: line.listingCount ?? 0, levelRequired: line.levelRequired ?? null, variant: line.variant || null,
      });
    }
  }
  return {
    league, updatedAt: Math.floor(Date.now() / 1000), source: "poe.ninja",
    divineInExalted, divineInChaos, currency, uniques,
  };
}

const leagues = await get(`${NINJA}/leagues`);
if (!Array.isArray(leagues) || !leagues.length) throw new Error("poe.ninja não listou as ligas");
fs.mkdirSync(out, { recursive: true });
const index = { updatedAt: Math.floor(Date.now() / 1000), leagues: [] };
let failures = 0;
for (const { id, name } of leagues) {
  try {
    const s = await snapshot(id);
    if (!(s.divineInExalted > 0)) {
      console.log(`${id}: sem cotação ainda, pulando`);
      continue;
    }
    fs.writeFileSync(path.join(out, `${slug(id)}.json`), JSON.stringify(s));
    index.leagues.push({ id, name, file: `${slug(id)}.json`, currency: s.currency.length, uniques: s.uniques.length });
    console.log(`${id}: ${s.currency.length} moedas, ${s.uniques.length} únicos, 1 div = ${s.divineInExalted} ex`);
  } catch (e) {
    failures++;
    console.error(`${id}: ${e.message}`);
  }
}
fs.writeFileSync(path.join(out, "index.json"), JSON.stringify(index, null, 1));
if (!index.leagues.length) throw new Error(`nenhuma liga salva (${failures} falhas)`);
