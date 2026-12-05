//! Translates an item copied from a non-English game client into the English text that
//! Path of Building reads.
//!
//! Mod lines are matched against the trade site's own stat list, which GGG publishes in every
//! language with the same ids (`/api/trade2/data/stats` on www and on the localised host,
//! e.g. br.pathofexile.com). Base types come from `/api/trade2/data/items` the same way. Fixed
//! labels ("Raridade", "Nível do Item"...) are listed here, from real copies of the game.

use serde_json::Value;
use std::collections::HashMap;

/// A game language we can read. English needs no translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    PtBr,
}

impl Lang {
    /// Trade-site host that serves this language's data.
    pub fn host(self) -> &'static str {
        match self {
            Lang::En => "https://www.pathofexile.com",
            Lang::PtBr => "https://br.pathofexile.com",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::PtBr => "pt-BR",
        }
    }
}

/// Guesses the client language from the first lines of a copied item.
pub fn detect(text: &str) -> Option<Lang> {
    let head: String = text.lines().take(3).collect::<Vec<_>>().join("\n");
    if head.contains("Item Class:") || head.contains("Rarity:") {
        Some(Lang::En)
    } else if head.contains("Classe do Item:") || head.contains("Raridade:") {
        Some(Lang::PtBr)
    } else {
        None
    }
}

/// Fixed labels of the Portuguese client, mapped to English.
const PT_LABELS: &[(&str, &str)] = &[
    ("Classe do Item:", "Item Class:"),
    ("Raridade:", "Rarity:"),
    ("Nível do Item:", "Item Level:"),
    ("Qualidade:", "Quality:"),
    ("Encaixes:", "Sockets:"),
    ("Requer:", "Requires:"),
    ("Requisitos:", "Requirements:"),
];
const PT_RARITY: &[(&str, &str)] = &[("Normal", "Normal"), ("Mágico", "Magic"), ("Raro", "Rare"), ("Único", "Unique")];
const PT_FLAGS: &[(&str, &str)] = &[
    ("Corrompido", "Corrupted"),
    ("Espelhado", "Mirrored"),
    ("Santificado", "Sanctified"),
    ("Não Identificado", "Unidentified"),
    ("Prefixo Profanado", "Desecrated Prefix"),
    ("Sufixo Profanado", "Desecrated Suffix"),
];

/// Splits a line into a template ("+# de vida máxima") and its numbers as written, including
/// the advanced copy's range ("53(40-59)").
pub fn tokenize(line: &str) -> (String, Vec<String>) {
    let b = line.as_bytes();
    let mut tpl = String::new();
    let mut nums = Vec::new();
    let mut i = 0;
    let num_end = |mut j: usize| -> usize {
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
        }
        j
    };
    while i < b.len() {
        // bare range from mod data: "(60-69)"
        if b[i] == b'(' {
            let mut k = i + 1;
            if k < b.len() && b[k] == b'-' {
                k += 1;
            }
            let lo_end = num_end(k);
            if lo_end > k && lo_end < b.len() && b[lo_end] == b'-' {
                let mut h = lo_end + 1;
                if h < b.len() && b[h] == b'-' {
                    h += 1;
                }
                let hi_end = num_end(h);
                if hi_end > h && hi_end < b.len() && b[hi_end] == b')' {
                    nums.push(line[i..=hi_end].to_string());
                    tpl.push('#');
                    i = hi_end + 1;
                    continue;
                }
            }
        }
        if b[i].is_ascii_digit() {
            let mut j = num_end(i);
            // optional "(lo-hi)" right after the number
            if j < b.len() && b[j] == b'(' {
                let mut k = j + 1;
                if k < b.len() && b[k] == b'-' {
                    k += 1;
                }
                let lo_end = num_end(k);
                if lo_end > k && lo_end < b.len() && b[lo_end] == b'-' {
                    let mut h = lo_end + 1;
                    if h < b.len() && b[h] == b'-' {
                        h += 1;
                    }
                    let hi_end = num_end(h);
                    if hi_end > h && hi_end < b.len() && b[hi_end] == b')' {
                        j = hi_end + 1;
                    }
                }
            }
            nums.push(line[i..j].to_string());
            tpl.push('#');
            i = j;
        } else {
            let ch = line[i..].chars().next().unwrap();
            tpl.push(ch);
            i += ch.len_utf8();
        }
    }
    (tpl, nums)
}

/// Key used to look a template up: lower case, no sign before numbers, single spaces.
pub(crate) fn key(tpl: &str) -> String {
    let t = tpl.to_lowercase().replace("+#", "#");
    let t = t.trim().trim_end_matches(" (local)").trim();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Default, Clone)]
