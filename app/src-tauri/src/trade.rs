//! Client for the PoE2 trade site (trade2). These endpoints are what the official trade
//! page uses; GGG does not document them for third parties, so this module stays small,
//! respects the rate-limit headers to the letter and never retries in a loop.

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const HOST: &str = "https://www.pathofexile.com";

/// Link that opens a bulk-exchange search on the trade site.
pub fn exchange_url(league: &str, query_id: &str) -> String {
    format!("{HOST}/trade2/exchange/poe2/{}/{}", urlencoding::encode(league), query_id)
}

/// GGG's public, hourly digest of the in-game Currency Exchange (no login needed).
pub const CX_HOST: &str = "https://web.poecdn.com";

/// Link that opens a search on the trade site.
pub fn search_url(league: &str, query_id: &str) -> String {
    format!("{HOST}/trade2/search/poe2/{}/{}", urlencoding::encode(league), query_id)
}

// ---------------------------------------------------------------------------
// Rate limiting
// ---------------------------------------------------------------------------

/// One `max:period:penalty` rule from `X-Rate-Limit-<Rule>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    pub max: u32,
    pub period: Duration,
}

/// Tracks one policy (search, fetch...) locally and syncs with what the server reports.
/// Logged in, the server applies an `Account` rule set on top of the `Ip` one; every set
/// is kept separately and all of them must allow a request.
#[derive(Debug, Default)]
pub struct Limiter {
    rules: HashMap<String, Vec<Rule>>,
    /// When this app sent each request (newest last).
    history: VecDeque<Instant>,
    /// Last count the server reported for each window, keyed by rule set and period:
    /// (hits, when it was reported). Requests made elsewhere on the same IP (the browser,
    /// other tools) only show up here.
    server: HashMap<(String, Duration), (u32, Instant)>,
    blocked_until: Option<Instant>,
}

/// Parses "5:10:60,15:60:300" into rules. Penalties are applied only when the server says so.
pub fn parse_rules(header: &str) -> Vec<Rule> {
    header
        .split(',')
        .filter_map(|part| {
            let mut it = part.trim().split(':');
            let max = it.next()?.parse().ok()?;
            let period = it.next()?.parse().ok()?;
            Some(Rule { max, period: Duration::from_secs(period) })
        })
        .collect()
}

/// Parses "1:10:0,3:60:0" into (current hits, period, penalty seconds left).
pub fn parse_state(header: &str) -> Vec<(u32, Duration, u64)> {
    header
        .split(',')
        .filter_map(|part| {
            let mut it = part.trim().split(':');
            Some((
                it.next()?.parse().ok()?,
                Duration::from_secs(it.next()?.parse().ok()?),
                it.next()?.parse().ok()?,
            ))
        })
        .collect()
}

impl Limiter {
    /// Conservative limits used until the server tells us the real ones.
    pub fn with_rules(rules: Vec<Rule>) -> Self {
        Self { rules: HashMap::from([("ip".to_string(), rules)]), ..Default::default() }
    }

    /// How long to wait before the next request may be sent. Keeps one request of headroom
    /// in every window, because other tools (or the browser) may share the same IP.
    ///
    /// Each window is checked against its own count: the server's last report for that
    /// window plus what this app sent since. A busy long window (the trade site also counts
    /// searches per 6 hours) must never make a short one look full.
    pub fn wait_time(&mut self, now: Instant) -> Duration {
        let longest = self.rules.values().flatten().map(|r| r.period).max().unwrap_or_default();
        while self.history.front().is_some_and(|t| now.duration_since(*t) >= longest) {
            self.history.pop_front();
        }
        self.server.retain(|(_, period), (_, at)| now.duration_since(*at) < *period);
        let mut wait = self.blocked_until.map(|t| t.saturating_duration_since(now)).unwrap_or_default();
        for (set, rules) in &self.rules {
            for rule in rules {
                let allowed = rule.max.saturating_sub(1).max(1) as usize;
                let local: Vec<&Instant> =
                    self.history.iter().filter(|t| now.duration_since(**t) < rule.period).collect();
                if local.len() >= allowed {
                    // Wait until enough of our own requests leave this window.
                    let oldest_to_expire = local[local.len() - allowed];
                    let w = (*oldest_to_expire + rule.period).saturating_duration_since(now);
                    wait = wait.max(w + Duration::from_millis(250));
                    continue;
                }
                if let Some(&(hits, at)) = self.server.get(&(set.clone(), rule.period)) {
                    let since = self.history.iter().filter(|t| **t > at).count();
                    if hits as usize + since >= allowed {
                        // Requests we did not make: we can't know when they leave the
                        // window, so assume the worst (right before the report).
                        let w = (at + rule.period).saturating_duration_since(now);
                        wait = wait.max(w + Duration::from_millis(250));
                    }
                }
            }
        }
        wait
    }

