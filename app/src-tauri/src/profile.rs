//! What the imported build relies on, read once from Path of Building (`build_profile` in
//! `engine/bridge.lua`). The waystone check and the vendor search both start from here.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildProfile {
    #[serde(default)]
    pub class_name: Option<String>,
    #[serde(default)]
    pub level: Option<f64>,
    #[serde(default)]
    pub main_skill: Option<String>,
    /// PoB skill types of the main skill ("Attack", "Spell", "Projectile", "Lightning"...).
    #[serde(default)]
    pub skill_types: Vec<String>,
    /// Average hit of the main skill by damage type ("Physical", "Fire"...).
    #[serde(default)]
    pub damage: HashMap<String, f64>,
    #[serde(default)]
    pub uses_curses: bool,
    /// Numbers straight from PoB's output (`PROFILE_KEYS` in the bridge).
    #[serde(default)]
    pub stats: HashMap<String, f64>,
    /// Elemental resistance penalty the numbers were calculated with (0 in act 1 ... -60 in
    /// maps). Missing means -60.
    #[serde(default)]
    pub resistance_penalty: Option<f64>,
}

pub const ELEMENTS: [(&str, &str); 3] = [("Fire", "fogo"), ("Cold", "frio"), ("Lightning", "raio")];

impl BuildProfile {
    pub fn from_value(v: &Value) -> Self {
        serde_json::from_value(v.clone()).unwrap_or_default()
    }

    pub fn stat(&self, key: &str) -> f64 {
        self.stats.get(key).copied().unwrap_or(0.0)
    }

    pub fn has_type(&self, t: &str) -> bool {
        self.skill_types.iter().any(|x| x == t)
    }

    pub fn is_attack(&self) -> bool {
        self.has_type("Attack")
    }
    pub fn is_spell(&self) -> bool {
        self.has_type("Spell")
    }
    pub fn is_minion(&self) -> bool {
        self.has_type("Minion") || self.has_type("CreatesMinion")
    }
    pub fn is_melee(&self) -> bool {
        self.has_type("Melee")
    }
    pub fn is_projectile(&self) -> bool {
        self.has_type("Projectile")
    }

    /// Share (0..1) of the main skill's hit that is of this damage type.
    pub fn damage_share(&self, kind: &str) -> f64 {
        let total: f64 = self.damage.values().filter(|v| **v > 0.0).sum();
        if total <= 0.0 {
            // No hit numbers (minions, damage over time): go by the skill's tags.
            return if self.has_type(kind) { 1.0 } else { 0.0 };
        }
        self.damage.get(kind).copied().unwrap_or(0.0).max(0.0) / total
    }

