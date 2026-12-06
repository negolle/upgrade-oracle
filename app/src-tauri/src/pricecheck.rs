//! "How much is this item worth?" for the item panel.
//!
//! - Currency, omens, essences and other stackables: poe.ninja price times the stack.
//! - Uniques: poe.ninja price; a trade search by name when poe.ninja doesn't list it yet
//!   (common in the first days of a league).
//! - Normal, magic and rare items: a trade search for the same base with the same mods at
//!   90% or more of this item's values, cheapest first. If too few are listed, a looser
//!   search (one mod fewer, 80% of the values), then the same over every base of the item's
//!   kind (all boots, all bows...). The search used is what "Buscar parecidos" opens.

use crate::engine::Engine;
use crate::i18n::{self, Lang};
use crate::oracle::Oracle;
use crate::prices::PriceSnapshot;
use crate::trade::{self, TradeClient};
use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;

/// Mod values asked for in the strict and in the loose search.
const STRICT: f64 = 0.9;
const LOOSE: f64 = 0.8;
/// Fewer listings than this and the loose search runs.
const MIN_LISTINGS: u64 = 3;
/// Listings fetched to read prices from (one fetch).
const SAMPLE: usize = 10;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ListingPrice {
    pub amount: f64,
    pub currency: String,
    /// In exalts, when the currency's value is known.
    pub exalted: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheck {
    /// "currency", "unique" or "item".
    pub kind: String,
    pub league: String,
    /// What the item is probably worth, in exalts.
    pub estimate: Option<f64>,
    /// Range of the cheapest comparable listings, in exalts.
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Price of one unit and how many there are, for stackables.
    pub unit: Option<f64>,
    pub stack: Option<f64>,
    /// "poe.ninja", "poe.ninja direto", "cache" or "trade".
    pub source: String,
    /// "alta", "média" or "baixa".
    pub confidence: String,
    /// Exalts in a divine, to show big prices in divines.
    pub divine_in_exalted: Option<f64>,
    /// When the poe.ninja prices were read (unix seconds).
    pub prices_updated: Option<u64>,
    /// Trade search: listings that matched, the cheapest ones, the mods it asked for.
    pub total: Option<u64>,
    pub listings: Vec<ListingPrice>,
    pub mods: Vec<String>,
    pub relaxed: bool,
    /// The search looked at every base of the item's kind, not only this base.
    pub wide: bool,
    /// Item name as copied (first name line), for titles.
    pub name: Option<String>,
    /// Opens the comparable search on the trade site.
    pub trade_url: Option<String>,
    /// Search body to run when there is no `trade_url` yet (the button runs it on demand).
    pub search: Option<Value>,
    pub notes: Vec<String>,
    /// Resale tip for the panel's "Lucro" line (filled by `flip::for_check`).
    pub flip: Option<crate::flip::FlipHint>,
}

// ---------------------------------------------------------------------------------------------
// Reading the item

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModLine {
    pub text: String,
    /// "explicit", "fractured", "desecrated", "implicit", "rune", "enchant", "crafted".
    pub kind: String,
}

#[derive(Debug, Clone, Default)]
pub struct ItemText {
    pub rarity: String,
    /// Lines between the rarity and the first separator (name and base, or one line).
    pub names: Vec<String>,
    pub corrupted: bool,
    pub stack: Option<f64>,
    /// "Item Level: 82": what a crafting base can still roll.
    pub item_level: Option<u32>,
    pub mods: Vec<ModLine>,
}

const MARKERS: &[&str] = &["implicit", "rune", "enchant", "fractured", "crafted", "desecrated", "augmented"];

/// Reads an English copy (the game's, or the translated one).
pub fn parse_item(text: &str) -> ItemText {
    let mut it = ItemText::default();
    let mut section = 0;
    let mut after_ilvl = false;
    let mut header_kind: Option<String> = None;
    for raw in text.replace('\r', "").lines() {
        let line = raw.trim();
        if line == "--------" {
            section += 1;
            header_kind = None;
            continue;
        }
        if section == 0 {
            if let Some(r) = line.strip_prefix("Rarity:") {
                it.rarity = r.trim().to_string();
            } else if !line.starts_with("Item Class:") && !line.is_empty() {
                it.names.push(line.to_string());
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("Stack Size:") {
            it.stack = v.trim().split('/').next().and_then(|n| n.replace(['.', ','], "").trim().parse().ok());
            continue;
        }
        if let Some(v) = line.strip_prefix("Item Level:") {
            it.item_level = v.trim().parse().ok();
            after_ilvl = true;
            continue;
        }
        if matches!(line, "Corrupted" | "Corrompido") {
            it.corrupted = true;
            continue;
        }
        if let Some(h) = line.strip_prefix("{ ").and_then(|l| l.strip_suffix(" }")) {
            let h = h.to_lowercase();
            header_kind = Some(
                if h.contains("implicit") {
                    "implicit"
                } else if h.contains("fractured") {
                    "fractured"
                } else if h.contains("desecrated") {
                    "desecrated"
                } else if h.contains("crafted") {
                    "crafted"
                } else {
                    "explicit"
                }
                .to_string(),
            );
            continue;
        }
        if !after_ilvl || line.is_empty() || line.contains(": ") && !line.starts_with("Bonded:") {
            continue;
        }
        let (body, marker) = i18n::split_marker(line);
        let marker = marker.trim().trim_start_matches('(').trim_end_matches(')');
        let kind = if MARKERS.contains(&marker) {
            marker.to_string()
        } else {
            header_kind.clone().unwrap_or_else(|| "explicit".into())
        };
        let body = body.strip_prefix("Bonded: ").unwrap_or(body);
        it.mods.push(ModLine { text: body.to_string(), kind });
    }
    it
}

/// The numbers of a mod line as written, without the advanced copy's ranges.
fn numbers(line: &str) -> Vec<f64> {
    i18n::tokenize(line)
        .1
        .iter()
        .filter_map(|n| {
            let n = n.split('(').next().unwrap_or(n);
            if n.is_empty() { None } else { n.parse::<f64>().ok() }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Matching mods to trade ids

#[derive(Debug, Clone)]
struct StatRef {
    id: String,
    group: String,
    local: bool,
}

/// English trade stat templates, to turn an item line into a trade filter id.
#[derive(Debug, Default)]
pub struct StatIndex {
    by_key: HashMap<String, Vec<StatRef>>,
}

impl StatIndex {
    /// From `/api/trade2/data/stats` (English).
    pub fn from_trade(stats: &Value) -> Self {
        let mut by_key: HashMap<String, Vec<StatRef>> = HashMap::new();
        for g in stats["result"].as_array().into_iter().flatten() {
            let group = g["id"].as_str().unwrap_or("").to_string();
            for e in g["entries"].as_array().into_iter().flatten() {
                let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) else { continue };
                if text.contains('\n') {
                    continue;
                }
                let local = text.ends_with("(Local)");
                let (tpl, _) = i18n::tokenize(text);
                by_key.entry(i18n::key(&tpl)).or_default().push(StatRef { id: id.into(), group: group.clone(), local });
            }
        }
        Self { by_key }
    }

    /// Trade id for one line. `kind` picks the group (explicit, fractured...); `local` prefers
    /// the "(Local)" version, which armour and weapons use for their own defences and damage.
    pub fn find(&self, line: &str, kind: &str, local: bool) -> Option<String> {
        let (tpl, _) = i18n::tokenize(line);
        let list = self.by_key.get(&i18n::key(&tpl))?;
        let group = match kind {
            "rune" | "augmented" => "rune",
            k => k,
        };
        let same: Vec<&StatRef> = list.iter().filter(|s| s.group == group).collect();
        let same = if same.is_empty() { list.iter().filter(|s| s.group == "explicit").collect() } else { same };
        same.iter().find(|s| s.local == local).or_else(|| same.first()).map(|s| s.id.clone())
    }
}

// ---------------------------------------------------------------------------------------------
// Building the search

#[derive(Debug, Clone, PartialEq)]
pub struct StatFilter {
    pub id: String,
    pub text: String,
    pub value: Option<f64>,
}

/// Mods worth searching for: explicit ones (fractured and desecrated count), with their values.
pub fn stat_filters(item: &ItemText, index: &StatIndex, local: bool) -> Vec<StatFilter> {
    let mut out: Vec<StatFilter> = Vec::new();
    for m in &item.mods {
        if !matches!(m.kind.as_str(), "explicit" | "fractured" | "desecrated" | "crafted") {
            continue;
        }
        let Some(id) = index.find(&m.text, &m.kind, local) else { continue };
        if out.iter().any(|f| f.id == id) {
            continue;
        }
        let n = numbers(&m.text);
        let value = if n.is_empty() { None } else { Some(n.iter().sum::<f64>() / n.len() as f64) };
        // Penalties ("-10% to Fire Resistance") don't make an item worth more.
        if value.is_some_and(|v| v <= 0.0) {
            continue;
        }
        out.push(StatFilter { id, text: m.text.clone(), value });
    }
    out
}

fn min_value(v: f64, factor: f64) -> Value {
    let m = v * factor;
    if v.fract() == 0.0 { json!(m.floor()) } else { json!((m * 100.0).floor() / 100.0) }
}

/// Which items a search looks at: the same base type, or every base of a trade category.
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    Base(&'a str),
    Category(&'a str),
}

/// Search body for items like this one. `min_count` below the number of mods makes it a
/// "count" search (any `min_count` of them).
pub fn similar_query(scope: Scope, filters: &[StatFilter], factor: f64, min_count: usize, corrupted: bool) -> Value {
    let list: Vec<Value> = filters
        .iter()
        .map(|f| match f.value {
            Some(v) => json!({ "id": f.id, "value": { "min": min_value(v, factor) } }),
            None => json!({ "id": f.id }),
        })
        .collect();
    let stats = if min_count < filters.len() {
        json!([{ "type": "count", "value": { "min": min_count }, "filters": list }])
    } else {
        json!([{ "type": "and", "filters": list }])
    };
    // Corrupted and uncorrupted copies are different markets (a corrupted item can't be
    // crafted any more): compare with the same kind only.
    let misc = json!({ "corrupted": { "option": if corrupted { "true" } else { "false" } } });
    let mut type_filters = json!({ "rarity": { "option": "nonunique" } });
    let mut q = json!({
        "status": { "option": "online" },
        "stats": stats,
        "filters": {},
    });
    match scope {
        Scope::Base(b) => q["type"] = json!(b),
        Scope::Category(c) => type_filters["category"] = json!({ "option": c }),
    }
    q["filters"] = json!({
        "type_filters": { "filters": type_filters },
        "misc_filters": { "filters": misc },
    });
    json!({ "query": q, "sort": { "price": "asc" } })
}

/// Item level from which every mod tier can roll (the highest tiers in PoB's data need 83);
/// a higher level is worth no more.
const TOP_ITEM_LEVEL: u32 = 83;

/// A white or blue item is mostly a crafting base, and its item level decides which mod tiers it
/// can still roll: a level 82 base sells for far more than a level 40 one. Asks for at least
/// this item's level (83 and above count the same).
pub fn with_item_level(mut body: Value, rarity: &str, item_level: Option<u32>) -> Value {
    if let (true, Some(il)) = (matches!(rarity, "Normal" | "Magic"), item_level) {
        if il > 1 {
            body["query"]["filters"]["misc_filters"]["filters"]["ilvl"] = json!({ "min": il.min(TOP_ITEM_LEVEL) });
        }
    }
    body
}

/// Rolls of a unique at or above this share of their ranges are "high": poe.ninja's price is
/// for an average copy, so such a copy is priced by listings with rolls like its own.
const HIGH_ROLLS: f64 = 0.75;

/// How good the rolls are, 0 (all at the minimum) to 1 (all perfect), from the ranges the
/// advanced copy (Ctrl+Alt+C) shows: "+65(60-69) to maximum Life". None without ranges.
pub fn roll_quality(item: &ItemText) -> Option<f64> {
    let mut shares = Vec::new();
    for m in item.mods.iter().filter(|m| m.kind == "explicit" && higher_is_better(&m.text)) {
        for tok in i18n::tokenize(&m.text).1 {
            let Some((v, range)) = tok.split_once('(') else { continue };
            let range = range.trim_end_matches(')');
            // "60-69", "-10--5": the separator is the '-' after the first number.
            let cut = range.char_indices().skip(1).find(|(_, c)| *c == '-').map(|(i, _)| i);
            let Some(cut) = cut else { continue };
            let (lo, hi) = (range[..cut].parse::<f64>(), range[cut + 1..].parse::<f64>());
            let (Ok(v), Ok(lo), Ok(hi)) = (v.parse::<f64>(), lo, hi) else { continue };
            let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
            if hi - lo > f64::EPSILON {
                shares.push(((v - lo) / (hi - lo)).clamp(0.0, 1.0));
            }
        }
    }
    (!shares.is_empty()).then(|| shares.iter().sum::<f64>() / shares.len() as f64)
}

/// Whether a bigger number in this mod is surely the better roll. Not for drawbacks and
/// "every N uses" lines, where a smaller number is better ("40% reduced Recovery" is worse than
/// 20%), nor for "reduced"/"less" lines, which can go either way: those are left out of the roll
/// grade and of the search, so the best copies are never the ones filtered away.
pub fn higher_is_better(text: &str) -> bool {
    let l = text.to_lowercase();
    !["reduced", "less", "every", "taken", "lose", "cost", "penalty", "slower"]
        .iter()
        .any(|w| l.contains(w))
}

/// A unique by name with its rolling mods at `factor` of this copy's values or more.
pub fn unique_rolls_query(name: &str, base: &str, filters: &[StatFilter], factor: f64, corrupted: bool) -> Value {
    let mut body = unique_query(name, base, corrupted);
    let list: Vec<Value> = filters
        .iter()
        .filter(|f| higher_is_better(&f.text))
        .filter_map(|f| f.value.map(|v| json!({ "id": f.id, "value": { "min": min_value(v, factor) } })))
        .collect();
    body["query"]["stats"] = json!([{ "type": "and", "filters": list }]);
    body
}

pub fn unique_query(name: &str, base: &str, corrupted: bool) -> Value {
    json!({
        "query": {
            "status": { "option": "online" },
            "name": name,
            "type": base,
            "stats": [{ "type": "and", "filters": [] }],
            "filters": { "misc_filters": { "filters": { "corrupted": { "option": if corrupted { "true" } else { "false" } } } } },
        },
        "sort": { "price": "asc" },
    })
}

// ---------------------------------------------------------------------------------------------
// Reading prices from listings

/// Prices of a `/api/trade2/fetch` answer, converted with `rates` (currency id -> exalts).
pub fn listing_prices(fetch: &Value, rates: &HashMap<String, f64>) -> Vec<ListingPrice> {
    fetch["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let p = &r["listing"]["price"];
            let amount = p["amount"].as_f64()?;
            let currency = p["currency"].as_str()?.to_string();
            let exalted = rates.get(&currency).map(|k| k * amount);
            Some(ListingPrice { amount, currency, exalted })
        })
        .collect()
}

fn median(v: &[f64]) -> f64 {
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// (estimate, low, high) from the cheapest listings. Prices far below the rest are usually
/// bait or price fixing, so anything under a third of the median is left out.
pub fn estimate(listings: &[ListingPrice]) -> Option<(f64, f64, f64)> {
    let mut v: Vec<f64> = listings.iter().filter_map(|l| l.exalted).filter(|x| *x > 0.0).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = median(&v);
    let kept: Vec<f64> = v.into_iter().filter(|x| *x >= m / 3.0).collect();
    let cheap = &kept[..kept.len().min(5)];
    Some((median(cheap), cheap[0], cheap[cheap.len() - 1]))
}

fn confidence(total: u64, relaxed: bool) -> &'static str {
    if total >= 10 && !relaxed {
        "alta"
    } else if total >= MIN_LISTINGS {
        "média"
    } else {
        "baixa"
    }
}

// ---------------------------------------------------------------------------------------------
// The whole check

/// Callbacks of a running check: waits for the trade's rate limit, and whether a newer
/// hotkey press made this one pointless.
pub struct Hooks<'a> {
    pub on_wait: &'a (dyn Fn(Duration) + Send + Sync),
    pub cancelled: &'a (dyn Fn() -> bool + Send + Sync),
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace('’', "'")
}

/// English base type and its trade group ("armour", "weapon", "accessory"...) inside a line.
fn find_base(items_en: &Value, line: &str) -> Option<(String, String)> {
    let mut best: Option<(String, String)> = None;
    for g in items_en["result"].as_array().into_iter().flatten() {
        let group = g["id"].as_str().unwrap_or("");
        for e in g["entries"].as_array().into_iter().flatten() {
            if e.get("name").is_some() {
                continue;
            }
            let Some(t) = e["type"].as_str() else { continue };
            if line.contains(t) && best.as_ref().is_none_or(|(b, _)| t.len() > b.len()) {
                best = Some((t.to_string(), group.to_string()));
            }
        }
    }
    best
}

/// Trade id of a stackable item from its name in the player's language (`static` data).
fn static_id(static_data: &Value, name: &str) -> Option<String> {
    let n = norm(name);
    static_data["result"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["entries"].as_array().into_iter().flatten())
        .find(|e| e["text"].as_str().is_some_and(|t| norm(t) == n))
        .and_then(|e| e["id"].as_str().map(String::from))
}

/// Prices the copied item (any language we read) in `league`.
pub async fn check(
    oracle: &Oracle,
    trade: &TradeClient,
    engine: Option<&Engine>,
    prices: Option<&PriceSnapshot>,
    source: &str,
    league: &str,
    hooks: &Hooks<'_>,
) -> Result<PriceCheck> {
    let lang = i18n::detect(source).ok_or_else(|| anyhow!("isso não parece um item do jogo"))?;
    let rates = match prices {
        Some(p) => p.rates(),
        None => crate::analysis::default_rates(),
    };
    let mut out = PriceCheck {
        league: league.to_string(),
        source: prices.map(|p| p.source.clone()).unwrap_or_default(),
        divine_in_exalted: prices.map(|p| p.divine_in_exalted).or_else(|| rates.get("divine").copied()),
        prices_updated: prices.map(|p| p.updated_at),
        ..Default::default()
    };
    if prices.is_none() {
        out.notes.push("Sem preços do poe.ninja agora: a conversão para exalts usa a tabela aproximada.".into());
    }

    // Stackables first: their name is in the trade's `static` list.
    let local = parse_item(&localized_labels(source, lang));
    out.name = local.names.first().cloned();
    if let Some(first) = local.names.first() {
        let st = oracle.data(trade, lang, "static").await.ok();
        if let Some(id) = st.as_ref().and_then(|s| static_id(s, first)) {
            out.kind = "currency".into();
            let stack = local.stack.unwrap_or(1.0);
            out.stack = Some(stack);
            let unit = prices.and_then(|p| p.exalted(&id));
            out.unit = unit;
            out.estimate = unit.map(|u| u * stack);
            out.confidence = match prices.and_then(|p| p.currency(&id)) {
                Some(c) if c.volume >= 1.0 => "alta",
                Some(_) => "baixa",
                None => "baixa",
            }
            .into();
            if unit.is_none() {
                out.notes.push("O poe.ninja ainda não tem preço para este item nesta liga.".into());
            }
            return Ok(out);
        }
    }

    // Everything else is read in English.
    let (text, translator) = match lang {
        Lang::En => (source.to_string(), None),
        _ => {
            let t = oracle.translator(trade, lang).await?;
            (t.translate(source).text, Some(t))
        }
    };
    let item = parse_item(&text);
    let items_en = oracle.data(trade, Lang::En, "items").await?;
    let base_line = item.names.last().cloned().unwrap_or_default();
    let (base, group) = find_base(&items_en, &base_line).ok_or_else(|| anyhow!("não reconheci a base deste item"))?;

    if item.rarity == "Unique" {
        out.kind = "unique".into();
        let local_name = item.names.first().cloned().unwrap_or_default();
        let name = translator.as_ref().and_then(|t| t.unique_name(&local_name)).unwrap_or(local_name);
        out.search = Some(unique_query(&name, &base, item.corrupted));
        let quality = roll_quality(&item);
        if !item.corrupted {
            if let Some(u) = prices.and_then(|p| p.unique(&name, Some(&base))) {
                out.estimate = Some(u.exalted);
                out.total = Some(u.listings as u64);
                out.confidence = if u.listings >= 10 { "alta" } else { "média" }.into();
                match quality {
                    // poe.ninja's price is for any copy; one with high rolls sells for more.
                    Some(q) if q >= HIGH_ROLLS && !(hooks.cancelled)() => {
                        let pct = (q * 100.0).round();
                        // The extra search only refines poe.ninja's price: when it fails (rate
                        // limit, network) the price already in hand stays.
                        let mut alt = out.clone();
                        let searched = async {
                            let stats_en = oracle.data(trade, Lang::En, "stats").await?;
                            let filters = stat_filters(&item, &StatIndex::from_trade(&stats_en), matches!(group.as_str(), "armour" | "weapon"));
                            let body = unique_rolls_query(&name, &base, &filters, STRICT, false);
                            let total = search_and_price(trade, league, &body, &rates, hooks, &mut alt).await?;
                            anyhow::Ok((total, filters))
                        }
                        .await;
                        let (total, filters) = match searched {
                            Ok(r) => r,
                            Err(e) => {
                                out.notes.push(format!(
                                    "Rolagens altas ({pct}% do máximo), mas a busca pelas rolagens falhou agora ({e:#}): fica o preço médio do poe.ninja."
                                ));
                                return Ok(out);
                            }
                        };
                        if total >= MIN_LISTINGS && alt.estimate.is_some_and(|e| e > u.exalted) {
                            alt.source = "trade".into();
                            alt.confidence = confidence(total, false).into();
                            alt.mods = filters.iter().map(|f| f.text.clone()).collect();
                            alt.notes.push(format!(
                                "Rolagens altas ({pct}% do máximo): preço pelos anúncios com rolagens parecidas. O poe.ninja dá {:.0} ex para qualquer rolagem.",
                                u.exalted
                            ));
                            return Ok(alt);
                        }
                        out.notes.push(format!("Rolagens altas ({pct}% do máximo): pode valer mais que o preço médio do poe.ninja."));
                    }
                    Some(q) if q <= 1.0 - HIGH_ROLLS => {
                        out.notes.push(format!("Rolagens baixas ({:.0}% do máximo): deve valer menos que o preço médio.", q * 100.0));
                    }
                    None if item.mods.iter().any(|m| m.kind == "explicit" && !numbers(&m.text).is_empty()) => {
                        out.notes.push("Copie com Ctrl+Alt+C para o preço considerar as rolagens.".into());
                    }
                    _ => {}
                }
                return Ok(out);
            }
        } else {
            out.notes.push("Único corrompido: o preço vem dos anúncios corrompidos no trade.".into());
        }
        // Not on poe.ninja (new league, rare unique or corrupted): ask the trade site.
        let body = out.search.clone().unwrap();
        search_and_price(trade, league, &body, &rates, hooks, &mut out).await?;
        out.source = "trade".into();
        out.confidence = confidence(out.total.unwrap_or(0), false).into();
        return Ok(out);
    }

    if !matches!(item.rarity.as_str(), "Rare" | "Magic" | "Normal") {
        bail!("ainda não sei dar preço para este tipo de item");
    }
    out.kind = "item".into();
    out.source = "trade".into();
    let stats_en = oracle.data(trade, Lang::En, "stats").await?;
    let index = StatIndex::from_trade(&stats_en);
    let local_mods = matches!(group.as_str(), "armour" | "weapon");
    let filters = stat_filters(&item, &index, local_mods);
    out.mods = filters.iter().map(|f| f.text.clone()).collect();
    if filters.is_empty() {
        out.notes.push("Nenhum mod deste item serve de filtro: a busca olha só a base.".into());
    }

    let level = |q: Value| with_item_level(q, &item.rarity, item.item_level);
    if let (true, Some(il)) = (matches!(item.rarity.as_str(), "Normal" | "Magic"), item.item_level.filter(|l| *l > 1)) {
        out.notes.push(format!("Base de nível {il}: comparada com bases de nível {} ou mais.", il.min(TOP_ITEM_LEVEL)));
    }
    let strict = level(similar_query(Scope::Base(&base), &filters, STRICT, filters.len(), item.corrupted));
    let mut total = search_and_price(trade, league, &strict, &rates, hooks, &mut out).await?;
    let loose_count = if filters.len() >= 2 { filters.len() - 1 } else { filters.len() };
    if total < MIN_LISTINGS && filters.len() >= 2 && !(hooks.cancelled)() {
        let loose = level(similar_query(Scope::Base(&base), &filters, LOOSE, loose_count, item.corrupted));
        let mut alt = out.clone();
        let t2 = search_and_price(trade, league, &loose, &rates, hooks, &mut alt).await?;
        if better_sample(t2, &alt, total, &out) {
            out = alt;
            out.relaxed = true;
            total = t2;
        }
    }
    // Still too few: the same mods on any base of this kind (PoB knows the trade category).
    if total < MIN_LISTINGS && !filters.is_empty() && !(hooks.cancelled)() {
        let category = match engine {
            Some(e) => e.call("trade_category", json!({ "text": text })).await.ok(),
            None => None,
        };
        if let Some(c) = category.as_ref().and_then(|c| c["category"].as_str()) {
            let wide = level(similar_query(Scope::Category(c), &filters, LOOSE, loose_count, item.corrupted));
            let mut alt = out.clone();
            let t3 = search_and_price(trade, league, &wide, &rates, hooks, &mut alt).await?;
            if better_sample(t3, &alt, total, &out) {
                out = alt;
                out.relaxed = true;
                out.wide = true;
                out.notes.push("Poucos desta base à venda: o preço considera outras bases do mesmo tipo.".into());
            }
        }
    }
    out.confidence = confidence(out.total.unwrap_or(0), out.relaxed).into();
    if out.total == Some(0) {
        out.notes.push("Nenhum item parecido à venda: pode ser raro de verdade, ou valer pouco.".into());
    }
    Ok(out)
}

/// Whether a looser search should replace the current one: more listings, but never one
/// whose sample came back with no usable price over one that had a price.
fn better_sample(total: u64, alt: &PriceCheck, current_total: u64, current: &PriceCheck) -> bool {
    total > current_total && (alt.estimate.is_some() || current.estimate.is_none())
}

/// Runs one search and reads the cheapest listings' prices into `out`. Returns the total.
async fn search_and_price(
    trade: &TradeClient,
    league: &str,
    body: &Value,
    rates: &HashMap<String, f64>,
    hooks: &Hooks<'_>,
    out: &mut PriceCheck,
) -> Result<u64> {
    if (hooks.cancelled)() {
        bail!("cancelado");
    }
    let found = trade.search(league, body, hooks.on_wait).await?;
    out.total = Some(found.total);
    out.trade_url = Some(trade::search_url(league, &found.id));
    out.search = Some(body.clone());
    out.listings.clear();
    out.estimate = None;
    out.low = None;
    out.high = None;
    let ids: Vec<String> = found.ids.iter().take(SAMPLE).cloned().collect();
    if ids.is_empty() || (hooks.cancelled)() {
        return Ok(found.total);
    }
    let raw = trade.fetch(&ids, &found.id, hooks.on_wait).await?;
    let v: Value = serde_json::from_str(&raw)?;
    out.listings = listing_prices(&v, rates);
    if let Some((e, lo, hi)) = estimate(&out.listings) {
        out.estimate = Some(e);
        out.low = Some(lo);
        out.high = Some(hi);
    }
    Ok(found.total)
}

/// The first lines of a copy in English labels, enough to read the name and the stack size.
fn localized_labels(source: &str, lang: Lang) -> String {
    match lang {
        Lang::En => source.to_string(),
        Lang::PtBr => source
            .replace("Raridade:", "Rarity:")
            .replace("Classe do Item:", "Item Class:")
            .replace("Tamanho da Pilha:", "Stack Size:"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real ids and texts from the trade site's English stat list (Dec 2026).
    fn index() -> StatIndex {
        StatIndex::from_trade(&json!({ "result": [
            { "id": "explicit", "entries": [
                { "id": "explicit.stat_3299347043", "text": "# to maximum Life" },
                { "id": "explicit.stat_3372524247", "text": "#% to Fire Resistance" },
                { "id": "explicit.stat_4220027924", "text": "#% to Cold Resistance" },
                { "id": "explicit.stat_2250533757", "text": "#% increased Movement Speed" },
                { "id": "explicit.stat_4052037485", "text": "# to maximum Energy Shield (Local)" },
                { "id": "explicit.stat_3489782002", "text": "# to maximum Energy Shield" },
                { "id": "explicit.stat_1940865751", "text": "Adds # to # Physical Damage" },
            ]},
            { "id": "implicit", "entries": [
                { "id": "implicit.stat_2250533757", "text": "#% increased Movement Speed" },
            ]},
            { "id": "fractured", "entries": [
                { "id": "fractured.stat_3299347043", "text": "# to maximum Life" },
            ]},
        ]}))
    }

    #[test]
    fn reads_plain_and_advanced_copies() {
        let plain = parse_item(include_str!("../../../fixtures/items/boots-plain.txt"));
        assert_eq!(plain.rarity, "Rare");
        assert_eq!(plain.names, vec!["Grim Spark", "Lizardscale Boots"]);
        assert_eq!(plain.mods.len(), 3);
        assert!(plain.mods.iter().all(|m| m.kind == "explicit"));

        let adv = parse_item(include_str!("../../../fixtures/items/boots-advanced.txt"));
        assert_eq!(adv.mods[0], ModLine { text: "+65(60-69) to maximum Life".into(), kind: "explicit".into() });

        let gloves = parse_item(include_str!("../../../fixtures/items/gloves-en-translated.txt"));
        let runes: Vec<_> = gloves.mods.iter().filter(|m| m.kind == "rune").collect();
        assert_eq!(runes.len(), 3, "{:?}", gloves.mods);
        assert_eq!(runes[1].text, "+20 to maximum Life");
    }

    #[test]
    fn builds_a_search_from_the_mods() {
        let item = parse_item(include_str!("../../../fixtures/items/boots-advanced.txt"));
        let f = stat_filters(&item, &index(), true);
        assert_eq!(f.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), [
            "explicit.stat_3299347043",
            "explicit.stat_3372524247",
            "explicit.stat_4220027924"
        ]);
        assert_eq!(f[0].value, Some(65.0));
        let q = similar_query(Scope::Base("Lizardscale Boots"), &f, STRICT, f.len(), false);
        assert_eq!(q["query"]["type"], "Lizardscale Boots");
        assert_eq!(q["query"]["stats"][0]["type"], "and");
        assert_eq!(q["query"]["stats"][0]["filters"][0]["value"]["min"], 58.0);
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "false");
        let loose = similar_query(Scope::Category("armour.boots"), &f, LOOSE, 2, false);
        assert!(loose["query"].get("type").is_none());
        assert_eq!(loose["query"]["filters"]["type_filters"]["filters"]["category"]["option"], "armour.boots");
        assert_eq!(loose["query"]["stats"][0]["type"], "count");
        assert_eq!(loose["query"]["stats"][0]["value"]["min"], 2);
        assert_eq!(loose["query"]["stats"][0]["filters"][2]["value"]["min"], 9.0);
    }

    #[test]
    fn reads_how_good_the_rolls_are() {
        let adv = parse_item(include_str!("../../../fixtures/items/boots-advanced.txt"));
        // 65 in 60-69 (0.56), 22 in 21-25 (0.25), 12 in 11-15 (0.25).
        let q = roll_quality(&adv).unwrap();
        assert!((q - (5.0 / 9.0 + 0.25 + 0.25) / 3.0).abs() < 1e-9, "{q}");
        // A plain copy has no ranges.
        assert!(roll_quality(&parse_item(include_str!("../../../fixtures/items/boots-plain.txt"))).is_none());
        let perfect = parse_item("Rarity: Unique\nX\nY\n--------\nItem Level: 80\n--------\n+30(20-30)% to Fire Resistance\n-10(-20--10)% to Cold Resistance\n");
        assert_eq!(roll_quality(&perfect), Some(1.0));
    }

    #[test]
    fn a_well_rolled_unique_is_searched_with_its_rolls() {
        let f = vec![StatFilter { id: "explicit.stat_3299347043".into(), text: "+95 to maximum Life".into(), value: Some(95.0) }];
        let q = unique_rolls_query("Bramblejack", "Hardleather Tunic", &f, STRICT, false);
        assert_eq!(q["query"]["name"], "Bramblejack");
        assert_eq!(q["query"]["stats"][0]["filters"][0]["value"]["min"], 85.0);
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "false");
    }

    #[test]
    fn drawbacks_do_not_count_as_good_rolls() {
        // 40% reduced recovery is the worst roll of 20-40: it must not raise the grade.
        let u = parse_item("Rarity: Unique\nX\nY\n--------\nItem Level: 80\n--------\n+30(20-30)% to Fire Resistance\n40(20-40)% reduced Recovery\n");
        assert_eq!(roll_quality(&u), Some(1.0));
        let u = parse_item("Rarity: Unique\nX\nY\n--------\nItem Level: 80\n--------\n40(20-40)% reduced Recovery\n");
        assert_eq!(roll_quality(&u), None);
        // Nor asked as a minimum in the search.
        let f = vec![
            StatFilter { id: "a".into(), text: "+95 to maximum Life".into(), value: Some(95.0) },
            StatFilter { id: "b".into(), text: "Gain a charge every 3 uses".into(), value: Some(3.0) },
        ];
        let q = unique_rolls_query("X", "Y", &f, STRICT, false);
        assert_eq!(q["query"]["stats"][0]["filters"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_crafting_base_is_compared_at_its_item_level() {
        let white = parse_item("Item Class: Body Armours\nRarity: Normal\nExpert Hexer's Robe\n--------\nItem Level: 84\n");
        assert_eq!(white.item_level, Some(84));
        let q = with_item_level(similar_query(Scope::Base("Expert Hexer's Robe"), &[], STRICT, 0, false), &white.rarity, white.item_level);
        // 84 rolls nothing 83 can't: asks for 83 or more.
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["ilvl"]["min"], 83);
        // The corrupted filter stays.
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "false");
        let q = with_item_level(similar_query(Scope::Base("x"), &[], STRICT, 0, false), "Magic", Some(65));
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["ilvl"]["min"], 65);
        // A rare is priced by its mods, not its level.
        let q = with_item_level(similar_query(Scope::Base("x"), &[], STRICT, 0, false), "Rare", Some(84));
        assert!(q["query"]["filters"]["misc_filters"]["filters"].get("ilvl").is_none());
    }

    #[test]
    fn a_corrupted_item_is_compared_with_corrupted_ones() {
        let f = vec![StatFilter { id: "explicit.stat_3299347043".into(), text: "+65 to maximum Life".into(), value: Some(65.0) }];
        let q = similar_query(Scope::Base("Lizardscale Boots"), &f, STRICT, 1, true);
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "true");
        let q = similar_query(Scope::Base("Lizardscale Boots"), &f, STRICT, 1, false);
        assert_eq!(q["query"]["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "false");
    }

    #[test]
    fn a_looser_search_never_trades_a_price_for_none() {
        let priced = PriceCheck { estimate: Some(21.0), ..Default::default() };
        let unpriced = PriceCheck::default();
        // 2 listings with a price beat 30 listings whose sample had no usable price.
        assert!(!better_sample(30, &unpriced, 2, &priced));
        assert!(better_sample(30, &priced, 2, &priced));
        assert!(better_sample(30, &unpriced, 0, &unpriced));
        assert!(!better_sample(2, &priced, 2, &unpriced));
    }

    #[test]
    fn picks_local_ids_for_armour_and_averages_damage() {
        let i = index();
        assert_eq!(i.find("+38(36-41) to maximum Energy Shield", "explicit", true).unwrap(), "explicit.stat_4052037485");
        assert_eq!(i.find("+38 to maximum Energy Shield", "explicit", false).unwrap(), "explicit.stat_3489782002");
        assert_eq!(i.find("+40 to maximum Life", "fractured", false).unwrap(), "fractured.stat_3299347043");
        // No fractured version listed: fall back to the explicit one.
        assert_eq!(i.find("+12% to Cold Resistance", "fractured", false).unwrap(), "explicit.stat_4220027924");
        let item = ItemText {
            mods: vec![
                ModLine { text: "Adds 10(8-12) to 20(18-22) Physical Damage".into(), kind: "explicit".into() },
                ModLine { text: "-10% to Fire Resistance".into(), kind: "explicit".into() },
                ModLine { text: "Some flavour text".into(), kind: "explicit".into() },
            ],
            ..Default::default()
        };
        let f = stat_filters(&item, &i, true);
        assert_eq!(f.len(), 1, "penalties and unknown lines are left out: {f:?}");
        assert_eq!(f[0].value, Some(15.0));
    }

    #[test]
    fn estimates_from_listings_without_bait() {
        let rates = HashMap::from([("exalted".to_string(), 1.0), ("divine".to_string(), 500.0)]);
        let fetch = json!({ "result": [
            { "listing": { "price": { "amount": 1, "currency": "exalted" } } },
            { "listing": { "price": { "amount": 20, "currency": "exalted" } } },
            { "listing": { "price": { "amount": 22, "currency": "exalted" } } },
            { "listing": { "price": { "amount": 25, "currency": "exalted" } } },
            { "listing": { "price": { "amount": 0.1, "currency": "divine" } } },
            { "listing": { "price": { "amount": 3, "currency": "weird" } } },
        ]});
        let l = listing_prices(&fetch, &rates);
        assert_eq!(l.len(), 6);
        assert_eq!(l[4].exalted, Some(50.0));
        assert_eq!(l[5].exalted, None);
        let (e, lo, hi) = estimate(&l).unwrap();
        assert_eq!((e, lo, hi), (23.5, 20.0, 50.0));
        assert!(estimate(&[]).is_none());
    }

    #[test]
    fn finds_bases_and_currency_names() {
        let items = json!({ "result": [
            { "id": "armour", "entries": [ { "type": "Lizardscale Boots" }, { "type": "Boots" }, { "name": "X", "type": "Silk Robe" } ] },
            { "id": "accessory", "entries": [ { "type": "Ruby Ring" } ] },
        ]});
        assert_eq!(find_base(&items, "Stout Lizardscale Boots of the Kiln").unwrap(), ("Lizardscale Boots".into(), "armour".into()));
        assert_eq!(find_base(&items, "Ruby Ring").unwrap().1, "accessory");
        assert!(find_base(&items, "Nothing").is_none());
        let st = json!({ "result": [ { "id": "Currency", "entries": [ { "id": "exalted", "text": "Exalted Orb" }, { "id": "divine", "text": "Orbe Divino" } ] } ] });
        assert_eq!(static_id(&st, "Exalted Orb").as_deref(), Some("exalted"));
        assert_eq!(static_id(&st, "orbe divino").as_deref(), Some("divine"));
        let stack = parse_item("Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 1,234/5000\n--------\nAugments a rare item");
        assert_eq!(stack.stack, Some(1234.0));
        assert_eq!(stack.names, vec!["Exalted Orb"]);
    }
}
