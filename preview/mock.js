// Injected before the app loads: a fake Tauri bridge with sample data.
(() => {
  const cbs = new Map(); let next = 1; const listeners = {};
  const raw = (rarity, name, base, lvl, req, impl, mods, props = []) =>
    [`Rarity: ${rarity}`, name, ...(base ? [base] : []), `Item Level: ${lvl}`, ...props, `LevelReq: ${req}`, `Implicits: ${impl.length}`, ...impl, ...mods].join("\n");
  const items = [
    { slot: "Weapon 1", name: "Storm Thirst, Recurve Bow", base: "Recurve Bow", type: "Bow", rarity: "RARE",
      raw: raw("RARE", "Storm Thirst", "Recurve Bow", 64, 58, [], ["Adds 9 to 151 Lightning Damage", "+2 to Level of all Projectile Skills", "18% increased Attack Speed", "+31% to Critical Damage Bonus", "Gain 12 Life per enemy killed"]) },
    { slot: "Weapon 2", name: "Serrated Broadhead Quiver of the Hunt", base: "Broadhead Quiver", type: "Quiver", rarity: "MAGIC",
      raw: raw("MAGIC", "Serrated Broadhead Quiver of the Hunt", "", 50, 45, ["Adds 4 to 9 Physical Damage to Attacks"], ["Adds 5 to 9 Physical Damage to Attacks", "14% increased Projectile Speed"]) },
    { slot: "Helmet", name: "Doom Visor, Soldier Greathelm", base: "Soldier Greathelm", type: "Helmet", rarity: "RARE",
      raw: raw("RARE", "Doom Visor", "Soldier Greathelm", 62, 55, [], ["+84 to maximum Life", "+29% to Fire Resistance", "+18% to Lightning Resistance", "+21 to Dexterity"], ["Armour: 212", "Evasion: 198"]) },
    { slot: "Body Armour", name: "Foxshade, Quilted Vest", base: "Quilted Vest", type: "Body Armour", rarity: "UNIQUE",
      raw: raw("UNIQUE", "Foxshade", "Quilted Vest", 66, 60, [], ["+120 to maximum Life", "30% increased Evasion Rating", "+40% to Cold Resistance", "Projectiles Pierce an additional Target"], ["Evasion: 614"]) },
    { slot: "Gloves", name: "Grim Grip, Stocky Mitts", base: "Stocky Mitts", type: "Gloves", rarity: "RARE",
      raw: raw("RARE", "Grim Grip", "Stocky Mitts", 40, 33, [], ["+41 to maximum Life", "Adds 2 to 30 Lightning damage to Attacks", "+12% to Cold Resistance"]) },
    { slot: "Boots", name: "Gale Stride, Rough Greaves", base: "Rough Greaves", type: "Boots", rarity: "RARE",
      raw: raw("RARE", "Gale Stride", "Rough Greaves", 38, 30, [], ["25% increased Movement Speed", "+38 to maximum Life", "+15% to Lightning Resistance"]) },
    { slot: "Amulet", name: "Ember Choir, Gold Amulet", base: "Gold Amulet", type: "Amulet", rarity: "RARE",
      raw: raw("RARE", "Ember Choir", "Gold Amulet", 60, 50, ["12% increased Rarity of Items found"], ["+1 to Level of all Projectile Skills", "+52 to maximum Life", "+22 to Dexterity"]) },
    { slot: "Ring 1", name: "Sapphire Ring of the Fox", base: "Sapphire Ring", type: "Ring", rarity: "MAGIC",
      raw: raw("MAGIC", "Sapphire Ring of the Fox", "", 30, 20, ["+20% to Cold Resistance"], ["+17 to Dexterity"]) },
    { slot: "Ring 2", name: "Rune Loop, Ruby Ring", base: "Ruby Ring", type: "Ring", rarity: "RARE",
      raw: raw("RARE", "Rune Loop", "Ruby Ring", 55, 44, ["+20% to Fire Resistance"], ["+44 to maximum Life", "+24% to Lightning Resistance", "Adds 3 to 41 Lightning damage to Attacks"]) },
    { slot: "Belt", name: "Wrath Cord, Heavy Belt", base: "Heavy Belt", type: "Belt", rarity: "RARE",
      raw: raw("RARE", "Wrath Cord", "Heavy Belt", 48, 40, ["+25 to Strength"], ["+61 to maximum Life", "+19% to Fire Resistance"]) },
    { slot: "Flask 1", name: "Medium Life Flask", base: "Medium Life Flask", type: "Flask", rarity: "NORMAL", raw: "Rarity: NORMAL\nMedium Life Flask\nItem Level: 20\nLevelReq: 16\nImplicits: 0" },
    { slot: "Flask 2", name: "Medium Mana Flask", base: "Medium Mana Flask", type: "Flask", rarity: "NORMAL", raw: "Rarity: NORMAL\nMedium Mana Flask\nItem Level: 20\nLevelReq: 16\nImplicits: 0" },
    { slot: "Charm 1", name: "Thawing Charm", base: "Thawing Charm", type: "Charm", rarity: "MAGIC", raw: "Rarity: MAGIC\nThawing Charm\nItem Level: 30\nImplicits: 0\nUsed when you become Frozen" },
  ];
  const build = { pobVersion: "0.23.1", className: "Ranger", ascendancy: "Deadeye", level: 68, mainSkill: "Lightning Arrow",
    stats: { FullDPS: 48210, Life: 1684, EnergyShield: 0, TotalEHP: 5930, FireResist: 75, ColdResist: 52, LightningResist: 61, ChaosResist: -4 }, items };
  const U = (slot, name, base, rarity, price, cur, ex, d) => ({
    slot, name: `${name}, ${base}`, itemText: raw(rarity, name, base, 70, 62, [], d.mods), priceAmount: price, priceCurrency: cur, priceEx: ex,
    dpsPct: d.dps ?? 0, ehpPct: d.ehp ?? 0, life: d.life ?? 0, energyShield: 0, fireRes: d.f ?? 0, coldRes: d.c ?? 0, lightningRes: d.l ?? 0, chaosRes: d.ch ?? 0,
    warnings: d.w ?? [], score: d.score, gain: 1, tradeUrl: "https://www.pathofexile.com/trade2/search/poe2/Standard" });
  window.__UPGRADES = [
    U("Boots", "Gloom Tread", "Rough Greaves", "RARE", 3, "exalted", 3, { dps: 0, life: 75, ehp: 14.2, f: 12, c: 38, l: 25, score: 9.1, mods: ["30% increased Movement Speed", "+75 to maximum Life", "+27% to Fire Resistance", "+38% to Cold Resistance", "+40% to Lightning Resistance"] }),
    U("Gloves", "Storm Clutch", "Stocky Mitts", "RARE", 5, "exalted", 5, { dps: 8.4, life: 32, ehp: 2.1, l: 10, score: 7.6, mods: ["Adds 4 to 61 Lightning damage to Attacks", "+73 to maximum Life", "+25% to Lightning Resistance", "12% increased Attack Speed"] }),
    U("Weapon 1", "Tempest Song", "Recurve Bow", "RARE", 1, "divine", 180, { dps: 41.3, l: 0, score: 6.2, w: ["falta destreza para os requisitos"], mods: ["Adds 14 to 266 Lightning Damage", "+3 to Level of all Projectile Skills", "22% increased Attack Speed", "+38% to Critical Damage Bonus"] }),
    U("Helmet", "Grave Crown", "Soldier Greathelm", "RARE", 8, "exalted", 8, { life: 46, ehp: 6.4, f: -14, c: 30, score: 4.4, w: ["resistência de fogo cai para 61%"], mods: ["+130 to maximum Life", "+15% to Fire Resistance", "+30% to Cold Resistance"] }),
    U("Ring 1", "Venom Band", "Ruby Ring", "RARE", 2, "regal", 1, { life: 30, ch: 17, ehp: 3.0, score: 3.9, mods: ["+17% to Chaos Resistance", "+74 to maximum Life", "+20 to Dexterity"] }),
    U("Boots", "Hollow Step", "Rough Greaves", "RARE", 1, "chaos", 0.5, { life: 18, l: 22, ehp: 4.1, score: 3.2, mods: ["25% increased Movement Speed", "+56 to maximum Life", "+37% to Lightning Resistance"] }),
  ];
  const handlers = {
    auth_status: () => ({ loggedIn: !!window.__LOGGED }),
    default_rates: () => ({ exalted: 1, divine: 180, chaos: 0.5 }),
    list_leagues: () => ["Rise of the Abyssal", "Standard", "Hardcore"],
    import_build: () => build,
    start_analysis: () => null,
    "plugin:updater|check": () => null,
    "plugin:event|listen": (a) => { const id = next++; (listeners[a.event] ??= []).push([id, a.handler]); return id; },
    "plugin:event|unlisten": (a) => { for (const k in listeners) listeners[k] = listeners[k].filter(([id]) => id !== a.eventId); return null; },
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback(cb) { const id = next++; cbs.set(id, cb); return id; },
    unregisterCallback(id) { cbs.delete(id); },
    async invoke(cmd, args) { const h = handlers[cmd]; if (!h) { console.warn("mock: no", cmd); return null; } return h(args ?? {}); },
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    convertFileSrc: (p) => p,
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__emit = (event, payload) => (listeners[event] ?? []).forEach(([id, h]) => cbs.get(h)?.({ event, id, payload }));
})();