pub struct Translator {
    /// localised template key → English template
    stats: HashMap<String, String>,
    /// English template key → localised template (to show mods in the player's language)
    local: HashMap<String, String>,
    /// localised base type → English base type
    bases: Vec<(String, String)>,
    /// localised unique name → English unique name
    uniques: Vec<(String, String)>,
}

/// What came out of a translation.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Translated {
    pub text: String,
    /// Mod lines that could not be translated (left out of the item).
    pub missing: Vec<String>,
    pub base_found: bool,
}

impl Translator {
    /// Builds the tables from the trade site's `stats` and `items` answers in both languages.
    pub fn from_trade(stats_local: &Value, stats_en: &Value, items_local: &Value, items_en: &Value) -> Self {
        let mut en_by_id = HashMap::new();
        for g in stats_en["result"].as_array().into_iter().flatten() {
            for e in g["entries"].as_array().into_iter().flatten() {
                if let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) {
                    en_by_id.insert(id.to_string(), text.to_string());
                }
            }
        }
        let mut stats = HashMap::new();
        let mut local = HashMap::new();
        for g in stats_local["result"].as_array().into_iter().flatten() {
            for e in g["entries"].as_array().into_iter().flatten() {
                let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) else { continue };
                let Some(en) = en_by_id.get(id) else { continue };
                // A stat may have several lines in the trade list ("\n"); keep each pair.
                for (l, e) in text.split('\n').zip(en.split('\n')) {
                    stats.entry(key(l)).or_insert_with(|| e.trim_end_matches(" (Local)").to_string());
                    local.entry(key(e)).or_insert_with(|| l.trim_end_matches(" (Local)").to_string());
                }
            }
        }
        let mut bases = Vec::new();
        let mut uniques = Vec::new();
        let groups_l = items_local["result"].as_array().cloned().unwrap_or_default();
        let groups_e = items_en["result"].as_array().cloned().unwrap_or_default();
        for g in &groups_l {
            let Some(ge) = groups_e.iter().find(|x| x["id"] == g["id"]) else { continue };
            let el = g["entries"].as_array().cloned().unwrap_or_default();
            let ee = ge["entries"].as_array().cloned().unwrap_or_default();
            if el.len() != ee.len() {
                continue;
            }
            for (a, b) in el.iter().zip(ee.iter()) {
                if a.get("name").is_some() || b.get("name").is_some() {
                    if let (Some(l), Some(e)) = (a["name"].as_str(), b["name"].as_str()) {
                        uniques.push((l.to_string(), e.to_string()));
                    }
                    continue;
                }
                if let (Some(l), Some(e)) = (a["type"].as_str(), b["type"].as_str()) {
                    bases.push((l.to_string(), e.to_string()));
                }
            }
        }
        // Longest names first, so "Luvas Barrocas Rúnicas" wins over "Luvas Barrocas".
        bases.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        bases.dedup();
        uniques.sort();
        uniques.dedup();
        Self { stats, local, bases, uniques }
    }

    /// English mod line (from the game copy or PoB's data, ranges allowed) in the player's
    /// language; the English line when there is no match.
    pub fn localize(&self, line: &str) -> String {
        let (tpl, nums) = tokenize(line);
        let Some(loc) = self.local.get(&key(&tpl)) else { return line.to_string() };
        let mut out = String::new();
        let mut it = nums.iter();
        for c in loc.chars() {
            if c == '#' {
                out.push_str(it.next().map(String::as_str).unwrap_or("0"));
            } else {
                out.push(c);
            }
        }
        out
    }

    /// English name of a unique from its name in the player's language.
    pub fn unique_name(&self, local: &str) -> Option<String> {
        let l = local.trim();
        self.uniques.iter().find(|(n, _)| n == l).map(|(_, e)| e.clone())
    }

    /// One localised mod line in English (numbers kept), or None when the stat list lacks it.
    pub fn line_to_en(&self, line: &str) -> Option<String> {
        let (body, marker) = split_marker(line.trim());
        self.stat(body).map(|e| format!("{e}{marker}"))
    }

    /// Every stat as (English template key, template in the player's language).
    pub fn templates(&self) -> impl Iterator<Item = (&str, &str)> {
        self.local.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.stats.is_empty()
    }

    fn stat(&self, line: &str) -> Option<String> {
        let (tpl, nums) = tokenize(line);
        let en = self.stats.get(&key(&tpl))?;
        let mut out = String::new();
        let mut it = nums.iter();
        for c in en.chars() {
            if c == '#' {
                out.push_str(it.next().map(String::as_str).unwrap_or("0"));
            } else {
                out.push(c);
            }
        }
        Some(out)
    }

    fn base(&self, line: &str) -> Option<String> {
        self.bases.iter().find(|(l, _)| line.contains(l.as_str())).map(|(_, e)| e.clone())
    }

    /// Translates a Portuguese copy into English item text.
    pub fn translate(&self, text: &str) -> Translated {
        let mut out = Vec::new();
        let mut missing = Vec::new();
        let mut base_found = false;
        // Lines 0..: class, rarity, then one or two name lines before the first separator.
        let mut section = 0;
        let mut in_block = false;
        let mut name_lines = Vec::new();
        for raw in text.replace('\r', "").lines() {
            let line = raw.trim_end();
            if line == "--------" {
                if section == 0 {
                    // Name section ends: the last name line is the base (rare) or the full name (magic).
                    let n = name_lines.len();
                    for (i, l) in name_lines.drain(..).enumerate() {
                        let l: String = l;
                        if i + 1 == n {
                            match self.base(&l) {
                                Some(b) => {
                                    base_found = true;
                                    out.push(b);
                                }
                                None => out.push(l),
                            }
                        } else {
                            out.push(l);
                        }
                    }
                }
                section += 1;
                in_block = false;
                out.push(line.to_string());
                continue;
            }
            if let Some(h) = line.strip_prefix("{ ").and_then(|l| l.strip_suffix(" }")) {
                in_block = true;
                out.push(advanced_header(h));
                continue;
            }
            if let Some((pt, en)) = PT_LABELS.iter().find(|(pt, _)| line.starts_with(pt)) {
                let rest = &line[pt.len()..];
                let rest = if *en == "Rarity:" {
                    let v = rest.trim();
                    PT_RARITY.iter().find(|(p, _)| *p == v).map(|(_, e)| format!(" {e}")).unwrap_or(rest.to_string())
                } else if *en == "Requires:" {
                    rest.replace("Nível", "Level")
                } else if *en == "Item Class:" {
                    String::new() // PoB reads the class from the base type
                } else {
                    rest.to_string()
                };
                if *en != "Item Class:" {
                    out.push(format!("{en}{rest}"));
                }
                continue;
            }
            if section == 0 {
                name_lines.push(line.to_string());
                continue;
            }
            if let Some((_, en)) = PT_FLAGS.iter().find(|(pt, _)| *pt == line) {
                out.push(en.to_string());
                continue;
            }
            if line.is_empty() || line.starts_with('(') {
                continue;
            }
            // Mod lines may carry an English marker such as " (rune)" or " (fractured)" and
            // rune lines may start with "Vinculado:".
            let (body, marker) = split_marker(line);
            let (bonded, body) = match body.strip_prefix("Vinculado: ") {
                Some(b) => (true, b),
                None => (false, body),
            };
            match self.stat(body) {
                Some(en) => {
                    let mut s = String::new();
                    if bonded {
                        s.push_str("Bonded: ");
                    }
                    s.push_str(&en);
                    s.push_str(marker);
                    out.push(s);
                }
                None => {
                    // "Escudo de Energia: 167" and similar properties: PoB recomputes them.
                    let is_property = !in_block && body.contains(": ");
                    if !is_property {
                        missing.push(line.to_string());
                    }
                }
            }
        }
        Translated { text: out.join("\n"), missing, base_found }
    }
}

