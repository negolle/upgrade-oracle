//! Waystone check: which mods of a waystone are dangerous for the imported build.
//!
//! The same Alt+D that prices an item reads a waystone. Each mod line is put in English (the
//! Portuguese client goes through the trade site's own stat list, like any item) and judged by
//! the rules below against what the build relies on (`profile.rs`): resistances under the cap,
//! recovery, curses, crits, ailments, the damage type... The rules match words, not exact
//! texts or numbers, so a new tier or a reworded value keeps working; a mod no rule knows is
//! shown as is, without a mark.

use crate::i18n::{self, Translator};
use crate::profile::{BuildProfile, ELEMENTS};
use serde::Serialize;

/// How bad a mod is for the build, worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    /// The build can't handle it: don't run the map.
    Grave,
    /// Dangerous: run only with care.
    Perigo,
    /// Worth knowing, rarely deadly.
    Atencao,
    /// Makes the map harder for any build, nothing special for this one.
    Leve,
    /// Neutral or unknown.
    Neutro,
    /// More loot or more monsters to kill.
    Bom,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneMod {
    /// The line as the game copied it (player's language).
    pub text: String,
    /// English text the rules read (same as `text` in an English client).
    pub en: String,
    pub level: Level,
    /// Why, in a few words ("sua resistência a frio está 65% abaixo do teto").
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneCheck {
    pub name: String,
    pub tier: Option<u32>,
    pub item_level: Option<u32>,
    pub corrupted: bool,
    /// Magic or rare and not identified: its mods are hidden, so nothing was judged.
    pub unidentified: bool,
    /// "Item Rarity: +50%" and the like, as copied.
    pub properties: Vec<String>,
    /// Worst first, then in the waystone's order.
    pub mods: Vec<WaystoneMod>,
    /// "nao", "cuidado" or "ok".
    pub verdict: String,
    pub verdict_title: String,
    pub verdict_detail: String,
    /// Build the marks were made for (absent: no build imported, generic marks).
    pub build: Option<String>,
    /// Identifica o perfil usado (rótulo + hash dos números): muda quando o perfil muda, mesmo
    /// com o mesmo rótulo. A triagem compara este, não `build`, que é só para mostrar.
    pub build_id: Option<String>,
    /// Search text that highlights, in a stash or the map device, the waystones that have none of
    /// the mods marked grave or dangerous for this build (game's own search box).
    pub avoid_search: Option<String>,
    /// Grave or dangerous mods that did not fit in `avoid_search` (the game's box takes 250
    /// letters): a waystone with one of them still lights up, so they must be checked by eye.
    pub avoid_left_out: Vec<String>,
}

/// English class line of a waystone copy.
pub fn is_waystone(english: &str) -> bool {
    english.lines().take(6).any(|l| {
        let l = l.trim();
        l.starts_with("Item Class: Waystone") || (l.starts_with("Waystone (Tier") && l.ends_with(')'))
    })
}

fn first_number(line: &str) -> Option<f64> {
    let (_, nums) = i18n::tokenize(line);
    nums.first().and_then(|n| n.split('(').next()?.parse().ok())
}

fn pct(v: f64) -> String {
    format!("{v:.0}%")
}

/// Judges one English mod line. `None` when no rule knows it.
pub fn judge(en: &str, p: Option<&BuildProfile>) -> Option<(Level, String)> {
    use Level::*;
    let l = en.to_lowercase();
    let has = |s: &str| l.contains(s);
    let v = first_number(en);
    let generic = |lvl: Level, why: &str| Some((lvl, why.to_string()));

    // --- Rewards first: "Rare Monsters" also appears in harmful lines.
    if (has("rarity of items") || has("item rarity") || has("quantity of items") || has("waystones found")
        || has("gold found") || has("experience") || has("pack size") || has("number of monster packs"))
        && !has("monsters have") && !has("players have")
    {
        return generic(Bom, "mais loot");
    }
    if (has("magic monsters") || has("rare monsters") || has("magic packs") || has("rare packs"))
        && (has("increased") || has("more"))
        && !has("modifier")
        && !has("monsters have")
    {
        return generic(Bom, "mais monstros valiosos");
    }
    if has("area contains") && (has("additional") || has("an extra")) && !has("monster") {
        return generic(Bom, "conteúdo extra no mapa");
    }

    // --- Player penalties.
    if has("deal no damage for") {
        return generic(Grave, "você e seus lacaios ficam sem causar dano parte do tempo");
    }
    if has("cannot regenerate") {
        return match p {
            Some(p) if p.regen_share() > 0.01 => generic(Grave, "sua build se cura regenerando e aqui não regenera"),
            _ => generic(Perigo, "sem regeneração de vida, mana e escudo"),
        };
    }
    // "Monsters cannot be Leeched from" is how PoB and the game word it; life and mana both.
    if has("cannot leech") || has("cannot be leeched") {
        return match p {
            // Só roubo puro conta: "ganho por acerto" (LeechGainRate) não é afetado pelo mod.
            Some(p) if p.stat("LifeLeechRate") > 0.0 || p.stat("EnergyShieldLeechRate") > 0.0 => {
                generic(Grave, "sua build se cura com roubo de vida e aqui não rouba")
            }
            // O mana ganho por acerto (ManaOnHitRate) também paga o custo e o mod não toca nele.
            Some(p)
                if p.stat("ManaLeechRate") > 0.0
                    && p.stat("ManaPerSecondCost") > p.stat("ManaRegenRecovery") + p.stat("ManaOnHitRate") =>
            {
                generic(Grave, "sua mana se paga com roubo de mana e aqui não rouba")
            }
            Some(p) if p.stat("ManaLeechRate") > 0.0 => generic(Atencao, "sem roubo de mana, mas sua regeneração cobre o custo"),
            Some(_) => generic(Leve, "sua build não depende de roubo de vida nem de mana"),
            None => generic(Atencao, "sem roubo de vida e de mana"),
        };
    }
    if has("less recovery") || (has("recovery rate") && has("less")) {
        let n = v.map(pct).unwrap_or_default();
        return match p {
            Some(p) if p.recovery_share() >= 0.04 || p.es_based() => Some((
                Grave,
                format!("{n} menos recuperação: sua build vive de {}", if p.es_based() { "recarga de escudo" } else { "regeneração e roubo de vida" }),
            )),
            _ => Some((Perigo, format!("{n} menos recuperação de vida e escudo (frascos, regeneração e roubo)").trim().to_string())),
        };
    }
    if has("maximum") && has("resistance") && (has("players") || has("player") || l.starts_with('-')) {
        // A lower cap costs what the build has above the new cap: a resistance already further
        // below the cap than the cut loses nothing, a capped one loses the whole cut (resistance
        // above the cap does not help: it is capped again at the new maximum).
        return match (p, v.map(f64::abs)) {
            (Some(p), Some(cut)) => {
                // "Todas as resistências máximas" inclui caos (sem a penalidade de ato, que é só elemental).
                let chaos_missing = (p.missing_res("Chaos") - p.overcap("Chaos")).max(0.0);
                let worst = ELEMENTS
                    .iter()
                    .map(|(e, _)| (cut - p.missing_res_in_maps(e)).max(0.0))
                    .chain(std::iter::once((cut - chaos_missing).max(0.0)))
                    .fold(0.0, f64::max);
                if worst > 0.0 {
                    Some((Perigo, format!("o teto cai {} e suas resistências caem até {}: todo dano elemental dói mais", pct(cut), pct(worst))))
                } else {
                    Some((Leve, "suas resistências já estão abaixo do novo teto: este mod não muda nada".to_string()))
                }
            }
            _ => generic(Perigo, "o teto das suas resistências cai: todo dano elemental dói mais"),
        };
    }
    if has("penetrat") && has("resistance") {
        return generic(Perigo, "o dano dos monstros ignora parte das suas resistências");
    }
    if has("cursed with") {
        if has("elemental weakness") {
            return match p {
                Some(p) => {
                    let low = ELEMENTS.iter().map(|(e, _)| p.overcap_in_maps(e)).fold(f64::MAX, f64::min);
                    if low < 30.0 {
                        Some((Perigo, format!("Fraqueza Elemental tira resistência e você só tem {} acima do teto", pct(low.max(0.0)))))
                    } else {
                        Some((Leve, format!("suas resistências têm {} de folga acima do teto", pct(low))))
                    }
                }
                None => generic(Perigo, "Fraqueza Elemental tira resistência"),
            };
        }
        if has("temporal chains") {
            return generic(Atencao, "você fica mais lento");
        }
        if has("enfeeble") {
            return generic(Atencao, "você causa menos dano");
        }
        return generic(Atencao, "você fica amaldiçoado");
    }
    if has("movement and skill speed") && has("each time") {
        return match p {
            Some(p) if p.stat("Speed") >= 3.0 => generic(Perigo, "sua habilidade principal é usada muitas vezes por segundo e cada uso deixa você mais lento"),
            _ => generic(Atencao, "cada habilidade usada deixa você mais lento"),
        };
    }
    if has("marked for death") {
        return generic(Atencao, "você recebe mais dano depois de matar raros");
    }
    if has("flask charges") || has("charm") {
        return generic(Atencao, "menos cargas de frasco");
    }
    if has("grasping vines") {
        return generic(Atencao, "monstros prendem você com vinhas");
    }

    // --- Ground effects.
    if has("patches of") || has("ground") {
        if has("mana siphoning") {
            return match p {
                Some(p) if p.mana_hungry() => generic(Atencao, "o chão drena mana e a sua já não dá conta"),
                _ => generic(Leve, "o chão drena mana"),
            };
        }
        if has("burning") || has("ignited") {
            return res_check(p, "Fire", "chão em chamas", Atencao);
        }
        if has("shocked") {
            return res_check(p, "Lightning", "chão eletrizado (mais dano recebido)", Atencao);
        }
        if has("chilled") {
            return generic(Atencao, "chão congelante deixa você lento");
        }
        return generic(Atencao, "chão com efeito ruim");
    }

    // --- Extra damage from monsters.
    if has("as extra") || has("extra damage as") || has("damage as extra") {
        for (e, pt) in ELEMENTS {
            if has(&e.to_lowercase()) {
                return res_check(p, e, &format!("monstros causam dano extra de {pt}"), Perigo);
            }
        }
        if has("chaos") {
            return chaos_check(p, "monstros causam dano extra de caos");
        }
    }
    if has("poison") && (has("monsters") || has("chance")) {
        return chaos_check(p, "monstros envenenam");
    }
    if has("bleed") {
        return match p {
            Some(p) if p.armour_based() => generic(Leve, "sangramento, mas sua armadura ajuda"),
            _ => generic(Atencao, "monstros causam sangramento"),
        };
    }
    if has("break armour") {
        return match p {
            Some(p) if p.armour_based() => generic(Atencao, "monstros quebram a armadura, que é a sua defesa principal"),
            Some(_) => generic(Leve, "quebra armadura, que não é a sua defesa principal"),
            None => generic(Leve, "monstros quebram armadura"),
        };
    }
    if has("accuracy") && has("monsters") {
        return match p {
            Some(p) if p.evasion_based() => generic(Atencao, "monstros acertam mais: sua defesa é evasão"),
            _ => generic(Leve, "monstros acertam mais"),
        };
    }
    if has("steal") && has("charges") {
        return generic(Leve, "monstros roubam suas cargas");
    }
    if has("additional projectile") {
        return generic(Atencao, "monstros disparam projéteis extras");
    }

    // --- Monsters harder to kill, judged by how the build kills.
    if has("monster") && has("elemental resistance") {
        return match p {
            Some(p) if p.elemental_share() >= 0.5 => Some((Atencao, format!("{} do seu dano é elemental", pct(p.elemental_share() * 100.0)))),
            Some(_) => generic(Leve, "pouco do seu dano é elemental"),
            None => generic(Leve, "monstros resistem a dano elemental"),
        };
    }
    if has("monster") && has("chaos resistance") {
        return match p {
            Some(p) if p.damage_share("Chaos") >= 0.5 => generic(Atencao, "seu dano é de caos"),
            _ => generic(Leve, "monstros resistem a caos"),
        };
    }
    if has("monsters are armoured") || (has("monster") && has("physical damage reduction")) {
        return match p {
            Some(p) if p.damage_share("Physical") >= 0.5 => generic(Atencao, "seu dano é físico e os monstros têm armadura"),
            _ => generic(Leve, "monstros com armadura"),
        };
    }
    if has("monsters are evasive") || (has("monster") && has("evasion")) {
        return match p {
            Some(p) if p.is_attack() => generic(Atencao, "seus ataques erram mais"),
            Some(_) => generic(Leve, "feitiços não erram"),
            None => generic(Leve, "monstros desviam de ataques"),
        };
    }
    if has("ailment threshold") {
        return match p {
            Some(p) if p.ailment_share() >= 0.3 => generic(Atencao, "seu dano depende de efeitos (ignição, veneno, sangramento)"),
            _ => generic(Leve, "monstros resistem a efeitos"),
        };
    }
    if has("reduced extra damage from critical") {
        return match p {
            Some(p) if p.crit_based() => Some((Perigo, format!("sua build é de crítico ({} de chance)", pct(p.stat("CritChance"))))),
            _ => generic(Leve, "críticos causam menos dano extra"),
        };
    }
    if has("curses on monsters") || has("hexproof") {
        return match p {
            Some(p) if p.uses_curses => generic(Atencao, "suas maldições perdem efeito"),
            _ => generic(Leve, "maldições perdem efeito"),
        };
    }
    if has("stun threshold") {
        return generic(Leve, "monstros resistem a atordoamento");
    }
    if has("energy shield") && has("monsters gain") {
        return generic(Leve, "monstros com escudo de energia");
    }
    if (has("monster") || has("monsters")) && (has("damage") || has("life") || has("speed") || has("critical") || has("effectiveness") || has("area of effect")) {
        return generic(Leve, "monstros mais fortes");
    }
    if has("rare monsters") && has("modifier") {
        return generic(Leve, "raros mais perigosos");
    }
    None
}

fn res_check(p: Option<&BuildProfile>, element: &str, what: &str, when_low: Level) -> Option<(Level, String)> {
    let pt = ELEMENTS.iter().find(|(e, _)| *e == element).map(|(_, p)| *p).unwrap_or(element);
    match p {
        Some(p) => {
            let missing = p.missing_res_in_maps(element);
            if missing > 0.0 {
                Some((when_low, format!("{what} e sua resistência a {pt} está {} abaixo do teto", pct(missing))))
            } else {
                Some((Level::Leve, format!("{what}, mas sua resistência a {pt} está no teto")))
            }
        }
        None => Some((Level::Atencao, format!("{what}: confira a resistência a {pt}"))),
    }
}

fn chaos_check(p: Option<&BuildProfile>, what: &str) -> Option<(Level, String)> {
    match p {
        Some(p) => {
            let r = p.stat("ChaosResist");
            let lvl = if r < 0.0 { Level::Perigo } else if r < 30.0 { Level::Atencao } else { Level::Leve };
            Some((lvl, format!("{what} e sua resistência a caos é {}", pct(r))))
        }
        None => Some((Level::Atencao, format!("{what}: confira a resistência a caos"))),
    }
}

/// Reads a copied waystone. `english` is the same copy in English (translated for a
/// Portuguese client); `translator` turns each localised mod line into English.
pub fn check(source: &str, translator: Option<&Translator>, p: Option<&BuildProfile>) -> WaystoneCheck {
    let mut name_lines = Vec::new();
    let mut properties = Vec::new();
    let mut mods = Vec::new();
    let mut item_level = None;
    let mut tier = None;
    let mut corrupted = false;
    let mut unidentified = false;
    let mut rarity = String::new();
    let mut section = 0;
    for raw in source.replace('\r', "").lines() {
        let line = raw.trim();
        if line == "--------" {
            section += 1;
            continue;
        }
        if line.is_empty() || line.starts_with('{') || line.starts_with('(') {
            continue;
        }
        if section == 0 {
            // Class and rarity lines, then the name and the base.
            if let Some(r) = line.strip_prefix("Rarity:").or_else(|| line.strip_prefix("Raridade:")) {
                rarity = r.trim().to_lowercase();
            }
            if !line.contains(": ") {
                name_lines.push(line.to_string());
                if let Some(t) = line.rsplit_once(' ').and_then(|(_, t)| t.trim_end_matches(')').parse().ok()) {
                    tier = Some(t);
                }
            }
            continue;
        }
        if matches!(line, "Corrupted" | "Corrompido") {
            corrupted = true;
            continue;
        }
        if matches!(line, "Unidentified" | "Não Identificado" | "Não identificado") {
            unidentified = true;
            continue;
        }
        if matches!(line, "Mirrored" | "Espelhado") {
            continue;
        }
        // "Label: value" lines: properties of the waystone (tier, rarity, pack size...).
        if line.contains(": ") {
            let (k, val) = line.split_once(": ").unwrap();
            let num: Option<u32> = val.trim().trim_start_matches('+').trim_end_matches('%').parse().ok();
            let lk = k.to_lowercase();
            if lk.contains("item level") || lk.contains("nível do item") {
                item_level = num;
            } else {
                if (lk.contains("tier") || lk.contains("grau") || lk.contains("nível")) && tier.is_none() {
                    tier = num;
                }
                properties.push(line.to_string());
            }
            continue;
        }
        // Rodapé de uso do item ("Can be used in a Map Device..."): instrução, não mod.
        let low = line.to_lowercase();
        if low.contains("map device") || low.contains("dispositivo de mapas") || low.contains("can only be used once") || low.contains("só podem ser usadas uma vez") {
            continue;
        }
        let translated = translator.and_then(|t| t.line_to_en(line));
        // A localised line the stat list lacks (a new mod) can't be judged: it must not pass for
        // harmless. The second line of a two-line mod (lowercase) is folded below instead.
        let unread = translator.is_some() && translated.is_none() && !line.chars().next().is_some_and(char::is_lowercase);
        let en = translated.unwrap_or_else(|| line.to_string());
        let (level, reason) = match judge(&en, p) {
            Some(j) => j,
            None if unread => (Level::Atencao, UNREAD.to_string()),
            None => (Level::Neutro, String::new()),
        };
        mods.push(WaystoneMod { text: line.to_string(), en, level, reason });
    }
    // Two-line mods ("Players are Marked for Death for 10 seconds" / "after killing a Rare..."):
    // the second line has no rule of its own; fold it into the first.
    let mut folded: Vec<WaystoneMod> = Vec::new();
    for m in mods {
        let continuation = m.level == Level::Neutro && m.text.chars().next().is_some_and(|c| c.is_lowercase());
        match folded.last_mut() {
            Some(prev) if continuation => {
                prev.text = format!("{} {}", prev.text, m.text);
                prev.en = format!("{} {}", prev.en, m.en);
            }
            _ => folded.push(m),
        }
    }
    let mut mods = folded;
    mods.sort_by_key(|m| m.level); // stable: keeps the waystone's order within a level

    let worst = mods.iter().map(|m| m.level).min().unwrap_or(Level::Neutro);
    let count = |l: Level| mods.iter().filter(|m| m.level == l).count();
    // A magic or rare waystone that is not identified hides its mods: nothing to judge yet, and
    // "no mods, a normal waystone" would be wrong.
    let hidden = unidentified && !matches!(rarity.as_str(), "normal" | "");
    let (verdict, title, detail) = match worst {
        _ if hidden => (
            "cuidado",
            "Identifique antes de rodar".to_string(),
            "os mods desta waystone estão escondidos; identifique e copie de novo".to_string(),
        ),
        Level::Grave => (
            "nao",
            "Não rode com esta build".to_string(),
            plural(count(Level::Grave), "mod que a build não aguenta", "mods que a build não aguenta"),
        ),
        Level::Perigo => (
            "cuidado",
            "Rode com cuidado".to_string(),
            plural(count(Level::Perigo), "mod perigoso para a build", "mods perigosos para a build"),
        ),
        _ => (
            "ok",
            "Pode rodar".to_string(),
            if count(Level::Atencao) > 0 {
                plural(count(Level::Atencao), "ponto de atenção", "pontos de atenção")
            } else {
                "nada perigoso para a build".to_string()
            },
        ),
    };
    let name = name_lines.iter().skip_while(|l| l.contains(':')).cloned().collect::<Vec<_>>().join(", ");
    let mut check = WaystoneCheck {
        name: if name.is_empty() { "Waystone".into() } else { name },
        tier,
        item_level,
        corrupted,
        unidentified: hidden,
        properties,
        mods,
        verdict: verdict.into(),
        verdict_title: title,
        verdict_detail: if p.is_none() { format!("{detail} (sem build importada: avaliação geral)") } else { detail },
        build: p.map(|p| p.label()),
        build_id: p.map(|p| p.fingerprint()),
        avoid_search: None,
        avoid_left_out: Vec::new(),
    };
    no_green_light_on_unread(&mut check);
    check
}

const UNREAD: &str = "o app não reconheceu este mod: leia antes de rodar";

/// With mods the app could not read, "Pode rodar" would be a guess.
fn no_green_light_on_unread(c: &mut WaystoneCheck) {
    let n = c.mods.iter().filter(|m| m.reason == UNREAD).count();
    if n > 0 && c.verdict == "ok" {
        c.verdict = "cuidado".into();
        c.verdict_title = "Confira os mods antes de rodar".into();
        c.verdict_detail = plural(n, "mod que o app não reconheceu", "mods que o app não reconheceu");
    }
}

/// A waystone copied in another language while the trade's stat list is out of reach: none of
/// its mods could be read, so none can count as harmless.
pub fn mark_all_unread(c: &mut WaystoneCheck) {
    for m in c.mods.iter_mut().filter(|m| m.level == Level::Neutro) {
        m.level = Level::Atencao;
        m.reason = UNREAD.to_string();
    }
    no_green_light_on_unread(c);
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// English templates of every mod the rules mark grave or dangerous for this build, from the
/// trade site's stat list (so the list follows the current league's mods).
pub fn dangerous_templates<'a>(english_templates: impl Iterator<Item = &'a str>, p: Option<&BuildProfile>) -> Vec<String> {
    english_templates
        .filter(|t| {
            let l = t.to_lowercase();
            // Waystone mods talk about the area, its monsters or the players in it.
            // Minion lines are player gear, except the map's "Players and their Minions deal no
            // damage..." (dropping every minion line left that grave mod out of the search).
            (l.contains("monster") || l.contains("players") || l.contains("area has") || l.contains("cursed with"))
                && (!l.contains("minion") || l.starts_with("players"))
        })
        .filter(|t| matches!(judge(&t.replace('#', "20"), p), Some((Level::Grave | Level::Perigo, _))))
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ranger;

    const WAYSTONE: &str = "Item Class: Waystones
Rarity: Rare
Grim Haven
Waystone (Tier 15)
--------
Waystone Tier: 15
Revives Available: 0
Monster Pack Size: +25%
Magic Monsters: +40%
Item Rarity: +52%
Waystone Drop Chance: +120%
--------
Item Level: 79
--------
Monsters deal 24% of Damage as Extra Cold
Players are Cursed with Elemental Weakness
Players have 60% less Recovery Rate of Life and Energy Shield
Monsters have 300% increased Critical Hit Chance
+40% Monster Elemental Resistances
Players are Marked for Death for 10 seconds
after killing a Rare or Unique monster
25% increased Rarity of Items found in this Area
Monsters have 40% chance to Poison on Hit
--------
Corrupted";

    fn level(c: &WaystoneCheck, start: &str) -> Level {
        c.mods.iter().find(|m| m.en.starts_with(start)).unwrap_or_else(|| panic!("{start} not in {:?}", c.mods)).level
    }

    #[test]
    fn detects_waystones() {
        assert!(is_waystone(WAYSTONE));
        assert!(!is_waystone(include_str!("../../../fixtures/items/boots-plain.txt")));
    }

    #[test]
    fn marks_mods_for_the_example_build() {
        let p = ranger();
        let c = check(WAYSTONE, None, Some(&p));
        assert_eq!(c.name, "Grim Haven, Waystone (Tier 15)");
        assert_eq!(c.tier, Some(15));
        assert_eq!(c.item_level, Some(79));
        assert!(c.corrupted);
        assert_eq!(c.properties.len(), 6, "{:?}", c.properties);
        // Cold resistance 65% under the cap: extra cold damage is dangerous.
        assert_eq!(level(&c, "Monsters deal 24% of Damage as Extra Cold"), Level::Perigo);
        // No resistance above the cap: Elemental Weakness bites.
        assert_eq!(level(&c, "Players are Cursed with Elemental Weakness"), Level::Perigo);
        assert_eq!(level(&c, "Players have 60% less Recovery"), Level::Perigo);
        // Lightning Arrow deals elemental damage.
        assert_eq!(level(&c, "+40% Monster Elemental Resistances"), Level::Atencao);
        assert_eq!(level(&c, "Monsters have 300%"), Level::Leve);
        assert_eq!(level(&c, "25% increased Rarity"), Level::Bom);
        // The second line of Marked for Death joins the first.
        let marked = c.mods.iter().find(|m| m.en.starts_with("Players are Marked")).unwrap();
        assert!(marked.text.ends_with("after killing a Rare or Unique monster"));
        assert_eq!(c.mods.len(), 8);
        assert_eq!(c.verdict, "cuidado");
        assert_eq!(c.verdict_detail, "3 mods perigosos para a build");
        // Worst first.
        assert_eq!(c.mods[0].level, Level::Perigo);
        assert_eq!(c.mods.last().unwrap().level, Level::Bom);
        if let Ok(dir) = std::env::var("UO_DUMP") {
            std::fs::write(format!("{dir}/waystone.json"), serde_json::to_string(&c).unwrap()).unwrap();
        }
    }

    #[test]
    fn an_unidentified_waystone_is_not_called_safe() {
        let rare = "Item Class: Waystones\nRarity: Rare\nWaystone (Tier 15)\n--------\nWaystone Tier: 15\n--------\nItem Level: 79\n--------\nUnidentified";
        let c = check(rare, None, Some(&ranger()));
        assert!(c.unidentified);
        assert!(c.mods.is_empty());
        assert_ne!(c.verdict, "ok");
        assert_eq!(c.verdict_title, "Identifique antes de rodar");
        // A normal waystone has no hidden mods: nothing to identify.
        let normal = "Item Class: Waystones\nRarity: Normal\nWaystone (Tier 15)\n--------\nWaystone Tier: 15\n--------\nItem Level: 79";
        let c = check(normal, None, Some(&ranger()));
        assert!(!c.unidentified);
        assert_eq!(c.verdict, "ok");
        // Portuguese client.
        let pt = "Classe do Item: Pedras-Guia\nRaridade: Mágico\nPedra-Guia (Grau 15)\n--------\nItem Level: 79\n--------\nNão Identificado";
        assert!(check(pt, None, None).unidentified);
    }

    #[test]
    fn a_cannot_regenerate_map_is_grave_only_for_builds_that_regenerate() {
        let mut p = ranger();
        p.stats.insert("Life".into(), 1000.0);
        p.stats.insert("EnergyShield".into(), 0.0);
        p.stats.insert("LifeRegenRecovery".into(), 0.0);
        p.stats.insert("LifeLeechGainRate".into(), 100.0);
        let line = "Players cannot Regenerate Life, Mana or Energy Shield";
        assert_eq!(judge(line, Some(&p)).unwrap().0, Level::Perigo);
        p.stats.insert("LifeRegenRecovery".into(), 50.0);
        assert_eq!(judge(line, Some(&p)).unwrap().0, Level::Grave);
    }

    #[test]
    fn judges_by_what_the_build_relies_on() {
        let mut p = ranger();
        // Capped resistances with room to spare: the same mods are mild.
        for e in ["Fire", "Cold", "Lightning"] {
            p.stats.insert(format!("Missing{e}Resist"), 0.0);
            p.stats.insert(format!("{e}ResistOverCap"), 40.0);
        }
        assert_eq!(judge("Monsters deal 24% of Damage as Extra Cold", Some(&p)).unwrap().0, Level::Leve);
        assert_eq!(judge("Players are Cursed with Elemental Weakness", Some(&p)).unwrap().0, Level::Leve);
        // A crit build hates crit damage reduction; this one doesn't care.
        assert_eq!(judge("Monsters take 40% reduced Extra Damage from Critical Hits", Some(&p)).unwrap().0, Level::Leve);
        p.stats.insert("CritChance".into(), 55.0);
        assert_eq!(judge("Monsters take 40% reduced Extra Damage from Critical Hits", Some(&p)).unwrap().0, Level::Perigo);
        // Energy shield builds can't live with less recovery.
        p.stats.insert("EnergyShield".into(), 3000.0);
        assert_eq!(judge("Players have 60% less Recovery Rate of Life and Energy Shield", Some(&p)).unwrap().0, Level::Grave);
        assert_eq!(judge("Players and their Minions deal no damage for 3 out of every 10 seconds", Some(&p)).unwrap().0, Level::Grave);
        // Unknown mods are left unmarked.
        assert!(judge("Area is inhabited by ghosts", Some(&p)).is_none());
    }

    #[test]
    fn a_lower_resistance_cap_hurts_capped_builds() {
        let mut p = ranger();
        let line = "Players have -10% to all maximum Resistances";
        // Every resistance capped (resistance above the cap does not help: it is capped again).
        for e in ["Fire", "Cold", "Lightning"] {
            p.stats.insert(format!("Missing{e}Resist"), 0.0);
            p.stats.insert(format!("{e}ResistOverCap"), 30.0);
        }
        assert_eq!(judge(line, Some(&p)).unwrap().0, Level::Perigo);
        // Every resistance already 25 below the cap: a 10 point lower cap changes nothing.
        for e in ["Fire", "Cold", "Lightning"] {
            p.stats.insert(format!("Missing{e}Resist"), 25.0);
            p.stats.insert(format!("{e}ResistOverCap"), 0.0);
        }
        assert_eq!(judge(line, Some(&p)).unwrap().0, Level::Leve);
        // Caos no teto: o mod também derruba a resistência a caos.
        p.stats.insert("MissingChaosResist".into(), 0.0);
        p.stats.insert("ChaosResistOverCap".into(), 5.0);
        assert_eq!(judge(line, Some(&p)).unwrap().0, Level::Perigo);
    }

    #[test]
    fn no_leech_maps_in_the_games_words() {
        let mut p = ranger();
        p.stats.insert("LifeLeechRate".into(), 120.0);
        assert_eq!(judge("Monsters cannot be Leeched from", Some(&p)).unwrap().0, Level::Grave);
        // Mana paid by leech alone.
        p.stats.insert("LifeLeechRate".into(), 0.0);
        p.stats.insert("ManaLeechRate".into(), 30.0);
        p.stats.insert("ManaPerSecondCost".into(), 25.0);
        p.stats.insert("ManaRegenRecovery".into(), 10.0);
        assert_eq!(judge("Monsters cannot be Leeched from", Some(&p)).unwrap().0, Level::Grave);
        // Mana ganho por acerto (30/s) + regeneração (10/s) cobrem o custo de 25/s: não é grave.
        p.stats.insert("ManaOnHitRate".into(), 30.0);
        assert_eq!(judge("Monsters cannot be Leeched from", Some(&p)).unwrap().0, Level::Atencao);
        p.stats.insert("ManaOnHitRate".into(), 0.0);
        // Mana "on hit" is not leech: the mod does not touch it.
        p.stats.insert("ManaLeechRate".into(), 0.0);
        p.stats.insert("ManaLeechGainRate".into(), 30.0);
        assert_eq!(judge("Monsters cannot be Leeched from", Some(&p)).unwrap().0, Level::Leve);
        // Energy shield leech counts too.
        p.stats.insert("EnergyShieldLeechRate".into(), 40.0);
        assert_eq!(judge("Monsters cannot be Leeched from", Some(&p)).unwrap().0, Level::Grave);
    }

    #[test]
    fn mods_the_app_cannot_read_take_the_green_light_away() {
        use crate::i18n::Translator;
        use serde_json::json;
        let en = json!({ "result": [{ "id": "explicit", "entries": [
            { "id": "explicit.r", "text": "#% increased Rarity of Items found in this Area" },
        ]}]});
        let pt = json!({ "result": [{ "id": "explicit", "entries": [
            { "id": "explicit.r", "text": "#% de aumento de Raridade de Itens encontrados nesta Área" },
        ]}]});
        let t = Translator::from_trade(&pt, &en, &json!({ "result": [] }), &json!({ "result": [] }));
        let ws = "Classe do Item: Pedras-Guia\nRaridade: Raro\nAbismo Sombrio\nPedra-Guia (Grau 15)\n--------\nGrau da Pedra-Guia: 15\n--------\nItem Level: 79\n--------\n25% de aumento de Raridade de Itens encontrados nesta Área\nUm mod novo que a lista do trade ainda não tem\n--------\nPode ser usado em um Dispositivo de Mapas, permitindo entrar em um Mapa. Pedras-Guia só podem ser usadas uma vez.";
        // Uma waystone segura em PT-BR, só com o rodapé de uso, continua com sinal verde.
        let safe = "Classe do Item: Pedras-Guia\nRaridade: Raro\nAbismo Sombrio\nPedra-Guia (Grau 15)\n--------\nGrau da Pedra-Guia: 15\n--------\nItem Level: 79\n--------\n25% de aumento de Raridade de Itens encontrados nesta Área\n--------\nPode ser usado em um Dispositivo de Mapas, permitindo entrar em um Mapa. Pedras-Guia só podem ser usadas uma vez.";
        let c = check(safe, Some(&t), Some(&ranger()));
        assert_eq!(c.verdict, "ok", "{c:?}");
        let c = check(ws, Some(&t), Some(&ranger()));
        assert_eq!(c.verdict, "cuidado", "{c:?}");
        assert_eq!(c.verdict_detail, "1 mod que o app não reconheceu");
        // No stat list at all: nothing read, nothing safe.
        let mut c = check(ws, None, Some(&ranger()));
        mark_all_unread(&mut c);
        assert_eq!(c.verdict, "cuidado");
    }

    #[test]
    fn the_no_damage_map_mod_is_in_the_avoid_search() {
        let t = ["Players and their Minions deal no damage for # out of every 10 seconds", "Minions have #% increased Life"];
        let bad = dangerous_templates(t.into_iter(), Some(&ranger()));
        assert_eq!(bad, vec!["Players and their Minions deal no damage for # out of every 10 seconds".to_string()]);
    }

    #[test]
    fn without_a_build_marks_are_generic() {
        let c = check(WAYSTONE, None, None);
        assert!(c.build.is_none());
        assert!(c.verdict_detail.contains("sem build"));
        assert_eq!(level(&c, "Monsters deal 24% of Damage as Extra Cold"), Level::Atencao);
    }

    #[test]
    fn picks_dangerous_templates_from_the_stat_list() {
        let p = ranger();
        let list = [
            "Monsters deal #% of Damage as Extra Cold",
            "Monsters deal #% of Damage as Extra Fire",
            "#% increased Rarity of Items found in this Area",
            "Players have #% less Recovery Rate of Life and Energy Shield",
            "+# to maximum Life",
            "Minions deal #% increased Damage",
        ];
        let d = dangerous_templates(list.into_iter(), Some(&p));
        assert_eq!(d, vec![list[0], list[1], list[3]]);
    }
}
