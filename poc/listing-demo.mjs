// Phase 0 check: convert real trade2 listings to PoB items and rank them for the Boots slot.
import fs from "node:fs";
import { startEngine } from "./engine.mjs";
import { decodeBuildCode } from "./buildcode.mjs";

const code = fs.readFileSync(new URL("../fixtures/ranger-lightning-arrow.txt", import.meta.url), "utf8");
const fetchJson = fs.readFileSync(new URL("../fixtures/trade2-fetch-boots.json", import.meta.url), "utf8");

const engine = startEngine();
await engine.ready;
await engine.call("load_build", { xml: decodeBuildCode(code) });
const { items, error } = await engine.call("convert_listings", { json: fetchJson });
if (error) throw new Error(error);
console.log("--- item convertido (1º) ---\n" + items[0].item_string + "\n");
const cmp = await engine.call("compare", { slot: "Boots", items: items.map((i) => i.item_string) });
const rows = cmp.results.map((r, i) => ({ r, l: items[i] })).filter((x) => x.r.ok);
for (const { r, l } of rows) {
  const dps = (100 * (r.diff.CombinedDPS ?? 0)) / cmp.base.CombinedDPS;
  console.log(`${r.name}: ${dps >= 0 ? "+" : ""}${dps.toFixed(1)}% DPS, ${r.diff.Life >= 0 ? "+" : ""}${r.diff.Life ?? 0} vida, ` +
    `res fogo/frio/raio ${r.stats.FireResist}/${r.stats.ColdResist}/${r.stats.LightningResist}, ${l.amount} ${l.currency}`);
}
engine.close();
