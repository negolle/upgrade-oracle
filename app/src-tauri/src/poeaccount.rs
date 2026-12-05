//! The player's Path of Exile account through GGG's official API, the way Path of Building
//! imports characters: OAuth 2.1 as a public client (Authorization Code with PKCE and a
//! local redirect), then `GET /character/poe2` and `/character/poe2/{name}`.
//!
//! GGG has to register the app first. Until it does there is no client id and the feature
//! says so; the id is not a secret (public clients have none) and comes from
//! `UO_OAUTH_CLIENT_ID`, at build time or at run time. The redirect GGG registers must be
//! `http://127.0.0.1:<port>/callback` with `UO_OAUTH_PORT` (default below).
//!
//! The password is only ever typed on pathofexile.com, in the player's own browser. The app
//! keeps the tokens it gets (10 hours for access, 7 days for refresh) in its config folder
//! and sends them only to pathofexile.com.

use crate::trade::Limiter;
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

const AUTHORIZE_URL: &str = "https://www.pathofexile.com/oauth/authorize";
const TOKEN_URL: &str = "https://www.pathofexile.com/oauth/token";
const API: &str = "https://api.pathofexile.com";
const SCOPES: &str = "account:profile account:characters";
const DEFAULT_PORT: u16 = 49_515;
/// How long the browser login may take before the app stops waiting.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

