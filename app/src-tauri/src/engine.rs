//! Runs Path of Building headless (engine/bridge.lua under LuaJIT) as a child process
//! and talks to it with one JSON request per line.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};

/// Where to find LuaJIT, the PoB checkout and the bridge script.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub luajit: PathBuf,
    /// PoB's `src` directory (the bridge must run from there).
    pub pob_src: PathBuf,
    pub bridge: PathBuf,
}

impl EngineConfig {
    /// Packaged app: files staged by scripts/stage-engine.mjs under `<resources>/engine`.
    /// Falls back to the repository layout for development.
    pub fn locate(resource_dir: Option<&Path>) -> Result<Self> {
        if let Some(dir) = resource_dir {
            let engine = dir.join("engine");
            let pob_src = engine.join("pob").join("src");
            if pob_src.join("HeadlessWrapper.lua").exists() {
                let exe = if cfg!(windows) { "luajit.exe" } else { "luajit" };
                let bundled = engine.join("bin").join(exe);
                let luajit = std::env::var_os("UO_LUAJIT")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| if bundled.exists() { bundled } else { PathBuf::from(exe) });
                return Ok(Self { luajit, pob_src, bridge: engine.join("bridge.lua") });
            }
        }
        Self::discover()
    }

    /// Development defaults: the repository layout, overridable with
    /// `UO_LUAJIT`, `UO_POB_DIR` and `UO_BRIDGE`.
    pub fn discover() -> Result<Self> {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pob_dir = std::env::var_os("UO_POB_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| repo.join("vendor/PathOfBuilding-PoE2"));
        let bridge = std::env::var_os("UO_BRIDGE")
            .map(PathBuf::from)
            .unwrap_or_else(|| repo.join("engine/bridge.lua"));
        let luajit = std::env::var_os("UO_LUAJIT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "luajit.exe" } else { "luajit" }));
        let pob_src = pob_dir.join("src");
        if !pob_src.join("HeadlessWrapper.lua").exists() {
            bail!(
                "Path of Building não encontrado em {}. Rode `git submodule update --init` ou defina UO_POB_DIR.",
                pob_dir.display()
            );
        }
        Ok(Self {
            luajit,
            pob_src: pob_src.canonicalize()?,
            bridge: bridge.canonicalize().context("engine/bridge.lua não encontrado")?,
        })
    }
}

/// Lua search paths use `?` as the module-name placeholder, so a Windows verbatim prefix
/// (`\\?\C:\...`, which `canonicalize` produces) breaks them. Strip it.
fn lua_safe(p: &Path) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        _ => s,
    }
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

/// A running engine. Calls are serialised by the bridge itself (one at a time, in order).
pub struct Engine {
    stdin: Mutex<ChildStdin>,
    pending: Pending,
    next_id: AtomicU64,
    /// Killed when PoB is given up on, so it doesn't live on while a call still holds this engine.
    child: std::sync::Mutex<Child>,
    pub pob_version: String,
    /// Cleared when PoB exits or stops answering: the app starts a new one on the next use.
    alive: Arc<AtomicBool>,
}

/// Longest a single PoB call may take. A stuck engine would otherwise hold the search, the
/// item panel and the alerts forever.
const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

