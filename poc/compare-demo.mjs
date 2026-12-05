// Phase 0 check: import a build code and simulate swapping boots with a few candidates.
// Usage: node compare-demo.mjs [path-to-build-code]
import fs from "node:fs";
import { startEngine } from "./engine.mjs";
import { decodeBuildCode } from "./buildcode.mjs";

const codePath = process.argv[2] ?? new URL("../fixtures/ranger-lightning-arrow.txt", import.meta.url);
const xml = decodeBuildCode(fs.readFileSync(codePath, "utf8"));

const candidates = [
`Rarity: RARE
Candidate A
Rough Greaves
Item Level: 80
Implicits: 0
+120 to maximum Life
+40% to Cold Resistance
+35% to Lightning Resistance
30% increased Movement Speed`,
`Rarity: RARE
Candidate B
Rough Greaves
Item Level: 80
Implicits: 0
+30 to maximum Life
+45 to Dexterity
+15% to Fire Resistance
25% increased Movement Speed`,
`Rarity: RARE
Broken text
Not A Real Base
+10 to maximum Life`,
];

const engine = startEngine();
const info = await engine.ready;
console.log(`PoB ${info.pobVersion} pronto`);
let t = performance.now();
const build = await engine.call("load_build", { xml });
console.log(`build carregada em ${Math.round(performance.now() - t)} ms: ${build.mainSkill}, ${build.items.length} itens`);
for (const i of build.items) console.log(`  ${i.slot}: ${i.name} (${i.base})`);

t = performance.now();
const cmp = await engine.call("compare", { slot: "Boots", items: candidates });
const ms = performance.now() - t;
console.log(`\ncomparação de ${candidates.length} botas em ${Math.round(ms)} ms`);
const fmt = (d, k, label, pct) => {
  if (!(k in d)) return null;
  const v = pct ? (100 * d[k]) / cmp.base[k] : d[k];
  return `${v > 0 ? "+" : ""}${v.toFixed(pct ? 1 : 0)}${pct ? "%" : ""} ${label}`;
};
cmp.results.forEach((r, i) => {
  if (!r.ok) return console.log(`  #${i + 1}: erro: ${r.error.split("\n")[0]}`);
  const d = r.diff;
  const parts = [
    fmt(d, "CombinedDPS", "DPS", true), fmt(d, "Life", "vida"), fmt(d, "TotalEHP", "EHP"),
    fmt(d, "FireResist", "fogo"), fmt(d, "ColdResist", "frio"), fmt(d, "LightningResist", "raio"),
  ].filter(Boolean);
  console.log(`  #${i + 1} ${r.name}: ${parts.join(", ")}`);
});
engine.close();