pub fn client_id() -> Option<String> {
    std::env::var("UO_OAUTH_CLIENT_ID")
        .ok()
        .or_else(|| option_env!("UO_OAUTH_CLIENT_ID").map(String::from))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn port() -> u16 {
    std::env::var("UO_OAUTH_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT)
}

fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: Option<String>,
    /// Unix seconds.
    access_expires: u64,
    refresh_expires: u64,
    account: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountState {
    /// GGG approved the app (a client id is built in).
    pub available: bool,
    pub logged_in: bool,
    pub account: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CharacterInfo {
    pub name: String,
    /// Ascendancy name when the API gives one ("Deadeye"), else the class.
    pub class: String,
    pub league: String,
    pub level: u32,
    /// The character last played.
    pub current: bool,
    /// From a league that has ended (now in Standard).
    pub expired: bool,
}

pub struct PoeAccount {
    http: reqwest::Client,
    client_id: Option<String>,
    tokens: Mutex<Option<Tokens>>,
    store: Option<PathBuf>,
    limiter: Mutex<Limiter>,
}

impl PoeAccount {
    pub fn new(contact: &str, store: Option<PathBuf>) -> Result<Self> {
        let client_id = client_id();
        // GGG asks OAuth clients to identify themselves like this.
        let ua = format!(
            "OAuth {}/{} (contact: {})",
            client_id.as_deref().unwrap_or("upgradeoracle"),
            env!("CARGO_PKG_VERSION"),
            contact
        );
        let http = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .build()?;
        let tokens = store
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Tokens>(&t).ok())
            .filter(|t| t.refresh_expires > now_secs() || t.access_expires > now_secs());
        Ok(Self { http, client_id, tokens: Mutex::new(tokens), store, limiter: Mutex::new(Limiter::default()) })
    }

    pub async fn state(&self) -> AccountState {
        let t = self.tokens.lock().await;
        AccountState {
            available: self.client_id.is_some(),
            logged_in: t.is_some(),
            account: t.as_ref().map(|t| t.account.clone()),
        }
    }

    fn save(&self, tokens: Option<&Tokens>) {
        let Some(path) = &self.store else { return };
        match tokens {
            Some(t) => {
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = std::fs::write(path, serde_json::to_string(t).unwrap_or_default());
            }
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    pub async fn logout(&self) {
        *self.tokens.lock().await = None;
        self.save(None);
    }

    /// Opens GGG's authorization page in the player's browser (through `open`) and waits for
    /// the redirect back to the app. Returns the account name.
    pub async fn login(&self, open: impl FnOnce(&str) -> Result<()>) -> Result<String> {
        let Some(client_id) = self.client_id.clone() else {
            bail!("a GGG ainda não aprovou o Upgrade Oracle para entrar com a conta");
        };
        let port = port();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .with_context(|| format!("a porta {port} já está em uso; feche o outro programa e tente de novo"))?;
        let pkce = Pkce::new()?;
        let redirect = redirect_uri(port);
        let url = authorize_url(&client_id, &redirect, &pkce);
        open(&url)?;

        let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(&listener, &pkce.state))
            .await
            .map_err(|_| anyhow!("o login não terminou em 5 minutos; tente de novo"))??;
        drop(listener);

        let form = [
            ("client_id", client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("scope", SCOPES),
            ("code_verifier", pkce.verifier.as_str()),
        ];
        let tok = self.token_request(&form).await?;
        let profile = self.get_with(&tok.access, "/profile").await?;
        let account = profile["name"].as_str().unwrap_or("?").to_string();
        let tokens = Tokens { account: account.clone(), ..tok };
        self.save(Some(&tokens));
        *self.tokens.lock().await = Some(tokens);
        Ok(account)
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> Result<Tokens> {
        let resp = self
            .http
            .post(TOKEN_URL)
            .form(form)
            .send()
            .await
            .map_err(|e| anyhow!("sem conexão com pathofexile.com ({e})"))?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("recusado");
            bail!("a GGG recusou o login ({status}: {msg})");
        }
        parse_token_response(&body, now_secs())
    }

    /// A valid access token, refreshed when it is about to expire.
    async fn access_token(&self) -> Result<String> {
        let mut guard = self.tokens.lock().await;
        let Some(t) = guard.as_ref() else { bail!("entre com a sua conta do Path of Exile primeiro") };
        let now = now_secs();
        if t.access_expires > now + 60 {
            return Ok(t.access.clone());
        }
        let (Some(refresh), Some(client_id)) = (t.refresh.clone(), self.client_id.clone()) else {
            *guard = None;
            self.save(None);
            bail!("o login expirou; entre de novo com a sua conta");
        };
        if t.refresh_expires <= now {
            *guard = None;
            self.save(None);
            bail!("o login expirou; entre de novo com a sua conta");
        }
        let form = [
            ("client_id", client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
        ];
        match self.token_request(&form).await {
            Ok(new) => {
                let account = t.account.clone();
                // A refreshed token keeps the original refresh deadline.
                let refresh_expires = t.refresh_expires;
                let tokens = Tokens { account, refresh_expires, ..new };
                let access = tokens.access.clone();
                self.save(Some(&tokens));
                *guard = Some(tokens);
                Ok(access)
            }
            Err(e) => {
                *guard = None;
                self.save(None);
                Err(e.context("o login expirou; entre de novo com a sua conta"))
            }
        }
    }

    async fn get_with(&self, token: &str, path: &str) -> Result<Value> {
        loop {
            let wait = {
                let mut lim = self.limiter.lock().await;
                let now = Instant::now();
                let w = lim.wait_time(now);
                if w.is_zero() {
                    lim.record(now);
                }
                w
            };
            if wait.is_zero() {
                break;
            }
            if wait > Duration::from_secs(10) {
                bail!("muitas consultas à conta; tente de novo em {} s", wait.as_secs());
            }
            tokio::time::sleep(wait).await;
        }
        let resp = self
            .http
            .get(format!("{API}{path}"))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| anyhow!("sem conexão com pathofexile.com ({e})"))?;
        {
            let h = resp.headers();
            let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            let now = Instant::now();
            let mut lim = self.limiter.lock().await;
            for rule in get("x-rate-limit-rules").split(',').map(str::trim).filter(|r| !r.is_empty()) {
                let key = format!("x-rate-limit-{}", rule.to_ascii_lowercase());
                lim.update_from_headers(rule, &get(&key), &get(&format!("{key}-state")), now);
            }
            if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let secs = get("retry-after").parse().unwrap_or(60);
                lim.block_for(secs, now);
                bail!("muitas consultas à conta; tente de novo em {secs} s");
            }
        }
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            bail!("o login expirou; entre de novo com a sua conta");
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            bail!("personagem não encontrado na conta");
        }
        if !status.is_success() {
            bail!("pathofexile.com respondeu HTTP {status}");
        }
        resp.json().await.map_err(|e| anyhow!("resposta inesperada da GGG ({e})"))
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let token = self.access_token().await?;
        match self.get_with(&token, path).await {
            Err(e) if e.to_string().contains("login expirou") => {
                // Revoked or expired early: forget it so the UI asks to log in again.
                *self.tokens.lock().await = None;
                self.save(None);
                Err(e)
            }
            r => r,
        }
    }

    /// The account's PoE2 characters, last played first, then by level.
    pub async fn characters(&self) -> Result<Vec<CharacterInfo>> {
        let v = self.get("/character/poe2").await?;
        Ok(parse_character_list(&v))
    }

    /// One character with equipment, skills and passives (the `character` object).
    pub async fn character(&self, name: &str) -> Result<Value> {
        let v = self.get(&format!("/character/poe2/{}", urlencoding::encode(name))).await?;
        let c = v.get("character").cloned().ok_or_else(|| anyhow!("resposta da GGG sem o personagem"))?;
        if !c["passives"].is_object() || !c["equipment"].is_array() {
            bail!("a GGG não mandou o equipamento ou a árvore desse personagem");
        }
        Ok(c)
    }
}

struct Pkce {
    verifier: String,
    challenge: String,
    state: String,
}

impl Pkce {
    fn new() -> Result<Self> {
        let mut bytes = [0u8; 48];
        getrandom::fill(&mut bytes).map_err(|e| anyhow!("sem fonte de aleatoriedade ({e})"))?;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let verifier = b64.encode(&bytes[..32]);
        let challenge = b64.encode(Sha256::digest(verifier.as_bytes()));
        let state = b64.encode(&bytes[32..]);
        Ok(Self { verifier, challenge, state })
    }
}

fn authorize_url(client_id: &str, redirect: &str, pkce: &Pkce) -> String {
    let q = [
        ("client_id", client_id),
        ("response_type", "code"),
        ("scope", SCOPES),
        ("state", pkce.state.as_str()),
        ("redirect_uri", redirect),
        ("code_challenge", pkce.challenge.as_str()),
        ("code_challenge_method", "S256"),
    ];
    let query: Vec<String> = q.iter().map(|(k, v)| format!("{k}={}", urlencoding::encode(v))).collect();
    format!("{AUTHORIZE_URL}?{}", query.join("&"))
}

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Upgrade Oracle</title>\
<body style=\"background:#080706;color:#c9c0af;font:16px system-ui;display:grid;place-items:center;height:90vh\">\
<div style=\"text-align:center\"><h2 style=\"color:#d4bd8a\">Conta conectada</h2>\
<p>Pode fechar esta aba e voltar para o Upgrade Oracle.</p></div>";
const PAGE_FAIL: &str = "<!doctype html><meta charset=utf-8><title>Upgrade Oracle</title>\
<body style=\"background:#080706;color:#c9c0af;font:16px system-ui;display:grid;place-items:center;height:90vh\">\
<div style=\"text-align:center\"><h2 style=\"color:#c25a43\">Login não concluído</h2>\
<p>Volte para o Upgrade Oracle e tente de novo.</p></div>";

/// Serves the local redirect until GGG sends the player back with a code.
async fn wait_for_code(listener: &tokio::net::TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut sock, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let n = match tokio::time::timeout(Duration::from_secs(10), sock.read(&mut buf)).await {
            Ok(Ok(n)) => n,
            _ => continue,
        };
        let req = String::from_utf8_lossy(&buf[..n]);
        let target = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("");
        let outcome = parse_callback(target, state);
        let page = match &outcome {
            Some(Ok(_)) => PAGE_OK,
            Some(Err(_)) => PAGE_FAIL,
            None => {
                // Favicon and the like.
                let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                continue;
            }
        };
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = sock.write_all(resp.as_bytes()).await;
        let _ = sock.shutdown().await;
        return outcome.unwrap();
    }
}

/// `None` for requests that are not the callback; otherwise the code, or why there is none.
fn parse_callback(target: &str, state: &str) -> Option<Result<String>> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return None;
    }
    let params: std::collections::HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    if let Some(err) = params.get("error") {
        return Some(Err(if err == "access_denied" {
            anyhow!("o acesso foi negado na página da GGG")
        } else {
            anyhow!("a GGG recusou o login ({err})")
        }));
    }
    if params.get("state").map(String::as_str) != Some(state) {
        return Some(Err(anyhow!("resposta de login inválida (state diferente); tente de novo")));
    }
    Some(params.get("code").filter(|c| !c.is_empty()).cloned().ok_or_else(|| anyhow!("a GGG não mandou o código de login")))
}

