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

/// The player pressed stop while a request was waiting (usually for the rate limit).
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("busca parada")
    }
}

impl std::error::Error for Cancelled {}

/// Runs a trade request but gives up as soon as `cancel` is set: a stop pressed during a long
/// wait for the rate limit used to take effect only after the wait (and the request) went by.
/// A request dropped while waiting was never sent, so it costs nothing.
pub async fn until_cancelled<T>(cancel: &std::sync::atomic::AtomicBool, f: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    use std::sync::atomic::Ordering;
    let stop = async {
        while !cancel.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::select! {
        r = f => r,
        _ = stop => Err(Cancelled.into()),
    }
}

// ---------------------------------------------------------------------------
// Rate limiting
// ---------------------------------------------------------------------------

/// Brings a policy's limiter in line with what the server reports in a reply.
async fn sync_limits(limiters: &Mutex<HashMap<&'static str, Limiter>>, policy: &'static str, resp: &reqwest::Response) {
    let h = resp.headers();
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let now = Instant::now();
    let mut limiters = limiters.lock().await;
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
    /// What the server's last count for each window held beyond this app's own requests,
    /// keyed by rule set and period: (requests made elsewhere, when it was reported). Requests
    /// made elsewhere on the same IP (the browser, other tools) only show up here.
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

/// How long until one more request fits a window where, at `at`, the server counted `external`
/// requests that this app did not make.
///
/// The server's count includes this app's own requests. Those are in `history`, so we know
/// when each leaves the window; only the rest (the browser, other tools on the same IP) is
/// unknown, and those are assumed to stay until the window that held them at the report has
/// passed. Treating the whole count as unknown made one stale 6-hour count hold the app for up
/// to six hours after its own requests had already left the window.
fn server_wait(external: u32, at: Instant, history: &VecDeque<Instant>, period: Duration, allowed: usize, now: Instant) -> Duration {
    let external = external as usize;
    let external_until = at + period;
    // When each of our requests still in the window leaves it.
    let ours: Vec<Instant> = history.iter().filter(|t| now.duration_since(**t) < period).map(|t| *t + period).collect();
    let count = |t: Instant| ours.iter().filter(|e| **e > t).count() + if t < external_until { external } else { 0 };
    if count(now) < allowed {
        return Duration::ZERO;
    }
    // The first moment, among the times something leaves the window, when one more fits.
    let mut times: Vec<Instant> = ours.iter().copied().chain([external_until]).filter(|t| *t > now).collect();
    times.sort();
    times
        .into_iter()
        .find(|t| count(*t) < allowed)
        .map(|t| t.saturating_duration_since(now))
        .unwrap_or_else(|| external_until.saturating_duration_since(now))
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
                if let Some(&(external, at)) = self.server.get(&(set.clone(), rule.period)) {
                    let w = server_wait(external, at, &self.history, rule.period, allowed, now);
                    if !w.is_zero() {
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
            // Our own requests are counted on their own (`history`); keep only the rest.
            let ours = self.history.iter().filter(|t| **t <= now && now.duration_since(**t) < period).count();
            let external = (hits as usize).saturating_sub(ours) as u32;
            self.server.insert((set.clone(), period), (external, now));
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
#[cfg(test)]
pub fn weighted_to_count(pob_query: &Value, max_mods: usize, min_count: u32, mods: Option<&Value>) -> Value {
    count_query(pob_query, max_mods, min_count, mods, None)
}

/// Usa o piso do PoB, que já desconta a diferença entre mods isolados e combinados.
/// O ganho mínimo e os requisitos do próprio item são avaliados na simulação.
pub fn upgrade_query(
    generated: &Value, need: &Value, price: Option<(f64, Option<&str>)>, logged_in: bool, relaxed: bool,
) -> Value {
    upgrade_query_with_mods(generated, need, price, logged_in, relaxed, 8)
}

/// Como `upgrade_query`, com o número de mods da busca `count` (8 normalmente; menos quando o
/// trade recusa a consulta como complexa demais).
pub fn upgrade_query_with_mods(
    generated: &Value, need: &Value, price: Option<(f64, Option<&str>)>, logged_in: bool, relaxed: bool,
    max_mods: usize,
) -> Value {
    let mut query = with_max_price(&generated["query"], price);
    if !relaxed {
        query = with_attributes(&query, need);
    }
    let weight_group = &mut query["stats"][0];
    if generated["equipped"] == true {
        let pob_floor = weight_group["value"]["min"].as_f64().unwrap_or_default().max(0.0);
        // O PoB põe o piso na metade do valor ponderado do item equipado (`minWeight =
        // currentStatDiff * 0.5`). Abaixo do equipado quase todo anúncio é pior que o que o
        // jogador veste. A busca estrita exige o valor
        // do próprio item (2x o piso do PoB). A relaxada aceita até 0,85x dele: os pesos são
        // aproximações lineares e o teto de resistência pode fazer uma soma um pouco menor valer.
        let floor = if relaxed { pob_floor * 1.7 } else { pob_floor * 2.0 };
        weight_group["value"]["min"] = json!(floor);
    } else {
        weight_group.as_object_mut().unwrap().remove("value");
    }

    if logged_in {
        fit_weighted_query(&mut query);
    } else {
        // A busca relaxada só afrouxa o filtro de atributos e o piso, nunca o rigor dos mods.
        let min_count = count_threshold(&query, max_mods);
        query = count_query(&query, max_mods, min_count, Some(&generated["mods"]), Some(0.75));
    }
    json!({ "query": query, "sort": { "price": "asc" } })
}

/// O trade recusou a consulta como complexa demais ("Query is too complex...").
pub fn is_too_complex(err: &anyhow::Error) -> bool {
    err.downcast_ref::<StopAll>().is_none() && format!("{err:#}").to_lowercase().contains("query is too complex")
}

/// A recusa por complexidade veio com a dica de login: o trade tratou o pedido como deslogado,
/// ou seja, ignorou o cookie da sessão.
pub fn suggests_login(err: &anyhow::Error) -> bool {
    format!("{err:#}").to_lowercase().contains("logging in will increase")
}

/// O teto de preço de uma consulta já montada, para refazê-la sem login com o mesmo teto.
pub fn body_price(body: &Value) -> Option<(f64, Option<String>)> {
    let price = &body["query"]["filters"]["trade_filters"]["filters"]["price"];
    Some((price["max"].as_f64()?, price["option"].as_str().map(String::from)))
}

/// Quantos dos mods importantes (até `max_mods`, só os que ajudam a build) o anúncio precisa
/// ter na busca `count`: ao menos metade deles, e nunca menos que 2.
fn count_threshold(query: &Value, max_mods: usize) -> u32 {
    let mut seen = std::collections::HashSet::new();
    let n = query["stats"].as_array().into_iter().flatten()
        .filter(|g| g["type"] == "weight")
        .flat_map(|g| g["filters"].as_array().into_iter().flatten())
        .filter(|f| f["value"]["weight"].as_f64().unwrap_or(0.0) > 0.0)
        .filter_map(|f| f["id"].as_str())
        .filter(|id| seen.insert(*id))
        .count()
        .min(max_mods);
    ((n as u32 + 1) / 2).max(2)
}

fn fit_weighted_query(query: &mut Value) {
    // Mesma conta de FinishQuery: 54 pelo grupo ponderado, 4 por and e
    // 4 por mod. Mantém os 4 pontos de reserva do gerador do PoB.
    let fields = query["filters"].as_object().into_iter().flatten().map(|(kind, group)| {
        let count = group["filters"].as_object().map_or(0, |f| f.len());
        count * if kind == "type_filters" { 2 } else { 3 }
    }).sum::<usize>();
    let extra = ["name", "type"].iter().filter(|key| query.get(**key).is_some()).count() * 2;
    let stats = query["stats"].as_array_mut().unwrap();
    let other_mods = stats.iter().skip(1).map(|g| g["filters"].as_array().map_or(0, Vec::len)).sum::<usize>();
    let budget = 196usize.saturating_sub(54 + 4 + fields + extra + other_mods * 4);
    stats[0]["filters"].as_array_mut().unwrap().truncate(budget / 4);
}

/// Define um teto na moeda pedida ou no equivalente em exalts.
fn with_max_price(query: &Value, price: Option<(f64, Option<&str>)>) -> Value {
    let mut q = query.clone();
    if let Some((max, currency)) = price.filter(|(max, _)| *max > 0.0) {
        let mut price = json!({ "max": max });
        if let Some(currency) = currency {
            price["option"] = json!(currency);
        }
        q["filters"]["trade_filters"]["filters"]["price"] = price;
    }
    q
}

/// Asks for enough of each attribute (`{"Str": 28, ...}`) that the build keeps meeting the
/// requirements of its other items and gems. Pseudo totals include runes, which also count
/// in the game.
pub fn with_attributes(query: &Value, need: &Value) -> Value {
    let mut q = query.clone();
    let mut filters = Vec::new();
    for (key, id) in [("Str", "pseudo.pseudo_total_strength"), ("Dex", "pseudo.pseudo_total_dexterity"), ("Int", "pseudo.pseudo_total_intelligence")] {
        if let Some(n) = need[key].as_f64().filter(|n| *n > 0.0) {
            filters.push(json!({ "id": id, "value": { "min": n.ceil() } }));
        }
    }
    if filters.is_empty() {
        return q;
    }
    if let Some(stats) = q["stats"].as_array_mut() {
        if let Some(and) = stats.iter_mut().find(|g| g["type"] == "and") {
            if let Some(existing) = and["filters"].as_array_mut() {
                existing.extend(filters);
            } else {
                and["filters"] = json!(filters);
            }
        } else {
            stats.push(json!({ "type": "and", "filters": filters }));
        }
    } else {
        q["stats"] = json!([{ "type": "and", "filters": filters }]);
    }
    q
}

/// Cada mod pede uma fração do piso total. A faixa em torno do roll típico evita
/// exigir valores inalcançáveis dos mods com menor peso.
fn count_query(pob_query: &Value, max_mods: usize, min_count: u32, mods: Option<&Value>, typical_min: Option<f64>) -> Value {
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
            let wanted = typical(id).map_or(0.0, |mean| {
                // Quando a busca relaxa para um mod, conserva a divisão do piso entre dois.
                let share = min_weight / (min.max(2).min(ids.len() as u32) as f64 * weight);
                let v = match typical_min {
                    Some(ratio) => share.max(mean * ratio).min(mean * (ratio + 0.25)),
                    None => share.min(mean),
                };
                if v >= 10.0 { v.floor() } else { (v * 10.0).floor() / 10.0 }
            });
            if wanted > 0.0 { json!({ "id": id, "value": { "min": wanted } }) } else { json!({ "id": id }) }
        })
        .collect();
    let mut new_stats = Vec::new();
    if !filters.is_empty() {
        new_stats.push(json!({ "type": "count", "value": { "min": min }, "filters": filters }));
    }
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
pub struct StopAll(pub String, pub(crate) Option<u64>);

impl std::fmt::Display for StopAll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StopAll {}

tokio::task_local! {
    // Aplica o teto só aos pedidos feitos no escopo do vigia.
    pub(crate) static MAX_LIMIT_WAIT: Duration;
}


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
    /// Shared with requests in flight: a reply still updates the limits after its search stops.
    limiters: std::sync::Arc<Mutex<HashMap<&'static str, Limiter>>>,
    /// Development only: a saved `/api/trade2/fetch` response to answer every fetch with,
    /// so the app can be exercised without touching the trade site (`UO_OFFLINE_FETCH=path`).
    offline_fetch: Option<String>,
    /// The user's own trade-site session (POESESSID), read from the login window's cookie
    /// store. Kept in memory only and sent only to www.pathofexile.com.
    session: std::sync::RwLock<(Option<String>, u64)>,
    /// O trade tratou a sessão como deslogada nesta análise: as buscas seguintes já saem na forma
    /// simples. Zera ao trocar de sessão e no início de cada análise.
    session_ignored: std::sync::atomic::AtomicBool,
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
        Ok(Self { http, limiters: std::sync::Arc::new(Mutex::new(limiters)), offline_fetch, session: Default::default(), session_ignored: Default::default() })
    }

    pub fn set_session(&self, poesessid: Option<String>) {
        let mut session = self.session.write().unwrap();
        let poesessid = poesessid.filter(|s| !s.is_empty());
        if session.0 != poesessid {
            session.0 = poesessid;
            session.1 += 1;
            self.session_ignored.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Há cookie E o trade ainda não o recusou nesta análise: vale a busca ponderada.
    pub fn effective_login(&self) -> bool {
        self.logged_in() && !self.session_ignored()
    }

    pub fn session_ignored(&self) -> bool {
        self.session_ignored.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_session_ignored(&self, ignored: bool) {
        self.session_ignored.store(ignored, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn logged_in(&self) -> bool {
        self.session.read().unwrap().0.is_some()
    }

    pub fn session_revision(&self) -> u64 {
        self.session.read().unwrap().1
    }

    /// How long the next request of this policy would wait, without sending anything.
    pub async fn wait_hint(&self, policy: &'static str) -> Duration {
        let mut limiters = self.limiters.lock().await;
        limiters.get_mut(policy).map(|l| l.wait_time(Instant::now())).unwrap_or_default()
    }

    /// Waits for the limiter, reporting any wait longer than a second through `on_wait`.
    async fn acquire(&self, policy: &'static str, on_wait: &(dyn Fn(Duration) + Send + Sync)) -> Result<()> {
        let deadline = MAX_LIMIT_WAIT.try_with(|max| Instant::now() + *max).ok();
        loop {
            let wait = {
                let mut limiters = self.limiters.lock().await;
                let lim = limiters.get_mut(policy).unwrap();
                let now = Instant::now();
                let w = lim.wait_time(now);
                // Espera já cumprida: registra e segue, mesmo que o relógio tenha passado do prazo.
                if w.is_zero() {
                    lim.record(now);
                    return Ok(());
                }
                if deadline.is_some_and(|end| now > end || w > end.saturating_duration_since(now)) {
                    return Err(StopAll("limite do trade".into(), None).into());
                }
                w
            };
            if wait > Duration::from_secs(1) {
                on_wait(wait);
            }
            tokio::time::sleep(wait).await;
        }
    }

    async fn sync(&self, policy: &'static str, resp: &reqwest::Response) {
        sync_limits(&self.limiters, policy, resp).await;
    }

    async fn send(
        &self,
        policy: &'static str,
        req: reqwest::RequestBuilder,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<String> {
        self.send_with_retry(policy, req, on_wait, false).await
    }

    // O limitador já recebeu o Retry-After. Só a busca manual espera uma penalidade curta e tenta de novo.
    async fn send_with_retry(
        &self,
        policy: &'static str,
        req: reqwest::RequestBuilder,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
        retry: bool,
    ) -> Result<String> {
        if retry {
            if let Some(again) = req.try_clone() {
                match self.send_once(policy, req, on_wait).await {
                    Err(e) if e.downcast_ref::<StopAll>().and_then(|s| s.1).is_some_and(|secs| secs <= 300) => {
                        // The limiter is already blocked for Retry-After; acquire waits it out.
                        return self.send_once(policy, again, on_wait).await;
                    }
                    other => return other,
                }
            }
        }
        self.send_once(policy, req, on_wait).await
    }

    async fn send_once(
        &self,
        policy: &'static str,
        req: reqwest::RequestBuilder,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<String> {
        self.acquire(policy, on_wait).await?;
        let session = self.session.read().unwrap().0.clone();
        let req = match session {
            Some(id) => req.header(reqwest::header::COOKIE, format!("POESESSID={id}")),
            None => req,
        };
        // Once sent, the reply is read to the end in a task of its own: a search stopped in the
        // middle drops this future, and the server's limits (a 429's Retry-After above all)
        // must still reach the limiter, or the next search goes out during the penalty.
        let limiters = self.limiters.clone();
        let sent = tokio::spawn(async move {
            let resp = req
                .send()
                .await
                .map_err(|e| StopAll(format!("sem conexão com o site de trade ({e})"), None))?;
            sync_limits(&limiters, policy, &resp).await;
            let status = resp.status();
            let retry_after: u64 = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())
                .unwrap_or(60);
            let body = resp.text().await?;
            anyhow::Ok((status, retry_after, body))
        });
        let (status, retry_after, body) = sent.await.map_err(|e| anyhow!("pedido ao trade interrompido ({e})"))??;
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let wait = if retry_after >= 120 { format!("{} min", retry_after.div_ceil(60)) } else { format!("{retry_after} s") };
            return Err(StopAll(format!("limite do trade atingido; tente de novo em {wait}"), Some(retry_after)).into());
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
        self.acquire("data", &|_| {}).await?;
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
        self.search_with_retry(league, body, on_wait, false).await
    }

    pub(crate) async fn search_with_retry(
        &self,
        league: &str,
        body: &Value,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
        retry: bool,
    ) -> Result<SearchResult> {
        if let Some(raw) = &self.offline_fetch {
            let v: Value = serde_json::from_str(raw)?;
            let ids: Vec<String> = v["result"].as_array().into_iter().flatten()
                .filter_map(|e| e["id"].as_str().map(String::from)).collect();
            return Ok(SearchResult { id: "offline".into(), total: ids.len() as u64, ids });
        }
        let url = format!("{HOST}/api/trade2/search/poe2/{}", urlencoding::encode(league));
        let text = self.send_with_retry("search", self.http.post(url).json(body), on_wait, retry).await?;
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
        self.acquire("cx", &|_| {}).await?;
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
        self.fetch_with_retry(ids, query_id, on_wait, false).await
    }

    pub(crate) async fn fetch_with_retry(
        &self,
        ids: &[String],
        query_id: &str,
        on_wait: &(dyn Fn(Duration) + Send + Sync),
        retry: bool,
    ) -> Result<String> {
        if ids.is_empty() || ids.len() > 10 {
            bail!("fetch aceita de 1 a 10 itens");
        }
        if let Some(raw) = &self.offline_fetch {
            let mut response: Value = serde_json::from_str(raw)?;
            if let Some(listings) = response["result"].as_array_mut() {
                listings.retain(|listing| listing["id"].as_str().is_some_and(|id| ids.iter().any(|wanted| wanted == id)));
            }
            return Ok(response.to_string());
        }
        let url = format!("{HOST}/api/trade2/fetch/{}?query={}", ids.join(","), query_id);
        self.send_with_retry("fetch", self.http.get(url), on_wait, retry).await
    }

    /// Pergunta ao GGG se o cookie é de uma conta logada: a GGG também dá POESESSID a visitantes
    /// anônimos. `/my-account` não é endpoint do trade, então não passa pelo limitador. Sem
    /// redirecionamento: um 3xx para /login é justamente a resposta de "deslogado".
    pub async fn check_session(&self, poesessid: &str) -> SessionCheck {
        let req = self
            .http
            .get(format!("{HOST}/my-account"))
            .header(reqwest::header::COOKIE, format!("POESESSID={poesessid}"))
            .timeout(Duration::from_secs(10));
        match req.send().await {
            Ok(resp) => {
                let location = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok());
                classify_session_response(resp.status().as_u16(), location)
            }
            Err(_) => SessionCheck::Unknown,
        }
    }
}

/// Resultado da checagem do cookie de sessão junto à GGG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCheck {
    Valid,
    Invalid,
    /// Rede, 5xx, Cloudflare etc.: tratado como logado; a busca corrige depois (`SessionLost`).
    Unknown,
}

impl SessionCheck {
    /// Só `Invalid` derruba a sessão; na dúvida o jogador não fica trancado para fora.
    pub fn is_logged_in(self) -> bool {
        self != SessionCheck::Invalid
    }
}

/// Decide a partir da resposta de `/my-account`: 200 = logado; 3xx para /login = deslogado.
pub fn classify_session_response(status: u16, location: Option<&str>) -> SessionCheck {
    match status {
        200 => SessionCheck::Valid,
        // Sem sessão, /my-account responde 401 a clientes como o app (conferido em dez/2026).
        401 => SessionCheck::Invalid,
        301 | 302 | 303 | 307 | 308 if location.is_some_and(|l| l.contains("/login")) => SessionCheck::Invalid,
        _ => SessionCheck::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fetch_offline_retorna_apenas_os_ids_de_cada_lote() {
        let mut trade = TradeClient::new("teste").unwrap();
        let listings: Vec<_> = (0..25).map(|id| json!({ "id": id.to_string() })).collect();
        trade.offline_fetch = Some(json!({ "result": listings }).to_string());
        let found = trade.search("liga", &json!({}), &|_| {}).await.unwrap();
        for ids in found.ids[..20].chunks(10) {
            let raw = trade.fetch(ids, &found.id, &|_| {}).await.unwrap();
            let fetched: Value = serde_json::from_str(&raw).unwrap();
            let fetched_ids: Vec<_> = fetched["result"].as_array().unwrap().iter()
                .map(|listing| listing["id"].as_str().unwrap()).collect();
            assert_eq!(fetched_ids, ids);
        }
    }

    #[tokio::test]
    async fn busca_manual_espera_429_curto_e_tenta_so_uma_vez() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        for (policy, seconds, retry, second_status) in [
            ("search", 1, true, Some("200 OK")),
            ("fetch", 0, true, Some("429 Too Many Requests")),
            ("search", 301, true, None),
            ("fetch", 1, false, None),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let mut requests = Vec::new();
                for status in ["429 Too Many Requests"].into_iter().chain(second_status) {
                    let (mut stream, _) = listener.accept().unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let mut reader = BufReader::new(&stream);
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                            break;
                        }
                    }
                    requests.push(Instant::now());
                    write!(stream, "HTTP/1.1 {status}\r\nRetry-After: {seconds}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                }
                requests
            });
            let mut trade = TradeClient::new("teste").unwrap();
            trade.http = reqwest::Client::builder().no_proxy().build().unwrap();
            let req = trade.http.get(url);
            let result = tokio::time::timeout(Duration::from_secs(5),
                trade.send_with_retry(policy, req, &|_| {}, retry)).await.unwrap();
            if second_status == Some("200 OK") {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().downcast_ref::<StopAll>().unwrap().1, Some(seconds));
            }
            let requests = server.join().unwrap();
            if let [first, second] = requests.as_slice() {
                assert!(*second - *first >= Duration::from_secs(seconds));
            }
        }
    }

    #[test]
    fn classifies_session_responses() {
        assert_eq!(classify_session_response(200, None), SessionCheck::Valid);
        assert_eq!(classify_session_response(302, Some("/login")), SessionCheck::Invalid);
        assert_eq!(classify_session_response(301, Some("https://www.pathofexile.com/login?redir=/my-account")), SessionCheck::Invalid);
        assert_eq!(classify_session_response(302, Some("/my-account/home")), SessionCheck::Unknown);
        assert_eq!(classify_session_response(302, None), SessionCheck::Unknown);
        assert_eq!(classify_session_response(401, None), SessionCheck::Invalid);
        assert_eq!(classify_session_response(403, None), SessionCheck::Unknown);
        assert_eq!(classify_session_response(503, Some("/login")), SessionCheck::Unknown);
        assert!(SessionCheck::Unknown.is_logged_in());
        assert!(SessionCheck::Valid.is_logged_in());
        assert!(!SessionCheck::Invalid.is_logged_in());
    }

    #[test]
    fn parses_headers() {
        let rules = parse_rules("5:10:60,15:60:300");
        assert_eq!(rules, vec![
            Rule { max: 5, period: Duration::from_secs(10) },
            Rule { max: 15, period: Duration::from_secs(60) }
        ]);
        assert_eq!(parse_state("1:10:0,3:60:45")[1], (3, Duration::from_secs(60), 45));
    }

    #[tokio::test]
    async fn vigia_desiste_quando_outra_busca_ocupa_a_cota_do_fetch() {
        let trade = TradeClient::new("teste").unwrap();
        trade.limiters.lock().await.insert("fetch", Limiter::with_rules(parse_rules("2:60:60")));
        assert!(trade.wait_hint("fetch").await.is_zero());

        // Outra busca ocupa a cota depois da checagem inicial.
        trade.acquire("fetch", &|_| {}).await.unwrap();
        let req = trade.http.get("url inválida");
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            MAX_LIMIT_WAIT.scope(Duration::from_secs(5), trade.send("fetch", req, &|_| {})),
        )
        .await
        .unwrap();
        let error = result.unwrap_err();
        assert_eq!(error.downcast_ref::<StopAll>().unwrap().0, "limite do trade");
        assert_eq!(trade.limiters.lock().await["fetch"].history.len(), 1);

        // Fora do vigia, a mesma política continua informando a espera.
        let wait = std::sync::Mutex::new(Duration::ZERO);
        let notify = |d| *wait.lock().unwrap() = d;
        assert!(tokio::time::timeout(Duration::from_millis(50), trade.acquire("fetch", &notify)).await.is_err());
        assert!(*wait.lock().unwrap() > Duration::from_secs(5));
    }

    #[tokio::test]
    async fn stop_ends_a_long_wait_at_once() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        // A request stuck behind a 10-minute rate-limit wait.
        let waiting = async {
            tokio::time::sleep(Duration::from_secs(600)).await;
            anyhow::Ok(())
        };
        let r = until_cancelled(&cancel, waiting).await;
        assert!(r.unwrap_err().downcast_ref::<Cancelled>().is_some());
        assert!(started.elapsed() < Duration::from_secs(2));
        // Not stopped: the request's own result comes back.
        let r = until_cancelled(&AtomicBool::new(false), async { anyhow::Ok(7) }).await;
        assert_eq!(r.unwrap(), 7);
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
    fn our_own_requests_leaving_the_window_free_it_up() {
        // 599 of 600 searches in 6 hours, all made by the app, one every 36 s. The server's
        // count still says 599 a second after the oldest left the window: the app can search
        // again now, not in six hours.
        let rule = "600:21600:3600";
        let mut lim = Limiter::with_rules(parse_rules(rule));
        let t0 = Instant::now();
        for i in 0..599u64 {
            lim.record(t0 + Duration::from_secs(i * 36));
        }
        let at = t0 + Duration::from_secs(598 * 36) + Duration::from_millis(300);
        lim.update_from_headers("Ip", rule, "599:21600:0", at);
        // Right after the report it is full (599 with one of headroom): wait only until our
        // oldest leaves, about 71 s later.
        let w = lim.wait_time(at + Duration::from_secs(1));
        assert!(w > Duration::from_secs(70) && w < Duration::from_secs(72), "{w:?}");
        let now = t0 + Duration::from_secs(21_601);
        assert!(lim.wait_time(now).is_zero(), "{:?}", lim.wait_time(now));
    }

    #[test]
    fn requests_from_elsewhere_stay_until_the_reported_window_passes() {
        // 10 searches by the browser, 3 of ours, 15 per minute (14 with headroom): the next
        // waits for the browser's, which we can't see leave, so until the report's window ends.
        let rule = "15:60:300";
        let mut lim = Limiter::with_rules(parse_rules(rule));
        let t0 = Instant::now();
        for i in 0..3u64 {
            lim.record(t0 + Duration::from_secs(i));
        }
        let at = t0 + Duration::from_secs(3);
        lim.update_from_headers("Ip", rule, "13:60:0", at);
        lim.record(at + Duration::from_millis(50));
        let w = lim.wait_time(at + Duration::from_millis(100));
        // Our first one leaves at 60 s from t0 (57 from the report): that is enough.
        assert!(w > Duration::from_secs(56) && w < Duration::from_secs(58), "{w:?}");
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
    fn stricter_tiers_ask_for_better_rolls() {
        let pob = json!({
            "stats": [
                { "type": "weight", "value": { "min": 60.0 }, "filters": [
                    { "id": "explicit.life", "value": { "weight": 0.5 } },
                    { "id": "explicit.fire", "value": { "weight": 1.0 } },
                    { "id": "explicit.regen", "value": { "weight": 4.0 } },
                    { "id": "explicit.a", "value": { "weight": 1.0 } },
                    { "id": "explicit.b", "value": { "weight": 1.0 } },
                    { "id": "explicit.c", "value": { "weight": 1.0 } }
                ]}
            ]
        });
        let mods = json!([
            { "id": "explicit.life", "weight": 0.5, "mean": 80.0 },
            { "id": "explicit.fire", "weight": 1.0, "mean": 15.0 },
            { "id": "explicit.regen", "weight": 4.0, "mean": 7.25 }
        ]);
        let cheap = weighted_to_count(&pob, 8, 3, Some(&mods));
        assert_eq!(cheap["stats"][0]["value"]["min"], 3);
        assert_eq!(cheap["stats"][0]["filters"][0]["value"]["min"], 40.0);
        let strong = count_query(&pob, 8, 3, Some(&mods), Some(1.0));
        assert_eq!(strong["stats"][0]["value"]["min"], 3);
        let f = &strong["stats"][0]["filters"];
        assert_eq!(f[0]["value"]["min"], 80.0);
        assert_eq!(f[1]["value"]["min"], 18.0);
        assert_eq!(f[2]["value"]["min"], 7.2);
        assert!(f[3].get("value").is_none());
        let top = count_query(&pob, 8, 3, Some(&mods), Some(1.25));
        assert_eq!(top["stats"][0]["filters"][0]["value"]["min"], 100.0);
        assert_eq!(top["stats"][0]["filters"][2]["value"]["min"], 9.0);
    }

    #[test]
    fn adds_budget_and_attributes_the_build_needs() {
        let q = json!({ "stats": [{ "type": "count", "value": { "min": 3 }, "filters": [] }], "filters": {} });
        let q = with_attributes(&q, &json!({ "Str": 28, "Dex": 0, "Int": 9.2 }));
        assert_eq!(q["stats"][1], json!({ "type": "and", "filters": [
            { "id": "pseudo.pseudo_total_strength", "value": { "min": 28.0 } },
            { "id": "pseudo.pseudo_total_intelligence", "value": { "min": 10.0 } }
        ]}));
        // Nothing needed: the query is left alone.
        let same = with_attributes(&q, &json!({ "Str": 0 }));
        assert_eq!(same, q);
        let priced = with_max_price(&q, Some((5500.4, None)));
        assert_eq!(priced["filters"]["trade_filters"]["filters"]["price"], json!({ "max": 5500.4 }));
        assert_eq!(with_max_price(&q, None), q);
    }

    #[test]
    fn query_de_upgrade_com_piso_leve_mantem_preco_e_nivel_ao_relaxar() {
        let generated = json!({
            "equipped": true,
            "weaponDps": 400.0,
            "attributes": { "Str": 110, "Dex": 140, "Int": 35 },
            "mods": [{ "id": "explicit.damage", "mean": 30.0 }],
            "query": {
                "stats": [{ "type": "weight", "value": { "min": 60.0 }, "filters": [
                    { "id": "explicit.damage", "value": { "weight": 2.0 } }
                ] }],
                "filters": { "req_filters": { "filters": { "lvl": { "max": 84 } } } }
            }
        });
        let need = json!({ "Str": 12 });
        let strict = upgrade_query(&generated, &need, Some((3830.0, None)), true, false);
        assert_eq!(strict["sort"], json!({ "price": "asc" }));
        // O piso estrito é o valor do próprio item equipado (2x o piso do PoB).
        assert_eq!(strict["query"]["stats"][0]["value"]["min"], 120.0);
        assert_eq!(strict["query"]["stats"][1]["filters"][0]["value"]["min"], 12.0);
        let filters = &strict["query"]["filters"];
        assert_eq!(filters["trade_filters"]["filters"]["price"]["max"], 3830.0);
        assert!(filters["equipment_filters"].is_null());
        assert_eq!(filters["req_filters"]["filters"], json!({ "lvl": { "max": 84 } }));
        let relaxed = upgrade_query(&generated, &need, Some((3830.0, None)), true, true);
        assert_eq!(relaxed["sort"], json!({ "price": "asc" }));
        // A relaxada aceita 0,85x do valor equipado (1,7x o piso do PoB).
        assert!((relaxed["query"]["stats"][0]["value"]["min"].as_f64().unwrap() - 102.0).abs() < 1e-9);
        assert_eq!(relaxed["query"]["filters"], *filters);
        assert_eq!(relaxed["query"]["stats"].as_array().unwrap().len(), 1);

        let anonymous = upgrade_query(&generated, &need, Some((3830.0, None)), false, false);
        assert_eq!(anonymous["sort"], json!({ "price": "asc" }));
        assert_eq!(anonymous["query"]["stats"][0]["type"], "count");
        assert_eq!(anonymous["query"]["stats"][0]["filters"][0]["value"]["min"], 30.0);
        assert_eq!(anonymous["query"]["filters"], *filters);
    }

    #[test]
    fn query_sem_arma_de_ataque_e_slot_vazio_preserva_mods_sem_piso() {
        let mut generated = json!({
            "equipped": true,
            "query": { "stats": [{ "type": "weight", "value": { "min": 25 }, "filters": [
                { "id": "explicit.spell", "value": { "weight": 4 } }
            ] }] }
        });
        let need = Value::Null;
        let caster = upgrade_query(&generated, &need, None, true, false);
        assert!(caster["query"]["filters"]["equipment_filters"].is_null());
        assert_eq!(caster["query"]["stats"][0]["value"]["min"], 50.0);
        generated["equipped"] = json!(false);
        let empty = upgrade_query(&generated, &need, None, true, false);
        assert!(empty["query"]["stats"][0].get("value").is_none());
        assert_eq!(empty["query"]["stats"][0]["filters"], caster["query"]["stats"][0]["filters"]);
    }

    #[test]
    fn consulta_cheia_reserva_complexidade_para_preco_e_atributos() {
        let mods: Vec<_> = (0..32).map(|n| json!({ "id": format!("explicit.{n}"), "value": { "weight": 1 } })).collect();
        let generated = json!({ "equipped": true, "query": {
            "filters": {
                "type_filters": { "filters": { "category": { "option": "armour.chest" }, "rarity": { "option": "nonunique" } } },
                "misc_filters": { "filters": { "mirrored": false } },
                "req_filters": { "filters": { "lvl": { "max": 84 } } }
            },
            "stats": [
                { "type": "weight", "value": { "min": 100 }, "filters": mods },
                { "type": "and", "filters": {} },
                { "type": "not", "filters": [] }
            ]
        } });
        let need = json!({ "Str": 15, "Dex": 10, "Int": 20 });
        let q = upgrade_query(&generated, &need, Some((100.0, None)), true, false);
        let stats = q["query"]["stats"].as_array().unwrap();
        let weights = stats[0]["filters"].as_array().unwrap();
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[1]["filters"].as_array().unwrap().len(), 3);
        assert_eq!(weights, &mods[..28]);
        assert!(54 + 4 + 4 + 3 * 3 + 4 * (weights.len() + 3) <= 196);
    }

    #[test]
    fn sem_login_exige_metade_dos_mods_importantes_e_o_relaxado_nao_vira_um_so_mod() {
        let filters: Vec<_> = (0..10).map(|n| json!({ "id": format!("explicit.m{n}"), "value": { "weight": 1.0 } })).collect();
        let mods: Vec<_> = (0..10).map(|n| json!({ "id": format!("explicit.m{n}"), "mean": 20.0 })).collect();
        let generated = json!({ "equipped": true, "mods": mods, "query": {
            "stats": [{ "type": "weight", "value": { "min": 50.0 }, "filters": filters }]
        } });
        for relaxed in [false, true] {
            let q = upgrade_query(&generated, &Value::Null, None, false, relaxed);
            // 8 mods considerados: pelo menos 4.
            assert_eq!(q["query"]["stats"][0]["value"]["min"], 4);
            assert_eq!(q["query"]["stats"][0]["filters"].as_array().unwrap().len(), 8);
            assert_eq!(q["sort"], json!({ "price": "asc" }));
        }
        let few = json!({ "stats": [{ "type": "weight", "filters": [
            { "id": "explicit.a", "value": { "weight": 1.0 } }, { "id": "explicit.b", "value": { "weight": 1.0 } },
            { "id": "explicit.c", "value": { "weight": 1.0 } }
        ] }] });
        assert_eq!(count_threshold(&few, 8), 2);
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
