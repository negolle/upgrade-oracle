mod analysis;
mod buildcode;
mod engine;
mod trade;

use analysis::{Analysis, AnalysisOptions, Progress};
use engine::{Engine, EngineConfig};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex;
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
    let engine = state.engine(&app).await?;
    let mut build = engine.call("load_build", json!({ "xml": xml })).await.map_err(|e| format!("{e:#}"))?;
    build["pobVersion"] = json!(engine.pob_version);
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let trade = Arc::new(TradeClient::new(&contact()).expect("cliente HTTP"));
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState {
            engine: Mutex::new(None),
            trade,
            cancel: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicBool::new(false)),
        })
        .invoke_handler(tauri::generate_handler![
            import_build,
            list_leagues,
            default_rates,
            start_analysis,
            cancel_analysis,
            auth_status,
            open_login,
            logout
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
