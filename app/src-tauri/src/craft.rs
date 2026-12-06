//! Crafting odds for one item.
//!
//! The engine (engine/craft.lua) reads the item, lists every mod that can still roll on its
//! base and asks Path of Building how much each one is worth to the build. This module runs
//! the currencies on that data many thousands of times (Monte Carlo) and turns the results
//! into odds, costs and advice.
//!
//! Rules (PoE2 0.5): a rare has up to 3 prefixes and 3 suffixes (jewels: 2 and 2),
//! and a magic item has up to 1 of each.
//! Exalted adds one mod; Greater/Perfect versions only roll mods of level 35/50 or more
//! (Transmutation/Augmentation: 44/70), but a family whose best tier is below the floor can
//! still roll that best tier. Chaos removes one random mod and adds one. Annulment removes one.
//! Fractured mods can't be removed. The required level of an item is the highest of its base
//! requirement and 80% of its highest mod level.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

// ---------------------------------------------------------------------------------------------
// Engine data

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)] // kept for logs and future use
pub struct ItemInfo {
    pub name: String,
    pub base: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub rarity: String,
    pub item_level: u32,
    #[serde(default)]
    pub level_req: u32,
    #[serde(default)]
    pub base_level_req: u32,
    #[serde(default)]
    pub rune_level_req: u32,
    #[serde(default)]
    pub corrupted: bool,
    #[serde(default)]
    pub mirrored: bool,
    #[serde(default)]
    pub sanctified: bool,
    #[serde(default)]
    pub unidentified: bool,
    #[serde(default)]
    pub abyss_jewel: bool,
    #[serde(default)]
    pub advanced_copy: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Current {
    pub gain: f64,
    pub dps_pct: f64,
    pub ehp_pct: f64,
    #[serde(default)]
    pub diff: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Affix {
    #[serde(rename = "type")]
    pub side: Option<String>,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub mod_id: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub affix: Option<String>,
    #[serde(default)]
    pub tier: Option<u32>,
    #[serde(default)]
    pub tier_count: Option<u32>,
    #[serde(default)]
    pub level: Option<u32>,
    #[serde(default)]
    pub roll: Option<f64>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub perfect_roll_value: Option<f64>,
    #[serde(default)]
    pub fractured: bool,
    #[serde(default)]
    pub desecrated: bool,
    #[serde(default)]
    pub crafted: bool,
    #[serde(default)]
    pub dps_pct: Option<f64>,
    #[serde(default)]
    pub ehp_pct: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolMod {
    pub mod_id: String,
    #[serde(rename = "type")]
    pub side: String,
    pub group: String,
    #[serde(default)]
    pub affix: Option<String>,
    pub tier: u32,
    pub tier_count: u32,
    pub level: u32,
    pub weight: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub dps_pct: Option<f64>,
    #[serde(default)]
    pub ehp_pct: Option<f64>,
    #[serde(default)]
    pub blocked: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EssenceMod {
    pub name: String,
    pub mod_id: String,
    #[serde(default)]
    pub currency_id: String,
    #[serde(rename = "type")]
    pub side: String,
    pub group: String,
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub value: Option<f64>,
}

impl EssenceMod {
    fn upgrades_magic(&self) -> bool {
        let id = self.currency_id.rsplit('/').next().unwrap_or_default();
        ["CurrencyLesserEssence", "CurrencyEssence", "CurrencyGreaterEssence"]
            .iter()
            .any(|prefix| id.starts_with(prefix))
    }

    fn replaces_rare(&self) -> bool {
        let id = self.currency_id.rsplit('/').next().unwrap_or_default();
        id.starts_with("CurrencyPerfectEssence") || id.starts_with("CurrencyCorruptedEssence")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)] // kept for logs and future use
pub struct EngineItem {
    pub item: ItemInfo,
    #[serde(default)]
    pub char_level: Option<u32>,
    pub max_prefixes: u32,
    pub max_suffixes: u32,
    #[serde(default)]
    pub build_loaded: bool,
    #[serde(default)]
    pub slot: Option<String>,
    #[serde(default)]
    pub current: Option<Current>,
    #[serde(default)]
    pub equipped: Option<Value>,
    #[serde(default, deserialize_with = "list_or_empty")]
    pub affixes: Vec<Affix>,
    #[serde(default, deserialize_with = "list_or_empty")]
    pub pool: Vec<PoolMod>,
    #[serde(default, deserialize_with = "list_or_empty")]
    pub essences: Vec<EssenceMod>,
}

/// The Lua JSON encoder writes an empty table as `{}`; accept it as an empty list.
fn list_or_empty<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let v = Value::deserialize(d)?;
    match v {
        Value::Array(_) => serde_json::from_value(v).map_err(serde::de::Error::custom),
        _ => Ok(Vec::new()),
    }
}

// ---------------------------------------------------------------------------------------------
// Report

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Strategy {
    pub id: String,
    pub title: String,
    /// The currencies to use, in order, for the UI.
    pub steps: Vec<String>,
    pub cost_ex: f64,
    pub unpriced_omen: bool,
    /// Zero for repeatable crafts, absent when a replacement is needed but unpriced.
    pub replacement_base_ex: Option<f64>,
    /// Chance the item ends better than it is now.
    pub p_improve: f64,
    /// Chance the item ends better than what the build has equipped (needs a build).
    pub p_upgrade: Option<f64>,
    /// Chance the item reaches the "excellent" mark.
    pub p_excellent: f64,
    /// Chance the item ends worse than now.
    pub p_worse: f64,
    /// Chance the required level ends above the character's level.
    pub p_level_risk: Option<f64>,
    /// Highest required level seen in the trials.
    pub max_level_req: u32,
    pub expected_delta: f64,
    /// 10th, 50th and 90th percentile of the item's score after the craft.
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
    /// Average currency spent until one try reaches "excellent".
    pub cost_to_finish_ex: Option<f64>,
    /// Custo médio das moedas e das bases de reposição, quando cotadas.
    /// Para estratégias repetíveis, equivale ao custo das moedas.
    pub total_to_finish_ex: Option<f64>,
    /// Tries for a 90% chance that at least one reaches "excellent".
    pub tries_for_90: Option<u32>,
}

/// Custo médio das moedas, total com reposições cotadas e tentativas para 90%.
/// Estratégias repetíveis têm custo de reposição zero.
fn finish_odds(cost_ex: f64, p: f64, base_price_ex: Option<f64>) -> (Option<f64>, Option<f64>, Option<u32>) {
    if !(p > 0.0) {
        return (None, None, None);
    }
    let p = p.min(1.0);
    let tries = ((1.0 - 0.9f64).ln() / (-p).ln_1p()).ceil().max(1.0) as u32;
    let currency = cost_ex / p;
    let total = base_price_ex.map(|base| currency + base * (1.0 / p - 1.0));
    (Some(currency), total, Some(tries))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub mod_id: String,
    /// The hit counts this tier or any better one of the family.
    pub or_better: bool,
    pub side: String,
    pub text: String,
    pub tier: u32,
    pub tier_count: u32,
    pub level: u32,
    pub value: f64,
    /// Chance of this exact family at this tier or better with one Exalted / Greater / Perfect.
    pub p_exalt: f64,
    pub p_greater: f64,
    pub p_perfect: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tip {
    pub kind: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CraftReport {
    /// 0..100: how close the item is to the best this base can be for the build.
    pub grade: f64,
    pub verdict: String,
    pub verdict_kind: String,
    pub promising: bool,
    pub open_prefixes: u32,
    pub open_suffixes: u32,
    /// Score of the item if it were empty, and of the ideal rare for this base.
    pub empty_score: f64,
    pub ideal_score: f64,
    pub current_score: f64,
    pub excellent_score: f64,
    pub divine_ex: f64,
    pub chaos_ex: f64,
    pub strategies: Vec<Strategy>,
    pub targets: Vec<Target>,
    pub tips: Vec<Tip>,
    pub trials: u32,
    pub weights_estimated: bool,
}

// ---------------------------------------------------------------------------------------------
// Simulation model

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Prefix,
    Suffix,
}

impl Side {
    fn parse(s: &str) -> Option<Side> {
        match s {
            "Prefix" => Some(Side::Prefix),
            "Suffix" => Some(Side::Suffix),
            _ => None,
        }
    }
    fn pt(self) -> &'static str {
        match self {
            Side::Prefix => "prefixo",
            Side::Suffix => "sufixo",
        }
    }
}

#[derive(Debug, Clone)]
struct Cand {
    side: Side,
    group: usize,
    weight: f64,
    value: f64,
    level: u32,
    /// Highest level among the tiers of this family that the item level allows.
    family_top: u32,
}

#[derive(Debug, Clone)]
struct Slot {
    side: Side,
    group: usize,
    value: f64,
    level: Option<u32>,
    locked: bool,
}

#[derive(Debug, Clone)]
struct State {
    slots: Vec<Slot>,
    max_side: u32,
    rare: bool,
}

impl State {
    fn count(&self, side: Side) -> u32 {
        self.slots.iter().filter(|s| s.side == side).count() as u32
    }
    fn open(&self, side: Side) -> bool {
        self.count(side) < self.max_side
    }
    fn full(&self) -> bool {
        !self.open(Side::Prefix) && !self.open(Side::Suffix)
    }
    fn score(&self, empty: f64) -> f64 {
        empty + self.slots.iter().map(|s| s.value).sum::<f64>()
    }
    fn level_req(&self, unknown_level_req: u32) -> u32 {
        self.slots.iter().map(|s| {
            s.level.map_or(unknown_level_req, |level| (f64::from(level) * 0.8).floor() as u32)
        }).max().unwrap_or(0)
    }
}

/// Small deterministic PRNG (xorshift64*), so results are stable between runs and in tests.
struct Rng(u64);
impl Rng {
    fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tier {
    Normal,
    Greater,
    Perfect,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Transmute(Tier),
    Augment(Tier),
    Regal(Tier),
    Exalt { tier: Tier, side: Option<Side>, greater_omen: bool },
    FillExalts(Tier),
    Chaos { tier: Tier, whittling: bool, side: Option<Side> },
    Annul { side: Option<Side> },
    /// Magic → rare with the essence's mod (lesser/normal/greater essences).
    Essence(usize),
    /// Rare: remove a random mod, add the essence's mod.
    ReplaceEssence(usize),
    Divine,
}

impl Step {
    fn omen_ids(self) -> [Option<&'static str>; 2] {
        let omen = match self {
            Self::Exalt { side: Some(Side::Prefix), .. } => Some("omen-of-sinistral-exaltation"),
            Self::Exalt { side: Some(Side::Suffix), .. } => Some("omen-of-dextral-exaltation"),
            Self::Annul { side: Some(Side::Prefix) } => Some("omen-of-sinistral-annulment"),
            Self::Annul { side: Some(Side::Suffix) } => Some("omen-of-dextral-annulment"),
            Self::Chaos { side: Some(Side::Prefix), .. } => Some("omen-of-sinistral-erasure"),
            Self::Chaos { side: Some(Side::Suffix), .. } => Some("omen-of-dextral-erasure"),
            _ => None,
        };
        let extra = match self {
            Self::Exalt { greater_omen: true, .. } => Some("omen-of-greater-exaltation"),
            Self::Chaos { whittling: true, .. } => Some("omen-of-whittling"),
            _ => None,
        };
        [omen, extra]
    }
}

fn min_level(step: &Step) -> u32 {
    match step {
        Step::Transmute(t) | Step::Augment(t) => match t {
            Tier::Normal => 0,
            Tier::Greater => 44,
            Tier::Perfect => 70,
        },
        Step::Regal(t) | Step::FillExalts(t) | Step::Exalt { tier: t, .. } | Step::Chaos { tier: t, .. } => match t {
            Tier::Normal => 0,
            Tier::Greater => 35,
            Tier::Perfect => 50,
        },
        _ => 0,
    }
}

struct Model {
    pool: Vec<Cand>,
    essences: Vec<(Side, usize, f64, u32)>,
    rare_max_side: u32,
    /// Divine: per existing slot, value gained per unit of roll (0..1), and current roll.
    divine: Vec<(usize, f64, f64)>,
}

impl Model {
    fn pick(&self, st: &State, floor: u32, side: Option<Side>, rng: &mut Rng) -> Option<usize> {
        let mut total = 0.0;
        let ok = |c: &Cand| {
            side.is_none_or(|s| s == c.side)
                && st.open(c.side)
                && !st.slots.iter().any(|s| s.group == c.group)
                && (c.level >= floor || c.level == c.family_top)
        };
        for c in &self.pool {
            if ok(c) {
                total += c.weight;
            }
        }
        if total <= 0.0 {
            return None;
        }
        let mut r = rng.next_f64() * total;
        for (i, c) in self.pool.iter().enumerate() {
            if ok(c) {
                r -= c.weight;
                if r <= 0.0 {
                    return Some(i);
                }
            }
        }
        self.pool.iter().rposition(ok)
    }

    fn add(&self, st: &mut State, floor: u32, side: Option<Side>, rng: &mut Rng) -> bool {
        match self.pick(st, floor, side, rng) {
            Some(i) => {
                let c = &self.pool[i];
                st.slots.push(Slot { side: c.side, group: c.group, value: c.value, level: Some(c.level), locked: false });
                true
            }
            None => false,
        }
    }

    fn remove(&self, st: &mut State, side: Option<Side>, whittling: bool, rng: &mut Rng) -> bool {
        let idx: Vec<usize> = st
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.locked && side.is_none_or(|x| x == s.side))
            .map(|(i, _)| i)
            .collect();
        if idx.is_empty() {
            return false;
        }
        let chosen = if whittling {
            let lowest = idx.iter().map(|&i| st.slots[i].level.unwrap_or(0)).min().unwrap();
            let ties: Vec<usize> = idx.into_iter().filter(|&i| st.slots[i].level.unwrap_or(0) == lowest).collect();
            ties[(rng.next_f64() * ties.len() as f64) as usize % ties.len()]
        } else {
            idx[(rng.next_f64() * idx.len() as f64) as usize % idx.len()]
        };
        st.slots.remove(chosen);
        true
    }

    fn apply(&self, st: &mut State, step: &Step, rng: &mut Rng) {
        let floor = min_level(step);
        match *step {
            Step::Transmute(_) => {
                st.max_side = 1;
                self.add(st, floor, None, rng);
            }
            Step::Augment(_) => {
                self.add(st, floor, None, rng);
            }
            Step::Regal(_) => {
                st.rare = true;
                st.max_side = self.rare_max_side;
                self.add(st, floor, None, rng);
            }
            Step::Exalt { side, greater_omen, .. } => {
                self.add(st, floor, side, rng);
                if greater_omen {
                    self.add(st, floor, side, rng);
                }
            }
            Step::FillExalts(_) => while !st.full() && self.add(st, floor, None, rng) {},
            Step::Chaos { whittling, side, .. } => {
                if self.remove(st, side, whittling, rng) {
                    self.add(st, floor, None, rng);
                }
            }
            Step::Annul { side } => {
                self.remove(st, side, false, rng);
            }
            Step::Essence(e) => {
                let (side, group, value, level) = self.essences[e];
                st.rare = true;
                st.max_side = self.rare_max_side;
                if st.open(side) && !st.slots.iter().any(|s| s.group == group) {
                    st.slots.push(Slot { side, group, value, level: Some(level), locked: false });
                }
            }
            Step::ReplaceEssence(e) => {
                let (side, group, value, level) = self.essences[e];
                // The removed mod is random; the new one must fit on its side afterwards.
                let mut tries = 0;
                loop {
                    let mut probe = st.clone();
                    if !self.remove(&mut probe, None, false, rng) {
                        break;
                    }
                    if probe.open(side) && !probe.slots.iter().any(|s| s.group == group) {
                        probe.slots.push(Slot { side, group, value, level: Some(level), locked: false });
                        *st = probe;
                        break;
                    }
                    tries += 1;
                    if tries > 8 {
                        break;
                    }
                }
            }
            Step::Divine => {
                for &(i, per_roll, roll) in &self.divine {
                    if let Some(s) = st.slots.get_mut(i) {
                        let new_roll = rng.next_f64();
                        s.value += (new_roll - roll) * per_roll;
                    }
                }
            }
        }
    }
}

/// Currency values in exalted orbs. Rough defaults; the app lets the player edit them.
pub fn default_craft_rates() -> HashMap<String, f64> {
    // poe.ninja, Forbidden Rites, 6 Dec 2026 (divine = 383 ex). Only used when no price
    // list loads; the old table had chaos at 10 ex (31), annulment at 3 (209) and the
    // perfect orbs at a fraction of their price, which made those crafts look cheap.
    [
        ("transmute", 0.4),
        ("greater_transmute", 0.3),
        ("perfect_transmute", 12.0),
        ("aug", 0.1),
        ("greater_aug", 1.0),
        ("perfect_aug", 97.0),
        ("regal", 1.8),
        ("greater_regal", 25.0),
        ("perfect_regal", 31.0),
        ("exalted", 1.0),
        ("greater_exalted", 50.0),
        ("perfect_exalted", 1475.0),
        ("chaos", 31.5),
        ("greater_chaos", 106.0),
        ("perfect_chaos", 4900.0),
        ("annul", 209.0),
        ("divine", 383.0),
        ("essence", 3.0),
        ("greater_essence", 25.0),
        ("perfect_essence", 60.0),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

fn tier_key(t: Tier, base: &str) -> String {
    match t {
        Tier::Normal => base.to_string(),
        Tier::Greater => format!("greater_{base}"),
        Tier::Perfect => format!("perfect_{base}"),
    }
}

fn tier_pt(t: Tier) -> &'static str {
    match t {
        Tier::Normal => "",
        Tier::Greater => " Maior",
        Tier::Perfect => " Perfeito",
    }
}

fn rate(rates: &HashMap<String, f64>, key: &str) -> f64 {
    rates.get(key).copied().or_else(|| default_craft_rates().get(key).copied()).unwrap_or(1.0)
}

/// poe.ninja/trade id of an item name: "Greater Essence of the Body" -> "greater-essence-of-the-body".
fn item_slug(name: &str) -> String {
    name.to_lowercase().replace('\'', "").split_whitespace().collect::<Vec<_>>().join("-")
}

fn step_label_cost(
    step: &Step,
    rates: &HashMap<String, f64>,
    essences: &[EssenceMod],
    ess_idx: &[usize],
    fill: (u32, u32, f64),
) -> (String, f64) {
    match *step {
        Step::Transmute(t) => (format!("Orbe de Transmutação{}", tier_pt(t)), rate(rates, &tier_key(t, "transmute"))),
        Step::Augment(t) => (format!("Orbe de Aumento{}", tier_pt(t)), rate(rates, &tier_key(t, "aug"))),
        Step::Regal(t) => (format!("Orbe Régio{}", tier_pt(t)), rate(rates, &tier_key(t, "regal"))),
        Step::Exalt { tier, side, greater_omen } => {
            let mut label = String::new();
            if let Some(s) = side {
                label.push_str(match s {
                    Side::Prefix => "Presságio da Exaltação Sinistra + ",
                    Side::Suffix => "Presságio da Exaltação Destra + ",
                });
            }
            if greater_omen {
                label.push_str("Presságio da Exaltação Maior + ");
            }
            label.push_str(&format!("Orbe Exaltado{}", tier_pt(tier)));
            (label, rate(rates, &tier_key(tier, "exalted")))
        }
        Step::FillExalts(t) => {
            let (min, max, mean) = fill;
            let count = if min == max { min.to_string() } else { format!("{min}–{max}") };
            (format!("{count}× Orbe Exaltado{} (até fechar)", tier_pt(t)), rate(rates, &tier_key(t, "exalted")) * mean)
        }
        Step::Chaos { tier, whittling, side } => {
            let mut label = String::new();
            if whittling {
                label.push_str("Presságio do Desbaste + ");
            }
            if let Some(s) = side {
                label.push_str(match s {
                    Side::Prefix => "Presságio da Erosão Sinistra + ",
                    Side::Suffix => "Presságio da Erosão Destra + ",
                });
            }
            label.push_str(&format!("Orbe do Caos{}", tier_pt(tier)));
            (label, rate(rates, &tier_key(tier, "chaos")))
        }
        Step::Annul { side } => {
            let mut label = String::new();
            if let Some(s) = side {
                label.push_str(match s {
                    Side::Prefix => "Presságio da Anulação Sinistra + ",
                    Side::Suffix => "Presságio da Anulação Destra + ",
                });
            }
            label.push_str("Orbe de Anulação");
            (label, rate(rates, "annul"))
        }
        Step::Essence(i) | Step::ReplaceEssence(i) => {
            let e = &essences[ess_idx[i]];
            let key = if e.replaces_rare() {
                "perfect_essence"
            } else if e.currency_id.rsplit('/').next().unwrap_or_default().starts_with("CurrencyGreaterEssence") {
                "greater_essence"
            } else {
                "essence"
            };
            // The essence's own price when poe.ninja has it, else the tier's rough value.
            let own = rates.get(&format!("ess:{}", item_slug(&e.name))).copied();
            (e.name.clone(), own.unwrap_or_else(|| rate(rates, key)))
        }
        Step::Divine => ("Orbe Divino".into(), rate(rates, "divine")),
    }
}

pub struct Options {
    pub trials: u32,
    /// Currency rates (omens use poe.ninja IDs) and replacement prices, in exalts.
    /// Replacement keys are `base:<rarity>:<base slug>:<item level>`.
    pub rates: HashMap<String, f64>,
    /// Fraction of the way from empty to ideal that counts as "excellent".
    pub excellent_fraction: f64,
    pub weights_estimated: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { trials: 4000, rates: default_craft_rates(), excellent_fraction: 0.6, weights_estimated: true }
    }
}

/// Best total of up to `n` mods from distinct families on one side.
fn best_side(pool: &[PoolMod], side: &str, n: usize, exclude: &[String]) -> f64 {
    let mut best: HashMap<&str, f64> = HashMap::new();
    for p in pool.iter().filter(|p| p.side == side && !exclude.contains(&p.group)) {
        let v = p.value.unwrap_or(0.0);
        let e = best.entry(p.group.as_str()).or_insert(f64::MIN);
        if v > *e {
            *e = v;
        }
    }
    let mut vals: Vec<f64> = best.into_values().filter(|v| *v > 0.0).collect();
    vals.sort_by(|a, b| b.partial_cmp(a).unwrap());
    vals.into_iter().take(n).sum()
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[i]
}

pub fn analyze(data: &EngineItem, opts: &Options) -> CraftReport {
    let mut groups: HashMap<String, usize> = HashMap::new();
    let mut gid = |g: &str| {
        let n = groups.len();
        *groups.entry(g.to_string()).or_insert(n)
    };

    // Current item.
    let rare = data.item.rarity == "RARE";
    let rare_max_side = if data.item.item_type == "Jewel" && !(data.item.abyss_jewel && data.item.corrupted) { 2 } else { 3 };
    let max_side = match (data.item.unidentified, data.item.rarity.as_str()) {
        (false, "RARE") => rare_max_side,
        (false, "MAGIC") => 1,
        _ => 0,
    };
    let mut base_level = data.item.base_level_req.max(data.item.rune_level_req);
    let mut slots = Vec::new();
    for (i, a) in data.affixes.iter().enumerate() {
        let Some(side) = a.side.as_deref().and_then(Side::parse) else {
            // A simulação não remove afixos cujo lado não foi identificado.
            if a.level.is_none() {
                base_level = base_level.max(data.item.level_req);
            }
            continue;
        };
        let group = match &a.group {
            Some(g) => gid(&format!("{side:?}|{g}")),
            None => gid(&format!("unknown|{i}")),
        };
        slots.push(Slot {
            side,
            group,
            value: a.value.unwrap_or(0.0),
            level: a.level,
            locked: a.fractured,
        });
    }
    let current_sum: f64 = slots.iter().map(|s| s.value).sum();
    let current_score = data.current.as_ref().map(|c| c.gain).unwrap_or(current_sum);
    let empty = current_score - current_sum;

    // Candidate pool (every tier the item level allows).
    let mut family_top: HashMap<String, u32> = HashMap::new();
    for p in &data.pool {
        let e = family_top.entry(format!("{}|{}", p.side, p.group)).or_insert(0);
        *e = (*e).max(p.level);
    }
    let pool: Vec<Cand> = data
        .pool
        .iter()
        .filter_map(|p| {
            let side = Side::parse(&p.side)?;
            let key = format!("{}|{}", p.side, p.group);
            Some(Cand {
                side,
                group: gid(&format!("{side:?}|{}", p.group)),
                weight: p.weight.max(0.0),
                value: p.value.unwrap_or(0.0),
                level: p.level,
                family_top: family_top[&key],
            })
        })
        .collect();

    // Essences worth showing: the best few that add a family not on the item.
    let mut ess_idx: Vec<usize> = (0..data.essences.len())
        .filter(|&i| !data.essences[i].blocked && data.essences[i].value.unwrap_or(0.0) > 0.0)
        .filter(|&i| data.essences[i].level <= data.item.item_level)
        .collect();
    ess_idx.sort_by(|&a, &b| data.essences[b].value.partial_cmp(&data.essences[a].value).unwrap());
    let essences: Vec<(Side, usize, f64, u32)> = ess_idx
        .iter()
        .map(|&i| {
            let e = &data.essences[i];
            let side = Side::parse(&e.side).unwrap_or(Side::Prefix);
            (side, gid(&format!("{side:?}|{}", e.group)), e.value.unwrap_or(0.0), e.level)
        })
        .collect();

    let divine: Vec<(usize, f64, f64)> = data
        .affixes
        .iter()
        .filter(|a| a.side.is_some())
        .enumerate()
        .filter_map(|(i, a)| {
            let roll = a.roll?;
            let prv = a.perfect_roll_value?;
            if roll >= 0.999 || prv <= 0.0 {
                return None;
            }
            Some((i, prv / (1.0 - roll), roll))
        })
        .collect();

    let model = Model { pool, essences, rare_max_side, divine };
    let state = State { slots, max_side, rare };

    // Ideal item and marks.
    let blocked_fractured: Vec<String> = Vec::new();
    let ideal = empty
        + best_side(&data.pool, "Prefix", rare_max_side as usize, &blocked_fractured)
        + best_side(&data.pool, "Suffix", rare_max_side as usize, &blocked_fractured);
    let span = (ideal - empty).max(1e-9);
    let grade = (100.0 * (current_score - empty) / span).clamp(0.0, 100.0);
    let excellent = empty + opts.excellent_fraction * span;
    let char_level = if data.build_loaded { data.char_level.filter(|l| *l > 1) } else { None };
    let open_p = max_side.saturating_sub(state.count(Side::Prefix));
    let open_s = max_side.saturating_sub(state.count(Side::Suffix));

    let sides = [Side::Prefix, Side::Suffix];
    let available = |side| model.pool.iter().filter(move |c| c.side == side && c.weight > 0.0)
        .filter(|c| !state.slots.iter().any(|s| s.group == c.group));
    let side_ev = |side| {
        let mut tw = 0.0;
        let mut tv = 0.0;
        for c in available(side) {
            tw += c.weight;
            tv += c.weight * c.value;
        }
        (tw > 0.0).then(|| tv / tw)
    };
    let best_open_side = match (open_p > 0 && open_s > 0, side_ev(Side::Prefix), side_ev(Side::Suffix)) {
        (true, Some(p), Some(s)) if p > s && p > 0.0 => Some(Side::Prefix),
        (true, Some(p), Some(s)) if s > p && s > 0.0 => Some(Side::Suffix),
        _ => None,
    };

    // Plans that apply to this item.
    let mut plans: Vec<(String, String, Vec<Step>)> = Vec::new();
    let blocked = data.item.unidentified || data.item.corrupted || data.item.mirrored || data.item.sanctified;
    if !blocked {
        match data.item.rarity.as_str() {
            "NORMAL" => {
                plans.push((
                    "alt-regal-fill".into(),
                    "Transmutar, aumentar, Régio e exaltar até fechar".into(),
                    vec![Step::Transmute(Tier::Normal), Step::Augment(Tier::Normal), Step::Regal(Tier::Normal), Step::FillExalts(Tier::Normal)],
                ));
                if let Some(i) = (0..model.essences.len()).find(|&i| data.essences[ess_idx[i]].upgrades_magic()) {
                    plans.push((
                        format!("ess-{i}"),
                        format!("Transmutar, {} e exaltar até fechar", data.essences[ess_idx[i]].name),
                        vec![Step::Transmute(Tier::Normal), Step::Essence(i), Step::FillExalts(Tier::Normal)],
                    ));
                }
            }
            "MAGIC" => {
                let mut pre = Vec::new();
                if !state.full() {
                    pre.push(Step::Augment(Tier::Normal));
                }
                for tier in [Tier::Normal, Tier::Greater] {
                    let mut steps = pre.clone();
                    steps.push(Step::Regal(tier));
                    steps.push(Step::FillExalts(tier));
                    plans.push((
                        format!("regal-fill-{tier:?}"),
                        format!("Régio{} e exaltar{} até fechar", tier_pt(tier), tier_pt(tier)),
                        steps,
                    ));
                }
                for i in (0..model.essences.len()).filter(|&i| data.essences[ess_idx[i]].upgrades_magic()).take(2) {
                    plans.push((
                        format!("ess-{i}"),
                        format!("{} e exaltar até fechar", data.essences[ess_idx[i]].name),
                        vec![Step::Essence(i), Step::FillExalts(Tier::Normal)],
                    ));
                }
            }
            "RARE" => {
                if !state.full() {
                    for tier in [Tier::Normal, Tier::Greater, Tier::Perfect] {
                        plans.push((
                            format!("exalt-{tier:?}"),
                            format!("1 Orbe Exaltado{}", tier_pt(tier)),
                            vec![Step::Exalt { tier, side: None, greater_omen: false }],
                        ));
                    }
                    if let Some(side) = best_open_side {
                        plans.push((
                            "exalt-side".into(),
                            format!(
                                "{} + Exaltado (só {})",
                                match side {
                                    Side::Prefix => "Presságio da Exaltação Sinistra",
                                    Side::Suffix => "Presságio da Exaltação Destra",
                                },
                                side.pt()
                            ),
                            vec![Step::Exalt { tier: Tier::Normal, side: Some(side), greater_omen: false }],
                        ));
                    }
                    let rollable_slots: usize = sides.iter().zip([open_p, open_s]).map(|(&side, open)| {
                        let families: std::collections::HashSet<_> = available(side).map(|c| c.group).collect();
                        families.len().min(open as usize)
                    }).sum();
                    if rollable_slots >= 2 {
                        plans.push((
                            "exalt-greater-omen".into(),
                            "Exaltado com Presságio da Exaltação Maior (2 mods)".into(),
                            vec![Step::Exalt { tier: Tier::Normal, side: None, greater_omen: true }],
                        ));
                    }
                    plans.push(("fill".into(), "Exaltar até fechar".into(), vec![Step::FillExalts(Tier::Normal)]));
                    plans.push(("fill-greater".into(), "Exaltar Maior até fechar".into(), vec![Step::FillExalts(Tier::Greater)]));
                }
                if !state.slots.is_empty() {
                    let exalt = Step::Exalt { tier: Tier::Normal, side: None, greater_omen: false };
                    let removable: Vec<_> = state.slots.iter().filter(|s| !s.locked).collect();
                    let known_sides = data.affixes.iter().filter(|a| !a.fractured).count() == removable.len();
                    plans.push((
                        "chaos".into(),
                        "1 Orbe do Caos".into(),
                        vec![Step::Chaos { tier: Tier::Normal, whittling: false, side: None }],
                    ));
                    if known_sides && removable.iter().all(|s| s.level.is_some())
                        && removable.windows(2).any(|pair| pair[0].level != pair[1].level)
                    {
                        plans.push((
                            "chaos-whittling".into(),
                            "Caos com Presságio do Desbaste".into(),
                            vec![Step::Chaos { tier: Tier::Normal, whittling: true, side: None }],
                        ));
                    }
                    if state.full() && !removable.is_empty() {
                        plans.push((
                            "annul-exalt".into(),
                            "Anular e exaltar".into(),
                            vec![Step::Annul { side: None }, exalt],
                        ));
                    }
                    if known_sides && sides.iter().all(|&side| removable.iter().any(|s| s.side == side)) {
                        for side in sides {
                            plans.push((
                                format!("annul-exalt-{}", side.pt()),
                                format!("Anular um {} e exaltar", side.pt()),
                                vec![Step::Annul { side: Some(side) }, exalt],
                            ));
                        }
                    }
                    for i in (0..model.essences.len()).filter(|&i| data.essences[ess_idx[i]].replaces_rare()).take(2) {
                        plans.push((format!("pess-{i}"), data.essences[ess_idx[i]].name.clone(), vec![Step::ReplaceEssence(i)]));
                    }
                }
                if !model.divine.is_empty() {
                    plans.push(("divine".into(), "Orbe Divino (rolar os valores de novo)".into(), vec![Step::Divine]));
                }
            }
            _ => {}
        }
    }

    let eps = 0.05 * span.max(0.2) / 10.0;
    let base_price = opts.rates.get(&format!(
        "base:{}:{}:{}", data.item.rarity.to_ascii_lowercase(), item_slug(&data.item.base), data.item.item_level
    )).copied().filter(|price| price.is_finite() && *price >= 0.0);
    let mut strategies = Vec::new();
    let mut omen_strategies = Vec::new();
    for (pi, (id, title, steps)) in plans.into_iter().enumerate() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ ((pi as u64 + 1) * 0x1000_0000_01B3));
        let mut scores = Vec::with_capacity(opts.trials as usize);
        let (mut improve, mut upgrade, mut exc, mut worse, mut risk) = (0u32, 0u32, 0u32, 0u32, 0u32);
        let mut max_req = 0;
        let (mut min_exalts, mut max_exalts, mut sum_exalts) = (u32::MAX, 0, 0.0);
        for _ in 0..opts.trials {
            let mut st = state.clone();
            for step in &steps {
                let before = st.slots.len();
                model.apply(&mut st, step, &mut rng);
                if matches!(step, Step::FillExalts(_)) {
                    let used = (st.slots.len() - before) as u32;
                    min_exalts = min_exalts.min(used);
                    max_exalts = max_exalts.max(used);
                    sum_exalts += f64::from(used);
                }
            }
            let s = st.score(empty);
            let req = base_level.max(st.level_req(data.item.level_req));
            max_req = max_req.max(req);
            if s > current_score + eps {
                improve += 1;
            }
            if s < current_score - eps {
                worse += 1;
            }
            if s > 0.0 {
                upgrade += 1;
            }
            if s >= excellent {
                exc += 1;
            }
            if char_level.is_some_and(|cl| req > cl) {
                risk += 1;
            }
            scores.push(s);
        }
        scores.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = opts.trials as f64;
        let mean = scores.iter().sum::<f64>() / n;
        let fill = (min_exalts.min(max_exalts), max_exalts, sum_exalts / n);
        let (labels, costs): (Vec<_>, Vec<_>) = steps.iter()
            .map(|s| step_label_cost(s, &opts.rates, &data.essences, &ess_idx, fill))
            .unzip();
        let mut cost_ex: f64 = costs.into_iter().sum();
        let mut uses_omen = false;
        let mut unpriced_omen = false;
        for id in steps.iter().flat_map(|step| step.omen_ids()).flatten() {
            uses_omen = true;
            if let Some(price) = opts.rates.get(id).filter(|price| price.is_finite() && **price > 0.0) {
                cost_ex += price;
            } else {
                unpriced_omen = true;
            }
        }
        let replacement = if steps == [Step::Divine] { Some(0.0) } else { base_price };
        let (cost_to_finish_ex, total_to_finish_ex, tries_for_90) = if unpriced_omen {
            (None, None, None)
        } else {
            finish_odds(cost_ex, exc as f64 / n, replacement)
        };
        let strategy = Strategy {
            cost_to_finish_ex,
            total_to_finish_ex,
            tries_for_90,
            id,
            title,
            steps: labels,
            cost_ex,
            unpriced_omen,
            replacement_base_ex: replacement,
            p_improve: improve as f64 / n,
            p_upgrade: data.build_loaded.then_some(upgrade as f64 / n),
            p_excellent: exc as f64 / n,
            p_worse: worse as f64 / n,
            p_level_risk: char_level.map(|_| risk as f64 / n),
            max_level_req: max_req,
            expected_delta: mean - current_score,
            p10: quantile(&scores, 0.1),
            p50: quantile(&scores, 0.5),
            p90: quantile(&scores, 0.9),
        };
        if !uses_omen {
            strategies.push(strategy);
        } else if strategy.expected_delta > eps && improve > 0 {
            omen_strategies.push(strategy);
        }
    }
    let value = |s: &Strategy| if s.unpriced_omen { s.expected_delta } else { s.expected_delta / s.cost_ex.max(0.1) };
    omen_strategies.sort_by(|a, b| a.unpriced_omen.cmp(&b.unpriced_omen).then_with(|| value(b).total_cmp(&value(a))));
    strategies.extend(omen_strategies.into_iter().take(3));

    // Targets: the most valuable mods that can still roll, with the odds of one currency.
    let targets = if blocked { Vec::new() } else { targets(&data.pool, &state, &model, &groups_of(&data.pool)) };

    let promising = !blocked
        && (current_score >= excellent
            || data.build_loaded && current_score > 0.0
            || strategies.iter().any(|s| s.p_excellent >= 0.15 || s.p_upgrade.unwrap_or(0.0) >= 0.25));
    let (verdict, verdict_kind) = verdict(data, &state, grade, current_score, excellent, blocked, &strategies);
    let tips = tips(data, &state, &strategies, &targets, char_level, promising, current_score, excellent);

    CraftReport {
        grade,
        verdict,
        verdict_kind,
        promising,
        open_prefixes: open_p,
        open_suffixes: open_s,
        empty_score: empty,
        ideal_score: ideal,
        current_score,
        excellent_score: excellent,
        divine_ex: rate(&opts.rates, "divine"),
        chaos_ex: rate(&opts.rates, "chaos"),
        strategies,
        targets,
        tips,
        trials: opts.trials,
        weights_estimated: opts.weights_estimated,
    }
}

fn groups_of(pool: &[PoolMod]) -> HashMap<String, Vec<usize>> {
    let mut m: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, p) in pool.iter().enumerate() {
        m.entry(format!("{}|{}", p.side, p.group)).or_default().push(i);
    }
    m
}

