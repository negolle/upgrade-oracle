//! Cheap-upgrade alerts: a slow watch over the trade site for the imported build.
//!
//! Every few minutes it runs the same per-slot search as "Buscar upgrades" (PoB's query, the
//! cheapest listings first, each one simulated in the build) and keeps the listings that beat
//! what the player wears by a good margin for a small price. It is deliberately slow: one
//! search and one fetch per slot, a pause between slots, the whole round skipped while the
//! player is pricing items with the hotkey or running a full search, and everything stops
//! until the next round when the site answers with a rate limit. Nothing is bought or sent:
//! an alert only shows up in the item panel.

use crate::analysis::{Analysis, AnalysisOptions, Progress, Upgrade};
use crate::trade;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertOptions {
    pub enabled: bool,
    /// Slots to watch; empty = every slot of the build that can be searched.
    pub slots: Vec<String>,
    /// Most the player wants to pay, in exalted orbs.
    pub max_price_ex: f64,
    /// Smallest weighted gain worth an alert (% DPS × weight + % EHP × weight).
    pub min_gain: f64,
    /// Minutes between rounds.
    pub every_minutes: u64,
}

impl Default for AlertOptions {
    fn default() -> Self {
        Self { enabled: false, slots: Vec::new(), max_price_ex: 20.0, min_gain: 5.0, every_minutes: 15 }
    }
}

