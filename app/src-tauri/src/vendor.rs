//! Search text for the game's search box (vendors, stash, map device).
//!
//! The box takes a small regular expression and matches it against the item text in the
//! client's language. We pick, for each stat the build wants, the shortest piece of its text
//! that no unrelated stat contains, and join the pieces with `|`. The texts come from the trade
//! site's stat list in the player's language (`i18n::Translator`), so the search follows the
//! current league's mods and works in the Portuguese client too.

use crate::i18n::Translator;
use crate::profile::{BuildProfile, ELEMENTS};
use serde::Serialize;

/// Characters the game's search box allows in total. The box grew from 50 to 250 characters;
/// quotes and separators count.
pub const MAX_LEN: usize = 250;

/// Lines every item shows (properties and requirements), so a piece must not match them either.
const NOISE: &[&str] = &[
    "item level", "requires", "requirements", "quality", "energy shield:", "armour:", "evasion rating:", "physical damage:",
    "elemental damage:", "critical hit chance:", "attacks per second:", "reload time:", "spirit:", "sockets", "corrupted",
    "nível do item", "requer", "requisitos", "qualidade", "escudo de energia:", "armadura:", "evasão:", "dano físico:",
    "dano elemental:", "chance de acerto crítico:", "ataques por segundo:", "encaixes", "corrompido",
];

/// Pieces we keep out of a search: regex syntax and the number placeholder.
fn usable(c: char) -> bool {
    c.is_alphabetic() || c == ' ' || c == '\''
}

/// Shortest piece of `target` (a template in the player's language, lower case) that matches
/// no template in `others`. Plain ASCII pieces first: accents are harder to type and to trust.
pub fn fragment(target: &str, others: &[&str]) -> Option<String> {
    let t: Vec<char> = target.to_lowercase().chars().collect();
    let mut cands: Vec<String> = Vec::new();
    for i in 0..t.len() {
        if !usable(t[i]) || t[i] == ' ' {
            continue;
        }
        let mut s = String::new();
        for &c in t.iter().skip(i).take(24) {
            if !usable(c) {
                break;
            }
            s.push(c);
            // At least one run of 3 letters: "g d" or "e r" would light up item names too.
            let word_run = s.split(' ').any(|w| w.chars().count() >= 3);
            if s.chars().count() >= 3 && !s.ends_with(' ') && word_run {
                cands.push(s.clone());
            }
        }
    }
    cands.sort_by_key(|c| (c.chars().count(), !c.is_ascii(), c.clone()));
    cands.dedup();
    let clean = |c: &str| !others.iter().any(|o| matches(o, c)) && !NOISE.iter().any(|n| matches(n, c));
    if let Some(c) = cands.iter().find(|c| clean(c)) {
        return Some(c.clone());
    }
    // No single piece is unique ("Monsters deal #% of Damage as Extra Cold" next to "Monsters
    // deal ... Extra Fire" and "Gain ... Extra Cold Damage"): two pieces in order, "a.+b".
    let short: Vec<&String> = cands.iter().filter(|c| c.chars().count() <= 8).take(60).collect();
    let mut best: Option<String> = None;
    for a in &short {
        let Some(pos) = target.to_lowercase().find(a.as_str()) else { continue };
        let rest = &target.to_lowercase()[pos + a.len()..];
        for b in &short {
            if !rest.contains(b.as_str()) {
                continue;
            }
            let pair = format!("{a}.+{b}");
            if best.as_ref().is_some_and(|x| x.len() <= pair.len()) {
                continue;
            }
            if clean(&pair) {
                best = Some(pair);
            }
        }
    }
    best
}