    pub fn record(&mut self, now: Instant) {
        self.history.push_back(now);
    }

    /// Sync with one `X-Rate-Limit-<Name>` / `-State` pair (Ip, Account) after a response.
    pub fn update_from_headers(&mut self, name: &str, rules: &str, state: &str, now: Instant) {
        let set = name.to_ascii_lowercase();
        let parsed = parse_rules(rules);
        if !parsed.is_empty() {
            self.rules.insert(set.clone(), parsed);
        }
        for (hits, period, penalty) in parse_state(state) {
            if penalty > 0 {
                let until = now + Duration::from_secs(penalty);
                self.blocked_until = Some(self.blocked_until.map_or(until, |b| b.max(until)));
            }
            self.server.insert((set.clone(), period), (hits, now));
        }
    }

    pub fn block_for(&mut self, secs: u64, now: Instant) {
        let until = now + Duration::from_secs(secs);
        self.blocked_until = Some(self.blocked_until.map_or(until, |b| b.max(until)));
    }
}

// ---------------------------------------------------------------------------
// Query shaping
// ---------------------------------------------------------------------------

/// The weighted-sum search PoB generates is refused without login ("Query is too complex",
/// even with two mods, checked Dec 2026). This turns it into a `count` search over the most
/// valuable mods, which anonymous users can run; PoB then re-ranks the results locally.
///
/// `mods` carries the typical roll of each mod (`trade_query`'s `mods`). With it, each mod
/// asks for a value that pulls its share of PoB's minimum weight (the weighted sum the
/// current item is worth), capped at the typical roll so it can still be found. Without
/// it any roll counts, and the cheapest listings tend to be worse than what the build wears.
pub fn weighted_to_count(pob_query: &Value, max_mods: usize, min_count: u32, mods: Option<&Value>) -> Value {
    let mut query = pob_query.clone();
    let stats = query["stats"].as_array().cloned().unwrap_or_default();
    let mut min_weight = 0.0;
    let mut ids: Vec<(String, f64)> = Vec::new();
    for group in &stats {
        if group["type"] == "weight" {
            min_weight = group["value"]["min"].as_f64().unwrap_or(0.0);
            for f in group["filters"].as_array().into_iter().flatten() {
                let weight = f["value"]["weight"].as_f64().unwrap_or(0.0);
                // A negative weight marks a mod that hurts the build: never ask for it.
                if let Some(id) = f["id"].as_str().filter(|_| weight > 0.0) {
                    ids.push((id.to_string(), weight));
                }
            }
        }
    }
    // PoB already orders by impact on the build; keep that order and drop duplicates.
    let mut seen = std::collections::HashSet::new();
    ids.retain(|(id, _)| seen.insert(id.clone()));
    ids.truncate(max_mods);
    let min = min_count.min(ids.len() as u32).max(1);
    let typical = |id: &str| {
        mods?.as_array()?.iter().find(|m| m["id"] == id).and_then(|m| m["mean"].as_f64()).filter(|v| *v > 0.0)
    };
    let filters: Vec<Value> = ids
        .iter()
        .map(|(id, weight)| {
            let wanted = match (mods, typical(id)) {
                (Some(_), Some(mean)) if min_weight > 0.0 => {
                    let share = min_weight / (min as f64 * weight);
                    // Whole numbers for big values, one decimal for small ones (regeneration...).
                    let v = share.min(mean);
                    if v >= 10.0 { v.floor() } else { (v * 10.0).floor() / 10.0 }
                }
                _ => 0.0,
            };
            if wanted > 0.0 { json!({ "id": id, "value": { "min": wanted } }) } else { json!({ "id": id }) }
        })
        .collect();
    let mut new_stats: Vec<Value> = vec![json!({ "type": "count", "value": { "min": min }, "filters": filters })];
    // Keep user "and"/"not" groups that actually have filters.
    for group in stats {
        if group["type"] != "weight" && group["filters"].as_array().is_some_and(|f| !f.is_empty()) {
            new_stats.push(group);
        }
    }
    query["stats"] = Value::Array(new_stats);
    query
}

