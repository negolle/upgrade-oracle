mod alerts;
mod analysis;
mod buildcode;
mod craft;
mod engine;
mod flip;
mod hotkey;
mod i18n;
mod oracle;
mod pobfiles;
mod pricecheck;
mod prices;
mod profile;
mod trade;
mod vendor;
mod waystone;

use alerts::{AlertsState, Watch};
use analysis::{Analysis, AnalysisOptions, Progress};
use engine::{Engine, EngineConfig};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex;
use oracle::{Oracle, OracleOptions, OracleResult};
use pricecheck::PriceCheck;
use prices::{PriceService, PriceSnapshot};
use profile::BuildProfile;
use trade::TradeClient;

/// Contact shown in the User-Agent, as GGG asks of tools that use its site.
/// Set UO_CONTACT to an e-mail or URL before publishing builds.
fn contact() -> String {
    std::env::var("UO_CONTACT").unwrap_or_else(|_| "github.com/negolle/upgrade-oracle".into())
}

struct AppState {
    engine: Mutex<Option<Arc<Engine>>>,
    trade: Arc<TradeClient>,
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    oracle: Oracle,
    oracle_options: std::sync::Mutex<OracleOptions>,
    /// Set once the player imports a build; until then items are judged by tier only.
    build_imported: AtomicBool,
    prices: Arc<PriceService>,
    /// Trade leagues, read once per run.
    leagues: Mutex<Option<Vec<String>>>,
    /// Counts item readings, so a newer hotkey press makes older ones stop and be ignored.
    reading: Arc<AtomicU64>,
    /// Profit finder ("Oportunidades"): stop flag and whether a scan is on.
    flip_cancel: Arc<AtomicBool>,
    flip_running: Arc<AtomicBool>,
    /// What the imported build relies on (waystone marks, vendor search, alerts).
    profile: std::sync::Mutex<Option<BuildProfile>>,
    /// Equipped slots of the build the trade search supports (alerts watch these).
    build_slots: std::sync::Mutex<Vec<String>>,
    /// When the hotkey last read an item: the alert watch keeps quiet right after.
    last_reading: std::sync::Mutex<Option<std::time::Instant>>,
    /// Cheap-upgrade alerts and a flag that wakes the watch early (new build, new options).
    watch: Arc<Watch>,
    watch_wake: Arc<AtomicBool>,
    /// Bumped by a new build or new alert options: a round started before that is stale and
    /// must not offer what it found (it was searched and simulated for the old setup).
    watch_round: Arc<AtomicU64>,
    /// The build loaded in PoB, put back when PoB has to be restarted.
    last_build: std::sync::Mutex<Option<String>>,
    /// Enemy chosen by a preset (campaign/maps: "None", bossing: "Pinnacle"); None keeps the
    /// build's own setting. Applied again to every build loaded and after a restart.
    enemy: std::sync::Mutex<Option<String>>,
    /// Protege a troca de build ou inimigo e as simulações do início de uma busca.
    build_change: Mutex<()>,
    search_cache: Arc<std::sync::Mutex<analysis::SearchCache>>,
}

impl AppState {
    async fn engine(&self, app: &AppHandle) -> Result<Arc<Engine>, String> {
        let mut guard = self.engine.lock().await;
        if let Some(e) = guard.as_ref().filter(|e| e.is_alive()) {
            return Ok(e.clone());
        }
        // First use, or PoB crashed or hung: start a new one. A restarted PoB has no build, so
        // the player's build goes back in before anything is simulated on it.
        let restart = guard.take().is_some();
        let resources = app.path().resource_dir().ok();
        let cfg = EngineConfig::locate(resources.as_deref()).map_err(|e| format!("{e:#}"))?;
        let engine = Arc::new(Engine::start(&cfg).await.map_err(|e| format!("{e:#}"))?);
        let xml = self.last_build.lock().unwrap().clone();
        if let Some(xml) = xml {
            engine.call("load_build", json!({ "xml": xml })).await.map_err(|e| format!("{e:#}"))?;
            let enemy = self.enemy.lock().unwrap().clone();
            if let Some(enemy) = enemy {
                engine.call("set_enemy", json!({ "enemy": enemy })).await.map_err(|e| format!("{e:#}"))?;
            }
        }
        if restart {
            let _ = app.emit("engine-restarted", ());
        }
        *guard = Some(engine.clone());
        Ok(engine)
    }

    async fn trade_leagues(&self) -> Vec<String> {
        let mut guard = self.leagues.lock().await;
        if let Some(l) = guard.as_ref() {
            return l.clone();
        }
        match self.trade.leagues().await {
            Ok(l) if !l.is_empty() => {
                *guard = Some(l.clone());
                l
            }
            _ => vec!["Standard".into()],
        }
    }

    /// League chosen by the player, else the first one the trade site lists (the current one).
    async fn league(&self) -> String {
        let chosen = self.oracle_options.lock().unwrap().league.clone();
        if !chosen.is_empty() {
            return chosen;
        }
        self.trade_leagues().await.into_iter().next().unwrap_or_else(|| "Standard".into())
    }

    /// Prices of the league, or None when they can't be had quickly (callers use the table).
    async fn prices_quick(&self, league: &str) -> Option<Arc<PriceSnapshot>> {
        tokio::time::timeout(std::time::Duration::from_secs(8), self.prices.snapshot(league)).await.ok()?.ok()
    }

    // Called with oracle_options locked, as when a round publishes results.
    fn reset_watch(&self, app: &AppHandle) {
        self.watch_round.fetch_add(1, Ordering::SeqCst);
        self.watch.reset();
        self.watch_wake.store(true, Ordering::SeqCst);
        let _ = app.emit("alerts", self.watch.snapshot());
    }
}

/// Decodes a build code and loads it into PoB. Returns class, main skill, stats and items.
#[tauri::command]
async fn import_build(app: AppHandle, state: State<'_, AppState>, code: String) -> Result<Value, String> {
    let xml = buildcode::decode(&code).map_err(|e| format!("{e:#}"))?;
    load_build_xml(&app, &state, xml).await
}