fn parse_token_response(v: &Value, now: u64) -> Result<Tokens> {
    let access = v["access_token"].as_str().ok_or_else(|| anyhow!("a GGG não mandou o token"))?.to_string();
    let expires_in = v["expires_in"].as_u64().unwrap_or(36_000);
    let refresh = v["refresh_token"].as_str().map(String::from);
    Ok(Tokens {
        access,
        refresh,
        access_expires: now + expires_in,
        // Public clients' refresh tokens last 7 days.
        refresh_expires: now + 7 * 24 * 3600,
        account: String::new(),
    })
}

/// Ascendancy names by the internal ids the API uses (PoB's tree 0.5).
fn ascendancy_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "Ranger1" => "Deadeye",
        "Ranger3" => "Pathfinder",
        "Huntress1" => "Amazon",
        "Huntress2" => "Spirit Walker",
        "Huntress3" => "Ritualist",
        "Warrior1" => "Titan",
        "Warrior2" => "Warbringer",
        "Warrior3" => "Smith of Kitava",
        "Mercenary1" => "Tactician",
        "Mercenary2" => "Witchhunter",
        "Mercenary3" => "Gemling Legionnaire",
        "Druid1" => "Oracle",
        "Druid2" => "Shaman",
        "Witch1" => "Infernalist",
        "Witch2" => "Blood Mage",
        "Witch3" => "Lich",
        "Witch3b" => "Abyssal Lich",
        "Sorceress1" => "Stormweaver",
        "Sorceress2" => "Chronomancer",
        "Sorceress3" => "Disciple of Varashta",
        "Monk1" => "Martial Artist",
        "Monk2" => "Invoker",
        "Monk3" => "Acolyte of Chayula",
        _ => return None,
    })
}