/// Exact chance that one exalt of each kind lands a given family at a tier at least as good.
fn targets(pool: &[PoolMod], state: &State, model: &Model, families: &HashMap<String, Vec<usize>>) -> Vec<Target> {
    if !state.rare || state.full() {
        return Vec::new();
    }
    let prob = |floor: u32, want: &[usize]| -> f64 {
        let mut total = 0.0;
        let mut hit = 0.0;
        for (i, c) in model.pool.iter().enumerate() {
            let ok = state.open(c.side)
                && !state.slots.iter().any(|s| s.group == c.group)
                && (c.level >= floor || c.level == c.family_top);
            if ok {
                total += c.weight;
                if want.contains(&i) {
                    hit += c.weight;
                }
            }
        }
        if total > 0.0 { hit / total } else { 0.0 }
    };
    // One target per family: its best-valued tier; "this tier or better" = tiers with value >= 90% of it.
    let mut out = Vec::new();
    for idx in families.values() {
        let best = *idx
            .iter()
            .max_by(|&&a, &&b| pool[a].value.unwrap_or(0.0).partial_cmp(&pool[b].value.unwrap_or(0.0)).unwrap())
            .unwrap();
        let p = &pool[best];
        let v = p.value.unwrap_or(0.0);
        if v <= 0.0 || p.blocked {
            continue;
        }
        // Count as a hit any tier of the family worth at least half of the best tier.
        let want: Vec<usize> = idx.iter().copied().filter(|&i| pool[i].value.unwrap_or(0.0) >= 0.5 * v).collect();
        let (p_exalt, p_greater, p_perfect) = (prob(0, &want), prob(35, &want), prob(50, &want));
        if p_exalt == 0.0 && p_greater == 0.0 && p_perfect == 0.0 {
            continue;
        }
        let weakest = want.iter().map(|&i| &pool[i]).min_by_key(|p| p.level).unwrap();
        out.push(Target {
            or_better: want.len() > 1,
            mod_id: weakest.mod_id.clone(),
            side: p.side.clone(),
            text: weakest.text.clone(),
            tier: weakest.tier,
            tier_count: weakest.tier_count,
            level: weakest.level,
            value: v,
            p_exalt,
            p_greater,
            p_perfect,
        });
    }
    out.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap());
    out.truncate(6);
    out
}

