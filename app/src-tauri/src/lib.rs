mod analysis;
mod buildcode;
mod craft;
mod engine;
mod flip;
mod hotkey;
mod i18n;
mod oracle;
mod pricecheck;
mod prices;
mod trade;

use analysis::{Analysis, AnalysisOptions, Progress};
use engine::{Engine, EngineConfig};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex;
use oracle::{Oracle, OracleOptions, OracleResult};
use pricecheck::PriceCheck;
use prices::{PriceService, PriceSnapshot};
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
}

impl AppState {
    async fn engine(&self, app: &AppHandle) -> Result<Arc<Engine>, String> {
        let mut guard = self.engine.lock().await;
        if let Some(e) = guard.as_ref() {
            return Ok(e.clone());
        }
        let resources = app.path().resource_dir().ok();
        let cfg = EngineConfig::locate(resources.as_deref()).map_err(|e| format!("{e:#}"))?;
        let engine = Arc::new(Engine::start(&cfg).await.map_err(|e| format!("{e:#}"))?);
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
}

/// Decodes a build code and loads it into PoB. Returns class, main skill, stats and items.
#[tauri::command]
async fn import_build(app: AppHandle, state: State<'_, AppState>, code: String) -> Result<Value, String> {
    let xml = buildcode::decode(&code).map_err(|e| format!("{e:#}"))?;
    let engine = state.engine(&app).await?;
    let mut build = engine.call("load_build", json!({ "xml": xml })).await.map_err(|e| format!("{e:#}"))?;
    build["pobVersion"] = json!(engine.pob_version);
    state.build_imported.store(true, Ordering::SeqCst);
    Ok(build)
}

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
        o.clone()
    };
    save_oracle_options(&app, &opts);
}

/// Starts the search in the background. Progress arrives as `analysis` events.
#[tauri::command]
async fn start_analysis(app: AppHandle, state: State<'_, AppState>, options: AnalysisOptions) -> Result<(), String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("uma análise já está rodando".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let engine = match state.engine(&app).await {
        Ok(e) => e,
        Err(e) => {
            state.running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };
    let analysis = Analysis { engine, trade: state.trade.clone(), cancel: state.cancel.clone() };
    let running = state.running.clone();
    tauri::async_runtime::spawn(async move {
        let emit = |p: Progress| {
            let _ = app.emit("analysis", p);
        };
        let _ = analysis.run(options, emit).await;
        running.store(false, Ordering::SeqCst);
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
    WebviewWindowBuilder::new(&app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("Entrar no Path of Exile")
        .inner_size(520.0, 760.0)
        .on_page_load(move |_win, payload| {
            if payload.event() != tauri::webview::PageLoadEvent::Finished {
                return;
            }
            // Logged in once the site sets POESESSID and leaves the login page.
            if payload.url().path().starts_with("/login") {
                return;
            }
            let handle = handle.clone();
            std::thread::spawn(move || {
                if let Some(session) = read_session(&handle) {
                    handle.state::<AppState>().trade.set_session(Some(session));
                    let _ = handle.emit("auth", AuthState { logged_in: true });
                    if let Some(w) = handle.get_webview_window(LOGIN_WINDOW) {
                        let _ = w.close();
                    }
                }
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
    let engine = state.engine.lock().await.clone();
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
    let old = state.oracle_options.lock().unwrap().hotkey.clone();
    if options.hotkey != old {
        if hotkey::is_game_copy(&options.hotkey) {
            return Err("esse atalho é a cópia do próprio jogo; escolha outro".into());
        }
        if let Err(e) = register_hotkey(&app, &options.hotkey) {
            // Keep the one that worked.
            let _ = register_hotkey(&app, &old);
            return Err(e);
        }
    }
    *state.oracle_options.lock().unwrap() = options.clone();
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
        let y = (cursor.y as i32 - size.height as i32 / 3)
            .clamp(mpos.y, mpos.y + msize.height as i32 - size.height as i32);
        let _ = win.set_position(tauri::PhysicalPosition::new(x.max(mpos.x), y));
    }
    let _ = win.show();
    let _ = win.set_focus();
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum OracleEvent {
    Reading { id: u64 },
    Result { id: u64, result: Box<OracleResult> },
    Error { id: u64, message: String },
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
    // Clipboard and key simulation block briefly; keep them off the event loop.
    std::thread::spawn(move || {
        let copied = hotkey::copy_item();
        show_oracle_window(&app);
        let id = app.state::<AppState>().reading.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = app.emit("oracle", OracleEvent::Reading { id });
        let text = match copied {
            Ok(t) if hotkey::looks_like_item(&t) => t,
            Ok(_) => {
                let message = "o texto copiado não é um item".to_string();
                let _ = app.emit("price", PriceEvent::Error { id, message: message.clone() });
                let _ = app.emit("oracle", OracleEvent::Error { id, message });
                return;
            }
            Err(e) => {
                let message = format!("{e:#}");
                let _ = app.emit("price", PriceEvent::Error { id, message: message.clone() });
                let _ = app.emit("oracle", OracleEvent::Error { id, message });
                return;
            }
        };
        start_reading(app, text, id);
    });
}

/// Price and analysis run side by side; each part shows up in the panel when it is ready.
fn start_reading(app: AppHandle, text: String, id: u64) {
    let (a, t) = (app.clone(), text.clone());
    tauri::async_runtime::spawn(async move {
        let state = a.state::<AppState>();
        let ev = match run_oracle(&a, &state, &t).await {
            Ok(r) => OracleEvent::Result { id, result: Box::new(r) },
            Err(message) => OracleEvent::Error { id, message },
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

fn register_hotkey(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    gs.on_shortcut(shortcut, |app, _sc, ev| {
        if ev.state == ShortcutState::Pressed {
            on_hotkey(app.clone());
        }
    })
    .map_err(|e| format!("não foi possível registrar o atalho {shortcut}: {e}"))
}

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
            });
            if let Err(e) = register_hotkey(&handle, &opts.hotkey) {
                eprintln!("{e}");
            }
            save_oracle_options(&handle, &opts);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            import_build,
            list_leagues,
            default_rates,
            start_analysis,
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
            copy_text
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
