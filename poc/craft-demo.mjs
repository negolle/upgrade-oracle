// Analyse an item copied from the game against the example build.
// Usage: node craft-demo.mjs [item.txt] [build-code.txt]
import fs from "node:fs";
import { startEngine } from "./engine.mjs";
import { decodeBuildCode } from "./buildcode.mjs";

const itemPath = process.argv[2] ?? new URL("../fixtures/items/boots-advanced.txt", import.meta.url);
const codePath = process.argv[3] ?? new URL("../fixtures/ranger-lightning-arrow.txt", import.meta.url);
const engine = startEngine({ onLog: process.env.DEBUG ? (l) => console.error(l) : undefined });
await engine.ready;
await engine.call("load_build", { xml: decodeBuildCode(fs.readFileSync(codePath, "utf8")) });
const t0 = Date.now();
const r = await engine.call("craft_analyze", { text: fs.readFileSync(itemPath, "utf8") });
console.log(`analysed in ${Date.now() - t0} ms (pool ${r.pool.length}, lua ${r.seconds.toFixed(2)} s)`);
console.log(r.item, "slot", r.slot, "current", r.current?.gain.toFixed(2), "char", r.charLevel);
for (const a of r.affixes) console.log(" ", a.type, a.modId, `T${a.tier}/${a.tierCount}`, a.lines.join(" / "), "roll", a.roll?.toFixed(2), "value", a.value?.toFixed(2));
const top = r.pool.filter((p) => !p.blocked).sort((a, b) => b.value - a.value).slice(0, 12);
console.log("best candidates:");
for (const p of top) console.log(" ", p.type, p.modId, `lvl ${p.level}`, p.text, "->", p.value.toFixed(2));
console.log("essences:", r.essences.filter((e) => !e.blocked).sort((a, b) => (b.value ?? 0) - (a.value ?? 0)).slice(0, 5).map((e) => `${e.name}: ${e.value?.toFixed(2)}`));
engine.close();
