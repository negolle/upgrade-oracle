// Reads Path of Building item text (what `item:BuildRaw()` and the trade converter produce)
// into the parts a tooltip needs.

export type Rarity = "normal" | "magic" | "rare" | "unique";

export interface ParsedItem {
  rarity: Rarity;
  title: string;
  base: string;
  itemLevel?: number;
  levelReq?: number;
  quality?: number;
  properties: string[];
  implicits: string[];
  mods: ModLine[];
}

export interface ModLine {
  text: string;
  kind: "explicit" | "crafted" | "rune" | "enchant" | "fractured" | "desecrated";
}

export const RARITY_COLOR: Record<Rarity, string> = {
  normal: "#c8c8c8",
  magic: "#8888ff",
  rare: "#ffff77",
  unique: "#af6025",
};

export function rarityOf(value?: string): Rarity {
  const r = (value ?? "").toLowerCase();
  if (r.startsWith("uni") || r === "relic") return "unique";
  if (r.startsWith("rare")) return "rare";
  if (r.startsWith("mag")) return "magic";
  return "normal";
}

/** "Storm Thirst, Crude Bow" → ["Storm Thirst", "Crude Bow"]. */
export function splitName(name: string, base?: string): [string, string] {
  const i = name.lastIndexOf(", ");
  if (i > 0) return [name.slice(0, i), name.slice(i + 2)];
  return [name, base && base !== name ? base : ""];
}

// Metadata lines PoB writes that aren't shown to players.
const META = /^(Unique ID|Item Level|Quality|Sockets|LevelReq|Implicits|Prefix|Suffix|Selected Variant|Variant|Has Alt Variant.*|League|Source|Catalyst.*|Talisman Tier|Radius|Limited to|Rune|Corrupted|Mirrored|Split|Spirit|Crafted|Shaper Item|Elder Item|Item Class|Rarity|\w+BasePercentile|Armour|Evasion|Energy Shield|Ward|Block|Requires .*|Charm Slots|Socketed Runes)\s*:/i;

export function parseItemText(raw: string, fallbackName = "", fallbackRarity?: string): ParsedItem {
  const lines = raw.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  let rarity = rarityOf(fallbackRarity);
  let i = 0;
  const rl = lines[0]?.match(/^Rarity:\s*(\w+)/i);
  if (rl) {
    rarity = rarityOf(rl[1]);
    i = 1;
  }
  // Rare and unique items have a name line and a base line; normal and magic only one.
  let title = lines[i] ?? fallbackName;
  let base = "";
  if ((rarity === "rare" || rarity === "unique") && lines[i + 1] && !META.test(lines[i + 1])) {
    base = lines[i + 1];
    i += 2;
  } else {
    i += 1;
  }
  if (!title) [title, base] = splitName(fallbackName);

  const out: ParsedItem = { rarity, title, base, properties: [], implicits: [], mods: [] };
  let implicitCount = 0;
  for (; i < lines.length; i++) {
    const line = lines[i];
    const kv = line.match(/^([\w ]+):\s*(.*)$/);
    if (kv && META.test(line)) {
      const [, k, v] = kv;
      const n = parseFloat(v);
      if (/^Item Level$/i.test(k)) out.itemLevel = n;
      else if (/^LevelReq$/i.test(k)) out.levelReq = n;
      else if (/^Quality$/i.test(k) && n > 0) out.quality = n;
      else if (/^Implicits$/i.test(k)) implicitCount = n || 0;
      else if (/^(Armour|Evasion|Energy Shield|Ward|Spirit)$/i.test(k) && n > 0) out.properties.push(`${k}: ${v}`);
      continue;
    }
    if (/^(Corrupted|Mirrored|Unidentified|Sanctified|Double Corrupted)$/i.test(line) || /^Requires /i.test(line)) continue;
    const tags = [...line.matchAll(/\{([^}]*)\}/g)].map((m) => m[1].toLowerCase());
    const text = line.replace(/\{[^}]*\}/g, "").replace(/\s*\((crafted|enchant|rune|fractured|implicit|desecrated)\)\s*$/i, "").trim();
    if (!text) continue;
    // PoB counts rune and enchant lines in "Implicits: N" (they come first): they are
    // neither implicits nor explicit mods, so show them as what they are.
    if (implicitCount > 0) {
      implicitCount--;
      if (tags.some((t) => t.startsWith("rune")) || /\(rune\)$/i.test(line)) out.mods.push({ text, kind: "rune" });
      else if (tags.some((t) => t.startsWith("enchant")) || /\(enchant\)$/i.test(line)) out.mods.push({ text, kind: "enchant" });
      else out.implicits.push(text);
      continue;
    }
    const kind: ModLine["kind"] = tags.some((t) => t.startsWith("crafted")) || /\(crafted\)$/i.test(line)
      ? "crafted"
      : tags.some((t) => t.startsWith("rune")) ? "rune"
      : tags.some((t) => t.startsWith("enchant")) ? "enchant"
      : tags.some((t) => t.startsWith("fractured")) ? "fractured"
      : tags.some((t) => t.startsWith("desecrated")) ? "desecrated"
      : "explicit";
    out.mods.push({ text, kind });
  }
  return out;
}
