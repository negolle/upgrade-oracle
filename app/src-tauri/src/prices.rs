//! Real prices of the league, from poe.ninja.
//!
//! poe.ninja asks desktop apps not to call its API from every player's machine, so a GitHub
//! Actions job (`.github/workflows/prices.yml`) downloads the overviews once an hour and
//! publishes one compact snapshot per league on the `prices` branch. The app reads that
//! snapshot; only when it is missing or too old does it ask poe.ninja directly (with a
//! descriptive User-Agent, at most once an hour), and as a last resort it uses the last
//! snapshot saved on disk.
//!
//! This module is shared: the item panel uses it for the price and the crafting costs, the
//! upgrade search for listing prices, and the resale finder for fair values.

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

/// Where the hourly snapshots live. `UO_PRICES_URL` overrides it (tests, forks).
const SNAPSHOT_BASE: &str = "https://raw.githubusercontent.com/negolle/upgrade-oracle/prices/poe2";
const NINJA: &str = "https://poe.ninja/poe2/api/economy";

/// Kept in memory this long before looking again.
const MEMORY_TTL: Duration = Duration::from_secs(15 * 60);
/// A snapshot on disk younger than this is used without any request.
const DISK_TTL: Duration = Duration::from_secs(60 * 60);
/// A published snapshot older than this means the hourly job stopped: ask poe.ninja directly.
const STALE_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

