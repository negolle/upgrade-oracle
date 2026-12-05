// Creates fixtures/ranger-lightning-arrow.txt: a small but realistic PoE2 build code
// made with PoB itself, so the import path can be tested without network access.
import fs from "node:fs";
import { startEngine } from "./engine.mjs";
import { encodeBuildCode } from "./buildcode.mjs";

const items = [
`Rarity: RARE
Storm Thirst
Crude Bow
Item Level: 80
Quality: 20
Implicits: 0
120% increased Physical Damage
Adds 20 to 38 Physical Damage
Adds 5 to 90 Lightning Damage
+3 to Level of all Projectile Skills
14% increased Attack Speed`,
`Rarity: RARE
Gale Stride
Rough Greaves
Item Level: 80
Implicits: 0
+70 to maximum Life
+25% to Fire Resistance
+20% to Cold Resistance
20% increased Movement Speed`,
`Rarity: RARE
Doom Visor
Soldier Greathelm
Item Level: 80
Implicits: 0
+80 to maximum Life
+30% to Lightning Resistance
+20% to Chaos Resistance`,
`Rarity: RARE
Grim Grip
Stocky Mitts
Item Level: 80
Implicits: 0
+60 to maximum Life
+28% to Fire Resistance
Adds 3 to 7 Physical Damage to Attacks`,
];

const engine = startEngine();
await engine.ready;
await engine.call("new_build");
await engine.call("set_level", { level: 80 });
for (const text of items) await engine.call("equip_raw", { text });
await engine.call("add_skill", { text: "Lightning Arrow 20/0  1" });
// Stand-in for the passive tree: enough attributes and resistances to look like a level 80 character.
await engine.call("set_custom_mods", { text: "+180 to Dexterity\n+40 to Strength\n+300 to maximum Life\n+40% to all Elemental Resistances" });
const groups = (await engine.call("socket_groups")).groups;
const s = await engine.call("set_main_group", { index: groups.findIndex((g) => g.includes("Lightning Arrow")) + 1 });
console.log("main skill:", s.mainSkill, s.stats);
const { xml } = await engine.call("save_xml");
fs.writeFileSync(new URL("../fixtures/ranger-lightning-arrow.txt", import.meta.url), encodeBuildCode(xml) + "\n");
engine.close();
