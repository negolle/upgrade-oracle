mod analysis;
mod buildcode;
mod craft;
mod engine;
mod hotkey;
mod i18n;
mod oracle;
mod poeaccount;
mod trade;

use analysis::{Analysis, AnalysisOptions, Progress};
use engine::{Engine, EngineConfig};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex;
use oracle::{Oracle, OracleOptions, OracleResult};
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
    account: poeaccount::PoeAccount,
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
}

/// Decodes a build code and loads it into PoB. Returns class, main skill, stats and items.
#[tauri::command]
async fn import_build(app: AppHandle, state: State<'_, AppState>, code: String) -> Result<Value, String> {
    let xml = buildcode::decode(&code).map_err(|e| format!("{e:#}"))?;
    load_into_pob(&app, &state, "load_build", json!({ "xml": xml })).await
}

async fn load_into_pob(app: &AppHandle, state: &AppState, method: &str, params: Value) -> Result<Value, String> {
    let engine = state.engine(app).await?;
    let mut build = engine.call(method, params).await.map_err(|e| format!("{e:#}"))?;
    build["pobVersion"] = json!(engine.pob_version);
    state.build_imported.store(true, Ordering::SeqCst);
    Ok(build)
}

// ---------------------------------------------------------------------------------------------
// Path of Exile account (GGG's official API, as Path of Building uses it)

#[tauri::command]
async fn account_status(state: State<'_, AppState>) -> Result<poeaccount::AccountState, String> {
    Ok(state.account.state().await)
}

/// Opens GGG's authorization page in the browser and waits for the player to come back.
#[tauri::command]
async fn account_login(app: AppHandle, state: State<'_, AppState>) -> Result<poeaccount::AccountState, String> {
    use tauri_plugin_opener::OpenerExt;
    state
        .account
        .login(|url| app.opener().open_url(url, None::<&str>).map_err(|e| anyhow::anyhow!("não foi possível abrir o navegador ({e})")))
        .await
        .map_err(|e| format!("{e:#}"))?;
    let _ = app.get_webview_window("main").map(|w| w.set_focus());
    Ok(state.account.state().await)
}

#[tauri::command]
async fn account_logout(state: State<'_, AppState>) -> Result<poeaccount::AccountState, String> {
    state.account.logout().await;
    Ok(state.account.state().await)
}

#[tauri::command]
async fn account_characters(state: State<'_, AppState>) -> Result<Vec<poeaccount::CharacterInfo>, String> {
    state.account.characters().await.map_err(|e| format!("{e:#}"))
}

/// Downloads a character from the account and imports it the way PoB's Import tab does.
#[tauri::command]
async fn import_character(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<Value, String> {
    let character = state.account.character(&name).await.map_err(|e| format!("{e:#}"))?;
    let league = character["league"].clone();
    let mut build = load_into_pob(&app, &state, "load_character", json!({ "character": character })).await?;
    build["source"] = json!({ "character": name, "league": league });
    Ok(build)
}

#[tauri::command]
async fn list_leagues(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.trade.leagues().await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn default_rates() -> HashMap<String, f64> {
    analysis::default_rates()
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
    state.oracle.analyze(&engine, &state.trade, text, &opts, imported).await.map_err(|e| format!("{e:#}"))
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
        register_hotkey(&app, &options.hotkey)?;
    }
    *state.oracle_options.lock().unwrap() = options.clone();
    save_oracle_options(&app, &options);
    Ok(options)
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
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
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
    Reading,
    Result { result: Box<OracleResult> },
    Error { message: String },
}

fn on_hotkey(app: AppHandle) {
    if !hotkey::game_focused() {
        return;
    }
    // Clipboard and key simulation block briefly; keep them off the event loop.
    std::thread::spawn(move || {
        let copied = hotkey::copy_item();
        show_oracle_window(&app);
        let _ = app.emit("oracle", OracleEvent::Reading);
        let text = match copied {
            Ok(t) if hotkey::looks_like_item(&t) => t,
            Ok(_) => {
                let _ = app.emit("oracle", OracleEvent::Error { message: "o texto copiado não é um item".into() });
                return;
            }
            Err(e) => {
                let _ = app.emit("oracle", OracleEvent::Error { message: format!("{e:#}") });
                return;
            }
        };
        tauri::async_runtime::spawn(async move {
            let state = app.state::<AppState>();
            let ev = match run_oracle(&app, &state, &text).await {
                Ok(r) => OracleEvent::Result { result: Box::new(r) },
                Err(message) => OracleEvent::Error { message },
            };
            let _ = app.emit("oracle", ev);
        });
    });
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
            let account_store = handle.path().app_config_dir().ok().map(|d| d.join("poe-account.json"));
            let account = poeaccount::PoeAccount::new(&contact(), account_store)?;
            app.manage(AppState {
                engine: Mutex::new(None),
                trade,
                cancel: Arc::new(AtomicBool::new(false)),
                running: Arc::new(AtomicBool::new(false)),
                oracle: Oracle::new(cache),
                oracle_options: std::sync::Mutex::new(opts.clone()),
                build_imported: AtomicBool::new(false),
                account,
            });
            if let Err(e) = register_hotkey(&handle, &opts.hotkey) {
                eprintln!("{e}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            import_build,
            account_status,
            account_login,
            account_logout,
            account_characters,
            import_character,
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
            close_oracle_window
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