/// Unique item overviews.
pub const UNIQUE_TYPES: &[&str] = &[
    "UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueFlasks", "UniqueCharms", "UniqueJewels",
    "UniqueSanctumRelics", "UniqueTablets", "PrecursorTablets",
];
/// What the app needs when it has to ask poe.ninja itself (fewer requests than the job).
const DIRECT_EXCHANGE_TYPES: &[&str] = &["Currency", "Ritual", "Essences", "Runes", "SoulCores", "Fragments"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyPrice {
    /// Trade site id ("divine", "omen-of-whittling"...), the same one listings are priced in.
    pub id: String,
    pub name: String,
    /// poe.ninja overview it came from ("Currency", "Ritual", "Essences"...).
    pub category: String,
    /// Value in divine orbs.
    pub divine: f64,
    /// Value in exalted orbs (filled in on load).
    #[serde(default)]
    pub exalted: f64,
    /// Traded volume in divines; 0 means the value is a guess from very few trades.
    #[serde(default)]
    pub volume: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniquePrice {
    pub name: String,
    pub base_type: String,
    pub category: String,
    pub divine: f64,
    #[serde(default)]
    pub exalted: f64,
    #[serde(default)]
    pub listings: u32,
    #[serde(default)]
    pub level_required: Option<u32>,
    #[serde(default)]
    pub variant: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceSnapshot {
    pub league: String,
    /// Unix seconds when the overviews were read.
    pub updated_at: u64,
    /// "poe.ninja" (published snapshot), "poe.ninja direto" or "cache".
    #[serde(default)]
    pub source: String,
    pub divine_in_exalted: f64,
    #[serde(default)]
    pub divine_in_chaos: f64,
    pub currency: Vec<CurrencyPrice>,
    pub uniques: Vec<UniquePrice>,
}

/// File name of a league's snapshot: "Runes of Aldur" -> "runesofaldur" (as poe.ninja's URLs).
pub fn league_slug(league: &str) -> String {
    league.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace('’', "'")
}

impl PriceSnapshot {
    /// Builds a snapshot from poe.ninja answers: exchange overviews and unique overviews,
    /// each paired with the overview type it came from.
    pub fn from_ninja(league: &str, exchange: &[(&str, Value)], uniques: &[(&str, Value)], updated_at: u64) -> Result<Self> {
        let mut divine_in_exalted = 0.0;
        let mut divine_in_chaos = 0.0;
        // `primaryValue` is in the overview's own primary currency (`core.primary`), and
        // `core.rates` says how much of each currency one primary is worth. Divines read as they
        // are; another primary is turned into divines once the divine's rate is known.
        for v in exchange.iter().map(|(_, v)| v).chain(uniques.iter().map(|(_, v)| v)) {
            let r = &v["core"]["rates"];
            match v["core"]["primary"].as_str() {
                Some("divine") => {
                    divine_in_exalted = r["exalted"].as_f64().unwrap_or(divine_in_exalted);
                    divine_in_chaos = r["chaos"].as_f64().unwrap_or(divine_in_chaos);
                }
                Some("exalted") if divine_in_exalted <= 0.0 => {
                    if let Some(d) = r["divine"].as_f64().filter(|d| *d > 0.0) {
                        divine_in_exalted = 1.0 / d;
                    }
                }
                _ => {}
            }
        }
        // Divines per unit of an overview's primary currency (None: can't tell, lines skipped).
        let (dex, dch) = (divine_in_exalted, divine_in_chaos);
        let to_divine = move |v: &Value| -> Option<f64> {
            match v["core"]["primary"].as_str() {
                None | Some("divine") => Some(1.0),
                Some(p) => v["core"]["rates"]["divine"].as_f64().filter(|d| *d > 0.0).or(match p {
                    "exalted" if dex > 0.0 => Some(1.0 / dex),
                    "chaos" if dch > 0.0 => Some(1.0 / dch),
                    _ => None,
                }),
            }
        };
        let mut currency = Vec::new();
        for (kind, v) in exchange {
            let Some(k) = to_divine(v) else { continue };
            let names: HashMap<&str, &str> = v["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| Some((i["id"].as_str()?, i["name"].as_str()?)))
                .collect();
            for l in v["lines"].as_array().into_iter().flatten() {
                let (Some(id), Some(value)) = (l["id"].as_str(), l["primaryValue"].as_f64()) else { continue };
                if value <= 0.0 {
                    continue;
                }
                currency.push(CurrencyPrice {
                    id: id.to_string(),
                    name: names.get(id).copied().unwrap_or(id).to_string(),
                    category: kind.to_string(),
                    divine: value * k,
                    exalted: 0.0,
                    volume: l["volumePrimaryValue"].as_f64().unwrap_or(0.0) * k,
                });
            }
        }
        if divine_in_exalted <= 0.0 {
            // No core rates: derive from the exalted line itself.
            let ex = currency.iter().find(|c| c.id == "exalted").map(|c| c.divine).unwrap_or(0.0);
            if ex > 0.0 {
                divine_in_exalted = 1.0 / ex;
            }
        }
        if divine_in_exalted <= 0.0 {
            bail!("o poe.ninja não trouxe a cotação do exalt para {league}");
        }
        let mut list = Vec::new();
        for (kind, v) in uniques {
            let Some(k) = to_divine(v) else { continue };
            for l in v["lines"].as_array().into_iter().flatten() {
                let (Some(name), Some(value)) = (l["name"].as_str(), l["primaryValue"].as_f64()) else { continue };
                if value <= 0.0 || l["corrupted"] == true {
                    continue;
                }
                list.push(UniquePrice {
                    name: name.to_string(),
                    base_type: l["baseType"].as_str().unwrap_or("").to_string(),
                    category: l["category"].as_str().unwrap_or(kind).to_string(),
                    divine: value * k,
                    exalted: 0.0,
                    listings: l["listingCount"].as_u64().unwrap_or(0) as u32,
                    level_required: l["levelRequired"].as_u64().map(|x| x as u32),
                    variant: l["variant"].as_str().filter(|s| !s.is_empty()).map(String::from),
                });
            }
        }
        let mut s = Self {
            league: league.to_string(),
            updated_at,
            source: "poe.ninja".into(),
            divine_in_exalted,
            divine_in_chaos,
            currency,
            uniques: list,
        };
        s.fill_exalted();
        Ok(s)
    }

    fn fill_exalted(&mut self) {
        let k = self.divine_in_exalted;
        for c in &mut self.currency {
            c.exalted = c.divine * k;
        }
        for u in &mut self.uniques {
            u.exalted = u.divine * k;
        }
    }

    pub fn age(&self) -> Duration {
        Duration::from_secs(now_secs().saturating_sub(self.updated_at))
    }

    /// A currency (or any stackable item) by trade id or English name.
    pub fn currency(&self, id_or_name: &str) -> Option<&CurrencyPrice> {
        let n = norm(id_or_name);
        self.currency.iter().find(|c| c.id == id_or_name).or_else(|| self.currency.iter().find(|c| norm(&c.name) == n))
    }

    /// Value in exalted orbs of a currency, by trade id or English name.
    pub fn exalted(&self, id_or_name: &str) -> Option<f64> {
        if id_or_name == "exalted" {
            return Some(1.0);
        }
        self.currency(id_or_name).map(|c| c.exalted)
    }

    /// A unique by name; with the base type when given (several bases share a name).
    pub fn unique(&self, name: &str, base: Option<&str>) -> Option<&UniquePrice> {
        let n = norm(name);
        let same: Vec<&UniquePrice> = self.uniques.iter().filter(|u| norm(&u.name) == n).collect();
        if let Some(b) = base.map(norm) {
            // Another base of the same unique (Silk Robe vs Runemastered Silk Robe) can cost
            // very differently: with a known base that isn't listed, there is no price here and
            // the caller searches the trade site by name and base.
            // Variants share name and base: the most listed one is the common version, not
            // whichever the list happens to name first.
            return same.into_iter().filter(|u| norm(&u.base_type) == b).max_by_key(|u| u.listings);
        }
        // Otherwise the most listed one: the common version, not a rare variant.
        same.into_iter().max_by_key(|u| u.listings)
    }

    /// Trade currency id -> value in exalts, to price listings ("divine" -> 550...).
    pub fn rates(&self) -> HashMap<String, f64> {
        let mut out: HashMap<String, f64> = self.currency.iter().map(|c| (c.id.clone(), c.exalted)).collect();
        out.insert("exalted".into(), 1.0);
        out.insert("divine".into(), self.divine_in_exalted);
        out
    }

    /// Crafting costs in exalts with the keys `craft::default_craft_rates` uses.
    pub fn craft_rates(&self) -> HashMap<String, f64> {
        let one = |id: &str| self.exalted(id);
        let avg = |a: &str, b: &str| match (one(a), one(b)) {
            (Some(x), Some(y)) => Some((x + y) / 2.0),
            (x, y) => x.or(y),
        };
        let pairs: [(&str, Option<f64>); 30] = [
            ("transmute", one("transmute")),
            ("greater_transmute", one("greater-orb-of-transmutation")),
            ("perfect_transmute", one("perfect-orb-of-transmutation")),
            ("aug", one("aug")),
            ("greater_aug", one("greater-orb-of-augmentation")),
            ("perfect_aug", one("perfect-orb-of-augmentation")),
            ("regal", one("regal")),
            ("greater_regal", one("greater-regal-orb")),
            ("perfect_regal", one("perfect-regal-orb")),
            ("exalted", Some(1.0)),
            ("greater_exalted", one("greater-exalted-orb")),
            ("perfect_exalted", one("perfect-exalted-orb")),
            ("chaos", one("chaos")),
            ("greater_chaos", one("greater-chaos-orb")),
            ("perfect_chaos", one("perfect-chaos-orb")),
            ("annul", one("annul")),
            ("divine", Some(self.divine_in_exalted)),
            ("omen_side_exalt", avg("omen-of-sinistral-exaltation", "omen-of-dextral-exaltation")),
            ("omen_greater_exalt", one("omen-of-greater-exaltation")),
            ("omen_whittling", one("omen-of-whittling")),
            ("omen_side_annul", avg("omen-of-sinistral-annulment", "omen-of-dextral-annulment")),
            // Each side has its own price (one can cost twice the other), and the Chaos Orb
            // omens are Erasure, not Annulment.
            ("omen_sinistral_exalt", one("omen-of-sinistral-exaltation")),
            ("omen_dextral_exalt", one("omen-of-dextral-exaltation")),
            ("omen_sinistral_annul", one("omen-of-sinistral-annulment")),
            ("omen_dextral_annul", one("omen-of-dextral-annulment")),
            ("omen_side_erasure", avg("omen-of-sinistral-erasure", "omen-of-dextral-erasure")),
            ("omen_sinistral_erasure", one("omen-of-sinistral-erasure")),
            ("omen_dextral_erasure", one("omen-of-dextral-erasure")),
            ("vaal", one("vaal")),
            ("alch", one("alch")),
        ];
        let mut out: HashMap<String, f64> =
            pairs.into_iter().filter_map(|(k, v)| v.filter(|x| *x > 0.0).map(|x| (k.to_string(), x))).collect();
        // Every essence by its own price ("ess:greater-essence-of-the-body"): one essence can
        // cost 1 ex and another of the same tier hundreds.
        for c in &self.currency {
            if c.id.contains("essence-of-") && c.exalted > 0.0 {
                out.insert(format!("ess:{}", c.id), c.exalted);
            }
        }
        out
    }
}

struct Cached {
    snap: Arc<PriceSnapshot>,
    at: Instant,
}

pub struct PriceService {
    http: reqwest::Client,
    cache_dir: Option<PathBuf>,
    base_url: String,
    memory: Mutex<HashMap<String, Cached>>,
    /// One load at a time, so a burst of hotkey presses makes one set of requests.
    loading: Mutex<()>,
}

impl PriceService {
    /// `contact` goes into the User-Agent, as poe.ninja asks.
    pub fn new(contact: &str, cache_dir: Option<PathBuf>) -> Result<Self> {
        let ua = format!("UpgradeOracle/{} (contact: {})", env!("CARGO_PKG_VERSION"), contact);
        let http = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(Duration::from_secs(20))
            .https_only(true)
            .build()?;
        let base_url = std::env::var("UO_PRICES_URL").unwrap_or_else(|_| SNAPSHOT_BASE.to_string());
        Ok(Self { http, cache_dir, base_url, memory: Mutex::new(HashMap::new()), loading: Mutex::new(()) })
    }

    fn disk_file(&self, league: &str) -> Option<PathBuf> {
        self.cache_dir.as_ref().map(|d| d.join(format!("prices-{}.json", league_slug(league))))
    }

    fn read_disk(&self, league: &str) -> Option<PriceSnapshot> {
        let text = std::fs::read_to_string(self.disk_file(league)?).ok()?;
        let mut s: PriceSnapshot = serde_json::from_str(&text).ok()?;
        s.fill_exalted();
        Some(s)
    }

    fn write_disk(&self, s: &PriceSnapshot) {
        if let Some(f) = self.disk_file(&s.league) {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, serde_json::to_string(s).unwrap_or_default());
        }
    }

    /// Prices of a league (trade league id, e.g. "Runes of Aldur").
    pub async fn snapshot(&self, league: &str) -> Result<Arc<PriceSnapshot>> {
        if let Some(c) = self.memory.lock().await.get(league) {
            if c.at.elapsed() < MEMORY_TTL {
                return Ok(c.snap.clone());
            }
        }
        let _guard = self.loading.lock().await;
        // Someone else may have loaded it while we waited.
        if let Some(c) = self.memory.lock().await.get(league) {
            if c.at.elapsed() < MEMORY_TTL {
                return Ok(c.snap.clone());
            }
        }
        let snap = Arc::new(self.load(league).await?);
        self.memory.lock().await.insert(league.to_string(), Cached { snap: snap.clone(), at: Instant::now() });
        Ok(snap)
    }

    async fn load(&self, league: &str) -> Result<PriceSnapshot> {
        let disk = self.read_disk(league);
        if let Some(d) = &disk {
            if d.age() < DISK_TTL {
                return Ok(d.clone());
            }
        }
        let published = self.fetch_published(league).await;
        if let Ok(s) = &published {
            if s.age() < STALE_AFTER {
                self.write_disk(s);
                return Ok(s.clone());
            }
        }
        match self.fetch_ninja(league).await {
            Ok(s) => {
                self.write_disk(&s);
                Ok(s)
            }
            Err(direct) => {
                // Anything old beats nothing; the screen shows how old it is.
                let newest = [published.ok(), disk].into_iter().flatten().max_by_key(|s| s.updated_at);
                match newest {
                    Some(mut s) => {
                        s.source = "cache".into();
                        Ok(s)
                    }
                    None => Err(direct.context(format!("sem preços do poe.ninja para {league}"))),
                }
            }
        }
    }

    async fn get_json(&self, url: &str) -> Result<Value> {
        let resp = self.http.get(url).send().await.map_err(|e| anyhow!("sem conexão ({e})"))?;
        let status = resp.status();
        if !status.is_success() {
            bail!("HTTP {status} em {url}");
        }
        Ok(resp.json().await?)
    }

    async fn fetch_published(&self, league: &str) -> Result<PriceSnapshot> {
        let url = format!("{}/{}.json", self.base_url, league_slug(league));
        let v = self.get_json(&url).await?;
        let mut s: PriceSnapshot = serde_json::from_value(v).context("snapshot de preços inválido")?;
        if league_slug(&s.league) != league_slug(league) {
            bail!("snapshot de outra liga: {}", s.league);
        }
        s.fill_exalted();
        Ok(s)
    }

    async fn fetch_ninja(&self, league: &str) -> Result<PriceSnapshot> {
        let l = urlencoding::encode(league);
        let mut exchange = Vec::new();
        for kind in DIRECT_EXCHANGE_TYPES {
            match self.get_json(&format!("{NINJA}/exchange/current/overview?league={l}&type={kind}")).await {
                Ok(v) => exchange.push((*kind, v)),
                // Currency carries the divine and exalt rates everything else needs.
                Err(e) if *kind == "Currency" => return Err(e),
                // One missing list (Soul Cores down...) only costs those prices, not all of them.
                Err(_) => {}
            }
        }
        let mut uniques = Vec::new();
        for kind in UNIQUE_TYPES {
            // A missing unique list only costs unique prices; keep going.
            if let Ok(v) = self.get_json(&format!("{NINJA}/stash/current/item/overview?league={l}&type={kind}")).await {
                uniques.push((*kind, v));
            }
        }
        let mut s = PriceSnapshot::from_ninja(league, &exchange, &uniques, now_secs())?;
        s.source = "poe.ninja direto".into();
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> PriceSnapshot {
        let currency = json!({
            "core": { "primary": "divine", "secondary": "chaos", "rates": { "exalted": 550.0, "chaos": 7.7 } },
            "lines": [
                { "id": "exalted", "primaryValue": 0.001818, "volumePrimaryValue": 60 },
                { "id": "chaos", "primaryValue": 0.13, "volumePrimaryValue": 968 },
                { "id": "divine", "primaryValue": 1, "volumePrimaryValue": 968 },
                { "id": "perfect-exalted-orb", "primaryValue": 2.0, "volumePrimaryValue": 158 }
            ],
            "items": [
                { "id": "exalted", "name": "Exalted Orb" }, { "id": "chaos", "name": "Chaos Orb" },
                { "id": "divine", "name": "Divine Orb" }, { "id": "perfect-exalted-orb", "name": "Perfect Exalted Orb" }
            ]
        });
        let ritual = json!({
            "core": { "primary": "divine", "rates": { "exalted": 550.0 } },
            "lines": [
                { "id": "omen-of-sinistral-exaltation", "primaryValue": 0.2 },
                { "id": "omen-of-dextral-exaltation", "primaryValue": 0.4 },
                { "id": "omen-of-whittling", "primaryValue": 15.0 }
            ],
            "items": [ { "id": "omen-of-whittling", "name": "Omen of Whittling" } ]
        });
        let armours = json!({ "lines": [
            { "name": "Temporalis", "baseType": "Silk Robe", "category": "Body Armour", "primaryValue": 4360, "listingCount": 35 },
            { "name": "Temporalis", "baseType": "Runemastered Silk Robe", "category": "Body Armour", "primaryValue": 3460, "listingCount": 14 },
            { "name": "Atziri's Step", "baseType": "Cinched Boots", "category": "Boots", "primaryValue": 0.5, "listingCount": 120 },
            { "name": "Atziri's Step", "baseType": "Cinched Boots", "category": "Boots", "primaryValue": 9, "listingCount": 3, "corrupted": true }
        ]});
        PriceSnapshot::from_ninja("Runes of Aldur", &[("Currency", currency), ("Ritual", ritual)], &[("UniqueArmours", armours)], 1_000)
            .unwrap()
    }

    #[test]
    fn converts_ninja_overviews_to_exalts() {
        let s = sample();
        assert_eq!(s.divine_in_exalted, 550.0);
        assert!((s.exalted("chaos").unwrap() - 71.5).abs() < 1e-9);
        assert_eq!(s.exalted("Divine Orb"), Some(550.0));
        assert_eq!(s.exalted("exalted"), Some(1.0));
        assert_eq!(s.currency("omen-of-whittling").unwrap().category, "Ritual");
        assert!(s.exalted("mirror").is_none());
        let r = s.rates();
        assert_eq!(r["divine"], 550.0);
        assert!((r["perfect-exalted-orb"] - 1100.0).abs() < 1e-9);
    }

    #[test]
    fn finds_uniques_by_name_and_base() {
        let s = sample();
        assert_eq!(s.unique("Temporalis", Some("Runemastered Silk Robe")).unwrap().divine, 3460.0);
        assert_eq!(s.unique("temporalis", None).unwrap().base_type, "Silk Robe");
        // Corrupted copies are left out.
        assert_eq!(s.unique("Atziri’s Step", Some("Cinched Boots")).unwrap().exalted, 275.0);
        assert!(s.unique("Nope", None).is_none());
        // A base poe.ninja doesn't list is not priced as another base of the same unique.
        assert!(s.unique("Temporalis", Some("Some Other Robe")).is_none());
    }

    #[test]
    fn maps_crafting_costs() {
        let r = sample().craft_rates();
        assert!((r["omen_side_exalt"] - 0.3 * 550.0).abs() < 1e-9);
        assert!((r["omen_whittling"] - 15.0 * 550.0).abs() < 1e-9);
        assert_eq!(r["exalted"], 1.0);
        assert!(!r.contains_key("greater_chaos"), "absent prices fall back to the table");
    }

    #[test]
    fn an_overview_in_exalts_is_read_in_exalts() {
        let currency = json!({
            "core": { "primary": "divine", "rates": { "exalted": 400.0, "chaos": 20.0 } },
            "lines": [ { "id": "divine", "primaryValue": 1.0 } ],
        });
        // An overview priced in exalts: 30 means 30 ex, not 30 div.
        let essences = json!({
            "core": { "primary": "exalted", "rates": { "divine": 0.0025 } },
            "lines": [ { "id": "essence-x", "primaryValue": 30.0 } ],
        });
        let s = PriceSnapshot::from_ninja("L", &[("Currency", currency), ("Essences", essences)], &[], 1).unwrap();
        assert!((s.exalted("essence-x").unwrap() - 30.0).abs() < 1e-9);
    }

    #[test]
    fn variants_of_a_unique_take_the_common_one() {
        let armours = json!({ "lines": [
            { "name": "U", "baseType": "B", "primaryValue": 10, "listingCount": 2, "variant": "rare" },
            { "name": "U", "baseType": "B", "primaryValue": 1, "listingCount": 80, "variant": "common" }
        ]});
        let currency = json!({ "core": { "primary": "divine", "rates": { "exalted": 400.0 } }, "lines": [] });
        let s = PriceSnapshot::from_ninja("L", &[("Currency", currency)], &[("UniqueArmours", armours)], 1).unwrap();
        assert_eq!(s.unique("U", Some("B")).unwrap().divine, 1.0);
    }

    #[test]
    fn slugs_like_poe_ninja() {
        assert_eq!(league_slug("Runes of Aldur"), "runesofaldur");
        assert_eq!(league_slug("HC Forbidden Rites"), "hcforbiddenrites");
    }

    #[test]
    fn snapshot_round_trips_through_json() {
        let s = sample();
        let text = serde_json::to_string(&s).unwrap();
        let mut back: PriceSnapshot = serde_json::from_str(&text).unwrap();
        back.fill_exalted();
        assert_eq!(back.currency.len(), s.currency.len());
        assert_eq!(back.unique("Temporalis", None).unwrap().exalted, s.unique("Temporalis", None).unwrap().exalted);
    }
}
