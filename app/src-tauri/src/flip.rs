//! Profit finder ("Oportunidades"): looks for listings on the trade site that can be bought
//! and resold at a profit. The app only reads public listings, at the pace the trade site
//! allows, and shows them; buying is always the player's own action in the game (copy the
//! whisper and paste it, or open the listing on the site). Nothing is bought, whispered or
//! clicked automatically, in line with GGG's one-action-per-keypress rule.
//!
//! Kinds of opportunity:
//! - `buyLow`: an item sold in bulk on the trade site below its in-game Currency Exchange
//!   price. Buy it on the site, sell it on the exchange.
//! - `sellHigh`: someone on the trade site pays more for an item than it costs on the
//!   exchange. Buy it on the exchange, sell it to them.
//! - `cross`: both sides on the trade site: one player sells below what another one pays.
//!   Needs no reference price, so it works from the first minutes of a new league.
//! - `unique`: a unique item listed well below the other listings and its poe.ninja price.

use crate::trade::{self, StopAll, TradeClient};
use anyhow::Result;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Cut assumed when reselling on the Currency Exchange (gold fee, slippage, a ratio that
/// moved while you walked to the hideout).
pub const EXCHANGE_HAIRCUT: f64 = 0.05;
/// Listings this far below the reference are flagged as possible bait (price fixing).
const SUSPICIOUS_RATIO: f64 = 0.3;
/// Cheapest sellers and best buyers paired up when both sides are on the site.
const CROSS_PAIRS: usize = 3;
/// Currencies a bulk listing is priced in. Anything else is ignored.
pub const PAY_WITH: [&str; 3] = ["exalted", "divine", "chaos"];

// ---------------------------------------------------------------------------------------------
// Reference prices

/// What things are worth, in exalted orbs.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    /// "poe.ninja", "Casa de Câmbio (GGG)" or "tabela aproximada", shown in the app.
    pub source: String,
    /// Value of the currencies listings are priced in (exalted = 1).
    pub rates: HashMap<String, f64>,
    /// Currency Exchange price of bulk items by trade id ("essence-of-the-breach").
    pub bulk: HashMap<String, f64>,
    /// Traded volume of bulk items, used to pick what to watch.
    #[serde(skip)]
    pub volume: HashMap<String, f64>,
    pub uniques: Vec<UniqueRef>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UniqueRef {
    pub name: String,
    pub base_type: String,
    pub exalted: f64,
    pub listings: u32,
}

impl Reference {
    pub fn rate(&self, currency: &str) -> Option<f64> {
        self.rates.get(currency).copied().filter(|r| *r > 0.0)
    }
}

/// Reference prices from the poe.ninja snapshot. Exchange lines with no traded volume are
/// guesses from very few trades, so they are left out of the bulk prices.
pub fn reference_from_prices(p: &crate::prices::PriceSnapshot) -> Reference {
    let mut bulk = HashMap::new();
    let mut volume = HashMap::new();
    for c in &p.currency {
        if c.exalted > 0.0 && c.volume > 0.0 {
            bulk.insert(c.id.clone(), c.exalted);
            volume.insert(c.id.clone(), c.volume);
        }
    }
    let uniques = p
        .uniques
        .iter()
        .filter(|u| u.exalted > 0.0 && u.variant.is_none())
        .map(|u| UniqueRef { name: u.name.clone(), base_type: u.base_type.clone(), exalted: u.exalted, listings: u.listings })
        .collect();
    Reference { source: "poe.ninja".into(), rates: p.rates(), bulk, volume, uniques }
}

/// Without poe.ninja (first hours of a league, or offline): the official Currency Exchange
/// digest for divine and chaos, else the app's rough table. No bulk or unique prices, so
/// only seller/buyer crossings and estimates from the listings themselves are found.
pub async fn fallback_reference(trade: &TradeClient, league: &str) -> Reference {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let hour = now / 3600 * 3600;
    // The digest for an hour is published after it ends; try the last two.
    for back in [1, 2] {
        if let Ok(d) = trade.cx_digest(hour - back * 3600).await {
            let rates = rates_from_digest(&d, league);
            if rates.contains_key("divine") {
                return Reference { source: "Casa de Câmbio (GGG)".into(), rates, ..Default::default() };
            }
        }
    }
    Reference { source: "tabela aproximada".into(), rates: crate::analysis::default_rates(), ..Default::default() }
}

/// Metadata ids the Currency Exchange digest uses for the currencies listings are priced in.
const CX_IDS: [(&str, &str); 3] = [
    ("exalted", "Metadata/Items/Currency/CurrencyAddModToRare"),
    ("divine", "Metadata/Items/Currency/CurrencyModValues"),
    ("chaos", "Metadata/Items/Currency/CurrencyRerollRare"),
];

/// Divine and chaos in exalted orbs from one hour of the Currency Exchange digest: the
/// volume-weighted ratio of each market against exalted orbs in `league`.
pub fn rates_from_digest(digest: &Value, league: &str) -> HashMap<String, f64> {
    let ex = CX_IDS[0].1;
    let mut out = HashMap::new();
    for m in digest["markets"].as_array().into_iter().flatten() {
        if m["league"] != league {
            continue;
        }
        let pair: Vec<&str> = m["market_pair"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
        if !pair.contains(&ex) {
            continue;
        }
        for (id, meta) in &CX_IDS[1..] {
            if !pair.contains(meta) {
                continue;
            }
            let v_other = m["volume_traded"][*meta].as_f64().unwrap_or(0.0);
            let v_ex = m["volume_traded"][ex].as_f64().unwrap_or(0.0);
            // A few trades make a noisy ratio; wait for a market with some volume.
            if v_other >= 5.0 && v_ex > 0.0 {
                out.insert(id.to_string(), v_ex / v_other);
            }
        }
    }
    if !out.is_empty() {
        out.insert("exalted".into(), 1.0);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Bulk item catalogue (from /api/trade2/data/static)

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkItem {
    pub id: String,
    /// Name in the app's language (Portuguese when the localised list is available).
    pub name: String,
    pub name_en: String,
    pub category: String,
    /// Art path under RePoE's `Art/2DItems/` ("Currency/Essence/ManaEssence").
    pub art: Option<String>,
}

/// The art path hidden in the trade site's generated image URL: `/gen/image/<base64 json>/...`
/// where the JSON is `[25, 14, {"f": "2DItems/Currency/...", ...}]`.
pub fn art_from_image(url: &str) -> Option<String> {
    let b64 = url.split("/gen/image/").nth(1)?.split('/').next()?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(b64.trim_end_matches('='))
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(b64))
        .ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    let f = v.as_array()?.iter().find_map(|x| x["f"].as_str())?;
    Some(f.trim_start_matches("2DItems/").to_string())
}

/// Builds the catalogue from the English list and, when given, a localised one with the
/// same ids.
pub fn catalog(static_en: &Value, static_local: Option<&Value>) -> Vec<BulkItem> {
    let mut local: HashMap<&str, &str> = HashMap::new();
    if let Some(l) = static_local {
        for cat in l["result"].as_array().into_iter().flatten() {
            for e in cat["entries"].as_array().into_iter().flatten() {
                if let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) {
                    local.insert(id, text);
                }
            }
        }
    }
    let mut out = Vec::new();
    for cat in static_en["result"].as_array().into_iter().flatten() {
        let category = cat["id"].as_str().unwrap_or("").to_string();
        for e in cat["entries"].as_array().into_iter().flatten() {
            let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) else { continue };
            if id == "sep" || text.is_empty() {
                continue;
            }
            out.push(BulkItem {
                id: id.to_string(),
                name: local.get(id).copied().unwrap_or(text).to_string(),
                name_en: text.to_string(),
                category: category.clone(),
                art: e["image"].as_str().and_then(art_from_image),
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Bulk exchange listings

/// One bulk listing: the seller gives `give_amount` of `give` for `take_amount` of `take`,
/// and has `stock` of `give`.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub listing_id: String,
    pub seller: String,
    pub character: String,
    pub status: String,
    pub indexed: String,
    pub give: String,
    pub give_amount: f64,
    pub stock: f64,
    pub take: String,
    pub take_amount: f64,
    whisper: String,
    give_whisper: String,
    take_whisper: String,
}

impl Offer {
    /// How many times the trade can be made with the seller's stock.
    pub fn lots(&self) -> f64 {
        if self.give_amount <= 0.0 { 0.0 } else { (self.stock / self.give_amount).floor() }
    }

    /// The seller's own whisper template filled for `lots` trades, in their language.
    pub fn whisper(&self, lots: f64) -> Option<String> {
        if self.whisper.is_empty() || lots < 1.0 {
            return None;
        }
        let give = self.give_whisper.replace("{0}", &fmt_amount(self.give_amount * lots));
        let take = self.take_whisper.replace("{0}", &fmt_amount(self.take_amount * lots));
        Some(self.whisper.replace("{0}", &give).replace("{1}", &take))
    }
}

fn fmt_amount(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{v:.2}") }
}

/// Reads the listings of an exchange search response (only single-offer listings, as the
/// trade site itself shows them).
pub fn parse_offers(resp: &Value) -> Vec<Offer> {
    let mut out = Vec::new();
    let Some(result) = resp["result"].as_object() else { return out };
    for (id, r) in result {
        let l = &r["listing"];
        let offers = l["offers"].as_array();
        let Some(o) = offers.filter(|o| o.len() == 1).and_then(|o| o.first()) else { continue };
        let acc = &l["account"];
        let status = if acc["online"].is_null() {
            "offline"
        } else {
            acc["online"]["status"].as_str().unwrap_or("online")
        };
        out.push(Offer {
            listing_id: id.clone(),
            seller: acc["name"].as_str().unwrap_or("").to_string(),
            character: acc["lastCharacterName"].as_str().unwrap_or("").to_string(),
            status: status.to_string(),
            indexed: l["indexed"].as_str().unwrap_or("").to_string(),
            give: o["item"]["currency"].as_str().unwrap_or("").to_string(),
            give_amount: o["item"]["amount"].as_f64().unwrap_or(0.0),
            stock: o["item"]["stock"].as_f64().unwrap_or(0.0),
            take: o["exchange"]["currency"].as_str().unwrap_or("").to_string(),
            take_amount: o["exchange"]["amount"].as_f64().unwrap_or(0.0),
            whisper: l["whisper"].as_str().unwrap_or("").to_string(),
            give_whisper: o["item"]["whisper"].as_str().unwrap_or("{0}").to_string(),
            take_whisper: o["exchange"]["whisper"].as_str().unwrap_or("{0}").to_string(),
        });
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Opportunities

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    BuyLow,
    SellHigh,
    Cross,
    Unique,
}

/// One side of a deal, as listed on the trade site.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deal {
    /// What you pay (currency id) and how much, for the whole deal.
    pub pay_amount: f64,
    pub pay_currency: String,
    /// What you get.
    pub get_amount: f64,
    pub get_currency: String,
    pub seller: String,
    /// "online", "afk" or "offline".
    pub status: String,
    pub indexed: String,
    /// Ready to paste in the game's chat; `None` for instant-buyout listings.
    pub whisper: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opportunity {
    /// Stable key, to replace an older copy of the same opportunity on a rescan.
    pub key: String,
    pub kind: Kind,
    pub item_id: String,
    pub name: String,
    pub base_type: Option<String>,
    pub category: String,
    pub art: Option<String>,
    pub units: f64,
    /// Per unit, in exalted orbs.
    pub unit_cost_ex: f64,
    pub unit_sell_ex: f64,
    pub cost_ex: f64,
    pub profit_ex: f64,
    pub margin_pct: f64,
    /// The listing to buy from (for `sellHigh`, the listing of the player who buys from you).
    pub buy: Option<Deal>,
    /// For `cross` and `sellHigh`: the player who buys it from you.
    pub sell: Option<Deal>,
    pub reference_ex: Option<f64>,
    pub reference_source: String,
    pub warnings: Vec<String>,
    pub trade_url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlipOptions {
    pub league: String,
    /// Only show deals that make at least this much, in exalted orbs.
    pub min_profit_ex: f64,
    /// And at least this margin over the cost, in percent.
    pub min_margin_pct: f64,
    /// Most you want to spend on one deal, in exalted orbs (0 = no limit).
    pub budget_ex: f64,
    /// Bulk item categories to watch (trade static ids: "Essences", "Ritual"...).
    pub categories: Vec<String>,
    /// Bulk items the player pinned, always watched.
    pub pinned: Vec<String>,
    pub uniques: bool,
    /// Bulk items checked per round (2 exchange searches each).
    pub max_items: usize,
    /// Uniques checked per round (1 search + 1 fetch each).
    pub max_uniques: usize,
    /// Keep watching: start a new round this many minutes after one ends (0 = one round).
    pub repeat_minutes: u64,
}

struct Side<'a> {
    offer: &'a Offer,
    /// Value per unit of the item, in exalted orbs.
    unit_ex: f64,
}

/// Value of one unit of the item in a seller's listing (they give the item, take currency).
fn seller_unit(o: &Offer, r: &Reference) -> Option<f64> {
    let rate = r.rate(&o.take)?;
    (o.give_amount > 0.0).then(|| o.take_amount * rate / o.give_amount)
}

/// What a buyer pays per unit (they give currency, take the item).
fn buyer_unit(o: &Offer, r: &Reference) -> Option<f64> {
    let rate = r.rate(&o.give)?;
    (o.take_amount > 0.0).then(|| o.give_amount * rate / o.take_amount)
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// Lots of `o` to buy for at most `budget` exalted orbs (and at most the stock).
fn lots_within(o: &Offer, lot_cost_ex: f64, budget: f64) -> f64 {
    let lots = o.lots();
    if budget > 0.0 && lot_cost_ex > 0.0 { lots.min((budget / lot_cost_ex).floor()) } else { lots }
}

fn status_warnings(o: &Offer, warnings: &mut Vec<String>) {
    match o.status.as_str() {
        "afk" => warnings.push(format!("{} está ausente (AFK)", side_name(o))),
        "offline" => warnings.push(format!("{} está offline", side_name(o))),
        _ => {}
    }
}

fn side_name(o: &Offer) -> String {
    if o.character.is_empty() { o.seller.clone() } else { o.character.clone() }
}

fn deal_from_seller(o: &Offer, lots: f64) -> Deal {
    Deal {
        pay_amount: o.take_amount * lots,
        pay_currency: o.take.clone(),
        get_amount: o.give_amount * lots,
        get_currency: o.give.clone(),
        seller: side_name(o),
        status: o.status.clone(),
        indexed: o.indexed.clone(),
        whisper: o.whisper(lots),
    }
}

fn deal_from_buyer(o: &Offer, lots: f64) -> Deal {
    // They give currency and take the item: from your side you pay the item, get currency.
    Deal {
        pay_amount: o.take_amount * lots,
        pay_currency: o.take.clone(),
        get_amount: o.give_amount * lots,
        get_currency: o.give.clone(),
        seller: side_name(o),
        status: o.status.clone(),
        indexed: o.indexed.clone(),
        whisper: o.whisper(lots),
    }
}

/// Finds the deals for one bulk item. `sellers` sell the item for currency, `buyers` sell
/// currency for the item.
#[allow(clippy::too_many_arguments)]
pub fn bulk_opportunities(
    item: &BulkItem,
    sellers: &[Offer],
    buyers: &[Offer],
    r: &Reference,
    opts: &FlipOptions,
    sellers_url: &str,
    buyers_url: &str,
) -> Vec<Opportunity> {
    let mut s: Vec<Side> = sellers
        .iter()
        .filter(|o| o.give == item.id && o.lots() >= 1.0)
        .filter_map(|o| seller_unit(o, r).map(|unit_ex| Side { offer: o, unit_ex }))
        .collect();
    let mut b: Vec<Side> = buyers
        .iter()
        .filter(|o| o.take == item.id && o.lots() >= 1.0)
        .filter_map(|o| buyer_unit(o, r).map(|unit_ex| Side { offer: o, unit_ex }))
        .collect();
    s.sort_by(|x, y| x.unit_ex.partial_cmp(&y.unit_ex).unwrap());
    b.sort_by(|x, y| y.unit_ex.partial_cmp(&x.unit_ex).unwrap());

    // Reference: the Currency Exchange price, or failing that the middle of the listings.
    let (reference, ref_source) = match r.bulk.get(&item.id) {
        Some(v) => (Some(*v), r.source.clone()),
        None => {
            let mut units: Vec<f64> = s.iter().map(|x| x.unit_ex).collect();
            if units.len() >= 5 {
                (median(&mut units), "estimativa pelos anúncios do trade".to_string())
            } else {
                (None, String::new())
            }
        }
    };
    let from_exchange = r.bulk.contains_key(&item.id);
    let min_margin = opts.min_margin_pct / 100.0;
    let mut out = Vec::new();
    let base = |kind: Kind, key: String| Opportunity {
        key,
        kind,
        item_id: item.id.clone(),
        name: item.name.clone(),
        base_type: None,
        category: item.category.clone(),
        art: item.art.clone(),
        units: 0.0,
        unit_cost_ex: 0.0,
        unit_sell_ex: 0.0,
        cost_ex: 0.0,
        profit_ex: 0.0,
        margin_pct: 0.0,
        buy: None,
        sell: None,
        reference_ex: reference,
        reference_source: ref_source.clone(),
        warnings: Vec::new(),
        trade_url: sellers_url.to_string(),
    };
    let suspicious = |unit: f64, w: &mut Vec<String>| {
        if let Some(rv) = reference {
            if unit < rv * SUSPICIOUS_RATIO {
                w.push("preço muito abaixo do normal: pode ser isca ou erro, confirme antes de ir".into());
            }
        }
    };

    // Buy on the site, resell on the exchange (or, as an estimate, relist on the site).
    if let Some(rv) = reference {
        let sell_unit = if from_exchange { rv * (1.0 - EXCHANGE_HAIRCUT) } else { rv * 0.97 };
        for side in s.iter().take(3) {
            let o = side.offer;
            let lot_cost = side.unit_ex * o.give_amount;
            let lots = lots_within(o, lot_cost, opts.budget_ex);
            if lots < 1.0 {
                continue;
            }
            let units = lots * o.give_amount;
            let cost = side.unit_ex * units;
            let profit = (sell_unit - side.unit_ex) * units;
            let margin = profit / cost;
            if profit < opts.min_profit_ex || margin < min_margin {
                continue;
            }
            let mut opp = base(Kind::BuyLow, format!("buy:{}", o.listing_id));
            opp.units = units;
            opp.unit_cost_ex = side.unit_ex;
            opp.unit_sell_ex = sell_unit;
            opp.cost_ex = cost;
            opp.profit_ex = profit;
            opp.margin_pct = margin * 100.0;
            opp.buy = Some(deal_from_seller(o, lots));
            status_warnings(o, &mut opp.warnings);
            suspicious(side.unit_ex, &mut opp.warnings);
            if !from_exchange {
                opp.warnings.push("sem preço da Casa de Câmbio: venda estimada pela média dos anúncios".into());
            }
            out.push(opp);
        }
    }

    // Buy on the exchange, sell to a player who pays more on the site. Only with a real
    // exchange price: the estimate comes from the very listings being compared.
    if let (Some(rv), true) = (reference, from_exchange) {
        let buy_unit = rv * (1.0 + EXCHANGE_HAIRCUT);
        for side in b.iter().take(3) {
            let o = side.offer;
            let lot_cost = buy_unit * o.take_amount;
            let lots = lots_within(o, lot_cost, opts.budget_ex);
            if lots < 1.0 {
                continue;
            }
            let units = lots * o.take_amount;
            let cost = buy_unit * units;
            let profit = (side.unit_ex - buy_unit) * units;
            let margin = profit / cost;
            if profit < opts.min_profit_ex || margin < min_margin {
                continue;
            }
            let mut opp = base(Kind::SellHigh, format!("sell:{}", o.listing_id));
            opp.units = units;
            opp.unit_cost_ex = buy_unit;
            opp.unit_sell_ex = side.unit_ex;
            opp.cost_ex = cost;
            opp.profit_ex = profit;
            opp.margin_pct = margin * 100.0;
            opp.sell = Some(deal_from_buyer(o, lots));
            opp.trade_url = buyers_url.to_string();
            status_warnings(o, &mut opp.warnings);
            if side.unit_ex > rv / SUSPICIOUS_RATIO {
                opp.warnings.push("paga muito acima do normal: pode ser erro, confirme antes de comprar".into());
            }
            out.push(opp);
        }
    }

    // Both sides on the site: buy from a seller, sell to a buyer who pays more. Each pair is
    // tried (the few cheapest sellers and best payers), not just the first: lot sizes that
    // don't divide (a buyer taking 100 at a time from a seller of 10) or a budget that buys
    // too little can sink the first pair while another one still pays.
    let cross = |sell: &Side, buy: &Side| -> Option<Opportunity> {
        if buy.unit_ex <= sell.unit_ex {
            return None;
        }
        let (so, bo) = (sell.offer, buy.offer);
        // Whole lots on both sides: for each number of the buyer's lots, the seller's lots that
        // cover it (units left over are worth nothing here), within the seller's stock and the
        // budget; the count that makes the most wins. Rounding the purchase down first once
        // sold 6 of 18 when buying 20 and selling 18 paid far more.
        let mut best: Option<(f64, f64, f64, f64)> = None; // (sell lots, buy lots, cost, profit)
        let max_sell = bo.lots().min(10_000.0) as u64;
        for k in 1..=max_sell {
            let units = k as f64 * bo.take_amount;
            let buy_lots = (units / so.give_amount - 1e-9).ceil();
            if buy_lots > so.lots() + 1e-9 {
                break;
            }
            let cost = sell.unit_ex * buy_lots * so.give_amount;
            if opts.budget_ex > 0.0 && cost > opts.budget_ex * 1.0001 {
                break;
            }
            let profit = buy.unit_ex * units - cost;
            // Os limites valem para cada quantidade: uma que não passa na margem não pode
            // esconder outra, menor, que passa.
            if cost <= 0.0 || profit < opts.min_profit_ex || profit / cost < min_margin {
                continue;
            }
            if best.is_none_or(|b| profit > b.3) {
                best = Some((k as f64, buy_lots, cost, profit));
            }
        }
        let (sell_lots, buy_lots, cost, profit) = best?;
        let units = sell_lots * bo.take_amount;
        if units < 1.0 || buy_lots < 1.0 {
            return None;
        }
        let margin = profit / cost;
        if profit < opts.min_profit_ex || margin < min_margin {
            return None;
        }
        let mut opp = base(Kind::Cross, format!("cross:{}:{}", so.listing_id, bo.listing_id));
        opp.units = units;
        opp.unit_cost_ex = sell.unit_ex;
        opp.unit_sell_ex = buy.unit_ex;
        opp.cost_ex = cost;
        opp.profit_ex = profit;
        opp.margin_pct = margin * 100.0;
        opp.buy = Some(deal_from_seller(so, buy_lots));
        opp.sell = Some(deal_from_buyer(bo, sell_lots));
        status_warnings(so, &mut opp.warnings);
        status_warnings(bo, &mut opp.warnings);
        suspicious(sell.unit_ex, &mut opp.warnings);
        opp.warnings.push("combine com o comprador antes de comprar: ele pode já ter fechado".into());
        Some(opp)
    };
    // One trade per item: the pair that makes the most.
    let best = s
        .iter()
        .take(CROSS_PAIRS)
        .flat_map(|sell| b.iter().take(CROSS_PAIRS).filter_map(move |buy| cross(sell, buy)))
        .max_by(|x, y| x.profit_ex.total_cmp(&y.profit_ex));
    out.extend(best);
    out
}

// ---------------------------------------------------------------------------------------------
// Uniques

/// Search body for the cheapest uncorrupted copies of a unique.
pub fn unique_query(u: &UniqueRef) -> Value {
    json!({
        "query": {
            "status": { "option": "available" },
            "name": u.name,
            "type": u.base_type,
            "stats": [{ "type": "and", "filters": [] }],
            "filters": { "misc_filters": { "filters": { "corrupted": { "option": "false" } } } },
        },
        "sort": { "price": "asc" },
    })
}

pub struct UniqueListing {
    pub id: String,
    pub price_ex: f64,
    pub amount: f64,
    pub currency: String,
    pub seller: String,
    pub status: String,
    pub indexed: String,
    pub whisper: Option<String>,
}

/// Reads a `/trade2/fetch` response into priced listings, cheapest first.
pub fn parse_unique_listings(fetch: &Value, r: &Reference) -> Vec<UniqueListing> {
    let mut out: Vec<UniqueListing> = fetch["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let l = &x["listing"];
            let amount = l["price"]["amount"].as_f64()?;
            let currency = l["price"]["currency"].as_str()?.to_string();
            let price_ex = amount * r.rate(&currency)?;
            let acc = &l["account"];
            let status = if acc["online"].is_null() {
                // Instant-buyout listings are sold by the merchant, owner online or not.
                if l["hideout_token"].is_string() { "online" } else { "offline" }
            } else {
                acc["online"]["status"].as_str().unwrap_or("online")
            };
            Some(UniqueListing {
                id: x["id"].as_str().unwrap_or("").to_string(),
                price_ex,
                amount,
                currency,
                seller: acc["lastCharacterName"].as_str().or(acc["name"].as_str()).unwrap_or("").to_string(),
                status: status.to_string(),
                indexed: l["indexed"].as_str().unwrap_or("").to_string(),
                whisper: l["whisper"].as_str().map(String::from),
            })
        })
        .collect();
    out.sort_by(|a, b| a.price_ex.partial_cmp(&b.price_ex).unwrap());
    out
}

/// The cheapest listing, if it sits well below both the next listings and poe.ninja.
pub fn unique_opportunity(u: &UniqueRef, listings: &[UniqueListing], r: &Reference, opts: &FlipOptions, url: &str) -> Option<Opportunity> {
    if listings.len() < 4 {
        return None;
    }
    let first = &listings[0];
    let mut next: Vec<f64> = listings[1..listings.len().min(6)].iter().map(|l| l.price_ex).collect();
    let market = median(&mut next)?;
    // Relist a bit under the next listings, and never above poe.ninja.
    let sell = market.min(if u.exalted > 0.0 { u.exalted } else { market }) * 0.95;
    let profit = sell - first.price_ex;
    let margin = profit / first.price_ex;
    if profit < opts.min_profit_ex || margin < opts.min_margin_pct / 100.0 {
        return None;
    }
    if opts.budget_ex > 0.0 && first.price_ex > opts.budget_ex {
        return None;
    }
    let mut warnings = vec!["confira os valores do item: um preço baixo pode ser por rolagens ruins".to_string()];
    match first.status.as_str() {
        "afk" => warnings.push("vendedor ausente (AFK)".into()),
        "offline" => warnings.push("vendedor offline".into()),
        _ => {}
    }
    if first.price_ex < market * SUSPICIOUS_RATIO {
        warnings.push("preço muito abaixo do normal: pode ser isca ou erro".into());
    }
    if first.whisper.is_none() {
        warnings.push("compra instantânea: abra no trade e use \"Ir ao esconderijo\"".into());
    }
    Some(Opportunity {
        key: format!("unique:{}", first.id),
        kind: Kind::Unique,
        item_id: u.name.clone(),
        name: u.name.clone(),
        base_type: Some(u.base_type.clone()),
        category: "Uniques".into(),
        art: None,
        units: 1.0,
        unit_cost_ex: first.price_ex,
        unit_sell_ex: sell,
        cost_ex: first.price_ex,
        profit_ex: profit,
        margin_pct: margin * 100.0,
        buy: Some(Deal {
            pay_amount: first.amount,
            pay_currency: first.currency.clone(),
            get_amount: 1.0,
            get_currency: u.name.clone(),
            seller: first.seller.clone(),
            status: first.status.clone(),
            indexed: first.indexed.clone(),
            whisper: first.whisper.clone(),
        }),
        sell: None,
        reference_ex: (u.exalted > 0.0).then_some(u.exalted),
        reference_source: if u.exalted > 0.0 { r.source.clone() } else { "anúncios do trade".into() },
        warnings,
        trade_url: url.to_string(),
    })
}

// ---------------------------------------------------------------------------------------------
// Picking what to watch

/// Bulk items for one round: pinned ones first, then the most traded valuable ones in the
/// chosen categories (or, without prices, the catalogue order of those categories).
pub fn watch_list<'a>(catalog: &'a [BulkItem], r: &Reference, opts: &FlipOptions) -> Vec<&'a BulkItem> {
    let mut out: Vec<&BulkItem> = Vec::new();
    for id in &opts.pinned {
        if let Some(i) = catalog.iter().find(|i| &i.id == id) {
            out.push(i);
        }
    }
    let mut rest: Vec<&BulkItem> = catalog
        .iter()
        .filter(|i| opts.categories.contains(&i.category))
        .filter(|i| !opts.pinned.contains(&i.id))
        // Listings are priced in these; flipping them against themselves makes no sense.
        .filter(|i| !PAY_WITH.contains(&i.id.as_str()))
        .collect();
    if !r.bulk.is_empty() {
        // Worth at least the minimum profit when a few are bought, and actually traded.
        let floor = (opts.min_profit_ex / 10.0).max(0.5);
        rest.retain(|i| r.bulk.get(&i.id).is_some_and(|v| *v >= floor));
        let score = |i: &BulkItem| r.bulk.get(&i.id).copied().unwrap_or(0.0) * r.volume.get(&i.id).copied().unwrap_or(1.0).sqrt();
        rest.sort_by(|a, b| score(b).partial_cmp(&score(a)).unwrap());
    }
    out.extend(rest);
    out.truncate(opts.max_items.max(opts.pinned.len()));
    out
}

pub fn unique_watch_list<'a>(r: &'a Reference, opts: &FlipOptions) -> Vec<&'a UniqueRef> {
    let floor = opts.min_profit_ex * 2.0;
    let mut v: Vec<&UniqueRef> = r
        .uniques
        .iter()
        .filter(|u| u.exalted >= floor && u.listings >= 5)
        .filter(|u| opts.budget_ex <= 0.0 || u.exalted <= opts.budget_ex * 1.5)
        .collect();
    // Popular items get mispriced most often and resell fastest.
    v.sort_by(|a, b| (b.listings as f64 * b.exalted.sqrt()).partial_cmp(&(a.listings as f64 * a.exalted.sqrt())).unwrap());
    v.truncate(opts.max_uniques);
    v
}

// ---------------------------------------------------------------------------------------------
// The scan

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum FlipEvent {
    Started { source: String, divine_ex: Option<f64>, items: usize, uniques: usize },
    Status { message: String, checked: usize, total: usize },
    Waiting { seconds: u64 },
    Found { opportunity: Box<Opportunity> },
    Error { message: String },
    RoundDone { checked: usize, found: usize, next_in: Option<u64> },
    Done,
}

pub struct Scanner {
    pub trade: Arc<TradeClient>,
    pub cancel: Arc<AtomicBool>,
}

impl Scanner {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// One round over the watch lists. Bulk items and uniques use separate rate-limit
    /// policies on the trade site, so they run side by side.
    pub async fn round(
        &self,
        catalog: &[BulkItem],
        r: &Reference,
        opts: &FlipOptions,
        emit: &(dyn Fn(FlipEvent) + Send + Sync),
    ) -> Result<(usize, usize)> {
        let bulk = watch_list(catalog, r, opts);
        let uniques = if opts.uniques { unique_watch_list(r, opts) } else { Vec::new() };
        let total = bulk.len() + uniques.len();
        emit(FlipEvent::Started {
            source: r.source.clone(),
            divine_ex: r.rate("divine"),
            items: bulk.len(),
            uniques: uniques.len(),
        });
        let checked = std::sync::atomic::AtomicUsize::new(0);
        let found = std::sync::atomic::AtomicUsize::new(0);
        let on_wait = |d: Duration| emit(FlipEvent::Waiting { seconds: d.as_secs().max(1) });
        let tick = |name: &str| {
            let c = checked.fetch_add(1, Ordering::Relaxed) + 1;
            emit(FlipEvent::Status { message: format!("conferindo {name}"), checked: c, total });
        };
        let report = |opps: Vec<Opportunity>| {
            for o in opps {
                found.fetch_add(1, Ordering::Relaxed);
                emit(FlipEvent::Found { opportunity: Box::new(o) });
            }
        };

        let bulk_task = async {
            for item in &bulk {
                if self.cancelled() {
                    break;
                }
                tick(&item.name);
                let sellers = self.trade.exchange(&opts.league, &PAY_WITH, &[item.id.as_str()], &on_wait).await?;
                if self.cancelled() {
                    break;
                }
                let buyers = self.trade.exchange(&opts.league, &[item.id.as_str()], &PAY_WITH, &on_wait).await?;
                let su = sellers["id"].as_str().map(|id| trade::exchange_url(&opts.league, id)).unwrap_or_default();
                let bu = buyers["id"].as_str().map(|id| trade::exchange_url(&opts.league, id)).unwrap_or_default();
                report(bulk_opportunities(item, &parse_offers(&sellers), &parse_offers(&buyers), r, opts, &su, &bu));
            }
            anyhow::Ok(())
        };
        let unique_task = async {
            for u in &uniques {
                if self.cancelled() {
                    break;
                }
                tick(&u.name);
                let found = self.trade.search(&opts.league, &unique_query(u), &on_wait).await?;
                if found.ids.is_empty() {
                    continue;
                }
                let ids: Vec<String> = found.ids.iter().take(10).cloned().collect();
                let raw = self.trade.fetch(&ids, &found.id, &on_wait).await?;
                let v: Value = serde_json::from_str(&raw)?;
                let listings = parse_unique_listings(&v, r);
                let url = trade::search_url(&opts.league, &found.id);
                if let Some(o) = unique_opportunity(u, &listings, r, opts, &url) {
                    report(vec![o]);
                }
            }
            anyhow::Ok(())
        };
        // Stop works even while a request waits for the rate limit.
        let (a, b) = tokio::join!(trade::until_cancelled(&self.cancel, bulk_task), trade::until_cancelled(&self.cancel, unique_task));
        for res in [a, b] {
            if let Err(e) = res {
                if e.downcast_ref::<trade::Cancelled>().is_some() {
                    continue;
                }
                let stop = e.downcast_ref::<StopAll>().is_some();
                emit(FlipEvent::Error { message: format!("{e:#}") });
                if stop {
                    return Err(e);
                }
            }
        }
        Ok((checked.into_inner(), found.into_inner()))
    }
}

// ---------------------------------------------------------------------------------------------
// Hint for the item panel

/// A short "what to do with it" for an item the player is pricing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlipHint {
    /// Suggested asking price, in exalted orbs.
    pub list_at_ex: f64,
    /// If the cheapest listing is a bargain: how much buying and relisting it makes.
    pub resale_profit_ex: Option<f64>,
    pub lines: Vec<String>,
}

/// The panel's resale tip for a price check: stackables sell on the Currency Exchange,
/// uniques can be flipped when one is listed well below the rest, and for rares (where the
/// listings are similar items, not the same one) only the asking price is suggested.
pub fn for_check(pc: &crate::pricecheck::PriceCheck) -> Option<FlipHint> {
    let from_trade = pc.source == "trade";
    let listed: Vec<f64> = pc.listings.iter().filter_map(|l| l.exalted).collect();
    match pc.kind.as_str() {
        "currency" => {
            let unit = pc.unit?;
            let stack = pc.stack.unwrap_or(1.0);
            let mut lines = vec![if stack > 1.0 {
                format!("Na Casa de Câmbio vale uns {} ex cada, {} ex o monte.", fmt_ex(unit), fmt_ex(unit * stack))
            } else {
                format!("Na Casa de Câmbio vale uns {} ex.", fmt_ex(unit))
            }];
            lines.push("Se alguém no trade pagar mais que isso, a aba Oportunidades mostra.".into());
            Some(FlipHint { list_at_ex: unit * stack, resale_profit_ex: None, lines })
        }
        "unique" => hint(&listed, if from_trade { None } else { pc.estimate }),
        _ => {
            let mut h = hint(&listed, None)?;
            h.resale_profit_ex = None;
            h.lines.truncate(1);
            Some(h)
        }
    }
}

/// `prices_ex`: the item's listings on the trade site, in exalted orbs (any order).
/// `reference_ex`: poe.ninja or Currency Exchange price, when known.
pub fn hint(prices_ex: &[f64], reference_ex: Option<f64>) -> Option<FlipHint> {
    let mut p: Vec<f64> = prices_ex.iter().copied().filter(|v| *v > 0.0).collect();
    p.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if p.is_empty() && reference_ex.is_none() {
        return None;
    }
    let mut lines = Vec::new();
    // Ask a little under the going price (the 2nd-4th listings, past any bait at the top).
    let mut going: Vec<f64> = p.iter().skip(1).take(3).copied().collect();
    let market = median(&mut going).or(p.first().copied()).or(reference_ex)?;
    let market = match reference_ex {
        Some(r) if p.len() < 3 => r,
        _ => market,
    };
    let list_at = market * 0.97;
    lines.push(format!("Para vender rápido, anuncie por uns {} ex.", fmt_ex(list_at)));
    let mut resale = None;
    if p.len() >= 3 {
        let cheapest = p[0];
        let sell = reference_ex.map_or(market, |r| r.min(market)) * 0.95;
        if cheapest < sell * 0.8 {
            let profit = sell - cheapest;
            resale = Some(profit);
            lines.push(format!(
                "Tem um anúncio a {} ex, bem abaixo do mercado: comprar e revender dá uns {} ex.",
                fmt_ex(cheapest),
                fmt_ex(profit)
            ));
        }
    }
    if let Some(r) = reference_ex {
        if p.len() >= 3 && market > r * 1.15 {
            lines.push(format!(
                "No trade está mais caro que o preço de referência ({} ex): compre na Casa de Câmbio e venda no trade.",
                fmt_ex(r)
            ));
        } else if p.len() >= 3 && market < r * 0.85 {
            lines.push(format!(
                "No trade está mais barato que o preço de referência ({} ex): compre no trade e venda na Casa de Câmbio.",
                fmt_ex(r)
            ));
        }
    }
    Some(FlipHint { list_at_ex: list_at, resale_profit_ex: resale, lines })
}

fn fmt_ex(v: f64) -> String {
    if v >= 100.0 { format!("{:.0}", v) } else if v >= 10.0 { format!("{:.0}", v) } else { format!("{:.1}", v).replace('.', ",") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eventos_da_rodada_enviam_cotacao_e_intervalo_em_camel_case() {
        let started = FlipEvent::Started { source: "teste".into(), divine_ex: Some(120.0), items: 1, uniques: 0 };
        let done = FlipEvent::RoundDone { checked: 1, found: 0, next_in: Some(300) };
        assert_eq!(serde_json::to_value(started).unwrap()["divineEx"], json!(120.0));
        assert_eq!(serde_json::to_value(done).unwrap(), json!({
            "kind": "roundDone", "checked": 1, "found": 0, "nextIn": 300,
        }));
    }

    fn reference() -> Reference {
        Reference {
            source: "poe.ninja".into(),
            rates: [("exalted", 1.0), ("divine", 500.0), ("chaos", 20.0)].into_iter().map(|(k, v)| (k.into(), v)).collect(),
            bulk: [("essence-of-the-breach".to_string(), 90.0)].into_iter().collect(),
            volume: HashMap::new(),
            uniques: Vec::new(),
        }
    }

    fn opts() -> FlipOptions {
        FlipOptions {
            league: "Runes of Aldur".into(),
            min_profit_ex: 20.0,
            min_margin_pct: 15.0,
            budget_ex: 0.0,
            categories: vec!["Essences".into()],
            pinned: vec![],
            uniques: true,
            max_items: 10,
            max_uniques: 10,
            repeat_minutes: 0,
        }
    }

    fn essence() -> BulkItem {
        BulkItem {
            id: "essence-of-the-breach".into(),
            name: "Essência da Ruptura".into(),
            name_en: "Essence of the Breach".into(),
            category: "Essences".into(),
            art: Some("Currency/Essence/BreachEssence".into()),
        }
    }

    /// A seller of the essence, as the exchange search returns it (copied from a real
    /// response on 5 Dec 2026, account names changed).
    fn sellers() -> Value {
        serde_json::from_str(include_str!("../../../fixtures/trade2-exchange-sellers.json")).unwrap()
    }

    fn offer(id: &str, give: &str, ga: f64, stock: f64, take: &str, ta: f64, status: &str) -> Offer {
        Offer {
            listing_id: id.into(),
            seller: format!("acc-{id}"),
            character: format!("char_{id}"),
            status: status.into(),
            indexed: "2026-12-05T15:00:00+00:00".into(),
            give: give.into(),
            give_amount: ga,
            stock,
            take: take.into(),
            take_amount: ta,
            whisper: format!("@char_{id} Hi, I'd like to buy your {{0}} for my {{1}} in Runes of Aldur."),
            give_whisper: format!("{{0}} {give}"),
            take_whisper: format!("{{0}} {take}"),
        }
    }

    #[test]
    fn parses_exchange_listing_and_fills_whisper() {
        let offers = parse_offers(&sellers());
        assert_eq!(offers.len(), 2);
        let o = offers.iter().find(|o| o.take == "exalted").unwrap();
        assert_eq!(o.give, "essence-of-the-breach");
        assert_eq!((o.give_amount, o.stock, o.take_amount), (1.0, 10.0, 50.0));
        assert_eq!(o.status, "online");
        assert_eq!(o.lots(), 10.0);
        assert_eq!(
            o.whisper(3.0).unwrap(),
            "@seller_char Hi, I'd like to buy your 3 Essence of the Breach for my 150 Exalted Orb in Runes of Aldur."
        );
        let afk = offers.iter().find(|o| o.take == "divine").unwrap();
        assert_eq!(afk.status, "afk");
    }

    #[test]
    fn finds_listing_below_exchange_price() {
        let r = reference();
        let offers = parse_offers(&sellers());
        let opps = bulk_opportunities(&essence(), &offers, &[], &r, &opts(), "u1", "u2");
        // 50 ex each against 90 * 0.95 = 85.5: 35.5 ex profit on each of 10.
        let o = opps.iter().find(|o| o.kind == Kind::BuyLow && o.unit_cost_ex == 50.0).unwrap();
        assert_eq!(o.units, 10.0);
        assert!((o.profit_ex - 355.0).abs() < 1e-6);
        assert_eq!(o.buy.as_ref().unwrap().pay_amount, 500.0);
        assert!(o.warnings.is_empty());
        // The divine listing (1 div = 500 ex each) is not a deal.
        assert!(opps.iter().all(|o| o.unit_cost_ex < 100.0));
    }

    #[test]
    fn budget_limits_the_lots() {
        let r = reference();
        let mut op = opts();
        op.budget_ex = 120.0;
        let offers = parse_offers(&sellers());
        let opps = bulk_opportunities(&essence(), &offers, &[], &r, &op, "u1", "u2");
        let o = opps.iter().find(|o| o.kind == Kind::BuyLow).unwrap();
        assert_eq!(o.units, 2.0);
        assert!(o.buy.as_ref().unwrap().whisper.as_ref().unwrap().contains("your 2 Essence"));
    }

    #[test]
    fn finds_player_paying_above_exchange() {
        let r = reference();
        // Pays 3 div for 20 essences: 75 ex each... not enough. Another pays 130 ex each.
        let buyers = vec![
            offer("b1", "divine", 3.0, 6.0, "essence-of-the-breach", 20.0, "online"),
            offer("b2", "exalted", 130.0, 1300.0, "essence-of-the-breach", 1.0, "online"),
        ];
        let opps = bulk_opportunities(&essence(), &[], &buyers, &r, &opts(), "u1", "u2");
        assert_eq!(opps.len(), 1);
        let o = &opps[0];
        assert_eq!(o.kind, Kind::SellHigh);
        assert_eq!(o.units, 10.0);
        assert!((o.unit_cost_ex - 94.5).abs() < 1e-9);
        assert!((o.profit_ex - 355.0).abs() < 1e-6);
        let sell = o.sell.as_ref().unwrap();
        assert_eq!((sell.pay_amount, sell.pay_currency.as_str()), (10.0, "essence-of-the-breach"));
        assert_eq!((sell.get_amount, sell.get_currency.as_str()), (1300.0, "exalted"));
        assert_eq!(o.trade_url, "u2");
    }

    #[test]
    fn crosses_seller_and_buyer_without_reference() {
        let mut r = reference();
        r.bulk.clear();
        let sellers = vec![offer("s1", "omen-x", 1.0, 4.0, "exalted", 40.0, "online")];
        let buyers = vec![offer("b1", "divine", 1.0, 3.0, "omen-x", 5.0, "afk")];
        let item = BulkItem { id: "omen-x".into(), name: "Presságio X".into(), name_en: "Omen X".into(), category: "Ritual".into(), art: None };
        let opps = bulk_opportunities(&item, &sellers, &buyers, &r, &opts(), "u1", "u2");
        // Buys 4 at 40 ex; the buyer takes 5 per divine (100 ex each) but only 4 can be bought.
        // Whole lots: 0 lots of 5 -> nothing. With 6 in stock, one lot of 5 works.
        assert!(opps.is_empty());
        let sellers = vec![offer("s1", "omen-x", 1.0, 6.0, "exalted", 40.0, "online")];
        let opps = bulk_opportunities(&item, &sellers, &buyers, &r, &opts(), "u1", "u2");
        assert_eq!(opps.len(), 1);
        let o = &opps[0];
        assert_eq!(o.kind, Kind::Cross);
        assert_eq!(o.units, 5.0);
        assert!((o.profit_ex - 300.0).abs() < 1e-6);
        assert!(o.buy.as_ref().unwrap().whisper.as_ref().unwrap().contains("your 5 omen-x for my 200 exalted"));
        assert!(o.sell.as_ref().unwrap().whisper.as_ref().unwrap().contains("your 1 divine for my 5 omen-x"));
        assert!(o.warnings.iter().any(|w| w.contains("AFK")));
    }

    #[test]
    fn crosses_try_more_than_the_first_pair() {
        let mut r = reference();
        r.bulk.clear();
        let item = BulkItem { id: "omen-x".into(), name: "Presságio X".into(), name_en: "Omen X".into(), category: "Ritual".into(), art: None };
        // The cheapest seller has only 4: the buyer who pays most takes 5 at a time, so that
        // first pair can't trade. The second seller (45 ex, 20 in stock) can.
        let sellers = vec![
            offer("s1", "omen-x", 1.0, 4.0, "exalted", 40.0, "online"),
            offer("s2", "omen-x", 1.0, 20.0, "exalted", 45.0, "online"),
        ];
        let buyers = vec![offer("b1", "divine", 1.0, 3.0, "omen-x", 5.0, "online")];
        let opps = bulk_opportunities(&item, &sellers, &buyers, &r, &opts(), "u1", "u2");
        let cross: Vec<_> = opps.iter().filter(|o| o.kind == Kind::Cross).collect();
        assert_eq!(cross.len(), 1, "{opps:?}");
        assert_eq!(cross[0].key, "cross:s2:b1");
        // 15 essences (3 divines' worth): 15 × 100 − 15 × 45.
        assert_eq!(cross[0].units, 15.0);
        assert!((cross[0].profit_ex - 825.0).abs() < 1e-6);
    }

    #[test]
    fn a_cross_buys_enough_lots_to_fill_the_buyer() {
        let mut r = reference();
        r.bulk.clear();
        let item = BulkItem { id: "omen-x".into(), name: "Presságio X".into(), name_en: "Omen X".into(), category: "Ritual".into(), art: None };
        // Seller: lots of 10 for 10 ex (1 ex each). Buyer: 3 ex each, 6 at a time, up to 18.
        let sellers = vec![offer("s1", "omen-x", 10.0, 100.0, "exalted", 10.0, "online")];
        let buyers = vec![offer("b1", "exalted", 18.0, 54.0, "omen-x", 6.0, "online")];
        let o = FlipOptions { budget_ex: 20.0, min_profit_ex: 10.0, ..opts() };
        let opps = bulk_opportunities(&item, &sellers, &buyers, &r, &o, "u1", "u2");
        let cross = opps.iter().find(|o| o.kind == Kind::Cross).expect("a cross");
        // Buy 2 lots (20 for 20 ex), sell 3 lots (18 for 54 ex): 34 ex, not 6 sold for 8 ex.
        assert_eq!(cross.units, 18.0);
        assert!((cross.cost_ex - 20.0).abs() < 1e-6);
        assert!((cross.profit_ex - 34.0).abs() < 1e-6, "{cross:?}");
    }

    #[test]
    fn a_cross_with_a_failing_margin_does_not_hide_a_smaller_one_that_passes() {
        let mut r = reference();
        r.bulk.clear();
        let item = BulkItem { id: "omen-x".into(), name: "Presságio X".into(), name_en: "Omen X".into(), category: "Ritual".into(), art: None };
        // Vendedor: lotes de 10 por 10 ex. Comprador: 11 ex por lote de 6, até 4 lotes.
        // 4 lotes vendidos: lucro 14 ex, margem 46,7%. 3 lotes: lucro 13 ex, margem 65%.
        let sellers = vec![offer("s1", "omen-x", 10.0, 100.0, "exalted", 10.0, "online")];
        let buyers = vec![offer("b1", "exalted", 11.0, 44.0, "omen-x", 6.0, "online")];
        let o = FlipOptions { min_profit_ex: 5.0, min_margin_pct: 50.0, ..opts() };
        let opps = bulk_opportunities(&item, &sellers, &buyers, &r, &o, "u1", "u2");
        let cross = opps.iter().find(|o| o.kind == Kind::Cross).expect("a cross");
        assert_eq!(cross.units, 18.0, "{cross:?}");
        assert!((cross.profit_ex - 13.0).abs() < 1e-6, "{cross:?}");
        assert!(cross.margin_pct >= 50.0);
    }

    #[test]
    fn estimates_reference_from_listings_when_no_price() {
        let mut r = reference();
        r.bulk.clear();
        let sellers: Vec<Offer> = [15.0, 60.0, 62.0, 65.0, 70.0]
            .iter()
            .enumerate()
            .map(|(i, p)| offer(&format!("s{i}"), "essence-of-the-breach", 1.0, 5.0, "exalted", *p, "online"))
            .collect();
        let opps = bulk_opportunities(&essence(), &sellers, &[], &r, &opts(), "u1", "u2");
        assert_eq!(opps.len(), 1);
        assert_eq!(opps[0].unit_cost_ex, 15.0);
        assert!(opps[0].reference_source.contains("estimativa"));
        assert!(opps[0].warnings.iter().any(|w| w.contains("sem preço da Casa")));
        assert!(opps[0].warnings.iter().any(|w| w.contains("isca")));
    }

    #[test]
    fn reads_rates_from_currency_exchange_digest() {
        let d: Value = serde_json::from_str(include_str!("../../../fixtures/cx-digest-poe2.json")).unwrap();
        let rates = rates_from_digest(&d, "Runes of Aldur");
        // 40271 ex for 73 div in that hour.
        assert!((rates["divine"] - 40271.0 / 73.0).abs() < 1e-9);
        assert!((rates["chaos"] - 11576.0 / 159.0).abs() < 1e-9);
        assert_eq!(rates["exalted"], 1.0);
        assert!(rates_from_digest(&d, "Standard").is_empty());
    }

    #[test]
    fn decodes_art_from_trade_image_url() {
        let url = "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvRXNzZW5jZS9NYW5hRXNzZW5jZSIsInNjYWxlIjoxfV0/abc/ManaEssence.png";
        assert_eq!(art_from_image(url).as_deref(), Some("Currency/Essence/ManaEssence"));
    }

    #[test]
    fn unique_below_market() {
        let r = reference();
        let u = UniqueRef { name: "Headhunter".into(), base_type: "Heavy Belt".into(), exalted: 1000.0, listings: 30 };
        let mk = |p: f64| UniqueListing {
            id: format!("l{p}"),
            price_ex: p,
            amount: p,
            currency: "exalted".into(),
            seller: "x".into(),
            status: "online".into(),
            indexed: String::new(),
            whisper: Some("@x hi".into()),
        };
        let listings: Vec<UniqueListing> = [600.0, 950.0, 980.0, 1000.0, 1100.0].into_iter().map(mk).collect();
        let o = unique_opportunity(&u, &listings, &r, &opts(), "url").unwrap();
        // Next listings' median 990, capped by ninja 1000 -> 990 * 0.95 = 940.5
        assert!((o.profit_ex - 340.5).abs() < 1e-6);
        let listings: Vec<UniqueListing> = [900.0, 950.0, 980.0, 1000.0].into_iter().map(mk).collect();
        assert!(unique_opportunity(&u, &listings, &r, &opts(), "url").is_none());
    }

    #[test]
    fn hint_for_item_panel() {
        let h = hint(&[40.0, 100.0, 105.0, 110.0, 120.0], Some(100.0)).unwrap();
        assert!((h.list_at_ex - 105.0 * 0.97).abs() < 1e-9);
        assert!(h.resale_profit_ex.unwrap() > 50.0);
        assert!(hint(&[], None).is_none());
        let h = hint(&[], Some(80.0)).unwrap();
        assert!((h.list_at_ex - 77.6).abs() < 1e-9);
    }

    #[test]
    fn panel_tip_by_item_kind() {
        use crate::pricecheck::{ListingPrice, PriceCheck};
        let lp = |v: f64| ListingPrice { amount: v, currency: "exalted".into(), exalted: Some(v) };
        let cur = PriceCheck { kind: "currency".into(), unit: Some(12.0), stack: Some(10.0), ..Default::default() };
        let h = for_check(&cur).unwrap();
        assert_eq!(h.list_at_ex, 120.0);
        assert!(h.lines[0].contains("12 ex cada, 120 ex o monte"));
        // A unique found on the trade site with one copy far below the rest.
        let uni = PriceCheck {
            kind: "unique".into(),
            source: "trade".into(),
            listings: [40.0, 100.0, 105.0, 110.0].into_iter().map(lp).collect(),
            ..Default::default()
        };
        assert!(for_check(&uni).unwrap().resale_profit_ex.is_some());
        // Rares: similar items, not the same one, so no resale claim.
        let rare = PriceCheck { kind: "item".into(), source: "trade".into(), listings: uni.listings.clone(), ..Default::default() };
        let h = for_check(&rare).unwrap();
        assert!(h.resale_profit_ex.is_none());
        assert_eq!(h.lines.len(), 1);
    }

    #[test]
    fn watch_list_prefers_pinned_and_valuable() {
        let mut r = reference();
        r.bulk.insert("cheap".into(), 0.1);
        r.bulk.insert("pricey".into(), 300.0);
        let cat = vec![
            BulkItem { id: "cheap".into(), name: "c".into(), name_en: "c".into(), category: "Essences".into(), art: None },
            essence(),
            BulkItem { id: "pricey".into(), name: "p".into(), name_en: "p".into(), category: "Essences".into(), art: None },
            BulkItem { id: "pinned".into(), name: "x".into(), name_en: "x".into(), category: "Runes".into(), art: None },
            BulkItem { id: "divine".into(), name: "d".into(), name_en: "d".into(), category: "Essences".into(), art: None },
        ];
        let mut op = opts();
        op.pinned = vec!["pinned".into()];
        let ids: Vec<&str> = watch_list(&cat, &r, &op).iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["pinned", "pricey", "essence-of-the-breach"]);
    }
}
