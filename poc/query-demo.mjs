// Phase 0 check: ask PoB to build the weighted trade2 search for each slot of the build.
import fs from "node:fs";
import { startEngine } from "./engine.mjs";
import { decodeBuildCode } from "./buildcode.mjs";

const codePath = process.argv[2] ?? new URL("../fixtures/ranger-lightning-arrow.txt", import.meta.url);
const engine = startEngine();
await engine.ready;
const build = await engine.call("load_build", { xml: decodeBuildCode(fs.readFileSync(codePath, "utf8")) });
for (const { slot } of build.items) {
  try {
    const r = await engine.call("trade_query", { slot });
    if (r.error) { console.log(`${slot}: ${r.error}`); continue; }
    const w = r.query.stats[0];
    console.log(`${slot}: ${r.filterCount} mods ponderados, soma mínima ${w.value.min.toFixed(1)}, ${r.seconds.toFixed(2)} s de CPU`);
    if (slot === "Boots") fs.writeFileSync("/tmp/boots-query.json", JSON.stringify({ query: r.query, sort: { "statgroup.0": "desc" } }, null, 2));
  } catch (e) {
    console.log(`${slot}: erro ${e.message.split("\n")[0]}`);
  }
}
engine.close();