impl AlertOptions {
    /// Keeps the watch slow whatever was saved.
    pub fn clamped(mut self) -> Self {
        self.every_minutes = self.every_minutes.clamp(5, 120);
        self.max_price_ex = self.max_price_ex.max(0.1);
        self.min_gain = self.min_gain.max(0.5);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub upgrade: Upgrade,
    /// Unix seconds when it was first seen.
    pub found_at: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertsState {
    pub alerts: Vec<Alert>,
    /// "vigiando botas", "próxima rodada em 15 min", "limite do trade: volta na próxima rodada"...
    pub status: String,
    pub running: bool,
    pub last_round: Option<u64>,
}

impl AlertsState {
    fn expire(&mut self, now: u64) {
        self.alerts.retain(|a| now.saturating_sub(a.found_at) < ALERT_TTL_SECS);
    }
}

/// Seconds between two slots of a round: leaves room in the trade's limits for the hotkey.
pub const SLOT_PAUSE: Duration = Duration::from_secs(20);
/// A hotkey reading this recent makes the watch wait (the player is pricing things).
pub const QUIET_AFTER_READING: Duration = Duration::from_secs(30);
/// Alerts kept, best first.
const MAX_ALERTS: usize = 12;
/// An alert older than this is dropped: cheap good items sell fast, and without it the best
/// finds of the morning kept all the places and hid everything found later.
pub const ALERT_TTL_SECS: u64 = 2 * 60 * 60;

/// Is this listing worth an alert?
pub fn qualifies(u: &Upgrade, o: &AlertOptions) -> bool {
    match u.price_ex {
        Some(p) => u.gain >= o.min_gain && p <= o.max_price_ex && !u.unusable && !crate::analysis::breaks_requirements(&u.warnings),
        None => false,
    }
}

/// Watch state shared by the app: seen listings and current alerts.
#[derive(Default)]
pub struct Watch {
    pub state: Mutex<AlertsState>,
    seen: Mutex<HashSet<String>>,
}

impl Watch {
    pub fn snapshot(&self) -> AlertsState {
        let mut s = self.state.lock().unwrap();
        s.expire(now());
        s.clone()
    }

    pub fn set_status(&self, status: impl Into<String>, running: bool) {
        let mut s = self.state.lock().unwrap();
        s.status = status.into();
        s.running = running;
    }

    /// Adds the new qualifying listings; returns how many were new.
    pub fn offer(&self, found: Vec<Upgrade>, o: &AlertOptions, now: u64) -> usize {
        let mut seen = self.seen.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        s.expire(now);
        let mut new_ids = Vec::new();
        for u in found {
            if !qualifies(&u, o) || u.listing_id.is_empty() || !seen.insert(u.listing_id.clone()) {
                continue;
            }
            new_ids.push(u.listing_id.clone());
            s.alerts.push(Alert { upgrade: u, found_at: now });
        }
        s.alerts.sort_by(|a, b| b.upgrade.score.total_cmp(&a.upgrade.score));
        s.alerts.truncate(MAX_ALERTS);
        // A listing cut by the limit was never shown: it may alert later, when there is room.
        let mut added = 0;
        for id in new_ids {
            if s.alerts.iter().any(|a| a.upgrade.listing_id == id) {
                added += 1;
            } else {
                seen.remove(&id);
            }
        }
        added
    }

    pub fn dismiss(&self, listing_id: &str) {
        self.state.lock().unwrap().alerts.retain(|a| a.upgrade.listing_id != listing_id);
    }

    pub fn apply_price_ceiling(&self, max_price_ex: f64) {
        self.state.lock().unwrap().alerts.retain(|a| a.upgrade.price_ex.is_some_and(|p| p <= max_price_ex));
    }

    /// A new build or league: old alerts and seen listings no longer apply.
    pub fn reset(&self) {
        self.seen.lock().unwrap().clear();
        let mut s = self.state.lock().unwrap();
        s.alerts.clear();
        s.last_round = None;
    }
}

/// Runs one slot of a round and returns the scored listings, or `Err(true)` when the trade site
/// asked to stop (the round ends there).
pub async fn watch_slot(analysis: &Analysis, slot: &str, opts: &AnalysisOptions) -> Result<Vec<Upgrade>, (bool, String)> {
    let found = Mutex::new(Vec::new());
    let emit = |p: Progress| {
        if let Progress::Result { upgrade } = p {
            found.lock().unwrap().push(*upgrade);
        }
    };
    // The watch never waits on the rate limit: it gives up the slot and tries next round.
    let waited = std::sync::atomic::AtomicBool::new(false);
    let on_wait = |d: Duration| {
        if d > Duration::from_secs(5) {
            waited.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    };
    match analysis.run_slot(slot, opts, &emit, &on_wait).await {
        Ok(()) => Ok(found.into_inner().unwrap()),
        Err(e) => {
            let stop = e.downcast_ref::<trade::StopAll>().is_some() || waited.into_inner();
            Err((stop, format!("{e:#}")))
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(id: &str, gain: f64, price: Option<f64>) -> Upgrade {
        Upgrade {
            slot: "Boots".into(),
            name: "x".into(),
            item_text: String::new(),
            price_amount: price.unwrap_or(0.0),
            price_currency: "exalted".into(),
            price_ex: price,
            dps_pct: gain,
            ehp_pct: 0.0,
            life: 0.0,
            energy_shield: 0.0,
            fire_res: 0.0,
            cold_res: 0.0,
            lightning_res: 0.0,
            chaos_res: 0.0,
            warnings: vec![],
            unusable: false,
            unsupported: vec![],
            tier: crate::trade::Tier::Cheap,
            score: price.map(|p| gain / p).unwrap_or(0.0),
            gain,
            trade_url: String::new(),
            listing_id: id.into(),
            whisper: None,
        }
    }

    #[test]
    fn keeps_new_cheap_good_listings_once() {
        let w = Watch::default();
        let start = now();
        let o = AlertOptions { enabled: true, max_price_ex: 10.0, min_gain: 5.0, ..Default::default() };
        let found = vec![
            up("a", 8.0, Some(3.0)),  // good and cheap
            up("b", 8.0, Some(50.0)), // too expensive
            up("c", 2.0, Some(1.0)),  // too small a gain
            up("d", 9.0, None),       // unknown currency
            up("e", 12.0, Some(2.0)), // best value
        ];
        assert_eq!(w.offer(found.clone(), &o, start), 2);
        let s = w.snapshot();
        assert_eq!(s.alerts.iter().map(|a| a.upgrade.listing_id.as_str()).collect::<Vec<_>>(), ["e", "a"]);
        // Seen once, never alerted again, even after dismissing.
        w.dismiss("e");
        assert_eq!(w.offer(found, &o, start + 1), 0);
        assert_eq!(w.snapshot().alerts.len(), 1);
        w.reset();
        assert!(w.snapshot().alerts.is_empty());
    }

    #[test]
    fn old_alerts_make_room_for_new_ones() {
        let w = Watch::default();
        let start = now();
        let o = AlertOptions { enabled: true, max_price_ex: 100.0, min_gain: 1.0, ..Default::default() };
        // Twelve great finds in the morning fill every place.
        let morning: Vec<Upgrade> = (0..12).map(|i| up(&format!("m{i}"), 50.0, Some(1.0))).collect();
        assert_eq!(w.offer(morning, &o, start), 12);
        // An hour later a smaller one doesn't fit: not shown, and not marked as seen either.
        assert_eq!(w.offer(vec![up("a", 6.0, Some(1.0))], &o, start + 3600), 0);
        assert!(w.snapshot().alerts.iter().all(|a| a.upgrade.listing_id != "a"));
        // Three hours later the old ones are gone and the same listing alerts.
        assert_eq!(w.offer(vec![up("a", 6.0, Some(1.0))], &o, start + 3 * 3600), 1);
        let ids: Vec<String> = w.snapshot().alerts.iter().map(|a| a.upgrade.listing_id.clone()).collect();
        assert_eq!(ids, ["a"]);
    }

    #[test]
    fn snapshot_expires_alerts_with_watch_off() {
        let w = Watch::default();
        let opts = AlertOptions::default();
        let start = now();
        w.offer(vec![up("fresh", 10.0, Some(1.0))], &opts, start - 60);
        w.offer(vec![up("expired", 10.0, Some(1.0))], &opts, start - ALERT_TTL_SECS);
        let snapshot = w.snapshot();
        assert!(!snapshot.running);
        assert_eq!(snapshot.alerts.len(), 1);
        assert_eq!(snapshot.alerts[0].upgrade.listing_id, "fresh");
    }

    #[test]
    fn lower_price_ceiling_removes_expensive_alerts() {
        let w = Watch::default();
        let opts = AlertOptions::default();
        w.offer(vec![up("at-ceiling", 10.0, Some(4.0)), up("above", 10.0, Some(5.0))], &opts, now());
        w.apply_price_ceiling(4.0);
        let snapshot = w.snapshot();
        assert_eq!(snapshot.alerts.len(), 1);
        assert_eq!(snapshot.alerts[0].upgrade.listing_id, "at-ceiling");
    }

    #[test]
    fn missing_attributes_never_alert() {
        let o = AlertOptions::default();
        let mut u = up("a", 20.0, Some(1.0));
        assert!(qualifies(&u, &o));
        u.warnings.push("falta força para os requisitos".into());
        assert!(!qualifies(&u, &o));
    }

    #[test]
    fn options_stay_slow() {
        let o = AlertOptions { every_minutes: 1, ..Default::default() }.clamped();
        assert_eq!(o.every_minutes, 5);
    }
}