pub(crate) fn split_marker(line: &str) -> (&str, &str) {
    if let Some(start) = line.rfind(" (") {
        let tail = &line[start..];
        if tail.ends_with(')') && tail[2..tail.len() - 1].chars().all(|c| c.is_ascii_lowercase()) {
            return (&line[..start], tail);
        }
    }
    (line, "")
}

/// `Modificador de Prefixo "Rija"(Nível: 6) — Vida` → `Prefix Modifier "" (Tier: 6)`.
/// The affix name is localised, so it is dropped; the engine matches by text, range and tier.
fn advanced_header(h: &str) -> String {
    let lower = h.to_lowercase();
    let mut kind = String::new();
    if lower.contains("fraturad") {
        kind.push_str("Fractured ");
    }
    if lower.contains("profanad") {
        kind.push_str("Desecrated ");
    }
    if lower.contains("essência") || lower.contains("criad") {
        kind.push_str("Crafted ");
    }
    if lower.contains("prefixo") {
        kind.push_str("Prefix Modifier");
    } else if lower.contains("sufixo") {
        kind.push_str("Suffix Modifier");
    } else if lower.contains("implícito") {
        kind.push_str("Implicit Modifier");
    } else {
        kind.push_str("Modifier");
    }
    let tier = h
        .split("Nível:")
        .nth(1)
        .or_else(|| h.split("Tier:").nth(1))
        .and_then(|r| r.trim().split(|c: char| !c.is_ascii_digit()).next())
        .filter(|d| !d.is_empty());
    match tier {
        Some(t) => format!("{{ {kind} \"\" (Tier: {t}) }}"),
        None => format!("{{ {kind} \"\" }}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn translator() -> Translator {
        let stats_en = json!({ "result": [{ "id": "explicit", "entries": [
            { "id": "explicit.stat_1", "text": "+# to maximum Energy Shield (Local)" },
            { "id": "explicit.stat_2", "text": "+# to maximum Life" },
            { "id": "explicit.stat_3", "text": "#% increased Energy Shield (Local)" },
            { "id": "explicit.stat_4", "text": "+# to Level of all Melee Skills" },
            { "id": "explicit.stat_5", "text": "+# to Intelligence" },
            { "id": "explicit.stat_6", "text": "Gain # Life per Enemy Hit with Attacks" },
            { "id": "explicit.stat_7", "text": "+# to maximum Mana" },
        ]}]});
        let stats_pt = json!({ "result": [{ "id": "explicit", "entries": [
            { "id": "explicit.stat_1", "text": "+# de escudo de energia máximo (Local)" },
            { "id": "explicit.stat_2", "text": "+# de vida máxima" },
            { "id": "explicit.stat_3", "text": "Escudo de energia aumentado em #% (Local)" },
            { "id": "explicit.stat_4", "text": "+# ao nível de todas as habilidades corpo a corpo" },
            { "id": "explicit.stat_5", "text": "+# à Inteligência" },
            { "id": "explicit.stat_6", "text": "Ganha # de vida por inimigo atingido com ataques" },
            { "id": "explicit.stat_7", "text": "+# de mana máximo" },
        ]}]});
        let items_en = json!({ "result": [{ "id": "armour", "entries": [
            { "type": "Baroque Gloves" }, { "name": "Some Unique", "type": "Baroque Gloves" }, { "type": "Runeforged Baroque Gloves" }
        ]}]});
        let items_pt = json!({ "result": [{ "id": "armour", "entries": [
            { "type": "Luvas Barrocas" }, { "name": "Um Único", "type": "Luvas Barrocas" }, { "type": "Luvas Barrocas Rúnicas" }
        ]}]});
        Translator::from_trade(&stats_pt, &stats_en, &items_pt, &items_en)
    }

    #[test]
    fn tokenizes_ranges() {
        assert_eq!(tokenize("+53(40-59) de vida máxima"), ("+# de vida máxima".into(), vec!["53(40-59)".into()]));
        assert_eq!(tokenize("Adds 3(1-4) to 7 Fire"), ("Adds # to # Fire".into(), vec!["3(1-4)".into(), "7".into()]));
        assert_eq!(tokenize("1.5% x"), ("#% x".into(), vec!["1.5".into()]));
    }

    #[test]
    fn localizes_english_lines_and_ranges() {
        let t = translator();
        assert_eq!(t.localize("+(40-59) to maximum Life"), "+(40-59) de vida máxima");
        assert_eq!(t.localize("+53(40-59) to maximum Life"), "+53(40-59) de vida máxima");
        assert_eq!(t.localize("Unknown 5 thing"), "Unknown 5 thing");
    }

    #[test]
    fn translates_unique_names() {
        let t = translator();
        assert_eq!(t.unique_name("Um Único").as_deref(), Some("Some Unique"));
        assert_eq!(t.unique_name("Outro"), None);
    }

    #[test]
    fn detects_language() {
        assert_eq!(detect("Classe do Item: Luvas\nRaridade: Raro"), Some(Lang::PtBr));
        assert_eq!(detect("Item Class: Gloves\nRarity: Rare"), Some(Lang::En));
        assert_eq!(detect("hello"), None);
    }

    #[test]
    fn translates_erick_gloves() {
        let pt = include_str!("../../../fixtures/items/gloves-ptbr.txt");
        let t = translator().translate(pt);
        assert!(t.missing.is_empty(), "{:?}", t.missing);
        assert!(t.base_found);
        let expected = include_str!("../../../fixtures/items/gloves-en-translated.txt");
        // The translation drops "Item Class" and properties the engine recomputes.
        let want: Vec<&str> = expected
            .lines()
            .filter(|l| !l.starts_with("Item Class:"))
            .map(|l| l.trim_end())
            .collect();
        let got: Vec<&str> = t.text.lines().map(|l| l.trim_end()).collect();
        assert_eq!(got, want);
    }
}