/// Does the search piece (plain text, or "a.+b") match this text?
fn matches(text: &str, piece: &str) -> bool {
    let mut rest = text;
    for part in piece.split(".+") {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    true
}

/// One thing the build wants from a vendor.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Want {
    /// "Movimento", "Resistência a frio"...
    pub label: String,
    /// The piece of text that goes in the search.
    pub piece: String,
    /// The full stat it stands for, in the player's language.
    pub stat: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VendorSearch {
    /// Ready to paste: `"a|b|c"`.
    pub text: String,
    pub wants: Vec<Want>,
    /// Wanted, but left out to stay within the box's limit.
    pub left_out: Vec<String>,
    pub lang: String,
    pub build: String,
}

/// A family of stats: `target` is the English template the piece is taken from; `accept` says
/// which other English templates may share the piece (same idea, so a match is still welcome).
struct Family {
    label: String,
    target: String,
    accept: Box<dyn Fn(&str) -> bool>,
}

fn fam(label: impl Into<String>, target: &str, accept: impl Fn(&str) -> bool + 'static) -> Family {
    Family { label: label.into(), target: target.to_lowercase(), accept: Box::new(accept) }
}

/// What the build wants, most valuable first.
fn wanted(p: &BuildProfile) -> Vec<Family> {
    let mut out = Vec::new();
    // Skill levels for the main skill.
    let mut kinds: Vec<&str> = Vec::new();
    if p.is_minion() {
        kinds.push("minion");
    } else if p.is_spell() {
        kinds.push("spell");
    } else if p.is_melee() {
        kinds.push("melee");
    } else if p.is_projectile() {
        kinds.push("projectile");
    }
    for k in kinds {
        let label = match k {
            "minion" => "Nível de lacaios",
            "spell" => "Nível de feitiços",
            "melee" => "Nível corpo a corpo",
            _ => "Nível de projéteis",
        };
        let kk = k.to_string();
        out.push(fam(label, &format!("# to level of all {k} skills"), move |t| t.contains("to level of all") && t.contains(&kk)));
    }
    // Damage of the main type.
    if let Some((kind, share)) = p.main_damage() {
        if share >= 0.4 && !p.is_minion() {
            let lk = kind.to_lowercase();
            let pt = match kind {
                "Physical" => "físico",
                "Fire" => "fogo",
                "Cold" => "frio",
                "Lightning" => "raio",
                _ => "caos",
            };
            if p.is_attack() {
                if kind == "Physical" {
                    out.push(fam("Dano físico na arma", "#% increased physical damage", |t| t.contains("physical damage") && t.contains("increased")));
                } else {
                    // Flat damage on the weapon is the target; "increased lightning damage" on
                    // rings and amulets is just as welcome.
                    let k2 = format!("{lk} damage");
                    out.push(fam(format!("Dano de {pt}"), &format!("adds # to # {lk} damage"), move |t| {
                        t.contains(&k2) && !t.contains("monster") && !t.contains("minion") && !t.contains("taken")
                    }));
                }
            } else if p.is_spell() {
                out.push(fam("Dano de feitiço", "#% increased spell damage", |t| t.contains("spell damage")));
            }
        }
    }
    out.push(fam("Velocidade de movimento", "#% increased movement speed", |t| t.contains("movement speed") && !t.contains("monster")));
    // Resistances still under the cap, biggest gap first.
    let mut gaps: Vec<(&str, &str, f64)> = ELEMENTS.iter().map(|(e, pt)| (*e, *pt, p.missing_res(e))).filter(|g| g.2 > 0.0).collect();
    gaps.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (e, pt, _) in gaps {
        let le = e.to_lowercase();
        out.push(fam(format!("Resistência a {pt}"), &format!("#% to {le} resistance"), move |t| {
            t.contains("resistance") && (t.contains(&le) || t.contains("all elemental")) && !t.contains("monster") && !t.contains("maximum")
        }));
    }
    if p.es_based() {
        out.push(fam("Escudo de energia", "# to maximum energy shield", |t| t.contains("energy shield") && !t.contains("monster")));
    } else {
        out.push(fam("Vida", "# to maximum life", |t| t.contains("maximum life") && !t.contains("monster")));
    }
    for (attr, pt, have, req) in [("strength", "Força", "Str", "ReqStr"), ("dexterity", "Destreza", "Dex", "ReqDex"), ("intelligence", "Inteligência", "Int", "ReqInt")] {
        if p.stat(req) > p.stat(have) {
            out.push(fam(pt, &format!("# to {attr}"), move |t| t.contains(attr) || t.contains("all attributes")));
        }
    }
    if p.crit_based() {
        out.push(fam("Chance de crítico", "#% increased critical hit chance", |t| t.contains("critical hit chance")));
    }
    if p.is_attack() {
        out.push(fam("Velocidade de ataque", "#% increased attack speed", |t| t.contains("attack speed")));
    } else if p.is_spell() {
        out.push(fam("Velocidade de conjuração", "#% increased cast speed", |t| t.contains("cast speed")));
    }
    out
}

/// Pieces for a list of (label, English template, accept) families, kept within `max_len`
/// once quoted and joined.
fn build_search(families: Vec<Family>, t: &Translator, max_len: usize, negate: bool) -> (String, Vec<Want>, Vec<String>) {
    let all: Vec<(&str, &str)> = t.templates().collect();
    let mut wants: Vec<Want> = Vec::new();
    let mut left_out = Vec::new();
    for f in families {
        // The stat in the player's language; a family missing from this league is skipped.
        let Some((_, local)) = all.iter().find(|(en, _)| *en == f.target.replace("+#", "#")) else {
            left_out.push(f.label);
            continue;
        };
        let local = local.to_lowercase();
        let others: Vec<&str> = all.iter().filter(|(en, _)| !(f.accept)(en)).map(|(_, l)| *l).collect();
        let others_lower: Vec<String> = others.iter().map(|o| o.to_lowercase()).collect();
        let refs: Vec<&str> = others_lower.iter().map(String::as_str).collect();
        let Some(piece) = fragment(&local, &refs) else {
            left_out.push(f.label);
            continue;
        };
        if wants.iter().any(|w| w.piece == piece) {
            continue;
        }
        let next_len = quoted(wants.iter().map(|w| w.piece.as_str()).chain([piece.as_str()]), negate).chars().count();
        if next_len > max_len {
            left_out.push(f.label);
            continue;
        }
        wants.push(Want { label: f.label, piece, stat: local });
    }
    let text = quoted(wants.iter().map(|w| w.piece.as_str()), negate);
    (text, wants, left_out)
}

fn quoted<'a>(pieces: impl Iterator<Item = &'a str>, negate: bool) -> String {
    let body = pieces.collect::<Vec<_>>().join("|");
    if body.is_empty() {
        return String::new();
    }
    if negate { format!("\"!{body}\"") } else { format!("\"{body}\"") }
}