// ---------------------------------------------------------------------------
// HTTP client
// ---------------------------------------------------------------------------

/// Errors that should stop the whole analysis instead of moving on to the next slot:
/// no connection, or the trade site's rate limit. Retrying other slots would only make
/// the penalty worse.
#[derive(Debug)]
pub struct StopAll(pub String);

impl std::fmt::Display for StopAll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StopAll {}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub id: String,
    pub total: u64,
    pub ids: Vec<String>,
}

pub struct TradeClient {
    http: reqwest::Client,
    limiters: Mutex<HashMap<&'static str, Limiter>>,
    /// Development only: a saved `/api/trade2/fetch` response to answer every fetch with,
    /// so the app can be exercised without touching the trade site (`UO_OFFLINE_FETCH=path`).
    offline_fetch: Option<String>,
    /// The user's own trade-site session (POESESSID), read from the login window's cookie
    /// store. Kept in memory only and sent only to www.pathofexile.com.
    session: std::sync::RwLock<Option<String>>,
}

impl TradeClient {
    /// `contact` goes into the User-Agent, as GGG asks of every tool.
    pub fn new(contact: &str) -> Result<Self> {
        let ua = format!("UpgradeOracle/{} (contact: {})", env!("CARGO_PKG_VERSION"), contact);
        // No redirects: the session cookie must never follow a redirect to another host.
        let http = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .build()?;
        let mut limiters = HashMap::new();
        // Values seen without login in Dec 2026; replaced by the server's headers on first use.
        limiters.insert("search", Limiter::with_rules(parse_rules("5:10:60,15:60:300,30:300:1800,600:21600:3600")));
        limiters.insert("fetch", Limiter::with_rules(parse_rules("12:4:10,16:12:300,50:300:300,1000:21600:1800")));
        limiters.insert("data", Limiter::with_rules(parse_rules("5:10:60")));
        limiters.insert("exchange", Limiter::with_rules(parse_rules("5:15:60,10:90:300,30:300:1800")));
        // Hourly data: a handful of calls per hour at most.
        limiters.insert("cx", Limiter::with_rules(parse_rules("3:10:60")));
        let offline_fetch = std::env::var_os("UO_OFFLINE_FETCH").and_then(|p| std::fs::read_to_string(p).ok());
        Ok(Self { http, limiters: Mutex::new(limiters), offline_fetch, session: Default::default() })
    }

    pub fn set_session(&self, poesessid: Option<String>) {
        *self.session.write().unwrap() = poesessid.filter(|s| !s.is_empty());
    }

    pub fn logged_in(&self) -> bool {
        self.session.read().unwrap().is_some()
    }

    /// How long the next request of this policy would wait, without sending anything.
    pub async fn wait_hint(&self, policy: &'static str) -> Duration {
        let mut limiters = self.limiters.lock().await;
        limiters.get_mut(policy).map(|l| l.wait_time(Instant::now())).unwrap_or_default()
    }

    /// Waits for the limiter, reporting any wait longer than a second through `on_wait`.
    async fn acquire(&self, policy: &'static str, on_wait: &(dyn Fn(Duration) + Send + Sync)) {
        loop {
            let wait = {
                let mut limiters = self.limiters.lock().await;
                let lim = limiters.get_mut(policy).unwrap();
                let now = Instant::now();
                let w = lim.wait_time(now);
                if w.is_zero() {
                    lim.record(now);
                }
                w
            };
            if wait.is_zero() {
                return;
            }
            if wait > Duration::from_secs(1) {
                on_wait(wait);
            }
            tokio::time::sleep(wait).await;
        }
    }

