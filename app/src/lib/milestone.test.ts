import { test } from "node:test";
import assert from "node:assert/strict";
import { milestoneDefence, milestoneSwaps, milestoneUpgrade } from "./milestone.ts";

test("the preview deduplicates identical swaps but keeps the two ring slots", () => {
  const ring = { slot: "Ring 1", itemText: "ring" };
  assert.deepEqual([...milestoneSwaps([ring, { ...ring }, { ...ring, slot: "Ring 2" }]).values()], [
    { slot: "Ring 1", item: "ring" }, { slot: "Ring 2", item: "ring" },
  ]);
});

test("deficits come from PoB's actual caps, including a raised maximum", () => {
  const defence = milestoneDefence({ FireResist: 75, MissingFireResist: 5, ColdResist: 75, MissingColdResist: 0, TotalEHP: 900 });
  assert.deepEqual(defence, {
    resistances: [{ label: "fogo", value: 75, missing: 5 }, { label: "frio", value: 75, missing: 0 }],
    ehp: 900,
  });
});

test("an upgrade reports negative resists, broken goals and EHP against the future baseline", () => {
  const base = { Life: 110, EnergyShield: 30, ChaosResist: 10, TotalEHP: 1000 };
  const stats = { Life: 90, EnergyShield: 40, ChaosResist: 10, FireResist: -5, MissingFireResist: 80, TotalEHP: 1250 };
  const goals = { life: 100, energyShield: 50, chaosRes: 20 };
  const preview = milestoneUpgrade(stats, base, goals);
  assert.deepEqual(preview.negative, ["fogo"]);
  assert.deepEqual(preview.breaks, ["vida"]);
  assert.equal(preview.ehpPct, 25);
  assert.equal(milestoneUpgrade(stats, { ...base, TotalEHP: 0 }, goals).ehpPct, undefined);
});