/// Builds saved by Path of Building on this computer, newest first.
#[tauri::command]
async fn pob_builds() -> pobfiles::PobFolder {
    tauri::async_runtime::spawn_blocking(pobfiles::folder).await.unwrap_or(pobfiles::PobFolder { dir: None, builds: vec![] })
}

/// Last save time of a PoB build file (seconds), or null when it is gone.
#[tauri::command]
fn pob_build_modified(path: String) -> Option<u64> {
    pobfiles::modified_at(std::path::Path::new(&path))
}

/// Loads a build saved by Path of Building, like a pasted code.
#[tauri::command]
async fn import_pob_file(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<Value, String> {
    let file = std::path::PathBuf::from(&path);
    let modified = pobfiles::modified_at(&file);
    let xml = pobfiles::read(&file).map_err(|e| format!("{e:#}"))?;
    let mut build = load_build_xml(&app, &state, xml).await?;
    build["source"] = json!({
        "path": path,
        "name": file.file_stem().map(|s| s.to_string_lossy().into_owned()),
        "modified": modified,
    });
    Ok(build)
}

async fn load_build_xml(app: &AppHandle, state: &AppState, xml: String) -> Result<Value, String> {
    let _change = state.build_change.lock().await;
    load_build_locked(app, state, xml).await
}

/// Loads a build; the caller holds `build_change`.
async fn load_build_locked(app: &AppHandle, state: &AppState, xml: String) -> Result<Value, String> {
    // The search simulates every listing in the build loaded in PoB: loading another one in
    // the middle would score the rest of the first build's listings against the new build.
    // Checked under the lock: a search that starts now waits for this load to end.
    if state.running.load(Ordering::SeqCst) {
        return Err("pare a busca de upgrades antes de trocar a build".into());
    }
    let engine = state.engine(app).await?;
    *state.search_cache.lock().unwrap() = analysis::SearchCache::default();
    let enemy = state.enemy.lock().unwrap().clone();
    let loaded = async {
        let mut build = engine.call("load_build", json!({ "xml": &xml })).await?;
        if let Some(enemy) = enemy {
            let set = engine.call("set_enemy", json!({ "enemy": enemy })).await?;
            build["stats"] = set["stats"].clone();
            build["assumptions"]["enemy"] = set["enemy"].clone();
            build["assumptions"]["enemyLevel"] = set["enemyLevel"].clone();
        }
        Ok::<_, anyhow::Error>(build)
    }.await;
    let mut build = loaded.map_err(|e| {
        // O PoB pode ter começado a alterar a build antes de devolver o erro.
        engine.give_up();
        format!("{e:#}")
    })?;
    let mut build_id = DefaultHasher::new();
    (&xml, &engine.pob_version).hash(&mut build_id);
    build["buildId"] = json!(format!("{:016x}", build_id.finish()));
    *state.last_build.lock().unwrap() = Some(xml);
    build["pobVersion"] = json!(engine.pob_version);
    state.build_imported.store(true, Ordering::SeqCst);
    let profile = engine.call("build_profile", json!({})).await.ok().map(|v| BuildProfile::from_value(&v));
    *state.profile.lock().unwrap() = profile;
    *state.build_slots.lock().unwrap() = build["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i["slot"].as_str())
        .filter(|s| SEARCHABLE.contains(s))
        .map(String::from)
        .collect();
    {
        let _options = state.oracle_options.lock().unwrap();
        state.reset_watch(app);
    }
    // Item readings compared against the old build no longer apply: stop them and clear the panel.
    let id = state.reading.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit("oracle", OracleEvent::Reset { id });
    Ok(build)
}

/// A preset's enemy ("None" for normal monsters, "Pinnacle" for bosses), or None to go back to
/// what the build itself says. Returns the build as it now calculates (stats and assumptions).
#[tauri::command]
async fn set_enemy(app: AppHandle, state: State<'_, AppState>, enemy: Option<String>) -> Result<Value, String> {
    if let Some(e) = &enemy {
        if !matches!(e.as_str(), "None" | "Boss" | "Pinnacle" | "Uber") {
            return Err(format!("inimigo desconhecido: {e}"));
        }
    }
    let _change = state.build_change.lock().await;
    if state.running.load(Ordering::SeqCst) {
        return Err("pare a busca de upgrades antes de trocar o foco".into());
    }
    let xml = state.last_build.lock().unwrap().clone().ok_or("importe a build primeiro")?;
    // Loading the build again starts from its own settings; the preset's enemy goes on top.
    // The new enemy only stays if it took: a failed change must not come back at the next
    // PoB restart while the app still shows the old focus.
    let before = std::mem::replace(&mut *state.enemy.lock().unwrap(), enemy);
    let result = load_build_locked(&app, &state, xml).await;
    if result.is_err() {
        *state.enemy.lock().unwrap() = before;
    }
    result
}

#[derive(serde::Deserialize, serde::Serialize)]
struct Swap {
    slot: String,
    item: String,
}

#[tauri::command]
async fn simulate_next_milestone(app: AppHandle, state: State<'_, AppState>, swaps: Vec<Swap>) -> Result<Value, String> {
    let _change = state.build_change.lock().await;
    if state.running.load(Ordering::SeqCst) {
        return Err("aguarde o fim da busca para simular o próximo marco".into());
    }
    let engine = state.engine(&app).await?;
    engine.call("compare_next_milestone", json!({ "swaps": swaps })).await.map_err(|e| format!("{e:#}"))
}

/// The purchase plan simulated in PoB as one change (every item in its slot at once): the plan
/// adds single-swap gains, which miss stacking multipliers, shared resistance caps and an
/// attribute two items both took away.
#[tauri::command]
async fn simulate_purchase(app: AppHandle, state: State<'_, AppState>, swaps: Vec<Swap>, dps_weight: f64, ehp_weight: f64) -> Result<analysis::PurchaseSim, String> {
    if swaps.is_empty() {
        return Err("nada para simular".into());
    }
    let _change = state.build_change.lock().await;
    if state.running.load(Ordering::SeqCst) {
        return Err("aguarde o fim da busca para simular a compra".into());
    }
    let engine = state.engine(&app).await?;
    let list: Vec<Value> = swaps.iter().map(|s| json!({ "slot": s.slot, "item": s.item })).collect();
    let sim = engine.call("compare_set", json!({ "swaps": list })).await.map_err(|e| format!("{e:#}"))?;
    Ok(analysis::purchase_sim(&sim, dps_weight, ehp_weight))
}

/// Slots the trade search supports (same list as the app's `SEARCHABLE`).
const SEARCHABLE: &[&str] =
    &["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Belt"];

#[tauri::command]
async fn list_leagues(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let ls = state.trade.leagues().await.map_err(|e| format!("{e:#}"))?;
    *state.leagues.lock().await = Some(ls.clone());
    Ok(ls)
}

#[tauri::command]
fn default_rates() -> HashMap<String, f64> {
    analysis::default_rates()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Rates {
    league: String,
    /// Trade currency id -> value in exalts.
    rates: HashMap<String, f64>,
    /// "poe.ninja", "poe.ninja direto", "cache" or "tabela" (the rough built-in table).
    source: String,
    updated_at: Option<u64>,
    divine_in_exalted: f64,
    error: Option<String>,
}

/// Currency values of a league for pricing listings: poe.ninja, else the built-in table.
#[tauri::command]
async fn currency_rates(state: State<'_, AppState>, league: Option<String>) -> Result<Rates, String> {
    let league = match league.filter(|l| !l.is_empty()) {
        Some(l) => l,
        None => state.league().await,
    };
    let mut table = analysis::default_rates();
    match state.prices.snapshot(&league).await {
        Ok(s) => {
            table.extend(s.rates());
            Ok(Rates {
                league,
                rates: table,
                source: s.source.clone(),
                updated_at: Some(s.updated_at),
                divine_in_exalted: s.divine_in_exalted,
                error: None,
            })
        }
        Err(e) => Ok(Rates {
            league,
            divine_in_exalted: table["divine"],
            rates: table,
            source: "tabela".into(),
            updated_at: None,
            error: Some(format!("{e:#}")),
        }),
    }
}

/// The whole price list of a league (currency and uniques), for screens that list prices.
#[tauri::command]
async fn price_snapshot(state: State<'_, AppState>, league: Option<String>) -> Result<Arc<PriceSnapshot>, String> {
    let league = match league.filter(|l| !l.is_empty()) {
        Some(l) => l,
        None => state.league().await,
    };
    state.prices.snapshot(&league).await.map_err(|e| format!("{e:#}"))
}

/// Remembers the league picked in the app (prices and the item panel use it).
#[tauri::command]
fn set_league(app: AppHandle, state: State<'_, AppState>, league: String) {
    let opts = {
        let mut o = state.oracle_options.lock().unwrap();
        if o.league == league {
            return;
        }
        o.league = league;
        state.reset_watch(&app);
        o.clone()
    };
    save_oracle_options(&app, &opts);
}

/// Mede o equipamento no PoB antes de escolher os espaços. Nenhuma consulta ao trade.
#[tauri::command]
async fn slot_strengths(
    app: AppHandle, state: State<'_, AppState>, slots: Vec<String>, dps_weight: f64, ehp_weight: f64,
) -> Result<HashMap<String, Value>, String> {
    let _change = state.build_change.lock().await;
    if state.running.load(Ordering::SeqCst) {
        return Err("aguarde a busca terminar".into());
    }
    let engine = state.engine(&app).await?;
    let mut strengths = HashMap::new();
    for slot in slots.into_iter().filter(|s| SEARCHABLE.contains(&s.as_str())) {
        if state.running.load(Ordering::SeqCst) {
            return Err("aguarde a busca terminar".into());
        }
        let strength = engine.call("slot_strength", json!({
            "slot": slot, "dpsWeight": dps_weight, "ehpWeight": ehp_weight, "tradeType": "securable",
        })).await.map_err(|e| format!("{e:#}"))?;
        strengths.insert(slot, strength);
    }
    Ok(strengths)
}

async fn wait_for_build_change(build_change: &Mutex<()>, cancel: &AtomicBool) -> bool {
    trade::until_cancelled(cancel, async {
        drop(build_change.lock().await);
        Ok(())
    }).await.is_ok() && !cancel.load(Ordering::SeqCst)
}

#[cfg(test)]
#[tokio::test]
async fn cancelar_a_busca_desiste_da_espera_pela_build() {
    let build_change = Mutex::new(());
    let guard = build_change.lock().await;
    let cancel = AtomicBool::new(false);
    let wait = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        tokio::join!(wait_for_build_change(&build_change, &cancel), async {
            tokio::task::yield_now().await;
            cancel.store(true, Ordering::SeqCst);
        })
    });
    assert!(!wait.await.unwrap().0);
    drop(guard);
    cancel.store(false, Ordering::SeqCst);
    assert!(wait_for_build_change(&build_change, &cancel).await);
}

/// Starts the search in the background. Progress arrives as `analysis` events.
#[tauri::command]
async fn start_analysis(
    app: AppHandle, state: State<'_, AppState>, options: AnalysisOptions, refresh: Option<bool>,
) -> Result<(), String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("uma análise já está rodando".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    // Uma troca de build, de inimigo ou simulação de compra em curso termina primeiro.
    if !wait_for_build_change(&state.build_change, &state.cancel).await {
        state.running.store(false, Ordering::SeqCst);
        let _ = app.emit("analysis", Progress::Done);
        return Ok(());
    }
    let engine = match state.engine(&app).await {
        Ok(e) => e,
        Err(e) => {
            state.running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };
    let source = app.clone();
    let restart: analysis::EngineSource = Arc::new(move || {
        let app = source.clone();
        Box::pin(async move { app.state::<AppState>().engine(&app).await })
    });
    let analysis = Analysis::new(engine, state.trade.clone(), state.cancel.clone(), Some(restart));
    let running = state.running.clone();
    let cache = state.search_cache.clone();
    if refresh.unwrap_or(false) {
        cache.lock().unwrap().invalidate_slots(&options.slots);
    }
    tauri::async_runtime::spawn(async move {
        let emit = |p: Progress| {
            let _ = app.emit("analysis", p);
        };
        let _ = analysis.run(options, &cache, emit).await;
        running.store(false, Ordering::SeqCst);
        let _ = app.emit("analysis", Progress::Done);
    });
    Ok(())
}

const POE_URL: &str = "https://www.pathofexile.com";
const LOGIN_WINDOW: &str = "poe-login";

/// Reads POESESSID from the app's cookie store (shared by all its webviews).
fn read_session(app: &AppHandle) -> Option<String> {
    let win = app.get_webview_window("main")?;
    let cookies = win.cookies_for_url(POE_URL.parse().ok()?).ok()?;
    cookies.into_iter().find(|c| c.name() == "POESESSID").map(|c| c.value().to_string())
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AuthState {
    logged_in: bool,
}

/// Restores a login from an earlier run, if the site's cookie is still there.
#[tauri::command]
async fn auth_status(app: AppHandle, state: State<'_, AppState>) -> Result<AuthState, String> {
    // Cookies must be read off the command thread (WebView2 deadlocks otherwise).
    let a = app.clone();
    let session = tauri::async_runtime::spawn_blocking(move || read_session(&a)).await.map_err(|e| e.to_string())?;
    // A GGG dá POESESSID até a visitantes anônimos: só vale se a conta estiver logada de fato.
    let session = match session {
        Some(s) if state.trade.check_session(&s).await.is_logged_in() => Some(s),
        _ => None,
    };
    state.trade.set_session(session);
    Ok(AuthState { logged_in: state.trade.logged_in() })
}

/// Opens the official login page in its own window. The password is typed on GGG's page;
/// the app only reads the resulting session cookie, never the credentials.
#[tauri::command]
async fn open_login(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = w.set_focus();
        return Ok(());
    }
    let url: tauri::Url = format!("{POE_URL}/login").parse().map_err(|e: url::ParseError| e.to_string())?;
    let handle = app.clone();
    let checking = Arc::new(std::sync::atomic::AtomicBool::new(false));
    WebviewWindowBuilder::new(&app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("Entrar no Path of Exile")
        .inner_size(520.0, 760.0)
        .on_page_load(move |_win, payload| {
            if payload.event() != tauri::webview::PageLoadEvent::Finished {
                return;
            }
            // Fora da página de login, o cookie só conta depois que a GGG confirma a conta logada
            // (páginas intermediárias e visitantes anônimos também têm POESESSID).
            if payload.url().path().starts_with("/login") {
                return;
            }
            // Uma validação por vez: carregamentos em sequência não geram pedidos repetidos.
            if checking.swap(true, Ordering::SeqCst) {
                return;
            }
            let handle = handle.clone();
            let checking = checking.clone();
            std::thread::spawn(move || {
                let session = read_session(&handle);
                tauri::async_runtime::spawn(async move {
                    if let Some(session) = session {
                        let trade = handle.state::<AppState>().trade.clone();
                        if trade.check_session(&session).await.is_logged_in() {
                            trade.set_session(Some(session));
                            let _ = handle.emit("auth", AuthState { logged_in: true });
                            if let Some(w) = handle.get_webview_window(LOGIN_WINDOW) {
                                let _ = w.close();
                            }
                        }
                    }
                    checking.store(false, Ordering::SeqCst);
                });
            });
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn logout(app: AppHandle, state: State<'_, AppState>) -> Result<AuthState, String> {
    state.trade.set_session(None);
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(win) = a.get_webview_window("main") {
            if let Ok(cookies) = win.cookies_for_url(POE_URL.parse().unwrap()) {
                for c in cookies.into_iter().filter(|c| c.name() == "POESESSID") {
                    let _ = win.delete_cookie(c);
                }
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(AuthState { logged_in: false })
}

// ---------------------------------------------------------------------------------------------
// Profit finder ("Oportunidades")

/// Items that trade in bulk (currency, essences, omens...), with Portuguese names when the
/// Brazilian site's list is available.
async fn bulk_catalog(state: &AppState) -> Result<Vec<flip::BulkItem>, String> {
    let en = state.oracle.data(&state.trade, i18n::Lang::En, "static").await.map_err(|e| format!("{e:#}"))?;
    let pt = state.oracle.data(&state.trade, i18n::Lang::PtBr, "static").await.ok();
    Ok(flip::catalog(&en, pt.as_ref()))
}

#[tauri::command]
async fn flip_catalog(state: State<'_, AppState>) -> Result<Vec<flip::BulkItem>, String> {
    bulk_catalog(&state).await
}

/// Starts watching the trade site for deals. Progress and deals arrive as `flip` events.
/// Rounds repeat every `repeatMinutes` until `stop_flip`.
#[tauri::command]
async fn start_flip(app: AppHandle, state: State<'_, AppState>, options: flip::FlipOptions) -> Result<(), String> {
    if state.flip_running.swap(true, Ordering::SeqCst) {
        return Err("a busca de oportunidades já está rodando".into());
    }
    state.flip_cancel.store(false, Ordering::SeqCst);
    let catalog = match bulk_catalog(&state).await {
        Ok(c) => c,
        Err(e) => {
            state.flip_running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };
    let scanner = flip::Scanner { trade: state.trade.clone(), cancel: state.flip_cancel.clone() };
    let prices = state.prices.clone();
    let running = state.flip_running.clone();
    tauri::async_runtime::spawn(async move {
        let emit = |e: flip::FlipEvent| {
            let _ = app.emit("flip", e);
        };
        loop {
            let reference = match prices.snapshot(&options.league).await {
                Ok(s) => flip::reference_from_prices(&s),
                Err(_) => flip::fallback_reference(&scanner.trade, &options.league).await,
            };
            let res = scanner.round(&catalog, &reference, &options, &emit).await;
            let stop = scanner.cancel.load(Ordering::Relaxed) || res.is_err() || options.repeat_minutes == 0;
            let (checked, found) = res.unwrap_or((0, 0));
            emit(flip::FlipEvent::RoundDone { checked, found, next_in: (!stop).then_some(options.repeat_minutes * 60) });
            if stop {
                break;
            }
            // Wait for the next round, checking the stop flag every second.
            for _ in 0..options.repeat_minutes * 60 {
                if scanner.cancel.load(Ordering::Relaxed) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            if scanner.cancel.load(Ordering::Relaxed) {
                break;
            }
        }
        emit(flip::FlipEvent::Done);
        running.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[tauri::command]
fn stop_flip(state: State<'_, AppState>) {
    state.flip_cancel.store(true, Ordering::SeqCst);
}

/// Puts a whisper on the clipboard, for the player to paste in the game's chat.
#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| format!("não foi possível copiar: {e}"))
}

#[tauri::command]
fn cancel_analysis(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------------------------
// Item oracle

const ORACLE_WINDOW: &str = "oracle";
static ITEM_CAPTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Analyses item text copied from the game (any supported language).
#[tauri::command]
async fn analyze_item(app: AppHandle, state: State<'_, AppState>, text: String) -> Result<OracleResult, String> {
    run_oracle(&app, &state, &text).await
}

async fn run_oracle(app: &AppHandle, state: &AppState, text: &str) -> Result<OracleResult, String> {
    let engine = state.engine(app).await?;
    let opts = state.oracle_options.lock().unwrap().clone();
    let imported = state.build_imported.load(Ordering::SeqCst);
    let league = state.league().await;
    let craft_rates = state.prices_quick(&league).await.map(|p| p.craft_rates());
    state.oracle.analyze(&engine, &state.trade, text, &opts, imported, craft_rates).await.map_err(|e| format!("{e:#}"))
}

/// How much the item is worth (pasted text; the hotkey sends `price` events instead).
#[tauri::command]
async fn price_item(state: State<'_, AppState>, text: String) -> Result<PriceCheck, String> {
    let id = state.reading.load(Ordering::SeqCst);
    run_price(&state, &text, id, &|_| {}).await
}

async fn run_price(
    state: &AppState,
    text: &str,
    id: u64,
    on_wait: &(dyn Fn(std::time::Duration) + Send + Sync),
) -> Result<PriceCheck, String> {
    let league = state.league().await;
    let prices = state.prices_quick(&league).await;
    let reading = state.reading.clone();
    let cancelled = move || reading.load(Ordering::SeqCst) != id;
    let hooks = pricecheck::Hooks { on_wait, cancelled: &cancelled };
    // The engine only helps widen a search with too few results; don't wait for it to start.
    let engine = state.engine.lock().await.clone().filter(|e| e.is_alive());
    let mut pc = pricecheck::check(&state.oracle, &state.trade, engine.as_deref(), prices.as_deref(), text, &league, &hooks)
        .await
        .map_err(|e| format!("{e:#}"))?;
    pc.flip = flip::for_check(&pc);
    Ok(pc)
}

/// Runs a search body on the trade site and returns the link that shows it there.
#[tauri::command]
async fn trade_search_url(state: State<'_, AppState>, body: Value) -> Result<String, String> {
    let league = state.league().await;
    let found = state.trade.search(&league, &body, &|_| {}).await.map_err(|e| format!("{e:#}"))?;
    Ok(trade::search_url(&league, &found.id))
}

#[tauri::command]
fn oracle_options(state: State<'_, AppState>) -> OracleOptions {
    state.oracle_options.lock().unwrap().clone()
}

/// Updates weights, currency values and the hotkey. Returns the options in effect.
#[tauri::command]
fn set_oracle_options(app: AppHandle, state: State<'_, AppState>, options: OracleOptions) -> Result<OracleOptions, String> {
    let mut options = options;
    options.alerts = options.alerts.clamped();
    let old = state.oracle_options.lock().unwrap().clone();
    if options.hotkey != old.hotkey || options.regex_hotkey != old.regex_hotkey {
        for hk in [&options.hotkey, &options.regex_hotkey] {
            if hotkey::is_game_copy(hk) {
                return Err("esse atalho é a cópia do próprio jogo; escolha outro".into());
            }
        }
        if options.hotkey.eq_ignore_ascii_case(&options.regex_hotkey) {
            return Err("os dois atalhos são iguais; escolha outro".into());
        }
        if let Err(e) = register_hotkeys(&app, &options.hotkey, &options.regex_hotkey) {
            // Keep the ones that worked.
            let _ = register_hotkeys(&app, &old.hotkey, &old.regex_hotkey);
            return Err(e);
        }
    }
    {
        let mut current = state.oracle_options.lock().unwrap();
        let alerts_changed = serde_json::to_value(&options.alerts).ok() != serde_json::to_value(&current.alerts).ok();
        let lower_ceiling = options.alerts.max_price_ex < current.alerts.max_price_ex;
        let league_changed = options.league != current.league;
        *current = options.clone();
        if league_changed {
            state.reset_watch(&app);
        } else if alerts_changed {
            state.watch_round.fetch_add(1, Ordering::SeqCst);
            if lower_ceiling {
                state.watch.apply_price_ceiling(options.alerts.max_price_ex);
                let _ = app.emit("alerts", state.watch.snapshot());
            }
            state.watch_wake.store(true, Ordering::SeqCst);
        }
    }
    save_oracle_options(&app, &options);
    Ok(options)
}

/// Warnings for a hotkey: needs two hands, clashes with the game or other tools.
#[tauri::command]
fn check_hotkey(hotkey: String) -> Vec<String> {
    hotkey::warnings(&hotkey)
}

#[tauri::command]
fn default_craft_rates() -> HashMap<String, f64> {
    craft::default_craft_rates()
}

#[tauri::command]
fn close_oracle_window(app: AppHandle) {
    if let Some(w) = app.get_webview_window(ORACLE_WINDOW) {
        let _ = w.hide();
    }
}

fn options_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("oracle.json"))
}

fn load_oracle_options(app: &AppHandle) -> OracleOptions {
    options_file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<OracleOptions>(&t).ok())
        .unwrap_or_default()
        .migrate()
}

fn save_oracle_options(app: &AppHandle, opts: &OracleOptions) {
    if let Some(f) = options_file(app) {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, serde_json::to_string_pretty(opts).unwrap_or_default());
    }
}

/// Opens (or brings back) the small always-on-top window next to the mouse.
fn show_oracle_window(app: &AppHandle) {
    let win = match app.get_webview_window(ORACLE_WINDOW) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, ORACLE_WINDOW, WebviewUrl::App("index.html".into()))
            .title("Oráculo de itens")
            .inner_size(480.0, 760.0)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(true)
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(_) => return,
        },
    };
    // Beside the cursor, kept on the cursor's monitor.
    if let (Ok(cursor), Ok(Some(monitor))) = (app.cursor_position(), win.current_monitor()) {
        let size = win.outer_size().unwrap_or(tauri::PhysicalSize::new(480, 760));
        let mpos = monitor.position();
        let msize = monitor.size();
        let mut x = cursor.x as i32 + 24;
        if x + size.width as i32 > mpos.x + msize.width as i32 {
            x = cursor.x as i32 - 24 - size.width as i32;
        }
        let x = clamp_panel_axis(x, mpos.x, msize.width, size.width);
        let y = clamp_panel_axis(cursor.y as i32 - size.height as i32 / 3, mpos.y, msize.height, size.height);
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    let _ = win.show();
    let _ = win.set_focus();
}

fn clamp_panel_axis(pos: i32, origin: i32, monitor_size: u32, panel_size: u32) -> i32 {
    let end = i64::from(origin) + i64::from(monitor_size.saturating_sub(panel_size));
    pos.clamp(origin, end.min(i64::from(i32::MAX)) as i32)
}

#[cfg(test)]
#[test]
fn pins_oversized_panel_to_monitor_origin() {
    assert_eq!(clamp_panel_axis(700, 0, 1080, 1140), 0);
    assert_eq!(clamp_panel_axis(-600, -1920, 1920, 2000), -1920);
    assert_eq!(clamp_panel_axis(900, 0, 1080, 760), 320);
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum OracleEvent {
    Reading { id: u64 },
    /// A new build: earlier readings are void.
    Reset { id: u64 },
    Result { id: u64, result: Box<OracleResult> },
    Error {
        id: u64,
        message: String,
        /// The copied item, so the panel can show what was read when nothing else came back.
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    Waystone { id: u64, check: Box<waystone::WaystoneCheck> },
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum PriceEvent {
    Waiting { id: u64, seconds: u64 },
    Result { id: u64, price: Box<PriceCheck> },
    Error { id: u64, message: String },
}

fn on_hotkey(app: AppHandle) {
    if !hotkey::game_focused() {
        return;
    }
    let reading = app.state::<AppState>().reading.clone();
    let id = reading.fetch_add(1, Ordering::SeqCst) + 1;
    // Clipboard and key simulation block briefly; keep them off the event loop.
    std::thread::spawn(move || {
        let copied = {
            let _capture = ITEM_CAPTURE.lock().unwrap();
            if reading.load(Ordering::SeqCst) != id {
                return;
            }
            hotkey::copy_item()
        };
        if reading.load(Ordering::SeqCst) != id {
            return;
        }
        show_oracle_window(&app);
        let _ = app.emit("oracle", OracleEvent::Reading { id });
        let text = match copied {
            Ok(t) if hotkey::looks_like_item(&t) => t,
            Ok(_) => {
                let message = "o texto copiado não é um item".to_string();
                let _ = app.emit("price", PriceEvent::Error { id, message: message.clone() });
                let _ = app.emit("oracle", OracleEvent::Error { id, message, source: None });
                return;
            }
            Err(e) => {
                let message = format!("{e:#}");
                let _ = app.emit("price", PriceEvent::Error { id, message: message.clone() });
                let _ = app.emit("oracle", OracleEvent::Error { id, message, source: None });
                return;
            }
        };
        start_reading(app, text, id);
    });
}

/// Price and analysis run side by side; each part shows up in the panel when it is ready.
/// A waystone gets the waystone check instead.
fn start_reading(app: AppHandle, text: String, id: u64) {
    *app.state::<AppState>().last_reading.lock().unwrap() = Some(std::time::Instant::now());
    remember_lang(&app, &text);
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if let Some(check) = waystone_check(&state, &text).await {
            if state.reading.load(Ordering::SeqCst) == id {
                let _ = app.emit("oracle", OracleEvent::Waystone { id, check: Box::new(check) });
            }
            return;
        }
        start_item_reading(app.clone(), text, id);
    });
}

/// The game's language, from the item just read (the vendor search is written in it).
fn remember_lang(app: &AppHandle, text: &str) {
    let Some(lang) = i18n::detect(text) else { return };
    let state = app.state::<AppState>();
    let opts = {
        let mut o = state.oracle_options.lock().unwrap();
        if o.game_lang == lang.code() {
            return;
        }
        o.game_lang = lang.code().into();
        o.clone()
    };
    save_oracle_options(app, &opts);
}

fn lang_of(code: &str) -> i18n::Lang {
    if code == "pt-BR" { i18n::Lang::PtBr } else { i18n::Lang::En }
}

/// Waystone check of a copied item, or None when it is not a waystone.
async fn waystone_check(state: &AppState, text: &str) -> Option<waystone::WaystoneCheck> {
    let lang = i18n::detect(text)?;
    let translator = state.oracle.translator(&state.trade, lang).await.ok();
    let english = match (lang, &translator) {
        (i18n::Lang::En, _) => text.to_string(),
        (_, Some(t)) => t.translate(text).text,
        // No stat list: only the class line can tell.
        (_, None) => text.lines().take(2).collect::<Vec<_>>().join("\n").replace("Pedras-Guia", "Waystones"),
    };
    if !waystone::is_waystone(&english) && !text.lines().next().is_some_and(|l| l.to_lowercase().contains("pedra")) {
        return None;
    }
    let profile = state.profile.lock().unwrap().clone();
    let local = if lang == i18n::Lang::En { None } else { translator.as_deref() };
    let mut check = waystone::check(text, local, profile.as_ref());
    if lang != i18n::Lang::En && translator.is_none() {
        waystone::mark_all_unread(&mut check);
    }
    if let Some(t) = &translator {
        let bad = waystone::dangerous_templates(t.templates().map(|(en, _)| en), profile.as_ref());
        let (s, left_out) = vendor::avoid_with_left_out(&bad, t);
        check.avoid_search = (!s.is_empty()).then_some(s);
        check.avoid_left_out = left_out;
    }
    Some(check)
}

fn start_item_reading(app: AppHandle, text: String, id: u64) {
    let (a, t) = (app.clone(), text.clone());
    tauri::async_runtime::spawn(async move {
        let state = a.state::<AppState>();
        let ev = match run_oracle(&a, &state, &t).await {
            Ok(r) => OracleEvent::Result { id, result: Box::new(r) },
            Err(message) => OracleEvent::Error { id, message, source: Some(t.clone()) },
        };
        let _ = a.emit("oracle", ev);
    });
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let waiter = app.clone();
        let on_wait = move |d: std::time::Duration| {
            let _ = waiter.emit("price", PriceEvent::Waiting { id, seconds: d.as_secs().max(1) });
        };
        let ev = match run_price(&state, &text, id, &on_wait).await {
            Ok(p) => PriceEvent::Result { id, price: Box::new(p) },
            Err(message) => PriceEvent::Error { id, message },
        };
        if state.reading.load(Ordering::SeqCst) == id {
            let _ = app.emit("price", ev);
        }
    });
}

/// Reads pasted item text the same way the hotkey does (events included).
#[tauri::command]
fn read_item(app: AppHandle, state: State<'_, AppState>, text: String) -> u64 {
    let id = state.reading.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit("oracle", OracleEvent::Reading { id });
    start_reading(app.clone(), text, id);
    id
}

fn register_hotkeys(app: &AppHandle, item: &str, regex: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    gs.on_shortcut(item, |app, _sc, ev| {
        if ev.state == ShortcutState::Pressed {
            on_hotkey(app.clone());
        }
    })
    .map_err(|e| format!("não foi possível registrar o atalho {item}: {e}"))?;
    gs.on_shortcut(regex, |app, _sc, ev| {
        if ev.state == ShortcutState::Pressed {
            on_regex_hotkey(app.clone());
        }
    })
    .map_err(|e| format!("não foi possível registrar o atalho {regex}: {e}"))
}

// ---------------------------------------------------------------------------------------------
// Vendor search (Alt+R)

async fn make_vendor_search(state: &AppState) -> Result<vendor::VendorSearch, String> {
    let profile = state.profile.lock().unwrap().clone().ok_or("importe a build primeiro: a busca do vendedor sai dela")?;
    let code = {
        let o = state.oracle_options.lock().unwrap();
        if o.game_lang.is_empty() { "en".to_string() } else { o.game_lang.clone() }
    };
    let lang = lang_of(&code);
    let t = state.oracle.translator(&state.trade, lang).await.map_err(|e| format!("lista de mods do trade: {e:#}"))?;
    Ok(vendor::for_build(&profile, &t, lang.code()))
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum VendorEvent {
    Copied { search: Box<vendor::VendorSearch> },
    Error { message: String },
}

/// Alt+R in the game: puts the vendor search on the clipboard, without opening any window
/// (the player pastes it with Ctrl+V in the vendor's search box). Only errors show the panel.
fn on_regex_hotkey(app: AppHandle) {
    if !hotkey::game_focused() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let ev = match make_vendor_search(&state).await {
            Ok(s) if s.text.is_empty() => VendorEvent::Error { message: "a build não pediu nada que dê para buscar no vendedor".into() },
            Ok(s) => match copy_text(s.text.clone()) {
                Ok(()) => VendorEvent::Copied { search: Box::new(s) },
                Err(message) => VendorEvent::Error { message },
            },
            Err(message) => VendorEvent::Error { message },
        };
        if matches!(ev, VendorEvent::Error { .. }) {
            show_oracle_window(&app);
        }
        let _ = app.emit("vendor", ev);
    });
}

/// The vendor search for the screens (and the "Copiar" button).
#[tauri::command]
async fn vendor_search(state: State<'_, AppState>) -> Result<vendor::VendorSearch, String> {
    make_vendor_search(&state).await
}

// ---------------------------------------------------------------------------------------------
// Cheap-upgrade alerts

#[tauri::command]
fn alerts_state(state: State<'_, AppState>) -> AlertsState {
    state.watch.snapshot()
}

#[tauri::command]
fn dismiss_alert(app: AppHandle, state: State<'_, AppState>, listing_id: String) {
    let _options = state.oracle_options.lock().unwrap();
    state.watch.dismiss(&listing_id);
    let _ = app.emit("alerts", state.watch.snapshot());
}

/// Sleeps up to `secs`, returning early when something wakes the watch.
async fn watch_sleep(state: &AppState, secs: u64) {
    for _ in 0..secs {
        if state.watch_wake.swap(false, Ordering::SeqCst) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// The watch runs for the whole life of the app and does nothing while alerts are off.
async fn alert_loop(app: AppHandle) {
    let state = app.state::<AppState>();
    let emit = |status: &str, running: bool| {
        let _options = state.oracle_options.lock().unwrap();
        state.watch.set_status(status, running);
        let _ = app.emit("alerts", state.watch.snapshot());
    };
    loop {
        let (round, all) = {
            let options = state.oracle_options.lock().unwrap();
            (state.watch_round.load(Ordering::SeqCst), options.clone())
        };
        let opts = all.alerts.clone().clamped();
        let imported = state.build_imported.load(Ordering::SeqCst);
        if !opts.enabled {
            emit("desligado", false);
            watch_sleep(&state, 3600).await;
            continue;
        }
        if !imported {
            emit("importe a build para vigiar o trade", false);
            watch_sleep(&state, 3600).await;
            continue;
        }
        if state.running.load(Ordering::SeqCst) {
            emit("esperando a busca de upgrades terminar", false);
            watch_sleep(&state, 30).await;
            continue;
        }
        let Ok(engine) = state.engine(&app).await else {
            emit("o Path of Building não abriu", false);
            watch_sleep(&state, 300).await;
            continue;
        };
        let league = state.league().await;
        let mut rates = analysis::default_rates();
        if let Some(p) = state.prices_quick(&league).await {
            rates.extend(p.rates());
        }
        let build_slots = state.build_slots.lock().unwrap().clone();
        let slots: Vec<String> = if opts.slots.is_empty() {
            build_slots
        } else {
            opts.slots.iter().filter(|s| build_slots.contains(s)).cloned().collect()
        };
        // A PoB that dies here is restarted by the next round's `state.engine`.
        let analysis = Analysis::new(engine, state.trade.clone(), Arc::new(AtomicBool::new(false)), None);
        let mut stopped = None;
        // A new build or new options since the round began (alerts turned off, another price
        // ceiling...): drop what this round found and start over with the new setup at once.
        let stale = || state.watch_round.load(Ordering::SeqCst) != round;
        for slot in &slots {
            // The player is pricing items: leave the trade's limits to the hotkey.
            loop {
                let recent = state.last_reading.lock().unwrap().is_some_and(|t| t.elapsed() < alerts::QUIET_AFTER_READING);
                if !recent {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
            if stale() || state.watch_wake.load(Ordering::SeqCst) || state.running.load(Ordering::SeqCst) {
                break;
            }
            // Se o trade estiver ocupado, deixa a cota para a busca de upgrades e o Alt+D.
            let busy = alerts::MAX_TRADE_WAIT;
            if state.trade.wait_hint("search").await > busy || state.trade.wait_hint("fetch").await > busy {
                stopped = Some("limite do trade".to_string());
                break;
            }
            let label = SLOT_PT.iter().find(|(k, _)| k == slot).map(|(_, v)| *v).unwrap_or(slot);
            emit(&format!("olhando {label}"), true);
            let a = AnalysisOptions {
                league: league.clone(),
                slots: vec![slot.clone()],
                dps_weight: all.dps_weight,
                ehp_weight: all.ehp_weight,
                listings_per_slot: 10,
                rates: rates.clone(),
                // A vigia usa uma busca por espaço, sob o teto do alerta.
                max_price_ex: Some(opts.max_price_ex),
                defense_targets: None,
                min_gain: opts.min_gain,
            };
            match alerts::watch_slot(&analysis, slot, &a).await {
                Ok(found) => {
                    let _options = state.oracle_options.lock().unwrap();
                    if stale() {
                        break;
                    }
                    if state.watch.offer(found, &opts, alerts::now()) > 0 {
                        let _ = app.emit("alerts", state.watch.snapshot());
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
                        }
                    }
                }
                Err((true, msg)) => {
                    stopped = Some(msg);
                    break;
                }
                Err((false, _)) => {}
            }
            watch_sleep(&state, alerts::SLOT_PAUSE.as_secs()).await;
        }
        {
            let _options = state.oracle_options.lock().unwrap();
            if stale() {
                continue;
            }
            state.watch.state.lock().unwrap().last_round = Some(alerts::now());
        }
        let status = match stopped {
            Some(_) => format!("o trade pediu uma pausa: volto em {} min", opts.every_minutes),
            None => format!("próxima olhada em {} min", opts.every_minutes),
        };
        emit(&status, false);
        watch_sleep(&state, opts.every_minutes * 60).await;
    }
}

const SLOT_PT: &[(&str, &str)] = &[
    ("Weapon 1", "a arma"), ("Weapon 2", "a arma secundária"), ("Helmet", "o elmo"), ("Body Armour", "o peitoral"),
    ("Gloves", "as luvas"), ("Boots", "as botas"), ("Amulet", "o amuleto"), ("Ring 1", "o anel 1"), ("Ring 2", "o anel 2"),
    ("Belt", "o cinto"),
];

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let trade = Arc::new(TradeClient::new(&contact()).expect("cliente HTTP"));
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let opts = load_oracle_options(&handle);
            let cache = handle.path().app_cache_dir().ok();
            let prices = Arc::new(PriceService::new(&contact(), cache.clone()).expect("cliente HTTP de preços"));
            app.manage(AppState {
                engine: Mutex::new(None),
                trade,
                cancel: Arc::new(AtomicBool::new(false)),
                running: Arc::new(AtomicBool::new(false)),
                oracle: Oracle::new(cache),
                oracle_options: std::sync::Mutex::new(opts.clone()),
                build_imported: AtomicBool::new(false),
                prices,
                leagues: Mutex::new(None),
                reading: Arc::new(AtomicU64::new(0)),
                flip_cancel: Arc::new(AtomicBool::new(false)),
                flip_running: Arc::new(AtomicBool::new(false)),
                profile: std::sync::Mutex::new(None),
                build_slots: std::sync::Mutex::new(Vec::new()),
                last_reading: std::sync::Mutex::new(None),
                watch: Arc::new(Watch::default()),
                watch_wake: Arc::new(AtomicBool::new(false)),
                watch_round: Arc::new(AtomicU64::new(0)),
                last_build: std::sync::Mutex::new(None),
                enemy: std::sync::Mutex::new(None),
                build_change: Mutex::new(()),
                search_cache: Default::default(),
            });
            if let Err(e) = register_hotkeys(&handle, &opts.hotkey, &opts.regex_hotkey) {
                eprintln!("{e}");
            }
            save_oracle_options(&handle, &opts);
            tauri::async_runtime::spawn(alert_loop(handle.clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            import_build,
            pob_builds,
            pob_build_modified,
            import_pob_file,
            list_leagues,
            default_rates,
            start_analysis,
            slot_strengths,
            cancel_analysis,
            auth_status,
            open_login,
            logout,
            analyze_item,
            oracle_options,
            set_oracle_options,
            default_craft_rates,
            close_oracle_window,
            currency_rates,
            price_snapshot,
            set_league,
            price_item,
            trade_search_url,
            read_item,
            check_hotkey,
            flip_catalog,
            start_flip,
            stop_flip,
            copy_text,
            vendor_search,
            alerts_state,
            dismiss_alert,
            simulate_purchase,
            simulate_next_milestone,
            set_enemy
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