    async fn sync(&self, policy: &'static str, resp: &reqwest::Response) {
        let h = resp.headers();
        let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let now = Instant::now();
        let mut limiters = self.limiters.lock().await;
        let lim = limiters.get_mut(policy).unwrap();
        for rule in get("x-rate-limit-rules").split(',').map(str::trim).filter(|r| !r.is_empty()) {
            let key = format!("x-rate-limit-{}", rule.to_ascii_lowercase());
            lim.update_from_headers(rule, &get(&key), &get(&format!("{key}-state")), now);
        }
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let secs = get("retry-after").parse().unwrap_or(60);
            lim.block_for(secs, now);
        }
    }

    async fn send(
        &self,
        policy: &'static str,
        req: reqwest::RequestBuilder,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<String> {
        self.acquire(policy, on_wait).await;
        let session = self.session.read().unwrap().clone();
        let req = match session {
            Some(id) => req.header(reqwest::header::COOKIE, format!("POESESSID={id}")),
            None => req,
        };
        let resp = req
            .send()
            .await
            .map_err(|e| StopAll(format!("sem conexão com o site de trade ({e})")))?;
        self.sync(policy, &resp).await;
        let status = resp.status();
        let body = resp.text().await?;
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(StopAll("limite do trade atingido; tente de novo em alguns minutos".into()).into());
        }
        if !status.is_success() {
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(String::from))
                .unwrap_or_else(|| format!("HTTP {status}"));
            bail!("o trade recusou a busca: {msg}");
        }
        Ok(body)
    }

    pub async fn leagues(&self) -> Result<Vec<String>> {
        let body = self
            .send("data", self.http.get(format!("{HOST}/api/trade2/data/leagues")), &|_| {})
            .await?;
        let v: Value = serde_json::from_str(&body)?;
        Ok(v["result"]
            .as_array()
            .ok_or_else(|| anyhow!("resposta inesperada do trade"))?
            .iter()
            .filter(|l| l["realm"] == "poe2")
            .filter_map(|l| l["id"].as_str().map(String::from))
            .collect())
    }

    /// Public data lists (`stats`, `items`...) from the English site or a localised one
    /// (e.g. br.pathofexile.com). Sent without the session cookie, which only ever goes to
    /// www.pathofexile.com.
    pub async fn public_data(&self, host: &str, kind: &str) -> Result<String> {
        if !host.starts_with("https://") || !host.ends_with(".pathofexile.com") {
            bail!("host de dados inesperado: {host}");
        }
        self.acquire("data", &|_| {}).await;
        let resp = self
            .http
            .get(format!("{host}/api/trade2/data/{kind}"))
            .send()
            .await
            .map_err(|e| anyhow!("sem conexão com {host} ({e})"))?;
        self.sync("data", &resp).await;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            bail!("{host} respondeu HTTP {status} para {kind}");
        }
        Ok(body)
    }

    /// `body` is the full search body: `{ "query": ..., "sort": ... }`.
    pub async fn search(
        &self,
        league: &str,
        body: &Value,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<SearchResult> {
        if let Some(raw) = &self.offline_fetch {
            let v: Value = serde_json::from_str(raw)?;
            let ids: Vec<String> = v["result"].as_array().into_iter().flatten()
                .filter_map(|e| e["id"].as_str().map(String::from)).collect();
            return Ok(SearchResult { id: "offline".into(), total: ids.len() as u64, ids });
        }
        let url = format!("{HOST}/api/trade2/search/poe2/{}", urlencoding::encode(league));
        let text = self.send("search", self.http.post(url).json(body), on_wait).await?;
        let v: Value = serde_json::from_str(&text)?;
        Ok(SearchResult {
            id: v["id"].as_str().unwrap_or_default().to_string(),
            total: v["total"].as_u64().unwrap_or(0),
            ids: v["result"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
        })
    }

    /// Bulk exchange search (`/trade2/exchange`). `have` is what the buyer pays with, `want`
    /// what they get. Returns the raw JSON: listings come inline, no fetch needed.
    pub async fn exchange(
        &self,
        league: &str,
        have: &[&str],
        want: &[&str],
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<Value> {
        let body = json!({
            "query": { "status": { "option": "online" }, "have": have, "want": want },
            "sort": { "have": "asc" },
            "engine": "new",
        });
        let url = format!("{HOST}/api/trade2/exchange/poe2/{}", urlencoding::encode(league));
        let text = self.send("exchange", self.http.post(url).json(&body), on_wait).await?;
        Ok(serde_json::from_str(&text)?)
    }

    /// One hour of the in-game Currency Exchange digest for PoE2, starting at `id` (a unix
    /// timestamp on the hour). Sent without the session cookie.
    pub async fn cx_digest(&self, id: u64) -> Result<Value> {
        self.acquire("cx", &|_| {}).await;
        let resp = self
            .http
            .get(format!("{CX_HOST}/api/currency-exchange/poe2/{id}"))
            .send()
            .await
            .map_err(|e| anyhow!("sem conexão com a Casa de Câmbio da GGG ({e})"))?;
        self.sync("cx", &resp).await;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            bail!("a Casa de Câmbio da GGG respondeu HTTP {status}");
        }
        Ok(serde_json::from_str(&body)?)
    }

    /// Fetches up to 10 listings; returns the raw JSON text for PoB's converter.
    pub async fn fetch(
        &self,
        ids: &[String],
        query_id: &str,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<String> {
        if ids.is_empty() || ids.len() > 10 {
            bail!("fetch aceita de 1 a 10 itens");
        }
        if let Some(raw) = &self.offline_fetch {
            return Ok(raw.clone());
        }
        let url = format!("{HOST}/api/trade2/fetch/{}?query={}", ids.join(","), query_id);
        self.send("fetch", self.http.get(url), on_wait).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headers() {
        let rules = parse_rules("5:10:60,15:60:300");
        assert_eq!(rules, vec![
            Rule { max: 5, period: Duration::from_secs(10) },
            Rule { max: 15, period: Duration::from_secs(60) }
        ]);
        assert_eq!(parse_state("1:10:0,3:60:45")[1], (3, Duration::from_secs(60), 45));
    }

    #[test]
    fn waits_when_window_is_full() {
        let mut lim = Limiter::with_rules(parse_rules("5:10:60"));
        let t0 = Instant::now();
        // 4 requests allowed (one of headroom).
        for i in 0..4 {
            let now = t0 + Duration::from_millis(i * 100);
            assert!(lim.wait_time(now).is_zero(), "request {i} should go");
            lim.record(now);
        }
        let now = t0 + Duration::from_millis(500);
        let w = lim.wait_time(now);
        assert!(w > Duration::from_secs(9) && w < Duration::from_secs(11), "{w:?}");
        // After the window passes, requests flow again.
        assert!(lim.wait_time(t0 + Duration::from_secs(11)).is_zero());
    }

    #[test]
    fn respects_server_penalty_and_counts() {
        let mut lim = Limiter::with_rules(parse_rules("5:10:60"));
        let now = Instant::now();
        lim.update_from_headers("Ip", "5:10:60,15:60:300", "1:10:0,1:60:120", now);
        assert!(lim.wait_time(now) >= Duration::from_secs(119));

        let mut lim = Limiter::with_rules(parse_rules("5:10:60"));
        // Server saw 4 searches we did not make: next one must wait.
        lim.update_from_headers("Ip", "5:10:60", "4:10:0", now);
        assert!(!lim.wait_time(now).is_zero());
    }

    #[test]
    fn a_busy_long_window_does_not_fill_the_short_ones() {
        // Real answer to one search (Dec 2026): 35 searches from this IP in the last 6 hours,
        // only 3 in the last 5 minutes. The next search may go right away; the old limiter
        // counted the 35 in every window and waited ~300 s.
        let rules = "5:10:60,15:60:300,30:300:1800,600:21600:3600";
        let mut lim = Limiter::with_rules(parse_rules(rules));
        let t0 = Instant::now();
        lim.record(t0);
        let t1 = t0 + Duration::from_millis(400);
        lim.update_from_headers("Ip", rules, "1:10:0,1:60:0,3:300:0,35:21600:0", t1);
        let t2 = t1 + Duration::from_secs(3);
        assert!(lim.wait_time(t2).is_zero(), "{:?}", lim.wait_time(t2));
        // Same for the fetch policy and its 6-hour window.
        let rules = "12:4:10,16:12:300,50:300:300,1000:21600:1800";
        let mut lim = Limiter::with_rules(parse_rules(rules));
        lim.record(t0);
        lim.update_from_headers("Ip", rules, "1:4:0,1:12:0,1:300:0,29:21600:0", t1);
        assert!(lim.wait_time(t1 + Duration::from_millis(500)).is_zero());
    }

    #[test]
    fn requests_made_elsewhere_still_count_in_their_window() {
        // The browser did 13 searches in the last minute: with ours, the 60 s window (15, one
        // of headroom) is full, so wait, but at most until that window has passed.
        let rules = "5:10:60,15:60:300,30:300:1800,600:21600:3600";
        let mut lim = Limiter::with_rules(parse_rules(rules));
        let t0 = Instant::now();
        lim.record(t0);
        lim.update_from_headers("Ip", rules, "1:10:0,14:60:0,14:300:0,40:21600:0", t0);
        let w = lim.wait_time(t0 + Duration::from_secs(1));
        assert!(w > Duration::from_secs(55) && w <= Duration::from_secs(60), "{w:?}");
        assert!(lim.wait_time(t0 + Duration::from_secs(61)).is_zero());
    }

    #[test]
    fn account_and_ip_rules_both_apply() {
        // Headers seen logged in (Dec 2026): Account 3 per 5 s on top of Ip 8 per 10 s.
        let mut lim = Limiter::default();
        let t0 = Instant::now();
        lim.update_from_headers("Account", "3:5:60", "0:5:0", t0);
        lim.update_from_headers("Ip", "8:10:60,15:60:120", "0:10:0,0:60:0", t0);
        for i in 0..2 {
            let now = t0 + Duration::from_millis(i * 100);
            assert!(lim.wait_time(now).is_zero());
            lim.record(now);
        }
        // The stricter Account rule (2 + 1 of headroom) must hold the third request.
        assert!(lim.wait_time(t0 + Duration::from_millis(300)) > Duration::from_secs(4));
    }

    #[test]
    fn count_query_asks_for_rolls_that_matter() {
        let pob = json!({
            "stats": [
                { "type": "weight", "value": { "min": 60.0 }, "filters": [
                    { "id": "explicit.life", "value": { "weight": 0.5 } },
                    { "id": "explicit.fire", "value": { "weight": 1.0 } },
                    { "id": "explicit.regen", "value": { "weight": 4.0 } },
                    { "id": "explicit.bad", "value": { "weight": -2.0 } },
                    { "id": "explicit.flag", "value": { "weight": 3.0 } }
                ]}
            ]
        });
        let mods = json!([
            { "id": "explicit.life", "weight": 0.5, "mean": 80.0 },
            { "id": "explicit.fire", "weight": 1.0, "mean": 15.0 },
            { "id": "explicit.regen", "weight": 4.0, "mean": 7.0 }
        ]);
        let q = weighted_to_count(&pob, 8, 3, Some(&mods));
        let f = &q["stats"][0]["filters"];
        // 60 / 3 = 20 per mod: life 40 (under its typical 80), fire capped at its typical 15,
        // regeneration 5.0; the harmful mod is left out and a mod without a value has no min.
        assert_eq!(f, &json!([
            { "id": "explicit.life", "value": { "min": 40.0 } },
            { "id": "explicit.fire", "value": { "min": 15.0 } },
            { "id": "explicit.regen", "value": { "min": 5.0 } },
            { "id": "explicit.flag" }
        ]));
        // Without the typical rolls (or a minimum), any roll counts as before.
        let q = weighted_to_count(&pob, 8, 3, None);
        assert!(q["stats"][0]["filters"].as_array().unwrap().iter().all(|f| f.get("value").is_none()));
    }

    #[test]
    fn converts_weighted_query() {
        let pob = json!({
            "status": { "option": "securable" },
            "filters": { "type_filters": { "filters": { "category": { "option": "armour.boots" } } } },
            "stats": [
                { "type": "weight", "value": { "min": 49.9 }, "filters": [
                    { "id": "explicit.a", "value": { "weight": 3.0 } },
                    { "id": "explicit.b", "value": { "weight": 2.0 } },
                    { "id": "explicit.a", "value": { "weight": 1.0 } },
                    { "id": "explicit.c", "value": { "weight": 1.0 } }
                ]},
                { "type": "and", "filters": [] },
                { "type": "not", "filters": [ { "id": "explicit.z" } ] }
            ]
        });
        let q = weighted_to_count(&pob, 2, 3, None);
        let stats = q["stats"].as_array().unwrap();
        assert_eq!(stats.len(), 2);
        assert_eq!(stats[0]["type"], "count");
        assert_eq!(stats[0]["value"]["min"], 2);
        assert_eq!(stats[0]["filters"], json!([{ "id": "explicit.a" }, { "id": "explicit.b" }]));
        assert_eq!(stats[1]["type"], "not");
        assert_eq!(q["filters"]["type_filters"]["filters"]["category"]["option"], "armour.boots");
    }
}