fn parse_character_list(v: &Value) -> Vec<CharacterInfo> {
    let mut out: Vec<CharacterInfo> = v["characters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| !c["deleted"].as_bool().unwrap_or(false))
        .filter_map(|c| {
            let class = c["class"].as_str().unwrap_or("?");
            Some(CharacterInfo {
                name: c["name"].as_str()?.to_string(),
                class: ascendancy_name(class).unwrap_or(class).to_string(),
                league: c["league"].as_str().unwrap_or("?").to_string(),
                level: c["level"].as_u64().unwrap_or(0) as u32,
                current: c["current"].as_bool().unwrap_or(false),
                expired: c["expired"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    out.sort_by(|a, b| b.current.cmp(&a.current).then(b.level.cmp(&a.level)).then(a.name.cmp(&b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pkce_challenge_is_sha256_of_verifier() {
        let p = Pkce::new().unwrap();
        assert!(p.verifier.len() >= 43, "RFC 7636 asks for 43+ characters");
        let expect = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(p.verifier.as_bytes()));
        assert_eq!(p.challenge, expect);
        assert_ne!(p.state, Pkce::new().unwrap().state);
    }

    #[test]
    fn known_pkce_vector() {
        // RFC 7636, appendix B.
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let c = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(v.as_bytes()));
        assert_eq!(c, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn builds_authorize_url() {
        let p = Pkce { verifier: "v".into(), challenge: "c-_".into(), state: "s".into() };
        let url = authorize_url("myapp", "http://127.0.0.1:49515/callback", &p);
        assert!(url.starts_with("https://www.pathofexile.com/oauth/authorize?client_id=myapp&response_type=code"));
        assert!(url.contains("scope=account%3Aprofile%20account%3Acharacters"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A49515%2Fcallback"));
        assert!(url.contains("code_challenge=c-_&code_challenge_method=S256"));
    }

    #[test]
    fn reads_callback() {
        assert!(parse_callback("/favicon.ico", "s").is_none());
        assert_eq!(parse_callback("/callback?code=abc&state=s", "s").unwrap().unwrap(), "abc");
        assert!(parse_callback("/callback?code=abc&state=x", "s").unwrap().is_err());
        let denied = parse_callback("/callback?error=access_denied&state=s", "s").unwrap().unwrap_err();
        assert!(denied.to_string().contains("negado"));
    }

    #[test]
    fn reads_tokens() {
        let t = parse_token_response(
            &json!({ "access_token": "a", "expires_in": 36000, "token_type": "bearer", "refresh_token": "r" }),
            1000,
        )
        .unwrap();
        assert_eq!(t.access, "a");
        assert_eq!(t.refresh.as_deref(), Some("r"));
        assert_eq!(t.access_expires, 37_000);
        assert!(parse_token_response(&json!({ "error": "x" }), 0).is_err());
    }

    #[test]
    fn lists_characters_current_first() {
        let v = json!({ "characters": [
            { "name": "Baixo", "class": "Witch1", "league": "Standard", "level": 30 },
            { "name": "Alto", "class": "Ranger1", "league": "Rise of the Abyssal", "level": 92 },
            { "name": "Atual", "class": "Monk", "league": "Rise of the Abyssal", "level": 50, "current": true },
            { "name": "Apagado", "class": "Monk", "league": "Standard", "level": 99, "deleted": true },
        ]});
        let list = parse_character_list(&v);
        let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Atual", "Alto", "Baixo"]);
        assert_eq!(list[1].class, "Deadeye");
        assert_eq!(list[0].class, "Monk");
        assert_eq!(list[2].class, "Infernalist");
    }

    #[tokio::test]
    async fn local_redirect_round_trip() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let waiter = tokio::spawn(async move { wait_for_code(&listener, "st").await });
        let get = |path: &'static str| async move {
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            s.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out
        };
        assert!(get("/favicon.ico").await.starts_with("HTTP/1.1 404"));
        assert!(get("/callback?code=xyz&state=st").await.contains("Conta conectada"));
        assert_eq!(waiter.await.unwrap().unwrap(), "xyz");
    }

    #[tokio::test]
    async fn without_client_id_login_explains() {
        let acc = PoeAccount { client_id: None, ..PoeAccount::new("t", None).unwrap() };
        let err = acc.login(|_| Ok(())).await.unwrap_err();
        assert!(err.to_string().contains("ainda não aprovou"));
        assert!(!acc.state().await.available);
    }
}
