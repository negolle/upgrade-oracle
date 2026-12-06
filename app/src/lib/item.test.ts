import { test } from "node:test";
import assert from "node:assert/strict";
import { parseItemText } from "./item.ts";

test("runes counted in Implicits are shown as runes, not implicits", () => {
  const raw = [
    "Rarity: RARE",
    "Doom Stride",
    "Advanced Leather Boots",
    "Implicits: 2",
    "{rune}+12% to Fire Resistance",
    "+8% to Cold Resistance",
    "+70 to maximum Life",
  ].join("\n");
  const it = parseItemText(raw);
  assert.deepEqual(it.implicits, ["+8% to Cold Resistance"]);
  assert.deepEqual(it.mods, [
    { text: "+12% to Fire Resistance", kind: "rune" },
    { text: "+70 to maximum Life", kind: "explicit" },
  ]);
});