fn pct(p: f64) -> String {
    let v = 100.0 * p;
    if v > 0.0 && v < 1.0 { "<1%".into() } else { format!("{v:.0}%") }
}

fn verdict(
    data: &EngineItem,
    state: &State,
    grade: f64,
    current: f64,
    excellent: f64,
    blocked: bool,
    strategies: &[Strategy],
) -> (String, String) {
    if blocked {
        if data.item.unidentified {
            return ("Identifique o item para ver as vagas e opções de craft.".into(), "neutral".into());
        }
        let why = if data.item.corrupted {
            "corrompido"
        } else if data.item.mirrored {
            "espelhado"
        } else {
            "santificado"
        };
        return (format!("Item {why}: não aceita mais moedas de craft."), "neutral".into());
    }
    if data.item.rarity == "NORMAL" || data.item.rarity == "MAGIC" {
        let best = strategies.iter().map(|s| s.p_excellent).fold(0.0, f64::max);
        if best >= 0.15 {
            return (format!("Boa base: {} de chance de virar um item excelente.", pct(best)), "good".into());
        }
        return ("Base comum. Vale só se for barato craftar.".into(), "neutral".into());
    }
    if current >= excellent {
        return ("Item excelente para a sua build. Cuidado com moedas que tiram mods.".into(), "great".into());
    }
    if data.build_loaded && current > 0.0 {
        return ("Já é melhor que o item que você usa.".into(), "good".into());
    }
    let best = strategies.iter().map(|s| s.p_excellent).fold(0.0, f64::max);
    if !state.full() && best >= 0.15 {
        return (format!("Promissor: com as vagas abertas tem {} de chance de ficar excelente.", pct(best)), "good".into());
    }
    if let Some(s) = strategies
        .iter()
        .filter(|s| s.p_upgrade.unwrap_or(0.0) >= 0.25)
        .max_by(|a, b| a.p_upgrade.partial_cmp(&b.p_upgrade).unwrap())
    {
        return (
            format!("Pode virar upgrade: {} de chance com {}.", pct(s.p_upgrade.unwrap_or(0.0)), s.title),
            "good".into(),
        );
    }
    if grade < 25.0 {
        return ("Pouco útil para a sua build.".into(), "bad".into());
    }
    ("Item razoável. O craft tem pouca chance de levar longe.".into(), "neutral".into())
}

