//! The item oracle: copied item text in, crafting report out.

use crate::craft::{self, CraftReport, EngineItem};
use crate::engine::Engine;
use crate::i18n::{self, Lang, Translator};
use crate::trade::TradeClient;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OracleOptions {
    pub dps_weight: f64,
    pub ehp_weight: f64,
    /// Weight of 1% movement speed (PoB gives it no DPS or EHP value).
    pub move_weight: f64,
    /// Currency values in exalted orbs; missing keys use `craft::default_craft_rates`.
    pub rates: HashMap<String, f64>,
    pub hotkey: String,
    /// Trade league for prices and searches; the first league the trade site lists when empty.
    #[serde(default)]
    pub league: String,
    /// Copies the vendor search for the build (Alt+R by default).
    #[serde(default = "default_regex_hotkey")]
    pub regex_hotkey: String,
    /// Game client language ("en", "pt-BR"), learnt from the last item read; the vendor search
    /// is written in it.
    #[serde(default)]
    pub game_lang: String,
    #[serde(default)]
    pub alerts: crate::alerts::AlertOptions,
}

/// Same hand as Alt+D: R is one key up and left of D.
pub const DEFAULT_REGEX_HOTKEY: &str = "Alt+R";

fn default_regex_hotkey() -> String {
    DEFAULT_REGEX_HOTKEY.into()
}

/// One hand: Alt with the thumb, D with the middle finger. Not a default key of the game,
/// and not Ctrl+D, which other price checkers use.
pub const DEFAULT_HOTKEY: &str = "Alt+D";
/// The old default, which needs both hands.
const OLD_HOTKEY: &str = "Alt+P";

impl Default for OracleOptions {
    fn default() -> Self {
        Self {
            dps_weight: 1.0,
            ehp_weight: 0.5,
            move_weight: 0.5,
            rates: HashMap::new(),
            hotkey: DEFAULT_HOTKEY.into(),
            league: String::new(),
            regex_hotkey: DEFAULT_REGEX_HOTKEY.into(),
            game_lang: String::new(),
            alerts: Default::default(),
        }
    }
}