    /// Share of the main element dealt, e.g. ("Lightning", 0.86).
    pub fn main_damage(&self) -> Option<(&'static str, f64)> {
        ["Physical", "Fire", "Cold", "Lightning", "Chaos"]
            .into_iter()
            .map(|k| (k, self.damage_share(k)))
            .filter(|(_, s)| *s > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn elemental_share(&self) -> f64 {
        ["Fire", "Cold", "Lightning"].iter().map(|k| self.damage_share(k)).sum()
    }

    /// Damage over time from ailments as a share of all the damage.
    /// PoB's `CombinedDPS` (and so `FullDPS`) already adds the ailments' DPS to the hits
    /// (`CalcOffence.lua`, `TotalDotDPS`), so the share is the ailments over that total; adding
    /// them again made a build with 35% of its damage in poison look like 26%.
    pub fn ailment_share(&self) -> f64 {
        let dot = self.stat("IgniteDPS") + self.stat("PoisonDPS") + self.stat("BleedDPS");
        let total = self.stat("CombinedDPS").max(self.stat("FullDPS"));
        if dot <= 0.0 { 0.0 } else { (dot / total.max(dot).max(1.0)).min(1.0) }
    }

    /// Energy shield is the main pool.
    pub fn es_based(&self) -> bool {
        self.stat("EnergyShield") > self.stat("Life")
    }

    /// Life regeneration per second as a share of the pool. Leech and energy shield recharge
    /// are not regeneration: a "cannot regenerate" map leaves them alone.
    pub fn regen_share(&self) -> f64 {
        let pool = (self.stat("Life") + self.stat("EnergyShield")).max(1.0);
        self.stat("LifeRegenRecovery") / pool
    }

    /// Recovery per second (regeneration, leech, shield recharge) as a share of the pool.
    pub fn recovery_share(&self) -> f64 {
        let pool = (self.stat("Life") + self.stat("EnergyShield")).max(1.0);
        let rec = self.stat("LifeRegenRecovery") + self.stat("LifeLeechGainRate") + self.stat("EnergyShieldRecharge") * 0.3;
        rec / pool
    }

    /// Resistance above the cap (how much a curse or penetration can take before it hurts).
    pub fn overcap(&self, element: &str) -> f64 {
        self.stat(&format!("{element}ResistOverCap"))
    }

    pub fn missing_res(&self, element: &str) -> f64 {
        self.stat(&format!("Missing{element}Resist")).max(0.0)
    }

    /// How much more resistance the character loses in maps than in the numbers: a build
    /// still in the campaign is calculated with its act's penalty, maps take the full -60%.
    pub fn maps_penalty_shift(&self) -> f64 {
        (self.resistance_penalty.unwrap_or(-60.0) + 60.0).max(0.0)
    }

    /// Resistance missing to the cap inside a map (waystones).
    pub fn missing_res_in_maps(&self, element: &str) -> f64 {
        (self.missing_res(element) - self.overcap(element) + self.maps_penalty_shift()).max(0.0)
    }

    /// Resistance above the cap inside a map (waystones).
    pub fn overcap_in_maps(&self, element: &str) -> f64 {
        (self.overcap(element) - self.missing_res(element) - self.maps_penalty_shift()).max(0.0)
    }

    pub fn crit_based(&self) -> bool {
        self.stat("CritChance") >= 30.0
    }

    pub fn armour_based(&self) -> bool {
        let a = self.stat("Armour");
        a > self.stat("Evasion") && a > self.stat("Life") * 0.5
    }

    pub fn evasion_based(&self) -> bool {
        let e = self.stat("Evasion");
        e > self.stat("Armour") && e > self.stat("Life") * 0.5
    }

    /// Mana is spent faster than it comes back on its own.
    pub fn mana_hungry(&self) -> bool {
        self.stat("ManaPerSecondCost") > self.stat("ManaRegenRecovery") * 1.5
    }

    /// Identificador da build para a triagem: o rótulo mais um hash curto (FNV-1a) do que os
    /// vereditos leem (números do PoB arredondados, tipos e dano da habilidade, penalidade).
    /// Duas builds com o mesmo rótulo mas perfis diferentes não se misturam.
    pub fn fingerprint(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |s: &str| {
            for b in s.bytes().chain(std::iter::once(0u8)) {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let mut stats: Vec<_> = self.stats.iter().collect();
        stats.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in stats {
            feed(&format!("{k}={:.1}", v));
        }
        let mut damage: Vec<_> = self.damage.iter().collect();
        damage.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in damage {
            feed(&format!("d:{k}={:.0}", v));
        }
        let mut types = self.skill_types.clone();
        types.sort();
        feed(&types.join(","));
        feed(&format!("curses={}", self.uses_curses));
        feed(&format!("pen={:?}", self.resistance_penalty));
        format!("{}#{:08x}", self.label(), h & 0xffff_ffff)
    }

    /// Short description for screens: "Lightning Arrow (ataque, raio)".
    pub fn label(&self) -> String {
        let mut tags = Vec::new();
        if self.is_minion() {
            tags.push("lacaios");
        } else if self.is_attack() {
            tags.push("ataque");
        } else if self.is_spell() {
            tags.push("feitiço");
        }
        if let Some((k, s)) = self.main_damage() {
            if s >= 0.5 {
                tags.push(match k {
                    "Physical" => "físico",
                    "Fire" => "fogo",
                    "Cold" => "frio",
                    "Lightning" => "raio",
                    _ => "caos",
                });
            }
        }
        let skill = self.main_skill.clone().unwrap_or_else(|| "build importada".into());
        if tags.is_empty() { skill } else { format!("{skill} ({})", tags.join(", ")) }
    }
}

#[cfg(test)]
pub(crate) fn ranger() -> BuildProfile {
    BuildProfile::from_value(&serde_json::from_str(include_str!("../../../fixtures/profile-ranger.json")).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_example_build() {
        let p = ranger();
        assert!(p.is_attack() && p.is_projectile() && !p.is_spell());
        assert_eq!(p.main_damage().unwrap().0, "Lightning");
        assert!(p.elemental_share() > 0.8);
        assert_eq!(p.missing_res("Cold"), 65.0);
        assert!(!p.es_based());
        assert_eq!(p.label(), "Lightning Arrow (ataque, raio)");
    }

    /// A campaign character's numbers carry its act's penalty; a map takes the full -60%.
    #[test]
    fn waystones_use_the_maps_penalty() {
        let mut p = BuildProfile::default();
        p.stats.insert("MissingFireResist".into(), 0.0);
        p.stats.insert("FireResistOverCap".into(), 30.0);
        p.stats.insert("MissingColdResist".into(), 25.0);
        p.stats.insert("ColdResistOverCap".into(), 0.0);
        // Already calculated at -60%: nothing changes.
        assert_eq!(p.missing_res_in_maps("Fire"), 0.0);
        assert_eq!(p.overcap_in_maps("Fire"), 30.0);
        // Act 3 (-20%): 40% more is lost in maps.
        p.resistance_penalty = Some(-20.0);
        assert_eq!(p.missing_res_in_maps("Fire"), 10.0);
        assert_eq!(p.overcap_in_maps("Fire"), 0.0);
        assert_eq!(p.missing_res_in_maps("Cold"), 65.0);
        // The vendor search (still leveling) keeps the numbers as they are.
        assert_eq!(p.missing_res("Cold"), 25.0);
    }

    #[test]
    fn same_label_with_another_profile_gets_another_id() {
        let a = ranger();
        let mut b = ranger();
        assert_eq!(a.fingerprint(), b.fingerprint());
        b.stats.insert("LifeLeechRate".into(), 120.0);
        assert_eq!(a.label(), b.label());
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn ailments_are_already_inside_combined_dps() {
        // PoB's CombinedDPS of 1000 includes the 350 of poison: 35% of the damage.
        let mut p = BuildProfile::default();
        p.stats.insert("CombinedDPS".into(), 1000.0);
        p.stats.insert("PoisonDPS".into(), 350.0);
        assert!((p.ailment_share() - 0.35).abs() < 1e-9, "{}", p.ailment_share());
        p.stats.insert("PoisonDPS".into(), 0.0);
        assert_eq!(p.ailment_share(), 0.0);
    }

    #[test]
    fn leech_and_shield_recharge_are_not_regeneration() {
        let mut p = BuildProfile::default();
        p.stats.insert("Life".into(), 1000.0);
        p.stats.insert("LifeLeechGainRate".into(), 100.0);
        p.stats.insert("EnergyShieldRecharge".into(), 200.0);
        assert_eq!(p.regen_share(), 0.0);
        assert!(p.recovery_share() > 0.1);
        p.stats.insert("LifeRegenRecovery".into(), 30.0);
        assert!((p.regen_share() - 0.03).abs() < 1e-9);
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use crate::engine::{Engine, EngineConfig};
    use serde_json::json;

    /// The bridge's `build_profile` with the example build (also refreshes the fixture with
    /// UO_DUMP=1). Needs LuaJIT; run with `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn profile_from_pob() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        let v = engine.call("build_profile", json!({})).await.unwrap();
        let p = BuildProfile::from_value(&v);
        assert_eq!(p.main_skill.as_deref(), Some("Lightning Arrow"));
        assert!(p.is_attack());
        assert!(p.stat("Life") > 0.0);
        assert_eq!(p.main_damage().unwrap().0, "Lightning");
        if std::env::var("UO_DUMP").is_ok() {
            std::fs::write("../../fixtures/profile-ranger.json", serde_json::to_string_pretty(&v).unwrap()).unwrap();
        }
    }
}
