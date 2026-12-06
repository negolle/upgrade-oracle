import { test } from "node:test";
import assert from "node:assert/strict";
import { changedSwapStats } from "./swapStats.ts";

test("a troca mostra valores absolutos, inclusive folga perdida com a resistência no teto", () => {
  assert.deepEqual(changedSwapStats({
    DPS: [0, 110], Life: [1000, 1000], EffectiveMovementSpeedMod: [1.3, 1.304],
    FireResist: [75, 75], FireResistOverCap: [20, 0], ColdResist: [-20, -10], TotalEHP: [100, Infinity],
  }), [
    { key: "DPS", label: "DPS", before: "0", after: "110", increased: true },
    { key: "EffectiveMovementSpeedMod", label: "Vel. de movimento", before: "130%", after: "130,4%", increased: true },
    { key: "ColdResist", label: "Res. frio", before: "-20%", after: "-10%", increased: true },
    { key: "FireResistOverCap", label: "Fogo acima do teto", before: "20%", after: "0%", increased: false },
  ]);
  assert.deepEqual(changedSwapStats(undefined), []);
});