impl OracleOptions {
    /// Moves saved settings from the old two-handed default to the new one.
    pub fn migrate(mut self) -> Self {
        if self.hotkey.eq_ignore_ascii_case(OLD_HOTKEY) {
            self.hotkey = DEFAULT_HOTKEY.into();
        }
        self
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OracleResult {
    pub lang: String,
    /// The item as the game copied it.
    pub source: String,
    /// The English text analysed (same as `source` for an English client).
    pub text: String,
    /// Lines that could not be translated and were left out.
    pub missing: Vec<String>,
    pub engine: Value,
    /// Crafting odds; absent for items currency can't improve (uniques, corrupted...).
    pub report: Option<CraftReport>,
}

pub struct Oracle {
    translators: Mutex<HashMap<&'static str, Arc<Translator>>>,
    cache_dir: Option<PathBuf>,
}

const CACHE_MAX_AGE: Duration = Duration::from_secs(3 * 24 * 3600);

impl Oracle {
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        Self { translators: Mutex::new(HashMap::new()), cache_dir }
    }

    /// Reads one trade data list, from the disk cache when fresh, else from the site
    /// (falling back to a stale cache when the site can't be reached).
    pub(crate) async fn data(&self, trade: &TradeClient, lang: Lang, kind: &str) -> Result<Value> {
        let file = self.cache_dir.as_ref().map(|d| d.join(format!("trade-{}-{kind}.json", lang.code())));
        let cached = file.as_ref().and_then(|f| {
            let meta = std::fs::metadata(f).ok()?;
            let age = SystemTime::now().duration_since(meta.modified().ok()?).unwrap_or_default();
            Some((std::fs::read_to_string(f).ok()?, age))
        });
        if let Some((text, age)) = &cached {
            if *age < CACHE_MAX_AGE {
                if let Ok(v) = serde_json::from_str(text) {
                    return Ok(v);
                }
            }
        }
        match trade.public_data(lang.host(), kind).await {
            Ok(text) => {
                if let Some(f) = &file {
                    if let Some(dir) = f.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(f, &text);
                }
                Ok(serde_json::from_str(&text)?)
            }
            Err(e) => match cached {
                Some((text, _)) => Ok(serde_json::from_str(&text)?),
                None => Err(e),
            },
        }
    }

    pub(crate) async fn translator(&self, trade: &TradeClient, lang: Lang) -> Result<Arc<Translator>> {
        let mut map = self.translators.lock().await;
        if let Some(t) = map.get(lang.code()) {
            return Ok(t.clone());
        }
        let stats_l = self.data(trade, lang, "stats").await.context("lista de mods traduzida")?;
        let stats_e = self.data(trade, Lang::En, "stats").await.context("lista de mods em inglês")?;
        let items_l = self.data(trade, lang, "items").await.context("lista de bases traduzida")?;
        let items_e = self.data(trade, Lang::En, "items").await.context("lista de bases em inglês")?;
        let t = Arc::new(Translator::from_trade(&stats_l, &stats_e, &items_l, &items_e).with_known_names(lang));
        if t.is_empty() {
            bail!("o site do trade não devolveu a lista de mods");
        }
        map.insert(lang.code(), t.clone());
        Ok(t)
    }

    pub async fn analyze(
        &self,
        engine: &Engine,
        trade: &TradeClient,
        source: &str,
        opts: &OracleOptions,
        build_imported: bool,
        craft_rates: Option<HashMap<String, f64>>,
    ) -> Result<OracleResult> {
        let lang = i18n::detect(source).ok_or_else(|| {
            anyhow!("isso não parece um item do jogo. Copie com o mouse sobre o item (Ctrl+Alt+C) e tente de novo")
        })?;
        let mut translator = None;
        let (text, missing) = match lang {
            Lang::En => (source.to_string(), Vec::new()),
            _ => {
                let t = self.translator(trade, lang).await?;
                let out = t.translate(source);
                if !out.base_found {
                    bail!(
                        "não reconheci a base de \"{}\". Se for uma base nova desta liga, o app ainda não tem o nome dela em português",
                        out.base_line.trim()
                    );
                }
                translator = Some(t);
                (out.text, out.missing)
            }
        };
        let params = json!({
            "text": text,
            "useBuild": build_imported,
            "statWeights": { "dps": opts.dps_weight, "ehp": opts.ehp_weight, "move": opts.move_weight },
        });
        let raw = match engine.call("craft_analyze", params.clone()).await {
            Ok(raw) => raw,
            // Uniques and other items currency can't improve: still say if they are worth equipping.
            Err(e) if format!("{e:#}").contains("só itens normais") => {
                let raw = engine.call("equip_compare", params).await?;
                return Ok(OracleResult { lang: lang.code().into(), source: source.into(), text, missing, engine: raw, report: None });
            }
            Err(e) => return Err(e),
        };
        let data: EngineItem = serde_json::from_value(raw.clone()).context("resposta inesperada do engine")?;
        // Table < live poe.ninja prices < values the player typed in.
        let mut rates = craft::default_craft_rates();
        rates.extend(craft_rates.unwrap_or_default());
        rates.extend(opts.rates.iter().map(|(k, v)| (k.clone(), *v)));
        let mut report = craft::analyze(&data, &craft::Options { rates, ..Default::default() });
        let mut raw = raw;
        if let Some(t) = &translator {
            localize(t, &mut raw, &mut report);
        }
        Ok(OracleResult { lang: lang.code().into(), source: source.into(), text, missing, engine: raw, report: Some(report) })
    }
}

/// Shows mod texts in the player's language (the analysis itself runs on English text).
fn localize(t: &Translator, engine: &mut Value, report: &mut CraftReport) {
    let join = |text: &str| text.split(" / ").map(|l| t.localize(l)).collect::<Vec<_>>().join(" / ");
    for key in ["affixes", "pool"] {
        if let Some(list) = engine[key].as_array_mut() {
            for m in list {
                if let Some(lines) = m["lines"].as_array_mut() {
                    for l in lines {
                        if let Some(s) = l.as_str() {
                            *l = Value::String(t.localize(s));
                        }
                    }
                }
                if let Some(s) = m["text"].as_str() {
                    m["text"] = Value::String(join(s));
                }
            }
        }
    }
    for target in &mut report.targets {
        let local = join(&target.text);
        for tip in &mut report.tips {
            tip.title = tip.title.replace(&target.text, &local);
        }
        target.text = local;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineConfig;

    /// The item panel's analysis with the example build: a rare gets crafting odds, a unique
    /// only the "is it worth equipping?" part. Needs LuaJIT; run with `cargo test -- --ignored`.
    /// With UO_DUMP=<dir> the results are saved there (used for screenshots of the panel).
    #[tokio::test]
    #[ignore]
    async fn rare_and_unique_with_build() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        let oracle = Oracle::new(None);
        let trade = TradeClient::new("test").unwrap();
        let opts = OracleOptions::default();
        let rates = HashMap::from([("omen_whittling".to_string(), 8000.0)]);

        let rare = include_str!("../../../fixtures/items/boots-advanced.txt");
        let r = oracle.analyze(&engine, &trade, rare, &opts, true, Some(rates.clone())).await.unwrap();
        let report = r.report.as_ref().expect("rare items get crafting odds");
        assert!(r.engine["current"]["gain"].as_f64().is_some());
        assert!(!report.strategies.is_empty());

        let unique = include_str!("../../../fixtures/items/boots-unique.txt");
        let u = oracle.analyze(&engine, &trade, unique, &opts, true, Some(rates)).await.unwrap();
        assert!(u.report.is_none());
        assert_eq!(u.engine["item"]["rarity"], "UNIQUE");
        assert_eq!(u.engine["slot"], "Boots");
        assert!(u.engine["current"]["diff"]["MovementSpeedMod"].as_f64().unwrap() > 0.0);

        if let Ok(dir) = std::env::var("UO_DUMP") {
            std::fs::write(format!("{dir}/rare.json"), serde_json::to_string(&r).unwrap()).unwrap();
            std::fs::write(format!("{dir}/unique.json"), serde_json::to_string(&u).unwrap()).unwrap();
        }
    }

    /// Erick's magic body armour from the Portuguese client, translated and read by PoB.
    /// Needs LuaJIT; run with `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn magic_body_armour_from_portuguese() {
        let engine = Engine::start(&EngineConfig::discover().unwrap()).await.unwrap();
        let xml = crate::buildcode::decode(include_str!("../../../fixtures/ranger-lightning-arrow.txt")).unwrap();
        engine.call("load_build", json!({ "xml": xml })).await.unwrap();
        let pt = include_str!("../../../fixtures/items/body-magic-ptbr.txt");
        let t = crate::i18n::tests::translator_short_pt_list().translate(pt);
        assert!(t.base_found);
        let params = json!({ "text": t.text, "useBuild": true, "statWeights": { "dps": 1.0, "ehp": 0.5, "move": 0.5 } });
        let raw = engine.call("craft_analyze", params).await.unwrap();
        assert_eq!(raw["item"]["rarity"], "MAGIC", "{raw:#}");
        assert_eq!(raw["item"]["base"], "Pilgrim Vestments", "{raw:#}");
        assert_eq!(raw["item"]["type"], "Body Armour", "{raw:#}");
        let affixes: Vec<&str> = raw["affixes"].as_array().unwrap().iter().filter_map(|a| a["affix"].as_str()).collect();
        assert_eq!(affixes, ["Hale", "of the Newt"]);
        assert!(raw["current"]["diff"].is_object(), "{raw:#}");
    }
}