/// The vendor search for the build (Alt+R).
pub fn for_build(p: &BuildProfile, t: &Translator, lang: &str) -> VendorSearch {
    let (text, wants, left_out) = build_search(wanted(p), t, MAX_LEN, false);
    VendorSearch { text, wants, left_out, lang: lang.into(), build: p.label() }
}

/// Search that highlights waystones with none of the given English templates (the mods the
/// waystone check marks grave or dangerous for the build).
#[cfg(test)]
pub fn avoid(templates: &[String], t: &Translator) -> String {
    avoid_with_left_out(templates, t).0
}

/// Like `avoid`, plus the dangerous mods (in the player's language) that did not fit in the
/// search: a waystone with one of them still lights up as safe, so the player must check those
/// by hand. Mods the league's stat list doesn't have can't roll and are not listed.
pub fn avoid_with_left_out(templates: &[String], t: &Translator) -> (String, Vec<String>) {
    avoid_within(templates, t, MAX_LEN)
}

fn avoid_within(templates: &[String], t: &Translator, max_len: usize) -> (String, Vec<String>) {
    let all: Vec<(&str, &str)> = t.templates().collect();
    let fams = templates
        .iter()
        .map(|en| {
            let e = en.to_lowercase();
            let same = e.clone();
            let label = all.iter().find(|(x, _)| *x == e.replace("+#", "#")).map(|(_, l)| l.to_string()).unwrap_or_default();
            fam(label, &e, move |x| x == same)
        })
        .collect();
    let (text, _, left_out) = build_search(fams, t, max_len, true);
    (text, left_out.into_iter().filter(|l| !l.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ranger;
    use crate::waystone;
    use serde_json::json;

    /// A small stat list in English and Portuguese, shaped like the trade site's.
    fn translator() -> (Translator, Translator) {
        let rows = [
            ("a", "+# to maximum Life", "+# de Vida máxima"),
            ("b", "#% increased maximum Life", "#% de aumento de Vida máxima"),
            ("c", "#% increased Movement Speed", "#% de aumento de Velocidade de Movimento"),
            ("d", "+#% to Cold Resistance", "+#% de Resistência a Frio"),
            ("e", "+#% to Fire Resistance", "+#% de Resistência a Fogo"),
            ("f", "+#% to Lightning Resistance", "+#% de Resistência a Raio"),
            ("g", "+# to Level of all Projectile Skills", "+# ao Nível de todas as Habilidades de Projétil"),
            ("h", "+# to Level of all Melee Skills", "+# ao Nível de todas as Habilidades Corpo a Corpo"),
            ("i", "Adds # to # Lightning Damage", "Adiciona # a # de Dano de Raio"),
            ("j", "Adds # to # Fire Damage", "Adiciona # a # de Dano de Fogo"),
            ("k", "#% increased Attack Speed", "#% de aumento de Velocidade de Ataque"),
            ("l", "+# to Dexterity", "+# de Destreza"),
            ("m", "#% increased Lightning Damage", "#% de aumento de Dano de Raio"),
            ("n", "+#% to Chaos Resistance", "+#% de Resistência a Caos"),
            ("o", "#% increased Cast Speed", "#% de aumento de Velocidade de Conjuração"),
            ("p", "Monsters deal #% of Damage as Extra Cold", "Monstros causam #% do Dano como Frio Adicional"),
            ("q", "Players have #% less Recovery Rate of Life and Energy Shield", "Jogadores têm #% a menos de Taxa de Recuperação de Vida e Escudo de Energia"),
            ("r", "#% increased Rarity of Items found in this Area", "#% de aumento de Raridade de Itens encontrados nesta Área"),
            // Decoys, so the pieces look like the ones the real list gives.
            ("s1", "#% increased Projectile Speed", "#% de aumento de Velocidade de Projéteis"),
            ("s2", "#% increased Damage with Bows", "#% de aumento de Dano com Arcos"),
            ("s3", "#% increased Energy Shield", "#% de aumento de Escudo de Energia"),
            ("s4", "#% increased Elemental Damage", "#% de aumento de Dano Elemental"),
            ("s5", "+#% to all Elemental Resistances", "+#% de todas as Resistências Elementais"),
            ("s6", "#% increased Cold Damage", "#% de aumento de Dano de Frio"),
            ("s7", "+# to Strength", "+# de Força"),
            ("s8", "+# to Intelligence", "+# de Inteligência"),
            ("s9", "#% increased Critical Hit Chance", "#% de aumento de Chance de Acerto Crítico"),
            ("s10", "#% increased Armour", "#% de aumento de Armadura"),
            ("s11", "#% reduced Damage taken from Projectiles", "#% de redução de Dano recebido de Projéteis"),
            ("s12", "#% increased Mana Regeneration Rate", "#% de aumento de Taxa de Regeneração de Mana"),
            ("s13", "# Life Regeneration per second", "# de Regeneração de Vida por segundo"),
            ("s14", "#% increased Skill Speed", "#% de aumento de Velocidade de Habilidade"),
            ("s15", "Leeches #% of Physical Damage as Life", "Rouba #% do Dano Físico como Vida"),
            ("s16", "#% increased Stun Threshold", "#% de aumento de Limiar de Atordoamento"),
            ("s17", "Adds # to # Physical Damage", "Adiciona # a # de Dano Físico"),
            ("s18", "+# to Accuracy Rating", "+# de Precisão"),
            ("s19", "#% increased Attack Damage", "#% de aumento de Dano de Ataque"),
            ("s20", "Players are Cursed with Elemental Weakness", "Jogadores são Amaldiçoados com Fraqueza Elemental"),
            ("s21", "Monsters have #% increased Area of Effect", "Monstros têm #% de aumento de Área de Efeito"),
            ("s22", "#% increased Movement Speed while Sprinting", "#% de aumento de Velocidade de Movimento durante Corrida"),
            ("s23", "Monsters deal #% of Damage as Extra Fire", "Monstros causam #% do Dano como Fogo Adicional"),
            ("s24", "+# to maximum Mana", "+# de Mana máxima"),
            ("s25", "Gain #% of Damage as Extra Cold Damage", "Recebe #% do Dano como Dano de Frio Adicional"),
        ];
        let list = |pt: bool| {
            json!({ "result": [{ "entries": rows.iter().map(|r| json!({ "id": r.0, "text": if pt { r.2 } else { r.1 } })).collect::<Vec<_>>() }] })
        };
        let en = list(false);
        let pt = list(true);
        let items = json!({ "result": [] });
        (Translator::from_trade(&en, &en, &items, &items), Translator::from_trade(&pt, &en, &items, &items))
    }

    #[test]
    fn shortest_unique_piece() {
        let others = ["#% increased maximum life", "#% increased attack speed"];
        assert_eq!(fragment("#% increased movement speed", &others).as_deref(), Some("mov"));
        // "life" is in an unrelated stat, so the piece must be longer.
        let p = fragment("# to maximum life", &others).unwrap();
        assert!("# to maximum life".contains(&p) && !others.iter().any(|o| o.contains(&p)), "{p}");
    }

    #[test]
    fn vendor_search_for_the_example_build() {
        let (en, pt) = translator();
        let p = ranger();
        let s = for_build(&p, &en, "en");
        let labels: Vec<&str> = s.wants.iter().map(|w| w.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Nível de projéteis", "Dano de raio", "Velocidade de movimento", "Resistência a frio", "Resistência a raio", "Resistência a fogo", "Vida", "Velocidade de ataque"]
        );
        assert!(s.text.starts_with('"') && s.text.ends_with('"') && s.text.chars().count() <= MAX_LEN, "{}", s.text);
        // Every piece matches its own stat and nothing outside its family.
        for w in &s.wants {
            assert!(matches(&w.stat, &w.piece), "{w:?}");
        }
        assert!(!s.text.contains("melee") && !s.text.contains("fire damage"));

        if let Ok(dir) = std::env::var("UO_DUMP") {
            std::fs::write(format!("{dir}/vendor.json"), serde_json::to_string(&s).unwrap()).unwrap();
            let bad = waystone::dangerous_templates(en.templates().map(|(k, _)| k), Some(&p));
            std::fs::write(format!("{dir}/avoid.txt"), avoid(&bad, &en)).unwrap();
        }
        let s = for_build(&p, &pt, "pt-BR");
        assert_eq!(s.wants.len(), 8, "{:?}", s.wants);
        assert!(s.wants.iter().any(|w| w.stat.contains("velocidade de movimento")));
        assert!(!s.text.contains('#'));
    }

    #[test]
    fn stays_within_the_limit() {
        let (en, _) = translator();
        let (text, wants, left) = build_search(wanted(&ranger()), &en, 20, false);
        assert!(text.chars().count() <= 20, "{text}");
        assert!(!wants.is_empty() && !left.is_empty());
    }

    #[test]
    fn waystone_avoid_search() {
        let (en, pt) = translator();
        let bad = vec![
            "Monsters deal #% of Damage as Extra Cold".to_string(),
            "Players have #% less Recovery Rate of Life and Energy Shield".to_string(),
        ];
        let s = avoid(&bad, &en);
        assert!(s.starts_with("\"!") && s.contains('|'), "{s}");
        let s = avoid(&bad, &pt);
        assert!(s.starts_with("\"!"), "{s}");
    }

    #[test]
    fn waystone_mods_that_do_not_fit_are_named() {
        let (_, pt) = translator();
        let bad = vec![
            "Monsters deal #% of Damage as Extra Cold".to_string(),
            "Players have #% less Recovery Rate of Life and Energy Shield".to_string(),
            "A mod this league does not have".to_string(),
        ];
        // Room for one piece only: the other dangerous mod is named, in the player's language;
        // the one the league can't roll is not.
        let (text, left) = avoid_within(&bad, &pt, 9);
        assert!(!text.is_empty() && text.chars().count() <= 9, "{text}");
        assert_eq!(left.len(), 1, "{left:?} {text}");
        let l = left[0].to_lowercase();
        assert!(l.starts_with("monstros") || l.starts_with("jogadores"), "{left:?}");
        // Everything fits: nothing to check by hand.
        assert!(avoid_within(&bad, &pt, MAX_LEN).1.is_empty());
    }
}