#[allow(clippy::too_many_arguments)]
fn tips(
    data: &EngineItem,
    state: &State,
    strategies: &[Strategy],
    targets: &[Target],
    char_level: Option<u32>,
    promising: bool,
    current: f64,
    excellent: f64,
) -> Vec<Tip> {
    let mut tips = Vec::new();
    if strategies.is_empty() {
        return tips;
    }
    let by_id = |id: &str| strategies.iter().find(|s| s.id == id);

    // Best value for money among plans that make the item better on average.
    let best = strategies
        .iter()
        .filter(|s| !s.unpriced_omen && s.expected_delta > 0.0 && s.cost_ex > 0.0)
        .max_by(|a, b| (a.expected_delta / a.cost_ex).partial_cmp(&(b.expected_delta / b.cost_ex)).unwrap());
    if let Some(s) = best.filter(|_| promising) {
        tips.push(Tip {
            kind: "best".into(),
            title: format!("Melhor custo-benefício: {}", s.title),
            detail: format!(
                "{}. {} de chance de melhorar{} e {} de ficar excelente, por cerca de {:.1} ex.",
                s.steps.join(" → "),
                pct(s.p_improve),
                s.p_upgrade.map(|p| format!(", {} de superar o que você usa", pct(p))).unwrap_or_default(),
                pct(s.p_excellent),
                s.cost_ex
            ),
        });
    }
    // Highest chance of an excellent item.
    if let Some(s) = strategies
        .iter()
        .filter(|s| s.p_excellent > 0.0)
        .max_by(|a, b| a.p_excellent.partial_cmp(&b.p_excellent).unwrap())
        .filter(|s| best.is_none_or(|b| b.id != s.id))
        .filter(|_| promising)
    {
        tips.push(Tip {
            kind: "max".into(),
            title: format!("Maior chance de item excelente: {}", s.title),
            detail: format!(
                "{}. {} de chance, por cerca de {:.1} ex{}.",
                s.steps.join(" → "), pct(s.p_excellent), s.cost_ex,
                if s.unpriced_omen { " sem o presságio" } else { "" }
            ),
        });
    }
    // Side omen when one side clearly holds the value.
    if let (Some(side), Some(plain)) = (by_id("exalt-side"), by_id("exalt-Normal")) {
        if side.expected_delta > 1.3 * plain.expected_delta && side.expected_delta > 0.0 {
            tips.push(Tip {
                kind: "omen".into(),
                title: side.title.clone(),
                detail: format!(
                    "Os mods que mais ajudam a sua build estão desse lado. Com o presságio, a chance de melhorar sobe de {} para {}.",
                    pct(plain.p_improve),
                    pct(side.p_improve)
                ),
            });
        }
    }
    // Specific targets.
    if let Some(t) = targets.first().filter(|_| !state.full()) {
        tips.push(Tip {
            kind: "target".into(),
            title: format!("Alvo principal: {}{}", t.text, if t.or_better { " ou melhor" } else { "" }),
            detail: format!(
                "Chance com 1 Exaltado: {}; Maior: {}; Perfeito: {}.",
                pct(t.p_exalt),
                pct(t.p_greater),
                pct(t.p_perfect)
            ),
        });
    }
    // Things that can ruin a good item.
    if current >= excellent || data.build_loaded && current > 0.0 {
        if let Some(c) = by_id("chaos").filter(|c| c.p_worse > 0.3) {
            tips.push(Tip {
                kind: "warn".into(),
                title: "Evite Orbe do Caos neste item".into(),
                detail: format!("{} de chance de piorar: ele tira um mod aleatório, inclusive os bons.", pct(c.p_worse)),
            });
        }
    }
    // Divine when good mods rolled low.
    if let Some(d) = by_id("divine").filter(|d| d.p_improve >= 0.5 && d.expected_delta >= 2.0) {
        tips.push(Tip {
            kind: "divine".into(),
            title: "Os valores rolaram baixo".into(),
            detail: format!(
                "Um Orbe Divino melhora o item em {} das vezes (cerca de {:.0} ex). Só vale se o item já for bom.",
                pct(d.p_improve),
                d.cost_ex
            ),
        });
    }
    // Level requirement.
    if let Some(cl) = char_level {
        let risky: Vec<&Strategy> = strategies.iter().filter(|s| s.p_level_risk.unwrap_or(0.0) >= 0.05).collect();
        if !risky.is_empty() {
            let worst = risky.iter().max_by_key(|s| s.max_level_req).unwrap();
            let names: Vec<&str> = risky.iter().take(3).map(|s| s.title.as_str()).collect();
            tips.push(Tip {
                kind: "level".into(),
                title: "Cuidado com o nível exigido".into(),
                detail: format!(
                    "Seu personagem é nível {cl}. {} pode subir a exigência para até nível {} ({} de chance no pior caso). Mods de nível alto exigem 80% do nível do mod.",
                    names.join(", "),
                    worst.max_level_req,
                    pct(worst.p_level_risk.unwrap_or(0.0))
                ),
            });
        }
        if data.item.level_req > cl {
            tips.push(Tip {
                kind: "level".into(),
                title: format!("Você ainda não pode usar este item (nível {})", data.item.level_req),
                detail: format!("Seu personagem é nível {cl}."),
            });
        }
    }
    if !promising {
        tips.push(Tip {
            kind: "skip".into(),
            title: "Não vale investir moedas aqui".into(),
            detail: "Nenhum caminho chega a 15% de chance de um item excelente, nem a 25% de superar o que você usa.".into(),
        });
    }
    tips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_finishing_the_item_takes() {
        // 20 ex a try, 25% chance: 80 ex on average; 9 tries for 90% (0.75^8 = 10.0% > 10%).
        let (cost, total, tries) = finish_odds(20.0, 0.25, Some(5.0));
        assert!((cost.unwrap() - 80.0).abs() < 1e-9);
        assert_eq!(total, Some(95.0));
        assert_eq!(tries, Some(9));
        assert_eq!(finish_odds(5.0, 1.0, None), (Some(5.0), None, Some(1)));
        assert_eq!(finish_odds(1.0, 1.0, Some(12.0)), (Some(1.0), Some(1.0), Some(1)));
        assert_eq!(finish_odds(5.0, 0.0, Some(5.0)), (None, None, None));
    }

    /// Omens are priced by side (Sinistral and Dextral can differ a lot), the Chaos Orb's
    /// omens are Erasure, and each essence has its own price.
    #[test]
    fn item_names_map_to_market_ids() {
        assert_eq!(item_slug("Greater Essence of the Body"), "greater-essence-of-the-body");
        assert_eq!(item_slug("Omen of Dextral Erasure"), "omen-of-dextral-erasure");
    }

    use serde_json::json;

    fn pool_mod(id: &str, side: &str, group: &str, tier: u32, level: u32, value: f64) -> Value {
        json!({ "modId": id, "type": side, "group": group, "tier": tier, "tierCount": 3, "level": level,
                "weight": 1000.0, "text": id, "value": value })
    }

    fn sample(rarity: &str, affixes: Value) -> EngineItem {
        serde_json::from_value(json!({
            "item": { "name": "X", "base": "Lizardscale Boots", "type": "Boots", "rarity": rarity,
                      "itemLevel": 80, "levelReq": 20, "baseLevelReq": 20 },
            "charLevel": 40, "maxPrefixes": 3, "maxSuffixes": 3, "buildLoaded": true, "slot": "Boots",
            "current": { "gain": -1.0, "dpsPct": 0.0, "ehpPct": 0.0 },
            "affixes": affixes,
            "pool": [
                pool_mod("Speed3", "Prefix", "MS", 1, 65, 10.0),
                pool_mod("Speed1", "Prefix", "MS", 3, 1, 4.0),
                pool_mod("Life3", "Prefix", "Life", 1, 60, 3.0),
                pool_mod("Life1", "Prefix", "Life", 3, 1, 1.0),
                pool_mod("Fire", "Suffix", "Fire", 1, 30, 2.0),
                pool_mod("Cold", "Suffix", "Cold", 1, 30, 2.0),
                pool_mod("Str", "Suffix", "Str", 1, 10, 0.0),
                pool_mod("Light", "Suffix", "Light", 1, 30, 0.0),
            ],
            "essences": {}
        }))
        .unwrap()
    }

    fn omen_fixture() -> (Model, State) {
        let model = Model {
            pool: [Side::Prefix, Side::Suffix].into_iter().enumerate().map(|(i, side)| Cand {
                side, group: i + 4, weight: 1.0, value: 3.0, level: 30, family_top: 30,
            }).collect(),
            essences: Vec::new(),
            rare_max_side: 3,
            divine: Vec::new(),
        };
        let state = State {
            slots: [
                (Side::Prefix, 20, false),
                (Side::Suffix, 50, false),
                (Side::Prefix, 1, true),
                (Side::Suffix, 60, true),
            ].into_iter().enumerate().map(|(group, (side, level, locked))| Slot {
                side, group, value: 1.0, level: Some(level), locked,
            }).collect(),
            max_side: 3,
            rare: true,
        };
        (model, state)
    }

    #[test]
    fn sinistral_and_dextral_exaltation_add_one_mod_on_the_named_side() {
        let (model, state) = omen_fixture();
        let mut rng = Rng(71);
        for (side, id) in [
            (Side::Prefix, "omen-of-sinistral-exaltation"),
            (Side::Suffix, "omen-of-dextral-exaltation"),
        ] {
            for _ in 0..16 {
                let mut rolled = state.clone();
                let step = Step::Exalt { tier: Tier::Normal, side: Some(side), greater_omen: false };
                assert_eq!(step.omen_ids(), [Some(id), None]);
                model.apply(&mut rolled, &step, &mut rng);
                assert_eq!(rolled.slots.len(), 5);
                assert_eq!(rolled.slots.last().unwrap().side, side);
            }
        }
    }

    #[test]
    fn greater_exaltation_adds_two_mods_respecting_slots_and_families() {
        let (mut model, state) = omen_fixture();
        let mut extra_tier = model.pool[0].clone();
        extra_tier.level = 10;
        model.pool.push(extra_tier);
        let step = Step::Exalt { tier: Tier::Normal, side: None, greater_omen: true };
        assert_eq!(step.omen_ids(), [None, Some("omen-of-greater-exaltation")]);
        let mut rng = Rng(72);
        for _ in 0..16 {
            let mut rolled = state.clone();
            model.apply(&mut rolled, &step, &mut rng);
            assert!(rolled.full());
            assert_eq!(rolled.slots.len(), 6);
            assert_ne!(rolled.slots[4].group, rolled.slots[5].group);
        }
    }

    #[test]
    fn sinistral_and_dextral_annulment_remove_one_unfractured_mod_on_the_named_side() {
        let (model, state) = omen_fixture();
        let mut rng = Rng(73);
        for (side, id, removed) in [
            (Side::Prefix, "omen-of-sinistral-annulment", 0),
            (Side::Suffix, "omen-of-dextral-annulment", 1),
        ] {
            for _ in 0..16 {
                let mut rolled = state.clone();
                let step = Step::Annul { side: Some(side) };
                assert_eq!(step.omen_ids(), [Some(id), None]);
                model.apply(&mut rolled, &step, &mut rng);
                let groups: Vec<_> = rolled.slots.iter().map(|s| s.group).collect();
                assert_eq!(groups, (0..4).filter(|&group| group != removed).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn whittling_chaos_replaces_the_lowest_level_unfractured_mod() {
        let (model, state) = omen_fixture();
        let mut rng = Rng(74);
        for _ in 0..16 {
            let mut rolled = state.clone();
            let step = Step::Chaos { tier: Tier::Normal, whittling: true, side: None };
            assert_eq!(step.omen_ids(), [None, Some("omen-of-whittling")]);
            model.apply(&mut rolled, &step, &mut rng);
            assert_eq!(rolled.slots.len(), 4);
            assert!(rolled.slots.iter().map(|s| s.group).take(3).eq([1, 2, 3]));
            assert!(rolled.slots[3].group >= 4);
        }
    }

    #[test]
    fn omen_report_limits_strategies_and_uses_only_the_named_quote() {
        let mut d = sample("RARE", json!([
            { "type": "Prefix", "group": "WeakPrefix", "level": 10, "value": -10.0 },
            { "type": "Suffix", "group": "WeakSuffix", "level": 20, "value": -10.0 }
        ]));
        let mut opts = Options::default();
        opts.rates.extend([
            ("chaos".into(), 1.0),
            ("annul".into(), 1.0),
            ("omen-of-dextral-exaltation".into(), 30.0),
            ("omen-of-sinistral-annulment".into(), 2.0),
            ("omen-of-dextral-annulment".into(), 100.0),
            ("omen-of-greater-exaltation".into(), 100.0),
        ]);
        let r = analyze(&d, &opts);
        let omens: Vec<_> = r.strategies.iter().filter(|s| s.steps[0].starts_with("Presságio")).collect();
        assert_eq!(omens.len(), 3);
        assert!(omens.iter().all(|s| !s.unpriced_omen));
        assert_eq!(omens[0].id, "annul-exalt-prefixo");
        assert_eq!(omens[0].cost_ex, 4.0);
        assert!(omens.iter().any(|s| s.id == "exalt-greater-omen"));

        opts.rates.retain(|id, _| !id.starts_with("omen-"));
        let r = analyze(&d, &opts);
        let omens: Vec<_> = r.strategies.iter().filter(|s| s.unpriced_omen).collect();
        assert_eq!(omens.len(), 3);
        assert!(omens.iter().all(|s| s.cost_to_finish_ex.is_none()));
        assert!(omens.windows(2).all(|pair| pair[0].expected_delta >= pair[1].expected_delta));

        // Three open slots still cannot accommodate the greater omen if only one family can roll.
        d.pool.retain(|m| m.group == "MS");
        let r = analyze(&d, &opts);
        assert!(r.strategies.iter().all(|s| !matches!(s.id.as_str(), "exalt-greater-omen" | "exalt-side")));
    }

    #[test]
    fn empty_lua_tables_become_lists() {
        let d = sample("RARE", json!({}));
        assert!(d.affixes.is_empty());
        assert!(d.essences.is_empty());
    }

    #[test]
    fn jewels_use_two_affixes_per_side_at_rare_rarity() {
        let mut d = sample("NORMAL", json!([]));
        d.item.item_type = "Jewel".into();
        d.pool.push(serde_json::from_value(pool_mod("Armour", "Prefix", "Armour", 1, 30, 5.0)).unwrap());
        let r = analyze(&d, &Options::default());
        assert_eq!((r.open_prefixes, r.open_suffixes), (0, 0));
        assert_eq!(r.ideal_score - r.empty_score, 19.0);
        let plan = &r.strategies[0];
        assert!(plan.steps.last().unwrap().starts_with("1× Orbe Exaltado"));
        assert!(plan.cost_ex < 4.0);
        assert!(plan.p90 <= r.ideal_score);

        let mut d = sample("RARE", json!([
            { "type": "Prefix", "group": "MS" }, { "type": "Prefix", "group": "Life" },
            { "type": "Suffix", "group": "Fire" }, { "type": "Suffix", "group": "Cold" }
        ]));
        d.item.item_type = "Jewel".into();
        let r = analyze(&d, &Options::default());
        assert_eq!((r.open_prefixes, r.open_suffixes), (0, 0));
        assert!(r.strategies.iter().all(|s| !s.id.starts_with("exalt") && !s.id.starts_with("fill")));
    }

    #[test]
    fn essence_routes_follow_currency_ids() {
        let mut d = sample("MAGIC", json!([{ "type": "Suffix", "group": "Fire" }]));
        d.essences = serde_json::from_value(json!([
            { "name": "Essence of Hysteria", "currencyId": "Metadata/Items/Currency/CurrencyCorruptedEssenceHysteria",
              "modId": "Hysteria", "type": "Prefix", "group": "Hysteria", "value": 10.0 },
            { "name": "Nome traduzido", "currencyId": "Metadata/Items/Currency/CurrencyGreaterEssenceLife",
              "modId": "Life3", "type": "Prefix", "group": "Life", "value": 4.0 }
        ])).unwrap();
        for rarity in ["NORMAL", "MAGIC", "RARE"] {
            d.item.rarity = rarity.into();
            let r = analyze(&d, &Options::default());
            let essence = r.strategies.iter().find(|s| s.id.starts_with(if rarity == "RARE" { "pess-" } else { "ess-" })).unwrap();
            let expected = if rarity == "RARE" { "Essence of Hysteria" } else { "Nome traduzido" };
            assert!(essence.steps.iter().any(|s| s == expected));
            assert_eq!(r.strategies.iter().filter(|s| s.id.contains("ess-")).count(), 1);
        }
    }

    #[test]
    fn unidentified_items_need_identification_before_crafting() {
        let mut d = sample("RARE", json!([]));
        d.item.unidentified = true;
        let r = analyze(&d, &Options::default());
        assert_eq!((r.open_prefixes, r.open_suffixes), (0, 0));
        assert!(r.strategies.is_empty() && r.targets.is_empty() && !r.promising);
        assert!(r.verdict.starts_with("Identifique"));
    }

    #[test]
    fn regal_fill_charges_for_actual_exalts_after_regal() {
        let mut d = sample("NORMAL", json!([]));
        d.pool.push(serde_json::from_value(pool_mod("Armour", "Prefix", "Armour", 1, 30, 5.0)).unwrap());
        let opts = Options::default();
        let r = analyze(&d, &opts);
        let plan = &r.strategies[0];
        assert!(plan.steps.last().unwrap().starts_with("3× Orbe Exaltado"));
        let expected = opts.rates["transmute"] + opts.rates["aug"] + opts.rates["regal"] + 3.0 * opts.rates["exalted"];
        assert!((plan.cost_ex - expected).abs() < 1e-9);
    }

    #[test]
    fn chaos_level_requirement_follows_remaining_affixes() {
        let mut d = sample("RARE", json!([{ "type": "Prefix", "group": "MS", "level": 75 }]));
        d.item.level_req = 60;
        d.item.rune_level_req = 25;
        d.pool.retain(|m| m.level <= 10);
        let r = analyze(&d, &Options::default());
        let chaos = r.strategies.iter().find(|s| s.id == "chaos").unwrap();
        assert_eq!((chaos.max_level_req, chaos.p_level_risk), (25, Some(0.0)));

        d.affixes[0].fractured = true;
        let r = analyze(&d, &Options::default());
        let chaos = r.strategies.iter().find(|s| s.id == "chaos").unwrap();
        assert_eq!((chaos.max_level_req, chaos.p_level_risk), (60, Some(1.0)));
    }

    #[test]
    fn unknown_affix_level_preserves_requirement_until_removed() {
        let mut d = sample("RARE", json!([{
            "type": "Prefix", "group": "Life", "value": 1.0, "roll": 0.1, "perfectRollValue": 2.0
        }]));
        d.item.level_req = 57;
        d.char_level = Some(50);
        d.pool.retain(|m| m.level <= 10);

        let r = analyze(&d, &Options::default());
        for id in ["divine", "exalt-Normal"] {
            let strategy = r.strategies.iter().find(|s| s.id == id).unwrap();
            assert_eq!((strategy.max_level_req, strategy.p_level_risk), (57, Some(1.0)));
        }
        let chaos = r.strategies.iter().find(|s| s.id == "chaos").unwrap();
        assert_eq!((chaos.max_level_req, chaos.p_level_risk), (20, Some(0.0)));

        d.affixes[0].fractured = true;
        let r = analyze(&d, &Options::default());
        let chaos = r.strategies.iter().find(|s| s.id == "chaos").unwrap();
        assert_eq!((chaos.max_level_req, chaos.p_level_risk), (57, Some(1.0)));
    }

    #[test]
    fn exalt_targets_require_an_applicable_currency_and_positive_odds() {
        let mut d = sample("RARE", json!([
            { "type": "Prefix", "group": "Existing1" }, { "type": "Prefix", "group": "Existing2" },
            { "type": "Prefix", "group": "Existing3" }
        ]));
        d.pool.iter_mut().find(|m| m.mod_id == "Fire").unwrap().weight = 0.0;
        let r = analyze(&d, &Options::default());
        assert_eq!(r.targets.len(), 1);
        assert_eq!(r.targets[0].mod_id, "Cold");
        assert!(r.tips.iter().any(|tip| tip.kind == "target" && tip.title.ends_with("Cold")));

        for (corrupted, mirrored, sanctified) in [(true, false, false), (false, true, false), (false, false, true)] {
            d.item.corrupted = corrupted;
            d.item.mirrored = mirrored;
            d.item.sanctified = sanctified;
            assert!(analyze(&d, &Options::default()).targets.is_empty());
        }
        d.item.sanctified = false;
        d.item.rarity = "MAGIC".into();
        d.affixes.truncate(1);
        assert!(analyze(&d, &Options::default()).targets.is_empty());
    }

    #[test]
    fn finish_cost_adds_priced_bases_only_for_independent_attempts() {
        let d = sample("RARE", json!([{
            "type": "Prefix", "group": "Life", "value": 1.0, "roll": 0.1, "perfectRollValue": 10.0
        }]));
        let mut opts = Options::default();
        opts.excellent_fraction = 0.5;
        let r = analyze(&d, &opts);
        let exalt = r.strategies.iter().find(|s| s.id == "exalt-Normal").unwrap();
        assert!(exalt.cost_to_finish_ex.is_some() && exalt.total_to_finish_ex.is_none());
        assert_eq!(exalt.replacement_base_ex, None);

        opts.rates.insert("base:rare:lizardscale-boots:80".into(), 12.0);
        let r = analyze(&d, &opts);
        let exalt = r.strategies.iter().find(|s| s.id == "exalt-Normal").unwrap();
        assert!(exalt.p_excellent > 0.0 && exalt.p_excellent < 1.0);
        let currency = exalt.cost_to_finish_ex.unwrap();
        assert_eq!(exalt.total_to_finish_ex, Some(currency + 12.0 * (1.0 / exalt.p_excellent - 1.0)));
        assert_eq!(exalt.replacement_base_ex, Some(12.0));
        let divine = r.strategies.iter().find(|s| s.id == "divine").unwrap();
        assert!(divine.cost_to_finish_ex.is_some());
        assert_eq!(divine.cost_to_finish_ex, divine.total_to_finish_ex);
        assert_eq!(divine.replacement_base_ex, Some(0.0));
    }

    #[test]
    fn exalt_odds_follow_weights() {
        // Rare with one life prefix: exalt can roll MS (2 tiers), Fire, Cold, Str, Light.
        let d = sample("RARE", json!([{ "type": "Prefix", "group": "Life", "level": 1, "value": 1.0, "lines": [] }]));
        let r = analyze(&d, &Options::default());
        let ex = r.strategies.iter().find(|s| s.id == "exalt-Normal").unwrap();
        // 6 candidates of equal weight; MS tiers (2/6) and Fire/Cold (2/6) improve the item.
        assert!((ex.p_improve - 4.0 / 6.0).abs() < 0.04, "{}", ex.p_improve);
        // Perfect exalt: floor 50 → only Speed3 (65) and the families whose top is below 50
        // (Fire, Cold, Str, Light at their best tier). 5 candidates, 3 improve.
        let pe = r.strategies.iter().find(|s| s.id == "exalt-Perfect").unwrap();
        assert!((pe.p_improve - 3.0 / 5.0).abs() < 0.04, "{}", pe.p_improve);
        // Speed3 is level 65 → requires level 52 > character 40.
        assert!(pe.p_level_risk.unwrap() > 0.15);
        let t = r.targets.iter().find(|t| t.mod_id.starts_with("Speed")).unwrap();
        assert!((t.p_exalt - 1.0 / 6.0).abs() < 1e-9, "{}", t.p_exalt);
    }

    #[test]
    fn fractured_mods_survive_chaos() {
        let d = sample(
            "RARE",
            json!([
                { "type": "Prefix", "group": "MS", "level": 65, "value": 10.0, "fractured": true, "lines": [] },
                { "type": "Prefix", "group": "Life", "level": 60, "value": 3.0, "lines": [] },
                { "type": "Suffix", "group": "Fire", "level": 30, "value": 2.0, "lines": [] }
            ]),
        );
        let r = analyze(&d, &Options::default());
        let c = r.strategies.iter().find(|s| s.id == "chaos").unwrap();
        // The worst case loses Life (3) or Fire (2) and adds a zero: score never drops below 10 + empty.
        assert!(c.p10 >= r.empty_score + 10.0 - 1e-9);
    }

    /// Needs LuaJIT and lua-utf8; run with `cargo test -- --include-ignored`.
    #[tokio::test]
    #[ignore]
    async fn engine_reads_and_values_real_items() {
        use crate::engine::{Engine, EngineConfig};
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        for (name, text) in [
            ("boots", include_str!("../../../fixtures/items/boots-advanced.txt")),
            ("boots-plain", include_str!("../../../fixtures/items/boots-plain.txt")),
            ("gloves", include_str!("../../../fixtures/items/gloves-en-translated.txt")),
        ] {
            let raw = engine.call("craft_analyze", json!({ "text": text })).await.unwrap();
            let data: EngineItem = serde_json::from_value(raw.clone()).unwrap();
            assert!(data.affixes.iter().all(|a| a.mod_id.is_some()), "{name}: unresolved mod");
            let r = analyze(&data, &Options::default());
            // UO_DUMP_DIR=dir writes what the UI receives, for previews.
            if let Some(dir) = std::env::var_os("UO_DUMP_DIR") {
                let out = json!({ "lang": "en", "source": text, "text": text, "missing": [], "engine": raw, "report": r });
                std::fs::write(std::path::Path::new(&dir).join(format!("{name}.json")), out.to_string()).unwrap();
            }
            eprintln!("== {name}: grade {:.0} verdict {} ({})", r.grade, r.verdict, r.verdict_kind);
            for s in &r.strategies {
                eprintln!(
                    "  {:<45} cost {:>6.1} improve {:>4.0}% exc {:>4.0}% worse {:>4.0}% Δ {:>6.2} lvl {}",
                    s.title, s.cost_ex, 100.0 * s.p_improve, 100.0 * s.p_excellent, 100.0 * s.p_worse, s.expected_delta, s.max_level_req
                );
            }
            for t in &r.targets {
                eprintln!("  target {} v{:.2} {:.1}% / {:.1}% / {:.1}%", t.text, t.value, 100.0 * t.p_exalt, 100.0 * t.p_greater, 100.0 * t.p_perfect);
            }
            for t in &r.tips {
                eprintln!("  tip [{}] {} — {}", t.kind, t.title, t.detail);
            }
        }
    }

    #[test]
    fn corrupted_items_get_no_plans() {
        let mut d = sample("RARE", json!([]));
        d.item.corrupted = true;
        let r = analyze(&d, &Options::default());
        assert!(r.strategies.is_empty());
        assert!(r.verdict.contains("corrompido"));
    }
}
