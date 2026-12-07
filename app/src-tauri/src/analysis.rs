//! The upgrade search: for each slot, ask PoB for the trade query, search the trade site,
//! convert the listings back into PoB items, simulate each swap and score it.

use crate::engine::Engine;
use crate::trade::{self, TradeClient};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisOptions {
    pub league: String,
    pub slots: Vec<String>,
    /// Weight of 1% DPS in the score.
    pub dps_weight: f64,
    /// Weight of 1% effective hit pool in the score.
    pub ehp_weight: f64,
    /// Anúncios por grupo, baixados em lotes de até dez.
    #[serde(default = "default_listings_per_slot")]
    pub listings_per_slot: usize,
    /// Value of each currency in exalted orbs.
    pub rates: HashMap<String, f64>,
    /// Teto por anúncio em exalts, aplicado antes da simulação.
    #[serde(default)]
    pub max_price_ex: Option<f64>,
    #[serde(default)]
    pub defense_targets: Option<DefenseTargets>,
    #[serde(default)]
    pub min_gain: f64,
}

fn default_listings_per_slot() -> usize {
    40
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemRequirements {
    pub level: u32,
    pub str: u32,
    pub dex: u32,
    pub int: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upgrade {
    pub slot: String,
    pub name: String,
    pub item_text: String,
    pub price_amount: f64,
    pub price_currency: String,
    /// Price in exalted orbs, when the currency is known.
    pub price_ex: Option<f64>,
    pub dps_pct: f64,
    pub ehp_pct: f64,
    pub life: f64,
    pub energy_shield: f64,
    pub fire_res: f64,
    pub cold_res: f64,
    pub lightning_res: f64,
    pub chaos_res: f64,
    pub chaos_res_over_cap: f64,
    pub attribute_margin_delta: [f64; 3],
    pub movement_speed: Option<f64>,
    pub swap_stats: std::collections::BTreeMap<&'static str, [f64; 2]>,
    pub requirements: Option<ItemRequirements>,
    pub warnings: Vec<String>,
    /// The build would stop meeting an attribute requirement: in the game that item or gem
    /// stops working, so the gain PoB shows is not real.
    pub unusable: bool,
    /// Mod lines PoB could not read; their effect is not in the numbers (gain is a floor).
    pub unsupported: Vec<String>,
    /// Campo mantido para clientes que ainda leem a classificação da busca.
    pub tier: &'static str,
    /// Weighted gain (in "percent points") per exalt.
    pub score: f64,
    pub gain: f64,
    pub trade_url: String,
    /// Trade listing id (the same item listed again keeps it).
    pub listing_id: String,
    /// Message for the seller, to paste in the game's chat.
    pub whisper: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum Progress {
    Slot { slot: String, message: String },
    RestartSlots { slots: Vec<String> },
    Waiting { seconds: u64 },
    Result { upgrade: Box<Upgrade> },
    SlotDone { slot: String, found: usize, checked: usize, message: String, cached: bool },
    SlotError { slot: String, message: String },
    /// O trade tratou a sessão como deslogada: o resto da análise usa a busca simples.
    SessionLost,
    Done,
}

const CACHE_TTL: Duration = Duration::from_secs(180);
const CACHE_CAPACITY: usize = 32;

struct CachedGroup {
    options: AnalysisOptions,
    session: u64,
    logged_in: bool,
    started: Instant,
    listings: GroupListings,
    completed: Option<(usize, Vec<Progress>)>,
}

#[derive(Default)]
pub(crate) struct SearchCache(VecDeque<CachedGroup>);

impl SearchCache {
    fn take(&mut self, options: &AnalysisOptions, session: u64, logged_in: bool, now: Instant) -> Option<CachedGroup> {
        let index = self.0.iter().position(|entry| {
            entry.options == *options && entry.session == session && entry.logged_in == logged_in
                && now.duration_since(entry.started) < CACHE_TTL
        })?;
        self.0.remove(index)
    }

    pub(crate) fn invalidate_slots(&mut self, slots: &[String]) {
        self.0.retain(|entry| !entry.options.slots.iter().any(|slot| slots.contains(slot)));
    }

    fn insert(&mut self, entry: CachedGroup, now: Instant) {
        if entry.listings.fallback.lost.load(Ordering::SeqCst) {
            return;
        }
        self.0.retain(|old| {
            now.duration_since(old.started) < CACHE_TTL && old.session == entry.session
                && (old.options != entry.options || old.logged_in != entry.logged_in)
        });
        if now.duration_since(entry.started) < CACHE_TTL {
            self.0.push_back(entry);
        }
        if self.0.len() > CACHE_CAPACITY {
            self.0.pop_front();
        }
    }
}

#[derive(Default)]
struct GroupListings {
    strict: Option<trade::SearchResult>,
    relaxed: Option<trade::SearchResult>,
    fallback: SearchFallback,
    // Cada lote guarda o número de IDs pedidos, mesmo se alguns anúncios já tiverem saído do trade.
    batches: Vec<(usize, String)>,
}

/// Exchange values in exalted orbs when no price list loads (poe.ninja, Forbidden Rites,
/// 6 Dec 2026). The old table had chaos at 10 ex and annulment at 3: in PoE2 a chaos orb is
/// worth about 30 exalts and an annulment about 200, so listings in those were mispriced.
pub fn default_rates() -> HashMap<String, f64> {
    [
        ("exalted", 1.0),
        ("chaos", 31.5),
        ("divine", 383.0),
        ("regal", 1.8),
        ("alch", 2.7),
        ("aug", 0.1),
        ("transmute", 0.4),
        ("vaal", 5.7),
        ("annul", 209.0),
        ("mirror", 3_000_000.0),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

fn num(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(0.0)
}

fn pct(diff: f64, base: f64) -> f64 {
    if base.abs() < f64::EPSILON { 0.0 } else { 100.0 * diff / base }
}

/// The resistance cap of the build: what it has plus what it misses to the maximum
/// (75% unless something raises it). PoB's `FireResist` is already capped.
fn res_cap(stats: &Value, key: &str) -> f64 {
    match stats.get(format!("Missing{key}")).and_then(Value::as_f64) {
        Some(missing) => num(stats, key) + missing,
        None => 75.0,
    }
}

/// The DPS stat to compare: Full DPS when some skill is in it, else the main skill's.
pub fn dps_key(base: &Value) -> &'static str {
    if num(base, "FullDPS") > 0.0 { "FullDPS" } else { "CombinedDPS" }
}

fn swap_stats(base: &Value, after: &Value) -> std::collections::BTreeMap<&'static str, [f64; 2]> {
    let mut stats = std::collections::BTreeMap::new();
    for (label, key) in [("DPS", dps_key(base))].into_iter().chain([
        "TotalEHP", "Life", "EnergyShield", "Spirit", "EffectiveMovementSpeedMod",
        "FireResist", "ColdResist", "LightningResist", "ChaosResist",
        "FireResistOverCap", "ColdResistOverCap", "LightningResistOverCap", "ChaosResistOverCap",
    ].map(|key| (key, key))) {
        if let Some((before, after)) = base[key].as_f64().zip(after[key].as_f64()) {
            stats.insert(label, [before, after]);
        }
    }
    stats
}

/// Scores one simulated swap. `base` and `stats` are PoB outputs before/after.
pub fn score_swap(base: &Value, stats: &Value, opts: &AnalysisOptions, price_ex: Option<f64>) -> (f64, f64, Vec<String>) {
    let dps_key = dps_key(base);
    let dps_pct = pct(num(stats, dps_key) - num(base, dps_key), num(base, dps_key));
    let ehp_pct = pct(num(stats, "TotalEHP") - num(base, "TotalEHP"), num(base, "TotalEHP"));
    let gain = dps_pct * opts.dps_weight + ehp_pct * opts.ehp_weight;

    let mut warnings = Vec::new();
    for (key, label) in [("FireResist", "fogo"), ("ColdResist", "frio"), ("LightningResist", "raio")] {
        let (b, n) = (num(base, key), num(stats, key));
        if n < res_cap(base, key) && n < b - 0.5 {
            warnings.push(format!("resistência de {label} cai para {n:.0}%"));
        }
    }
    for (missing, label) in attribute_deficits(base, stats).into_iter().zip(["força", "destreza", "inteligência"]) {
        if missing > 0.0 {
            warnings.push(format!(
                "falta {missing:.0} de {label} para os requisitos: pegue em outro item ou na árvore, senão um item ou gema para de funcionar"
            ));
        }
    }
    let score = match price_ex {
        Some(p) => gain / p.max(0.1),
        None => 0.0,
    };
    (gain, score, warnings)
}

// Ordem compartilhada com o plano de compra: força, destreza, inteligência.
fn attribute_margins(stats: &Value) -> [f64; 3] {
    [("Str", "ReqStr"), ("Dex", "ReqDex"), ("Int", "ReqInt")]
        .map(|(have, req)| num(stats, have) - num(stats, req))
}

fn attribute_deficits(base: &Value, stats: &Value) -> [f64; 3] {
    let before = attribute_margins(base);
    let after = attribute_margins(stats);
    // Uma build que já tinha um déficit só falha se ele aumentar.
    std::array::from_fn(|i| {
        let missing = -after[i];
        if missing > (-before[i]).max(0.0) + 0.5 { missing } else { 0.0 }
    })
}

#[derive(Default)]
struct ListingProgress<'a> {
    checked: HashMap<&'a str, usize>,
    good: HashMap<&'a str, usize>,
}

/// A swap goes to the app when it gains with the current weights, or when it improves damage
/// or defence by some other weighting (the list is re-weighed live in the app).
pub fn worth_keeping(base: &Value, stats: &Value, gain: f64) -> bool {
    let dps_key = dps_key(base);
    let dps = pct(num(stats, dps_key) - num(base, dps_key), num(base, dps_key));
    let ehp = pct(num(stats, "TotalEHP") - num(base, "TotalEHP"), num(base, "TotalEHP"));
    gain > 0.0 || dps > 0.05 || ehp > 0.05
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseDefence {
    pub life: f64,
    pub energy_shield: f64,
    pub chaos_res: f64,
}

/// Metas e defesa de referência usadas pelo filtro da lista.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct DefenseTargets {
    goals: PurchaseDefence,
    base: PurchaseDefence,
}

/// Compra simulada no PoB com todas as peças equipadas ao mesmo tempo.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseSim {
    pub dps_pct: f64,
    pub ehp_pct: f64,
    /// Weighted like the list.
    pub gain: f64,
    pub life: f64,
    pub energy_shield: f64,
    pub fire_res: f64,
    pub cold_res: f64,
    pub lightning_res: f64,
    pub chaos_res: f64,
    pub base: PurchaseDefence,
    pub warnings: Vec<String>,
    pub attribute_deficits: [f64; 3],
    pub level_blocked_slots: Vec<String>,
    /// O conjunto viola um requisito de nível ou agrava um déficit de atributo.
    pub unusable: bool,
}

/// Scores PoB's `compare_set` answer with the list's weights.
pub fn purchase_sim(sim: &Value, dps_weight: f64, ehp_weight: f64) -> PurchaseSim {
    let (base, stats, d) = (&sim["base"], &sim["stats"], &sim["diff"]);
    let o = AnalysisOptions {
        league: String::new(),
        slots: vec![],
        dps_weight,
        ehp_weight,
        listings_per_slot: 0,
        rates: HashMap::new(),
        max_price_ex: None,
        defense_targets: None,
        min_gain: 0.0,
    };
    let (gain, _, warnings) = score_swap(base, stats, &o, None);
    let level_blocked_slots: Vec<String> = sim["levelBlockedSlots"].as_array().into_iter().flatten()
        .filter_map(|slot| slot.as_str().map(String::from)).collect();
    let key = dps_key(base);
    PurchaseSim {
        dps_pct: pct(num(d, key), num(base, key)),
        ehp_pct: pct(num(d, "TotalEHP"), num(base, "TotalEHP")),
        gain,
        life: num(d, "Life"),
        energy_shield: num(d, "EnergyShield"),
        fire_res: num(d, "FireResist"),
        cold_res: num(d, "ColdResist"),
        lightning_res: num(d, "LightningResist"),
        chaos_res: num(d, "ChaosResist"),
        base: PurchaseDefence {
            life: num(base, "Life"),
            energy_shield: num(base, "EnergyShield"),
            chaos_res: num(base, "ChaosResist"),
        },
        unusable: !level_blocked_slots.is_empty() || breaks_requirements(&warnings),
        attribute_deficits: attribute_deficits(base, stats),
        level_blocked_slots,
        warnings,
    }
}

/// True when a warning says the swap breaks an attribute requirement.
pub fn breaks_requirements(warnings: &[String]) -> bool {
    warnings.iter().any(|w| w.starts_with("falta"))
}

/// Starts a new PoB (with the player's build loaded) when the one in use has died.
pub type EngineSource =
    Arc<dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Arc<Engine>, String>> + Send>> + Send + Sync>;

pub struct Analysis {
    pub engine: std::sync::Mutex<Arc<Engine>>,
    pub trade: Arc<TradeClient>,
    pub cancel: Arc<AtomicBool>,
    /// How to get a working PoB again if it crashes in the middle of the search.
    pub restart: Option<EngineSource>,
}

impl Analysis {
    pub fn new(engine: Arc<Engine>, trade: Arc<TradeClient>, cancel: Arc<AtomicBool>, restart: Option<EngineSource>) -> Self {
        Self { engine: std::sync::Mutex::new(engine), trade, cancel, restart }
    }

    fn pob(&self) -> Arc<Engine> {
        self.engine.lock().unwrap().clone()
    }

    pub(crate) async fn run(
        &self, opts: AnalysisOptions, cache: &Mutex<SearchCache>, emit: impl Fn(Progress) + Send + Sync,
    ) -> Result<()> {
        let on_wait = |d: std::time::Duration| emit(Progress::Waiting { seconds: d.as_secs().max(1) });
        // Cada análise confere de novo se o trade aceita a sessão.
        self.trade.set_session_ignored(false);
        let mut groups: VecDeque<_> = search_groups(&opts.slots).into_iter().map(|slots| (slots, None)).collect();
        while let Some((mut group, mut need)) = groups.pop_front() {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            if let [first, second] = group.as_slice() {
                let first_need = self.slot_need(first).await.ok();
                let second_need = self.slot_need(second).await.ok();
                if !can_share_search(first_need.as_ref(), second_need.as_ref()) {
                    let second = group.pop().unwrap();
                    groups.push_front((vec![second], second_need));
                }
                need = first_need;
            }
            let logged_in = self.trade.effective_login();
            let mut result = self.run_cached_group(&group, need, &opts, logged_in, cache, &emit, &on_wait).await;
            // PoB crashed or hung on this slot: start it again (with the build) and redo the slot
            // once, instead of failing this and every slot after it.
            if result.is_err() && !self.pob().is_alive() && !self.cancel.load(Ordering::Relaxed) {
                if let Some(restart) = &self.restart {
                    for slot in &group {
                        emit(Progress::Slot { slot: slot.clone(), message: "o Path of Building caiu; reiniciando".into() });
                    }
                    match restart().await {
                        Ok(engine) => {
                            *self.engine.lock().unwrap() = engine;
                            emit(Progress::RestartSlots { slots: group.clone() });
                            result = self.run_cached_group(&group, None, &opts, self.trade.effective_login(), cache, &emit, &on_wait).await;
                        }
                        Err(e) => result = Err(anyhow::anyhow!("o Path of Building caiu e não reabriu: {e}")),
                    }
                }
            }
            if let Err(e) = result {
                // Stopped by the player: not an error of the slot.
                if e.downcast_ref::<trade::Cancelled>().is_some() {
                    // O slot parou na metade: marca como interrompido (nunca como concluído).
                    for slot in &group {
                        emit(Progress::SlotError { slot: slot.clone(), message: "busca cancelada".into() });
                    }
                    break;
                }
                let stop = e.downcast_ref::<trade::StopAll>().is_some();
                for slot in &group {
                    emit(Progress::SlotError { slot: slot.clone(), message: format!("{e:#}") });
                }
                if stop {
                    break;
                }
            }
        }
        Ok(())
    }

    async fn run_cached_group(
        &self,
        slots: &[String],
        need: Option<Value>,
        opts: &AnalysisOptions,
        logged_in: bool,
        cache: &Mutex<SearchCache>,
        emit: &(impl Fn(Progress) + Send + Sync),
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<()> {
        let now = Instant::now();
        let session = self.trade.session_revision();
        let limit = opts.listings_per_slot.clamp(1, 100);
        let mut options = opts.clone();
        options.slots = slots.to_vec();
        // A quantidade muda a amostra, sem alterar os critérios enviados ao trade.
        options.listings_per_slot = 0;
        let mut entry = cache.lock().unwrap().take(&options, session, logged_in, now)
            .unwrap_or(CachedGroup {
                options, session, logged_in, started: now, listings: GroupListings::default(), completed: None,
            });

        let marked = |event| {
            if matches!(event, Progress::SessionLost) && session == self.trade.session_revision() {
                self.trade.set_session_ignored(true);
            }
            emit(event);
        };
        let result = self.resume_group(slots, need, opts, limit, &mut entry, &marked, on_wait).await;
        if session == self.trade.session_revision() {
            cache.lock().unwrap().insert(entry, Instant::now());
        }
        result
    }

    async fn resume_group(
        &self, slots: &[String], need: Option<Value>, opts: &AnalysisOptions, limit: usize, entry: &mut CachedGroup,
        emit: &(impl Fn(Progress) + Send + Sync),
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(trade::Cancelled.into());
        }
        if let Some((_, events)) = entry.completed.as_ref().filter(|(count, _)| *count == limit) {
            for mut event in events.iter().cloned() {
                if let Progress::SlotDone { cached, .. } = &mut event {
                    *cached = true;
                }
                emit(event);
            }
            return Ok(());
        }
        let events = Mutex::new(Vec::new());
        let capture = |event: Progress| {
            if matches!(event, Progress::Result { .. } | Progress::SessionLost | Progress::SlotDone { .. }) {
                events.lock().unwrap().push(event.clone());
            }
            emit(event);
        };
        self.run_group(slots, need, opts, entry.logged_in, &mut entry.listings, true, &capture, on_wait).await?;
        entry.completed = Some((limit, events.into_inner().unwrap()));
        Ok(())
    }

    pub(crate) async fn run_slot(
        &self,
        slot: &str,
        opts: &AnalysisOptions,
        emit: &(impl Fn(Progress) + Send + Sync),
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<()> {
        let session = self.trade.session_revision();
        let marked = |event| {
            if matches!(event, Progress::SessionLost) && session == self.trade.session_revision() {
                self.trade.set_session_ignored(true);
            }
            emit(event);
        };
        self.run_group(&[slot.to_string()], None, opts, self.trade.effective_login(), &mut GroupListings::default(), false, &marked, on_wait).await
    }

    /// PoB's trade query for a slot, with the same weights as the score, so the search looks for
    /// what the list will rank.
    async fn trade_query(&self, slot: &str, opts: &AnalysisOptions) -> Result<Value> {
        let generated = self
            .pob()
            .call(
                "upgrade_trade_query",
                json!({ "slot": slot, "tradeType": "securable", "dpsWeight": opts.dps_weight, "ehpWeight": opts.ehp_weight }),
            )
            .await?;
        if let Some(err) = generated["error"].as_str() {
            anyhow::bail!("{err}");
        }
        Ok(generated)
    }

    async fn slot_need(&self, slot: &str) -> Result<Value> {
        self.pob().call("slot_needs", json!({ "slot": slot })).await
    }

    // Anéis com os mesmos requisitos usam a amostra do anel com o menor piso.
    async fn run_group(
        &self,
        slots: &[String],
        need: Option<Value>,
        opts: &AnalysisOptions,
        logged_in: bool,
        listings: &mut GroupListings,
        allow_relaxed: bool,
        emit: &(impl Fn(Progress) + Send + Sync),
        on_wait: &(dyn Fn(std::time::Duration) + Send + Sync),
    ) -> Result<()> {
        let say = |m: &str| {
            for slot in slots {
                emit(Progress::Slot { slot: slot.clone(), message: m.to_string() });
            }
        };

        say("calculando quais mods ajudam a build");
        let need = match need {
            Some(need) => need,
            None => match self.slot_need(&slots[0]).await {
                Ok(need) => need,
                Err(e) if !self.pob().is_alive() => return Err(e),
                Err(_) => Value::Null,
            },
        };
        let mut queries = Vec::new();
        for slot in slots {
            queries.push((slot.as_str(), self.trade_query(slot, opts).await?));
        }
        let (_, generated) = easiest_to_beat(queries);
        run_group_search(
            slots, opts, &generated, &need, logged_in, allow_relaxed, listings, &say, emit,
            |body| async move {
                trade::until_cancelled(&self.cancel, self.trade.search_with_retry(&opts.league, &body, on_wait, allow_relaxed)).await
            },
            |ids, query_id| async move {
                trade::until_cancelled(&self.cancel, self.trade.fetch_with_retry(&ids, &query_id, on_wait, allow_relaxed)).await
            },
            |method, args| async move {
                if self.cancel.load(Ordering::Relaxed) {
                    return Err(trade::Cancelled.into());
                }
                self.pob().call(method, args).await
            },
        ).await
    }
}

async fn run_group_search<S, F, P>(
    slots: &[String], opts: &AnalysisOptions, generated: &Value, need: &Value, logged_in: bool,
    allow_relaxed: bool, sample: &mut GroupListings,
    say: &(impl Fn(&str) + Sync),
    emit: &(impl Fn(Progress) + Sync),
    search: impl Fn(Value) -> S + Send + Sync,
    fetch: impl Fn(Vec<String>, String) -> F + Send + Sync,
    pob: impl Fn(&'static str, Value) -> P + Send + Sync,
) -> Result<()>
where
    S: std::future::Future<Output = Result<trade::SearchResult>> + Send,
    F: std::future::Future<Output = Result<String>> + Send,
    P: std::future::Future<Output = Result<Value>> + Send,
{
    let fallback = &sample.fallback;
    if fallback.lost.load(Ordering::SeqCst) {
        emit(Progress::SessionLost);
    }
    let mut cached = true;
    let price = search_price(opts);
    let strict_body = trade::upgrade_query(generated, need, price, logged_in, false);
    if sample.strict.is_none() {
        say("buscando upgrades no trade");
        sample.strict = Some(search_or_simplify(&search, generated, need, strict_body.clone(), false, logged_in, fallback, emit).await?);
        cached = false;
    }
    let strict = sample.strict.as_ref().unwrap();
    let relaxed_body = (allow_relaxed && strict.total == 0)
        .then(|| trade::upgrade_query(generated, need, price, logged_in, true))
        .filter(|body| *body != strict_body);
    let relaxed = relaxed_body.is_some();
    let found = if let Some(body) = relaxed_body {
        if sample.relaxed.is_none() {
            say("tentando filtros mais leves");
            sample.relaxed = Some(search_or_simplify(&search, generated, need, body, true, logged_in, fallback, emit).await?);
            cached = false;
        }
        sample.relaxed.as_ref().unwrap()
    } else {
        strict
    };

    let mut listings = ListingProgress::default();
    let mut seen = std::collections::HashSet::new();
    let wanted: Vec<_> = found.ids.iter().filter(|id| seen.insert(*id))
        .take(opts.listings_per_slot.clamp(1, 100)).cloned().collect();
    let trade_url = trade::search_url(&opts.league, &found.id);
    let mut offset = 0;
    let mut batch = 0;
    while offset < wanted.len() {
        if batch == sample.batches.len() {
            let missing = &wanted[offset..];
            say(&format!("baixando {} de {} anúncios", missing.len(), found.total));
            let ids = &missing[..missing.len().min(10)];
            let raw = fetch(ids.to_vec(), found.id.clone()).await?;
            sample.batches.push((ids.len(), raw));
            cached = false;
        }
        let (size, raw) = &sample.batches[batch];
        let end = offset + size;
        let converted = pob("convert_listings", json!({ "json": raw })).await?;
        let items: Vec<_> = converted["items"].as_array().into_iter().flatten()
            .filter(|l| end <= wanted.len() || l["id"].as_str().is_some_and(|id| wanted[offset..].iter().any(|wanted| wanted == id)))
            .filter(|l| listing_within_budget(l, opts))
            .filter_map(|l| Some((l, l["item_string"].as_str()?)))
            .collect();
        let texts: Vec<_> = items.iter().map(|(_, text)| *text).collect();
        if !texts.is_empty() {
            say("simulando trocas no Path of Building");
            for slot in slots {
                let cmp = pob("compare", json!({ "slot": slot, "items": texts })).await?;
                let base = &cmp["base"];
                for ((listing, _), result) in items.iter().zip(cmp["results"].as_array().into_iter().flatten()) {
                    *listings.checked.entry(slot.as_str()).or_default() += 1;
                    if result["ok"] != true {
                        continue;
                    }
                    let Some(upgrade) = upgrade_of(slot, listing, base, result, opts, &trade_url) else { continue };
                    if !upgrade.unusable && upgrade.gain > 0.0 && upgrade.gain >= opts.min_gain
                        && !breaks_defense_goals(&upgrade, opts)
                    {
                        *listings.good.entry(slot.as_str()).or_default() += 1;
                    }
                    emit(Progress::Result { upgrade: Box::new(upgrade) });
                }
            }
        }
        offset = end;
        batch += 1;
    }
    let note = *fallback.note.lock().unwrap();
    for slot in slots {
        let s = slot.as_str();
        let found = listings.good.get(s).copied().unwrap_or(0);
        let checked = listings.checked.get(s).copied().unwrap_or(0);
        let outcome = slot_outcome(found, checked, relaxed, opts);
        let message = match note {
            Some(note) if outcome.is_empty() => note.to_string(),
            Some(note) => format!("{outcome}. {note}"),
            None => outcome,
        };
        emit(Progress::SlotDone { slot: slot.clone(), found, checked, message, cached });
    }
    Ok(())
}

const NOTE_SESSION_LOST: &str = "O trade não reconheceu o login. Entre de novo no trade.";
const NOTE_SIMPLIFIED: &str = "Busca simplificada após recusa do trade.";

/// Estado da busca de um grupo quando o trade recusa a consulta como complexa demais.
#[derive(Default)]
struct SearchFallback {
    /// O trade tratou a sessão como deslogada: as próximas buscas já saem na forma simples.
    lost: AtomicBool,
    note: std::sync::Mutex<Option<&'static str>>,
}

/// Roda a busca; se o trade a recusar como complexa demais, tenta de novo na forma `count`
/// sem login (a de `upgrade_query` com `logged_in = false`), com até 2 tentativas de simplificação:
/// 8 e 6 mods vindos da consulta ponderada, ou 6 e 4 quando a consulta já era `count`.
/// Cada tentativa passa por `search`, isto é, pelo limitador. Se o trade ainda disse
/// "Logging in will increase this limit" com a sessão presente, ele ignorou o cookie: as buscas
/// seguintes pulam a busca ponderada.
#[allow(clippy::too_many_arguments)]
async fn search_or_simplify<S, F>(
    search: &S, generated: &Value, need: &Value, body: Value, relaxed: bool, logged_in: bool,
    state: &SearchFallback, emit: &(impl Fn(Progress) + Sync),
) -> Result<trade::SearchResult>
where
    S: Fn(Value) -> F,
    F: std::future::Future<Output = Result<trade::SearchResult>> + Send,
{
    let mut last;
    let sizes = if logged_in && state.lost.load(Ordering::SeqCst) {
        last = None;
        [8, 6]
    } else {
        match search(body.clone()).await {
            Err(e) if trade::is_too_complex(&e) => {
                if logged_in && trade::suggests_login(&e) {
                    state.lost.store(true, Ordering::SeqCst);
                    emit(Progress::SessionLost);
                }
                last = Some(e);
                if logged_in { [8, 6] } else { [6, 4] }
            }
            other => return other,
        }
    };
    let price = trade::body_price(&body);
    for mods in sizes {
        let price = price.as_ref().map(|(max, currency)| (*max, currency.as_deref()));
        let simple = trade::upgrade_query_with_mods(generated, need, price, false, relaxed, mods);
        match search(simple).await {
            Err(e) if trade::is_too_complex(&e) => last = Some(e),
            Ok(found) => {
                let lost = state.lost.load(Ordering::SeqCst);
                *state.note.lock().unwrap() = Some(if lost { NOTE_SESSION_LOST } else { NOTE_SIMPLIFIED });
                return Ok(found);
            }
            err => return err,
        }
    }
    Err(last.expect("ao menos uma tentativa falhou"))
}

fn breaks_defense_goals(upgrade: &Upgrade, opts: &AnalysisOptions) -> bool {
    opts.defense_targets.as_ref().is_some_and(|DefenseTargets { goals, base }| {
        [
            (goals.life, upgrade.life, base.life),
            (goals.energy_shield, upgrade.energy_shield, base.energy_shield),
            (goals.chaos_res, upgrade.chaos_res, base.chaos_res),
        ].into_iter().any(|(goal, delta, current)| goal > 0.0 && delta < 0.0 && current + delta < goal)
    })
}

fn listing_price_ex(listing: &Value, rates: &HashMap<String, f64>) -> Option<f64> {
    Some(listing["amount"].as_f64()? * rates.get(listing["currency"].as_str()?)?)
}

fn listing_within_budget(listing: &Value, opts: &AnalysisOptions) -> bool {
    opts.max_price_ex.filter(|m| *m > 0.0).is_none_or(|max| {
        // A conversão do teto e a do anúncio podem arredondar em sentidos opostos.
        listing_price_ex(listing, &opts.rates).is_some_and(|price| price > 0.0 && price <= max * (1.0 + 4.0 * f64::EPSILON))
    })
}

fn slot_outcome(found: usize, checked: usize, relaxed: bool, opts: &AnalysisOptions) -> String {
    if found > 0 {
        return String::new();
    }
    let budget = match (opts.max_price_ex.filter(|m| *m > 0.0), opts.rates.get("divine").filter(|r| **r > 0.0)) {
        (Some(max), Some(rate)) if max >= *rate => format!("teto de {} div", format!("{:.2}", max / rate).trim_end_matches('0').trim_end_matches('.').replace('.', ",")),
        (Some(max), _) => format!("teto de {} ex", format!("{max:.2}").trim_end_matches('0').trim_end_matches('.').replace('.', ",")),
        _ => "sem teto de preço".into(),
    };
    let min_gain = opts.min_gain.to_string().replace('.', ",");
    let setup = format!("busca com {budget} e ganho mínimo de {min_gain}%");
    let attempt = if relaxed { ", mesmo com filtros mais leves" } else { "" };
    if checked == 0 {
        format!("{setup} encontrou zero anúncios para simular{attempt}")
    } else {
        format!("{setup} encontrou zero upgrades{attempt}")
    }
}

fn search_price(opts: &AnalysisOptions) -> Option<(f64, Option<&str>)> {
    opts.max_price_ex.filter(|m| *m > 0.0).map(|m| (m, None))
}

fn can_share_search(first: Option<&Value>, second: Option<&Value>) -> bool {
    first.zip(second).is_some_and(|(a, b)| {
        ["Str", "Dex", "Int"].iter().all(|attr| num(a, attr) == num(b, attr))
    })
}

/// Usa o menor piso quando os dois anéis compartilham a busca.
fn easiest_to_beat(queries: Vec<(&str, Value)>) -> (&str, Value) {
    let floor = |g: &Value| {
        if g["equipped"] == false { 0.0 } else { g["query"]["stats"][0]["value"]["min"].as_f64().unwrap_or(f64::INFINITY) }
    };
    queries.into_iter().min_by(|a, b| floor(&a.1).total_cmp(&floor(&b.1))).expect("at least one slot")
}

/// Groups the slots to search: both rings together when both are chosen, the rest one by one,
/// in the order chosen.
pub fn search_groups(slots: &[String]) -> Vec<Vec<String>> {
    let ring = |s: &str| s == "Ring 1" || s == "Ring 2";
    let mut rings: Vec<String> = slots.iter().filter(|s| ring(s)).cloned().collect();
    rings.sort();
    let mut groups = Vec::new();
    let mut rings_done = false;
    for s in slots {
        if ring(s) && rings.len() > 1 {
            if !rings_done {
                groups.push(rings.clone());
                rings_done = true;
            }
        } else {
            groups.push(vec![s.clone()]);
        }
    }
    groups
}

/// The scored upgrade of one simulated listing, or None when it improves nothing.
fn upgrade_of(slot: &str, listing: &Value, base: &Value, result: &Value, opts: &AnalysisOptions, trade_url: &str) -> Option<Upgrade> {
    let stats = &result["stats"];
    let amount = listing["amount"].as_f64().unwrap_or(0.0);
    let currency = listing["currency"].as_str().unwrap_or("").to_string();
    let price_ex = listing_price_ex(listing, &opts.rates);
    let (gain, score, warnings) = score_swap(base, stats, opts, price_ex);
    // Kept when it improves damage or defence at all, even if the weighted sum is not positive:
    // the app re-weighs the list when the player moves the weights.
    if !worth_keeping(base, stats, gain) {
        return None;
    }
    let unusable = breaks_requirements(&warnings);
    let d = &result["diff"];
    let dps_key = dps_key(base);
    let before = attribute_margins(base);
    let after = attribute_margins(stats);
    Some(Upgrade {
        slot: slot.to_string(),
        name: result["name"].as_str().unwrap_or("").to_string(),
        item_text: listing["item_string"].as_str().unwrap_or("").to_string(),
        price_amount: amount,
        price_currency: currency,
        price_ex,
        dps_pct: pct(num(d, dps_key), num(base, dps_key)),
        ehp_pct: pct(num(d, "TotalEHP"), num(base, "TotalEHP")),
        life: num(d, "Life"),
        energy_shield: num(d, "EnergyShield"),
        fire_res: num(d, "FireResist"),
        cold_res: num(d, "ColdResist"),
        lightning_res: num(d, "LightningResist"),
        chaos_res: num(d, "ChaosResist"),
        chaos_res_over_cap: num(d, "ChaosResistOverCap"),
        attribute_margin_delta: std::array::from_fn(|i| after[i] - before[i]),
        movement_speed: stats["EffectiveMovementSpeedMod"].as_f64().zip(base["EffectiveMovementSpeedMod"].as_f64())
            .map(|(after, before)| (after - before) * 100.0),
        swap_stats: swap_stats(base, stats),
        requirements: serde_json::from_value(result["requirements"].clone()).ok(),
        warnings,
        unusable,
        unsupported: result["unsupported"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(String::from)).collect(),
        tier: "cheap",
        score: if unusable { 0.0 } else { score },
        gain,
        trade_url: trade_url.to_string(),
        listing_id: listing["id"].as_str().unwrap_or("").to_string(),
        whisper: listing["whisper"].as_str().map(String::from),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> AnalysisOptions {
        AnalysisOptions {
            league: "Standard".into(),
            slots: vec![],
            dps_weight: 1.0,
            ehp_weight: 0.5,
            listings_per_slot: 20,
            rates: default_rates(),
            max_price_ex: None,
            defense_targets: None,
            min_gain: 0.0,
        }
    }

    fn cache_entry(options: AnalysisOptions, session: u64, started: Instant) -> CachedGroup {
        CachedGroup {
            options, session, logged_in: true, started, listings: GroupListings::default(), completed: None,
        }
    }

    #[test]
    fn search_cache_matches_exact_group_options_and_session_until_expiry() {
        let now = Instant::now();
        let mut options = opts();
        options.slots = vec!["Boots".into()];
        let mut cache = SearchCache::default();
        cache.insert(cache_entry(options.clone(), 1, now), now);

        assert!(cache.take(&options, 1, true, now + CACHE_TTL).is_none());
        assert!(cache.take(&options, 2, true, now).is_none());
        assert!(cache.take(&options, 1, false, now).is_none());
        let mut changed = options.clone();
        changed.max_price_ex = Some(100.0);
        assert!(cache.take(&changed, 1, true, now).is_none());
        changed = options.clone();
        changed.slots.push("Helmet".into());
        assert!(cache.take(&changed, 1, true, now).is_none());
        assert!(cache.take(&options, 1, true, now + CACHE_TTL - Duration::from_secs(1)).is_some());
    }

    #[test]
    fn cache_descarta_a_amostra_de_sessao_recusada() {
        let now = Instant::now();
        let options = opts();
        let mut cache = SearchCache::default();
        let entry = cache_entry(options.clone(), 1, now);
        entry.listings.fallback.lost.store(true, Ordering::SeqCst);
        cache.insert(entry, now);
        assert!(cache.take(&options, 1, true, now).is_none());
    }

    #[test]
    fn atualizar_descarta_grupos_dos_espacos_selecionados() {
        let now = Instant::now();
        let mut cache = SearchCache::default();
        let mut rings = opts();
        rings.slots = vec!["Ring 1".into(), "Ring 2".into()];
        let mut boots = opts();
        boots.slots = vec!["Boots".into()];
        for options in [&rings, &boots] {
            cache.insert(cache_entry(options.clone(), 1, now), now);
        }
        cache.invalidate_slots(&["Ring 2".into()]);
        assert!(cache.take(&rings, 1, true, now).is_none());
        assert!(cache.take(&boots, 1, true, now).is_some());
    }

    #[test]
    fn configuracao_antiga_com_niveis_carrega() {
        let mut saved = json!({ "league": "x", "slots": ["Boots"], "dpsWeight": 1, "ehpWeight": 0.5, "rates": {}, "tiers": 3 });
        let options: AnalysisOptions = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(options.listings_per_slot, 40);
        saved["listingsPerSlot"] = json!(25);
        let options: AnalysisOptions = serde_json::from_value(saved).unwrap();
        assert_eq!(options.listings_per_slot, 25);
    }

    #[test]
    fn aneis_so_compartilham_busca_com_os_mesmos_requisitos() {
        let with_dex = json!({ "Dex": 30 });
        let zero = json!({ "Dex": 0 });
        assert!(!can_share_search(Some(&with_dex), Some(&zero)));
        assert!(can_share_search(Some(&with_dex), Some(&json!({ "Dex": 30, "Str": 0 }))));
        assert!(!can_share_search(None, Some(&zero)));
    }

    #[test]
    fn search_cache_replaces_a_group_and_keeps_only_recent_groups_up_to_capacity() {
        let now = Instant::now();
        let mut cache = SearchCache::default();
        let insert = |cache: &mut SearchCache, slot: usize, started: Instant| {
            let mut options = opts();
            options.slots = vec![slot.to_string()];
            cache.insert(cache_entry(options, 0, started), started);
        };
        for slot in 0..CACHE_CAPACITY {
            insert(&mut cache, slot, now);
        }
        insert(&mut cache, 0, now);
        insert(&mut cache, CACHE_CAPACITY, now);
        let mut options = opts();
        options.slots = vec!["0".into()];
        assert_eq!(cache.0.len(), CACHE_CAPACITY);
        assert!(cache.take(&options, 0, true, now).is_some());
        options.slots = vec!["1".into()];
        assert!(cache.take(&options, 0, true, now).is_none());
        insert(&mut cache, 0, now + CACHE_TTL);
        assert_eq!(cache.0.len(), 1);
    }

    #[test]
    fn scores_gain_per_exalt() {
        let base = json!({ "CombinedDPS": 100.0, "TotalEHP": 1000.0, "FireResist": 75, "Str": 50, "ReqStr": 40 });
        let new = json!({ "CombinedDPS": 110.0, "TotalEHP": 1100.0, "FireResist": 75, "Str": 50, "ReqStr": 40 });
        let (gain, score, warnings) = score_swap(&base, &new, &opts(), Some(5.0));
        assert!((gain - 15.0).abs() < 1e-9); // 10% DPS + 0.5 * 10% EHP
        assert!((score - 3.0).abs() < 1e-9);
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_purchase_is_scored_as_one_swap() {
        // Two items that each give +10% DPS: together +21% (more multipliers), and the
        // pair also costs 20 dexterity the build needs.
        let sim = json!({
            "base": { "CombinedDPS": 100.0, "TotalEHP": 1000.0, "Dex": 100, "ReqDex": 90, "Life": 4000, "EnergyShield": 500, "ChaosResist": 75 },
            "stats": { "CombinedDPS": 121.0, "TotalEHP": 1000.0, "Dex": 80, "ReqDex": 90, "Life": 4050, "EnergyShield": 380, "ChaosResist": 65 },
            "diff": { "CombinedDPS": 21.0, "TotalEHP": 0.0, "Dex": -20, "Life": 50, "EnergyShield": -120, "ChaosResist": -10 },
        });
        let s = purchase_sim(&sim, 1.0, 0.5);
        assert!((s.dps_pct - 21.0).abs() < 1e-9);
        assert!((s.gain - 21.0).abs() < 1e-9);
        assert!(s.unusable, "{:?}", s.warnings);
        let payload = serde_json::to_value(s).unwrap();
        assert_eq!(payload["base"], json!({ "life": 4000.0, "energyShield": 500.0, "chaosRes": 75.0 }));
        assert_eq!(payload["life"], json!(50.0));
        assert_eq!(payload["energyShield"], json!(-120.0));
        assert_eq!(payload["chaosRes"], json!(-10.0));
        assert_eq!(payload["attributeDeficits"], json!([0.0, 10.0, 0.0]));
    }

    #[test]
    fn a_purchase_with_a_level_blocked_slot_is_unusable() {
        let sim = json!({
            "base": { "CombinedDPS": 100.0 },
            "stats": { "CombinedDPS": 110.0 },
            "diff": { "CombinedDPS": 10.0 },
            "levelBlockedSlots": ["Boots"],
        });
        let purchase = purchase_sim(&sim, 1.0, 1.0);
        assert!(purchase.unusable);
        assert_eq!(purchase.attribute_deficits, [0.0; 3]);
        assert_eq!(serde_json::to_value(purchase).unwrap()["levelBlockedSlots"], json!(["Boots"]));
    }

    #[test]
    fn upgrade_reports_attribute_margin_delta_and_effective_movement_speed() {
        let base = json!({ "CombinedDPS": 100.0, "Dex": 100, "ReqDex": 80,
            "MovementSpeedMod": 1.30, "EffectiveMovementSpeedMod": 1.30 });
        let result = json!({
            "stats": { "CombinedDPS": 110.0, "Dex": 90, "ReqDex": 85,
                "MovementSpeedMod": 1.30, "EffectiveMovementSpeedMod": 1.43 },
            "diff": { "CombinedDPS": 10.0 },
        });
        let upgrade = upgrade_of("Boots", &json!({}), &base, &result, &opts(), "").unwrap();
        assert!(!upgrade.unusable);
        assert_eq!(upgrade.attribute_margin_delta, [0.0, -15.0, 0.0]);
        assert!((upgrade.movement_speed.unwrap() - 13.0).abs() < 1e-9);
    }

    #[test]
    fn comparacao_da_troca_usa_o_mesmo_dps_do_ranking_e_preserva_zeros() {
        let base = json!({ "FullDPS": 100, "CombinedDPS": 50, "EnergyShield": 0,
            "FireResist": 75, "FireResistOverCap": 20, "Life": 1000 });
        let result = json!({ "stats": { "FullDPS": 110, "CombinedDPS": 40, "EnergyShield": 20,
            "FireResist": 75, "FireResistOverCap": 5 } });
        let upgrade = upgrade_of("Boots", &json!({}), &base, &result, &opts(), "").unwrap();
        let stats = &serde_json::to_value(upgrade).unwrap()["swapStats"];
        assert_eq!(stats["DPS"], json!([100.0, 110.0]));
        assert_eq!(stats["EnergyShield"], json!([0.0, 20.0]));
        assert_eq!(stats["FireResist"], json!([75.0, 75.0]));
        assert_eq!(stats["FireResistOverCap"], json!([20.0, 5.0]));
        assert!(stats.get("Life").is_none());
    }

    #[test]
    fn upgrade_reports_chaos_over_cap_loss() {
        let base = json!({ "CombinedDPS": 100.0, "ChaosResist": 75, "ChaosResistOverCap": 20 });
        let result = json!({
            "stats": { "CombinedDPS": 110.0, "ChaosResist": 75, "ChaosResistOverCap": 5 },
            "diff": { "CombinedDPS": 10.0, "ChaosResist": 0, "ChaosResistOverCap": -15 },
        });
        let upgrade = upgrade_of("Boots", &json!({}), &base, &result, &opts(), "").unwrap();
        assert_eq!(upgrade.chaos_res, 0.0);
        assert_eq!(upgrade.chaos_res_over_cap, -15.0);
    }

    #[test]
    fn both_rings_share_one_search() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            search_groups(&s(&["Helmet", "Ring 1", "Boots", "Ring 2"])),
            vec![s(&["Helmet"]), s(&["Ring 1", "Ring 2"]), s(&["Boots"])]
        );
        assert_eq!(
            search_groups(&s(&["Ring 2", "Ring 1"])),
            search_groups(&s(&["Ring 1", "Ring 2"])),
        );
        // One ring alone searches on its own.
        assert_eq!(search_groups(&s(&["Ring 2", "Belt"])), vec![s(&["Ring 2"]), s(&["Belt"])]);
        // The search is for the ring whose item is weaker (the lower weighted minimum).
        let q = |min: f64| json!({ "query": { "stats": [{ "type": "weight", "value": { "min": min } }] } });
        let (slot, _) = easiest_to_beat(vec![("Ring 1", q(40.0)), ("Ring 2", q(12.5))]);
        assert_eq!(slot, "Ring 2");
    }

    #[test]
    fn a_swap_that_helps_one_side_is_kept_for_other_weights() {
        let base = json!({ "CombinedDPS": 100.0, "TotalEHP": 1000.0 });
        // -10% DPS, +10% EHP: negative with weights 1 / 0.5, but the player may favour defence.
        let tanky = json!({ "CombinedDPS": 90.0, "TotalEHP": 1100.0 });
        let (gain, _, _) = score_swap(&base, &tanky, &opts(), Some(1.0));
        assert!(gain < 0.0);
        assert!(worth_keeping(&base, &tanky, gain));
        // Worse at both: never worth showing.
        let worse = json!({ "CombinedDPS": 90.0, "TotalEHP": 900.0 });
        let (gain, _, _) = score_swap(&base, &worse, &opts(), Some(1.0));
        assert!(!worth_keeping(&base, &worse, gain));
    }

    fn search_result(query: &str, ids: &[&str]) -> trade::SearchResult {
        trade::SearchResult {
            id: query.into(), total: ids.len() as u64, ids: ids.iter().map(|id| id.to_string()).collect(),
        }
    }

    #[tokio::test]
    async fn busca_unica_simula_a_amostra_em_lotes_de_dez_mesmo_sem_upgrade() {
        let mut opts = opts();
        opts.listings_per_slot = 43;
        opts.min_gain = 10.0;
        opts.max_price_ex = Some(1000.0);
        for logged_in in [false, true] {
            let attempts = Mutex::new(Vec::new());
            let batches = Mutex::new(Vec::new());
            let events = Mutex::new(Vec::new());
            let mut sample = GroupListings::default();
            let generated = eight_mods();
            let slots = ["Ring 1".into(), "Ring 2".into()];
            run_group_search(&slots, &opts, &generated, &json!({ "Str": 10 }), logged_in, true, &mut sample,
                &|_| {}, &|event| events.lock().unwrap().push(event),
                |body| {
                    attempts.lock().unwrap().push(body);
                    std::future::ready(Ok(trade::SearchResult {
                        id: "estrita".into(), total: 200, ids: (0..100).map(|i| i.to_string()).collect(),
                    }))
                },
                |ids: Vec<String>, query| {
                    assert_eq!(query, "estrita");
                    batches.lock().unwrap().push(ids.len());
                    std::future::ready(Ok(json!(ids).to_string()))
                },
                |method, args| std::future::ready(simulate_batch(method, args)),
            ).await.unwrap();
            let attempts = attempts.into_inner().unwrap();
            assert_eq!(attempts.len(), 1);
            assert_eq!(attempts[0]["sort"], json!({ "price": "asc" }));
            assert_eq!(attempts[0]["query"]["filters"]["trade_filters"]["filters"]["price"]["max"], 1000.0);
            assert_eq!(attempts[0]["query"]["stats"][0]["type"], if logged_in { "weight" } else { "count" });
            assert_eq!(batches.into_inner().unwrap(), [10, 10, 10, 10, 3]);
            assert_eq!(sample.strict.unwrap().ids.len(), 100);
            let events = events.into_inner().unwrap();
            assert_eq!(events.len(), 88);
            assert!(events[86..].iter().all(|event| matches!(event, Progress::SlotDone { checked: 43, found: 0, .. })));
        }
    }

    fn simulate_batch(method: &str, args: Value) -> Result<Value> {
        match method {
            "convert_listings" => {
                let ids: Vec<String> = serde_json::from_str(args["json"].as_str().unwrap())?;
                let items: Vec<_> = ids.into_iter().map(|id| json!({
                    "id": id, "item_string": id, "amount": 1, "currency": "exalted",
                })).collect();
                Ok(json!({ "items": items }))
            }
            "compare" => {
                let results: Vec<_> = args["items"].as_array().unwrap().iter().map(|_| json!({
                    "ok": true, "name": "Anel", "stats": { "CombinedDPS": 105 }, "diff": { "CombinedDPS": 5 },
                })).collect();
                Ok(json!({ "base": { "CombinedDPS": 100 }, "results": results }))
            }
            _ => panic!("método inesperado: {method}"),
        }
    }

    #[tokio::test]
    async fn cache_reaproveita_ids_e_lotes_de_uma_busca_interrompida() {
        let now = Instant::now();
        let slots = ["Boots".into()];
        let mut opts = opts();
        opts.slots = slots.to_vec();
        opts.listings_per_slot = 0;
        let mut cached = cache_entry(opts.clone(), 1, now);
        let mut cache = SearchCache::default();
        let attempts = Mutex::new(0);
        let requested = Mutex::new(Vec::new());
        let events = Mutex::new(Vec::new());
        let generated = eight_mods();
        let search = |_| {
            *attempts.lock().unwrap() += 1;
            std::future::ready(Ok(trade::SearchResult {
                id: "estrita".into(), total: 100, ids: (0..100).map(|i| i.to_string()).collect(),
            }))
        };
        let fetch = |ids: Vec<String>, query| {
            assert_eq!(query, "estrita");
            let first = ids[0].parse::<usize>().unwrap();
            let mut requested = requested.lock().unwrap();
            requested.push((first, ids.len()));
            std::future::ready(if requested.len() == 2 {
                Err(trade::Cancelled.into())
            } else {
                Ok(json!(ids).to_string())
            })
        };
        let pob = |method, args| std::future::ready(simulate_batch(method, args));
        let emit = |event| events.lock().unwrap().push(event);
        let mut run_opts = opts.clone();
        run_opts.listings_per_slot = 23;
        let run = async |opts: &AnalysisOptions, sample: &mut GroupListings| {
            run_group_search(&slots, opts, &generated, &Value::Null, true, true, sample,
                &|_| {}, &emit, &search, &fetch, &pob).await
        };
        assert!(run(&run_opts, &mut cached.listings).await.unwrap_err().is::<trade::Cancelled>());
        cache.insert(cached, now);
        let mut cached = cache.take(&opts, 1, true, now + Duration::from_secs(60)).unwrap();
        run(&run_opts, &mut cached.listings).await.unwrap();
        run_opts.listings_per_slot = 43;
        run(&run_opts, &mut cached.listings).await.unwrap();
        run_opts.listings_per_slot = 14;
        run(&run_opts, &mut cached.listings).await.unwrap();
        assert_eq!(cached.listings.strict.unwrap().ids.len(), 100);
        assert_eq!(attempts.into_inner().unwrap(), 1);
        assert_eq!(requested.into_inner().unwrap().as_slice(), [(0, 10), (10, 10), (10, 10), (20, 3), (23, 10), (33, 10)]);
        let checked: Vec<_> = events.into_inner().unwrap().into_iter().filter_map(|event| match event {
            Progress::SlotDone { checked, cached, .. } => Some((checked, cached)),
            _ => None,
        }).collect();
        assert_eq!(checked, [(23, false), (43, false), (14, true)]);
    }

    #[tokio::test]
    async fn consulta_estrita_vazia_pula_direto_para_os_filtros_leves() {
        let mut opts = opts();
        opts.max_price_ex = Some(1000.0);
        let generated = json!({ "equipped": true, "mods": [
            { "id": "explicit.a", "mean": 100 }, { "id": "explicit.b", "mean": 100 }
        ], "query": { "stats": [{ "type": "weight", "value": { "min": 100 }, "filters": [
            { "id": "explicit.a", "value": { "weight": 1 } },
            { "id": "explicit.b", "value": { "weight": 1 } }
        ] }] } });
        for logged_in in [false, true] {
            let attempts = Mutex::new(Vec::new());
            let events = Mutex::new(Vec::new());
            run_group_search(&["Helmet".into()], &opts, &generated, &json!({ "Str": 10 }), logged_in, true, &mut GroupListings::default(),
                &|_| {}, &|event| events.lock().unwrap().push(event),
                |body| {
                    let mut attempts = attempts.lock().unwrap();
                    attempts.push(body);
                    std::future::ready(Ok(if attempts.len() == 1 {
                        search_result("estrita", &[])
                    } else {
                        search_result("relaxada", &["elmo"])
                    }))
                },
                |ids, query| {
                    assert_eq!(query, "relaxada");
                    assert_eq!(ids, ["elmo"]);
                    std::future::ready(Ok(json!(ids).to_string()))
                },
                |method, args| std::future::ready(simulate_batch(method, args)),
            ).await.unwrap();
            let attempts = attempts.into_inner().unwrap();
            assert_eq!(attempts.len(), 2);
            if logged_in {
                assert!((attempts[1]["query"]["stats"][0]["value"]["min"].as_f64().unwrap() - 170.0).abs() < 1e-9);
            } else {
                assert_eq!(attempts[1]["query"]["stats"][0]["value"]["min"], 2);
            }
            assert!(matches!(events.into_inner().unwrap().as_slice(),
                [Progress::Result { .. }, Progress::SlotDone { checked: 1, .. }]));
        }
    }

    #[tokio::test]
    async fn consulta_sem_filtros_para_relaxar_nao_repete_o_post() {
        let mut generated = eight_mods();
        generated["equipped"] = json!(false);
        for logged_in in [false, true] {
            let attempts = Mutex::new(0);
            let events = Mutex::new(Vec::new());
            run_group_search(&["Weapon 2".into()], &opts(), &generated, &json!({}), logged_in, true,
                &mut GroupListings::default(), &|_| {}, &|event| events.lock().unwrap().push(event),
                |_| {
                    *attempts.lock().unwrap() += 1;
                    std::future::ready(Ok(search_result("vazia", &[])))
                },
                |_, _| std::future::ready(Err(anyhow::anyhow!("sem anúncios"))),
                |_, _| std::future::ready(Err(anyhow::anyhow!("sem anúncios"))),
            ).await.unwrap();
            assert_eq!(attempts.into_inner().unwrap(), 1);
            assert!(matches!(events.into_inner().unwrap().as_slice(),
                [Progress::SlotDone { checked: 0, message, .. }] if !message.contains("filtros mais leves")));
        }
    }

    const TOO_COMPLEX: &str = "o trade recusou a busca: Query is too complex. Please reduce the amount of filters used.";
    const LOGIN_HINT: &str = " Logging in will increase this limit.";

    fn eight_mods() -> Value {
        let filters: Vec<Value> = (0..8).map(|i| json!({ "id": format!("explicit.m{i}"), "value": { "weight": 8 - i } })).collect();
        json!({ "query": { "stats": [{ "type": "weight", "filters": filters }] } })
    }

    fn mods_asked(body: &Value) -> usize {
        body["query"]["stats"][0]["filters"].as_array().map_or(0, Vec::len)
    }

    #[tokio::test]
    async fn recusa_por_complexidade_com_login_refaz_uma_vez_como_count_e_marca_a_sessao() {
        let generated = eight_mods();
        let bodies = Mutex::new(Vec::new());
        let events = Mutex::new(Vec::new());
        let state = SearchFallback::default();
        let found = search_or_simplify(
            &|body: Value| {
                let mut bodies = bodies.lock().unwrap();
                bodies.push(body);
                std::future::ready(if bodies.len() == 1 {
                    Err(anyhow::anyhow!("{TOO_COMPLEX}{LOGIN_HINT}"))
                } else {
                    Ok(search_result("simples", &["elmo"]))
                })
            },
            &generated, &Value::Null, trade::upgrade_query(&generated, &Value::Null, None, true, false),
            false, true, &state, &|event| events.lock().unwrap().push(event),
        ).await.unwrap();
        assert_eq!(found.id, "simples");
        let bodies = bodies.into_inner().unwrap();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0]["query"]["stats"][0]["type"], "weight");
        assert_eq!(bodies[1]["query"]["stats"][0]["type"], "count");
        assert_eq!(bodies[1]["sort"], json!({ "price": "asc" }));
        assert_eq!(mods_asked(&bodies[1]), 8);
        assert!(matches!(events.into_inner().unwrap().as_slice(), [Progress::SessionLost]));
        assert!(state.lost.load(Ordering::SeqCst));
        assert_eq!(state.note.lock().unwrap().unwrap(), NOTE_SESSION_LOST);
    }

    #[tokio::test]
    async fn sessao_marcada_como_ignorada_pula_a_busca_ponderada_nas_consultas_seguintes() {
        let generated = eight_mods();
        let state = SearchFallback::default();
        state.lost.store(true, Ordering::SeqCst);
        let bodies = Mutex::new(Vec::new());
        search_or_simplify(
            &|body: Value| {
                bodies.lock().unwrap().push(body);
                std::future::ready(Ok(search_result("simples", &[])))
            },
            &generated, &Value::Null, trade::upgrade_query(&generated, &Value::Null, None, true, false),
            false, true, &state, &|_| panic!("a sessão já estava marcada"),
        ).await.unwrap();
        let bodies = bodies.into_inner().unwrap();
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0]["query"]["stats"][0]["type"], "count");
    }

    #[tokio::test]
    async fn count_complexo_demais_reduz_os_mods_ate_duas_novas_tentativas() {
        let generated = eight_mods();
        for (succeed_at, currency) in [(Some(6), None), (Some(4), Some("divine")), (None, None)] {
            let state = SearchFallback::default();
            let asked = Mutex::new(Vec::new());
            let body = trade::upgrade_query(&generated, &Value::Null, Some((50.0, currency)), false, false);
            assert_eq!(mods_asked(&body), 8);
            let result = search_or_simplify(
                &|body: Value| {
                    let n = mods_asked(&body);
                    asked.lock().unwrap().push(n);
                    assert_eq!(trade::body_price(&body), Some((50.0, currency.map(String::from))));
                    // Sem login nunca aparece a dica de login.
                    std::future::ready(if Some(n) == succeed_at {
                        Ok(search_result("menor", &["elmo"]))
                    } else {
                        Err(anyhow::anyhow!("{TOO_COMPLEX}"))
                    })
                },
                &generated, &Value::Null, body, false, false, &state, &|_| panic!("sem login não há sessão a marcar"),
            ).await;
            // 1 busca original + no máximo 2 novas.
            let expected: &[usize] = match succeed_at { Some(6) => &[8, 6], _ => &[8, 6, 4] };
            assert_eq!(*asked.lock().unwrap(), expected);
            assert_eq!(result.is_ok(), succeed_at.is_some());
            if let Err(e) = result {
                assert!(trade::is_too_complex(&e));
            }
            assert!(!state.lost.load(Ordering::SeqCst));
        }
    }

    #[tokio::test]
    async fn outros_erros_nao_disparam_a_busca_simples() {
        let generated = eight_mods();
        let calls = Mutex::new(0);
        let result = search_or_simplify(
            &|_| {
                *calls.lock().unwrap() += 1;
                std::future::ready(Err(anyhow::anyhow!("o trade recusou a busca: HTTP 400")))
            },
            &generated, &Value::Null, json!({}), false, true, &SearchFallback::default(), &|_| {},
        ).await;
        assert!(result.is_err());
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn nota_da_busca_simples_chega_ao_resumo_do_espaco() {
        let opts = opts();
        let generated = eight_mods();
        let events = Mutex::new(Vec::new());
        let attempts = Mutex::new(0);
        run_group_search(&["Helmet".into()], &opts, &generated, &Value::Null, true, true, &mut GroupListings::default(),
            &|_| {}, &|event| events.lock().unwrap().push(event),
            |_| {
                let mut attempts = attempts.lock().unwrap();
                *attempts += 1;
                std::future::ready(if *attempts == 1 {
                    Err(anyhow::anyhow!("{TOO_COMPLEX}{LOGIN_HINT}"))
                } else {
                    Ok(search_result("vazia", &[]))
                })
            },
            |_, _| std::future::ready(Err(anyhow::anyhow!("sem anúncios"))),
            |_, _| std::future::ready(Err(anyhow::anyhow!("sem anúncios"))),
        ).await.unwrap();
        let events = events.into_inner().unwrap();
        assert!(matches!(&events[0], Progress::SessionLost));
        assert!(matches!(events.last(), Some(Progress::SlotDone { message, .. }) if message.contains("Entre de novo no trade")));
    }

    #[test]
    fn trade_classifica_a_recusa_por_complexidade_e_a_dica_de_login() {
        let plain = anyhow::anyhow!("{TOO_COMPLEX}");
        let hinted = anyhow::anyhow!("{TOO_COMPLEX}{LOGIN_HINT}");
        assert!(trade::is_too_complex(&plain) && !trade::suggests_login(&plain));
        assert!(trade::is_too_complex(&hinted) && trade::suggests_login(&hinted));
        assert!(!trade::is_too_complex(&anyhow::anyhow!("o trade recusou a busca: HTTP 400")));
        assert!(!trade::is_too_complex(&trade::StopAll("sem conexão".into(), None).into()));
    }

    #[test]
    fn teto_de_preco_da_consulta_original_e_recuperado() {
        let generated = eight_mods();
        let body = trade::upgrade_query(&generated, &Value::Null, Some((50.0, Some("divine"))), true, false);
        assert_eq!(trade::body_price(&body), Some((50.0, Some("divine".to_string()))));
        assert_eq!(trade::body_price(&json!({})), None);
        let six = trade::upgrade_query_with_mods(&generated, &Value::Null, None, false, false, 6);
        assert_eq!(mods_asked(&six), 6);
    }

    #[test]
    fn carteira_aceita_anuncios_em_outras_moedas_dentro_do_teto() {
        let mut opts = opts();
        opts.max_price_ex = Some(383.0);
        let body = trade::upgrade_query(&eight_mods(), &Value::Null, search_price(&opts), true, false);
        assert_eq!(trade::body_price(&body), Some((383.0, None)));
        assert!(listing_within_budget(&json!({ "amount": 50, "currency": "exalted" }), &opts));
        assert!(listing_within_budget(&json!({ "amount": 1, "currency": "divine" }), &opts));
        assert!(!listing_within_budget(&json!({ "amount": 1.01, "currency": "divine" }), &opts));
    }

    #[test]
    fn resumo_identifica_os_filtros_da_busca_original() {
        let mut opts = opts();
        opts.max_price_ex = Some(766.0);
        opts.min_gain = 3.5;
        assert_eq!(slot_outcome(0, 20, true, &opts),
            "busca com teto de 2 div e ganho mínimo de 3,5% encontrou zero upgrades, mesmo com filtros mais leves");
        opts.max_price_ex = Some(0.3 * 383.0);
        assert_eq!(slot_outcome(0, 0, false, &opts),
            "busca com teto de 114,9 ex e ganho mínimo de 3,5% encontrou zero anúncios para simular");
    }

    #[test]
    fn preco_convertido_do_anuncio_respeita_o_orcamento() {
        let mut opts = opts();
        opts.max_price_ex = Some(3830.0);
        assert!(listing_within_budget(&json!({ "currency": "divine", "amount": 10 }), &opts));
        assert!(!listing_within_budget(&json!({ "currency": "divine", "amount": 11 }), &opts));
        assert!(!listing_within_budget(&json!({ "currency": "unknown", "amount": 1 }), &opts));
        opts.rates.insert("chaos".into(), 3.0);
        opts.max_price_ex = Some(0.3 * opts.rates["chaos"]);
        assert!(listing_within_budget(&json!({ "currency": "exalted", "amount": 0.9 }), &opts));
        assert!(!listing_within_budget(&json!({ "currency": "exalted", "amount": 0.91 }), &opts));
    }

    #[test]
    fn warns_on_lost_resistance_and_attributes() {
        let base = json!({ "CombinedDPS": 100.0, "TotalEHP": 1000.0, "ColdResist": 75, "Dex": 100, "ReqDex": 90 });
        let new = json!({ "CombinedDPS": 120.0, "TotalEHP": 900.0, "ColdResist": 40, "Dex": 80, "ReqDex": 90 });
        let (_, _, warnings) = score_swap(&base, &new, &opts(), Some(1.0));
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn a_build_already_short_of_an_attribute_still_warns_when_it_gets_worse() {
        // 85 strength for 90: already 5 short. The swap leaves 80 (10 short): worse.
        let base = json!({ "CombinedDPS": 100.0, "TotalEHP": 1000.0, "Str": 85, "ReqStr": 90 });
        let worse = json!({ "CombinedDPS": 120.0, "TotalEHP": 1000.0, "Str": 80, "ReqStr": 90 });
        let (_, _, warnings) = score_swap(&base, &worse, &opts(), Some(1.0));
        assert!(breaks_requirements(&warnings), "{warnings:?}");
        // Same gap as before (or smaller): the swap breaks nothing new.
        let same = json!({ "CombinedDPS": 120.0, "TotalEHP": 1000.0, "Str": 85, "ReqStr": 90 });
        let (_, _, warnings) = score_swap(&base, &same, &opts(), Some(1.0));
        assert!(!breaks_requirements(&warnings), "{warnings:?}");
        let better = json!({ "CombinedDPS": 120.0, "TotalEHP": 1000.0, "Str": 88, "ReqStr": 90 });
        let (_, _, warnings) = score_swap(&base, &better, &opts(), Some(1.0));
        assert!(!breaks_requirements(&warnings), "{warnings:?}");
    }
}

#[cfg(test)]
mod pipeline_tests {
    use super::*;
    use crate::engine::{Engine, EngineConfig};

    /// The whole slot pipeline minus HTTP: PoB query -> count query -> saved trade2 fetch
    /// response -> PoB items -> simulated swaps -> scores.
    /// Needs LuaJIT (2026+) and lua-utf8; run with `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn boots_pipeline_offline() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        engine.call("load_build", json!({ "xml": xml })).await.unwrap();

        let generated = engine.call("trade_query", json!({ "slot": "Boots" })).await.unwrap();
        let q = trade::weighted_to_count(&generated["query"], 8, 3, Some(&generated["mods"]));
        assert_eq!(q["stats"][0]["type"], "count");
        // The fixture is a level 1 build in PoB's "Auto" level mode: no level filter.
        assert!(q["filters"]["req_filters"].is_null());
        assert_eq!(q["stats"][0]["filters"].as_array().unwrap().len(), 8);
        // Typical rolls from PoB turn into minimum values (the boots are worth something).
        assert!(q["stats"][0]["filters"].as_array().unwrap().iter().any(|f| f["value"]["min"].as_f64().is_some_and(|v| v > 0.0)));

        let raw = include_str!("../../../fixtures/trade2-fetch-boots.json");
        let converted = engine.call("convert_listings", json!({ "json": raw })).await.unwrap();
        let listings = converted["items"].as_array().unwrap();
        assert_eq!(listings.len(), 3);
        let texts: Vec<&str> = listings.iter().map(|l| l["item_string"].as_str().unwrap()).collect();
        let cmp = engine.call("compare", json!({ "slot": "Boots", "items": texts })).await.unwrap();
        let o = AnalysisOptions {
            league: "x".into(), slots: vec![], dps_weight: 1.0, ehp_weight: 0.5, listings_per_slot: 20, rates: default_rates(),
            max_price_ex: None, defense_targets: None, min_gain: 0.0,
        };
        let scored: Vec<_> = cmp["results"]
            .as_array()
            .unwrap()
            .iter()
            .zip(listings)
            .map(|(r, l)| {
                let price = o.rates[l["currency"].as_str().unwrap()] * l["amount"].as_f64().unwrap();
                score_swap(&cmp["base"], &r["stats"], &o, Some(price))
            })
            .collect();
        // At level 85, only items the character can wear: required level up to 85.
        engine.call("set_level", json!({ "level": 85 })).await.unwrap();
        let generated = engine.call("trade_query", json!({ "slot": "Boots" })).await.unwrap();
        assert_eq!(generated["query"]["filters"]["req_filters"]["filters"]["lvl"]["max"], 85);
        // Vortex Spur (+100 life, 1 transmute) is the cheapest, but it needs 39 more strength:
        // in the game it or another item would stop working, so it can't be the best buy.
        let name = |i: usize| listings[i]["item_string"].as_str().unwrap().lines().nth(1).unwrap();
        let vortex = (0..3).find(|&i| name(i) == "Vortex Spur").unwrap();
        assert!(breaks_requirements(&scored[vortex].2), "{:?}", scored[vortex].2);
        // Of the usable ones, Gloom Tread (1 regal) gains the most per exalt.
        let best = (0..3)
            .filter(|&i| !breaks_requirements(&scored[i].2))
            .max_by(|&a, &b| scored[a].1.total_cmp(&scored[b].1))
            .unwrap();
        assert_eq!(name(best), "Gloom Tread");
    }
}