impl Engine {
    pub async fn start(cfg: &EngineConfig) -> Result<Self> {
        let runtime_lua = cfg.pob_src.join("../runtime/lua");
        let lua_path = format!(
            "{0}/?.lua;{0}/?/init.lua;{1}",
            lua_safe(&runtime_lua),
            std::env::var("LUA_PATH").unwrap_or_else(|_| ";".into())
        );
        let mut cmd = Command::new(&cfg.luajit);
        cmd.arg(lua_safe(&cfg.bridge)).current_dir(&cfg.pob_src).env("LUA_PATH", lua_path);
        // Bundled C modules (lua-utf8) live next to the LuaJIT binary. On Windows LuaJIT
        // already searches the executable's folder; elsewhere point LUA_CPATH at it.
        if !cfg!(windows) && std::env::var_os("LUA_CPATH").is_none() {
            if let Some(bin) = cfg.luajit.parent().filter(|p| !p.as_os_str().is_empty()) {
                cmd.env("LUA_CPATH", format!("{}/?.so;;", lua_safe(bin)));
            }
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("não foi possível iniciar o LuaJIT ({})", cfg.luajit.display()))?;

        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
        let stderr = child.stderr.take().unwrap();

        // PoB logs go to stderr; keep the tail for error messages.
        let log_tail = Arc::new(Mutex::new(Vec::<String>::new()));
        {
            let log_tail = log_tail.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut tail = log_tail.lock().await;
                    tail.push(line);
                    if tail.len() > 50 {
                        tail.remove(0);
                    }
                }
            });
        }

        // The first line is the ready banner (or a startup error). PoB takes a few seconds.
        let first = tokio::time::timeout(std::time::Duration::from_secs(90), stdout.next_line())
            .await
            .map_err(|_| anyhow!("o Path of Building não respondeu em 90 s"))??;
        let banner: Value = match first {
            Some(line) => serde_json::from_str(&line)?,
            None => {
                let tail = log_tail.lock().await.join("\n");
                bail!("o Path of Building fechou ao iniciar:\n{tail}");
            }
        };
        if let Some(err) = banner.get("error").and_then(|e| e.as_str()) {
            let tail = log_tail.lock().await.join("\n");
            bail!("{err}\n{tail}");
        }
        let pob_version = banner["result"]["pobVersion"].as_str().unwrap_or("?").to_string();

        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        {
            let pending = pending.clone();
            let alive = alive.clone();
            tokio::spawn(async move {
                while let Ok(Some(line)) = stdout.next_line().await {
                    let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
                    let Some(id) = msg["id"].as_u64() else { continue };
                    if let Some(tx) = pending.lock().await.remove(&id) {
                        let res = match msg.get("error") {
                            Some(err) if !err.is_null() => {
                                Err(anyhow!(err.as_str().unwrap_or("erro no engine").to_string()))
                            }
                            _ => Ok(msg["result"].clone()),
                        };
                        let _ = tx.send(res);
                    }
                }
                // Process ended: fail everything still waiting.
                alive.store(false, Ordering::SeqCst);
                for (_, tx) in pending.lock().await.drain() {
                    let _ = tx.send(Err(anyhow!("o Path of Building parou de responder")));
                }
            });
        }

        Ok(Self { stdin: Mutex::new(stdin), pending, next_id: AtomicU64::new(1), child: std::sync::Mutex::new(child), pob_version, alive })
    }

    /// False once PoB has exited or a call timed out; such an engine is replaced.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        // Already gone: nothing would ever answer (the reader drained the waiting calls when
        // PoB exited; this one came after).
        if !self.is_alive() {
            self.pending.lock().await.remove(&id);
            bail!("o Path of Building parou de responder");
        }
        let mut line = serde_json::to_string(&json!({ "id": id, "method": method, "params": params }))?;
        line.push('\n');
        // One deadline for writing and answering: a PoB that stopped reading fills the pipe,
        // and a write stuck there used to wait with no limit at all.
        // Outer error: the pipe broke (PoB is gone). Inner result: PoB's own answer.
        let call = async {
            let sent = async {
                let mut stdin = self.stdin.lock().await;
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await
            };
            if let Err(e) = sent.await {
                return Err(anyhow!("o Path of Building parou de responder ({e})"));
            }
            rx.await.map_err(|_| anyhow!("o Path of Building parou de responder"))
        };
        match tokio::time::timeout(CALL_TIMEOUT, call).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(e)) => {
                self.pending.lock().await.remove(&id);
                self.give_up();
                Err(e)
            }
            Err(_) => {
                // Calls are answered in order, so everything after this one would wait too.
                self.pending.lock().await.remove(&id);
                self.give_up();
                bail!("o Path of Building travou ({method} sem resposta em {} s)", CALL_TIMEOUT.as_secs())
            }
        }
    }

    /// Marks this PoB dead and ends its process: calls still holding the engine fail at once
    /// (the reader sees the pipe close) instead of keeping a hung PoB alive.
    pub(crate) fn give_up(&self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Ok(mut c) = self.child.lock() {
            let _ = c.start_kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for PoB, run with Node (which the build already needs): answers "ping" and
    /// exits on "die", like a PoB that crashes.
    fn fake_engine() -> EngineConfig {
        let dir = std::env::temp_dir().join(format!("uo-fake-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("bridge.js");
        std::fs::write(
            &script,
            r#"
const rl = require("readline").createInterface({ input: process.stdin });
console.log(JSON.stringify({ result: { pobVersion: "fake" } }));
rl.on("line", (l) => {
  const m = JSON.parse(l);
  if (m.method === "die") process.exit(3);
  console.log(JSON.stringify({ id: m.id, result: { pong: m.params } }));
});
"#,
        )
        .unwrap();
        EngineConfig { luajit: PathBuf::from(if cfg!(windows) { "node.exe" } else { "node" }), pob_src: dir, bridge: script }
    }

    #[tokio::test]
    async fn a_crashed_engine_says_so_and_fails_fast() {
        let engine = Engine::start(&fake_engine()).await.unwrap();
        assert_eq!(engine.pob_version, "fake");
        assert!(engine.is_alive());
        assert_eq!(engine.call("ping", json!(1)).await.unwrap()["pong"], 1);
        // The crash fails the call that was waiting and marks the engine for a restart.
        assert!(engine.call("die", json!({})).await.is_err());
        assert!(!engine.is_alive());
        // Later calls fail at once instead of waiting forever.
        let later = tokio::time::timeout(std::time::Duration::from_secs(5), engine.call("ping", json!(2))).await;
        assert!(matches!(later, Ok(Err(_))), "{later:?}");
    }

    #[test]
    fn strips_windows_verbatim_prefix() {
        assert_eq!(lua_safe(Path::new(r"\\?\D:\a\runtime\lua")), r"D:\a\runtime\lua");
        assert_eq!(lua_safe(Path::new("/home/x/lua")), "/home/x/lua");
    }

    /// Needs LuaJIT (2026+) and lua-utf8 installed; run with `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn loads_fixture_and_compares() {
        let cfg = EngineConfig::discover().unwrap();
        let engine = Engine::start(&cfg).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        let build = engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        assert_eq!(build["mainSkill"], "Lightning Arrow");
        let cmp = engine
            .call(
                "compare",
                json!({ "slot": "Boots", "items": ["Rarity: RARE\nX\nRough Greaves\nImplicits: 0\n+100 to maximum Life"] }),
            )
            .await
            .unwrap();
        assert!(cmp["results"][0]["diff"]["Life"].as_f64().unwrap() > 0.0);
    }

    /// The "Chefes" and "Mapas" presets: the enemy PoB calculates against changes the numbers.
    #[tokio::test]
    #[ignore]
    async fn the_enemy_can_be_chosen() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let high = engine.call("load_build", json!({ "xml": fixture_at(90, "") })).await.unwrap();
        assert_eq!(high["assumptions"]["enemy"], "Pinnacle");
        let normal = engine.call("set_enemy", json!({ "enemy": "None" })).await.unwrap();
        assert_eq!(normal["enemy"], "None");
        assert!(normal["stats"]["CombinedDPS"].as_f64().is_some(), "{normal}");
        let profile = engine.call("build_profile", json!({})).await.unwrap();
        assert!(profile.is_object());
        assert!(engine.call("set_enemy", json!({ "enemy": "Dragon" })).await.is_err());
    }

    /// A whole purchase in one simulation, and the build is left exactly as it was.
    #[tokio::test]
    #[ignore]
    async fn compares_a_set_of_swaps_and_restores_the_build() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        let before = engine.call("stats", json!({})).await.unwrap();
        let boots = "Rarity: RARE\nX\nRough Greaves\nImplicits: 0\n+100 to maximum Life";
        let gloves = "Rarity: RARE\nY\nStocky Mitts\nImplicits: 0\n+500 to maximum Life";
        let set = engine
            .call("compare_set", json!({ "swaps": [{ "slot": "Boots", "item": boots }, { "slot": "Gloves", "item": gloves }] }))
            .await
            .unwrap();
        let one = engine.call("compare", json!({ "slot": "Boots", "items": [boots] })).await.unwrap();
        // Both items count: more life than the boots alone.
        assert!(set["diff"]["Life"].as_f64().unwrap() > one["results"][0]["diff"]["Life"].as_f64().unwrap(), "{set}");
        let after = engine.call("stats", json!({})).await.unwrap();
        assert_eq!(before["stats"]["Life"], after["stats"]["Life"]);
        assert_eq!(before["stats"]["CombinedDPS"], after["stats"]["CombinedDPS"]);
    }

    /// The fixture's build at another level, optionally with Configuration inputs saved.
    fn fixture_at(level: u32, inputs: &str) -> String {
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        let start = xml.find("<Build ").unwrap();
        let end = start + xml[start..].find('>').unwrap();
        let tag = format!("<Build level=\"{level}\" characterLevelAutoMode=\"false\" mainSocketGroup=\"1\" targetVersion=\"0_1\" className=\"Ranger\" ascendClassName=\"None\">");
        let mut xml = format!("{}{}{}", &xml[..start], tag, &xml[end + 1..]);
        if !inputs.is_empty() {
            let at = xml.find("<ConfigSet").unwrap();
            let close = at + xml[at..].find('>').unwrap() + 1;
            xml.insert_str(close, inputs);
        }
        xml
    }

    #[tokio::test]
    #[ignore]
    async fn level_one_cannot_equip_a_higher_level_purchase() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        engine.call("load_build", json!({ "xml": fixture_at(1, "") })).await.unwrap();
        let boots = "Rarity: RARE\nX\nRough Greaves\nRequires Level 5\nImplicits: 0\n+100 to maximum Life";
        let set = engine.call("compare_set", json!({ "swaps": [{ "slot": "Boots", "item": boots }] })).await.unwrap();
        assert_eq!(set["levelBlockedSlots"], json!(["Boots"]));
    }

    #[tokio::test]
    #[ignore]
    async fn endgame_has_no_next_milestone_with_a_manual_penalty() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let chosen = r#"<Input name="resistancePenalty" number="-50"/>"#;
        let build = engine.call("load_build", json!({ "xml": fixture_at(90, chosen) })).await.unwrap();
        assert_eq!(build["assumptions"]["act"], "endgame");
        assert_eq!(build["assumptions"]["resistancePenalty"], -50);
        assert!(build["assumptions"].get("nextResistancePenalty").is_none());
        assert!(engine.call("compare_next_milestone", json!({ "swaps": [] })).await.is_err());
    }

    /// A character in the campaign is calculated with its act's resistance penalty and against
    /// monsters of its level, not PoB's endgame defaults (-60% and a level 82 pinnacle boss):
    /// a level 4 Huntress showed -60% fire resistance and 4 DPS.
    #[tokio::test]
    #[ignore]
    async fn campaign_characters_use_their_act() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();

        let low = engine.call("load_build", json!({ "xml": fixture_at(4, "") })).await.unwrap();
        let a = &low["assumptions"];
        assert_eq!(a["act"], 1, "{a}");
        assert_eq!(a["resistancePenalty"], 0);
        assert_eq!(a["nextResistancePenalty"], -10);
        assert_eq!(a["enemy"], "None");
        assert_eq!(a["enemyLevel"], 4);
        // Uncapped resistance: what counts against the cap plus what goes over it.
        let total = |b: &Value| b["stats"]["FireResist"].as_f64().unwrap() + b["stats"]["FireResistOverCap"].as_f64().unwrap_or(0.0);
        let fire = total(&low);
        assert!(low["stats"]["FireResist"].as_f64().unwrap() > -10.0, "{}", low["stats"]);

        // Act 3 by level: -20%.
        let mid = engine.call("load_build", json!({ "xml": fixture_at(35, "") })).await.unwrap();
        assert_eq!(mid["assumptions"]["act"], 3, "{}", mid["assumptions"]);
        assert_eq!(mid["assumptions"]["resistancePenalty"], -20);
        let fire_mid = total(&mid);
        assert!((fire - fire_mid - 20.0).abs() < 1.0, "{fire} vs {fire_mid}");

        // Endgame: PoB's own defaults stay.
        let high = engine.call("load_build", json!({ "xml": fixture_at(90, "") })).await.unwrap();
        assert_eq!(high["assumptions"]["act"], "endgame");
        assert_eq!(high["assumptions"]["resistancePenalty"], -60);
        assert!(high["assumptions"].get("nextResistancePenalty").is_none());
        assert_eq!(high["assumptions"]["enemy"], "Pinnacle");
        assert_eq!(high["assumptions"]["adjusted"].as_array().unwrap().len(), 0);

        // What the player chose in PoB is kept, even in the campaign.
        let chosen = r#"<Input name="resistancePenalty" number="-30"/><Input name="enemyIsBoss" string="Boss"/>"#;
        let kept = engine.call("load_build", json!({ "xml": fixture_at(4, chosen) })).await.unwrap();
        assert_eq!(kept["assumptions"]["resistancePenalty"], -30, "{}", kept["assumptions"]);
        assert_eq!(kept["assumptions"]["nextResistancePenalty"], -40);
        assert_eq!(kept["assumptions"]["enemy"], "Boss");
        assert_eq!(kept["assumptions"]["adjusted"].as_array().unwrap().len(), 0);

        // The waystone check knows the penalty the numbers carry.
        let profile = engine.call("build_profile", json!({})).await.unwrap();
        assert_eq!(profile["resistancePenalty"], -30);
    }

    #[tokio::test]
    #[ignore]
    async fn simulates_the_next_milestone_and_restores_the_build_even_on_error() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let chosen = r#"<Input name="resistancePenalty" number="-50"/>"#;
        let build = engine.call("load_build", json!({ "xml": fixture_at(4, chosen) })).await.unwrap();
        assert_eq!(build["assumptions"]["nextResistancePenalty"], -60);
        let before = engine.call("stats", json!({})).await.unwrap();
        // Big enough to outweigh the resistances of the equipped boots it replaces.
        let boots = "Rarity: RARE\nX\nRough Greaves\nImplicits: 0\n+1000 to maximum Life";
        let sim = engine.call("compare_next_milestone", json!({ "swaps": [
            { "slot": "Boots", "item": boots }, { "slot": "Invalid", "item": boots },
        ] })).await.unwrap();
        let stat = |stats: &Value, key: &str| stats[key].as_f64().unwrap();
        assert_eq!(stat(&sim["base"], "FireResist"), stat(&before["stats"], "FireResist") - 10.0);
        assert_eq!(sim["base"]["ChaosResist"], before["stats"]["ChaosResist"]);
        assert!(stat(&sim["results"][0], "TotalEHP") > stat(&sim["base"], "TotalEHP"));
        assert!(sim["results"][1].is_null());
        assert_eq!(engine.call("stats", json!({})).await.unwrap(), before);

        let base_only = engine.call("compare_next_milestone", json!({ "swaps": [] })).await.unwrap();
        assert_eq!(base_only["base"], sim["base"]);
        assert_eq!(base_only["results"], json!([]));
        assert!(engine.call("compare_next_milestone", json!({ "swaps": true })).await.is_err());
        assert_eq!(engine.call("stats", json!({})).await.unwrap(), before);
        let profile = engine.call("build_profile", json!({})).await.unwrap();
        assert_eq!(profile["resistancePenalty"], -50);
    }

    /// Builds with no skill in Full DPS (FullDPS = 0) still search for damage: the trade
    /// query weighs the main skill's DPS, with the weights the app scores with.
    #[tokio::test]
    #[ignore]
    async fn trade_query_weighs_the_dps_the_app_scores() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let build = engine.call("load_build", json!({ "xml": fixture_at(30, "") })).await.unwrap();
        let full = build["stats"]["FullDPS"].as_f64().unwrap_or(0.0);
        let q = engine.call("trade_query", json!({ "slot": "Gloves", "dpsWeight": 2.0, "ehpWeight": 0.25 })).await.unwrap();
        let w = q["statWeights"].as_array().unwrap();
        assert_eq!(w[0]["stat"], if full > 0.0 { "FullDPS" } else { "CombinedDPS" }, "{w:?}");
        assert_eq!(w[0]["weightMult"], 2.0);
        assert_eq!(w[1]["stat"], "TotalEHP");
        assert_eq!(w[1]["weightMult"], 0.25);
    }

    #[tokio::test]
    #[ignore]
    async fn forca_do_espaco_inclui_a_runa_e_preserva_a_build() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let build = engine.call("load_build", json!({ "xml": fixture_at(80, "") })).await.unwrap();
        let params = json!({ "slot": "Helmet", "dpsWeight": 0.0, "ehpWeight": 1.0, "tradeType": "securable" });
        let strength = engine.call("slot_strength", params.clone()).await.unwrap();
        assert_eq!(strength["itemLevel"], 80);
        assert!(strength["typicalValue"].as_f64().unwrap() > 0.0, "{strength}");
        assert!(strength["usefulMods"].as_u64().unwrap() > 0, "{strength}");
        assert_eq!(engine.call("items", json!({})).await.unwrap()["items"], build["items"]);

        let xml = fixture_at(80, "").replacen("Implicits: 0\n+80 to maximum Life",
            "Implicits: 1\n{rune}+100 to maximum Life\n+80 to maximum Life", 1);
        let with_rune = engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        let improved = engine.call("slot_strength", params).await.unwrap();
        assert!(with_rune["stats"]["Life"].as_f64().unwrap() > build["stats"]["Life"].as_f64().unwrap());
        assert!(
            improved["equippedValue"].as_f64().unwrap() > strength["equippedValue"].as_f64().unwrap(),
            "{strength} -> {improved}",
        );

        assert_eq!(build["canSearchOffhand"], true);
        let query = engine.call("upgrade_trade_query", json!({
            "slot": "Weapon 2", "dpsWeight": 1.0, "ehpWeight": 0.5, "tradeType": "securable",
        })).await.unwrap();
        assert_eq!(query["equipped"], false);
        assert_eq!(query["query"]["filters"]["type_filters"]["filters"]["category"]["option"], "armour.quiver");
        assert_eq!(engine.call("items", json!({})).await.unwrap()["items"], with_rune["items"]);
    }
}
