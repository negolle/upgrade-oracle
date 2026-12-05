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
use tauri::{AppHandle, Emitter, State};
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
    async fn engine(&self) -> Result<Arc<Engine>, String> {
        let mut guard = self.engine.lock().await;
        if let Some(e) = guard.as_ref() {
            return Ok(e.clone());
        }
        let cfg = EngineConfig::discover().map_err(|e| format!("{e:#}"))?;
        let engine = Arc::new(Engine::start(&cfg).await.map_err(|e| format!("{e:#}"))?);
        *guard = Some(engine.clone());
        Ok(engine)
    }
}

/// Decodes a build code and loads it into PoB. Returns class, main skill, stats and items.
#[tauri::command]
async fn import_build(state: State<'_, AppState>, code: String) -> Result<Value, String> {
    let xml = buildcode::decode(&code).map_err(|e| format!("{e:#}"))?;
    let engine = state.engine().await?;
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
    let engine = match state.engine().await {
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

#[tauri::command]
fn cancel_analysis(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let trade = Arc::new(TradeClient::new(&contact()).expect("cliente HTTP"));
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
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
            cancel_analysis
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
