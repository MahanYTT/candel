// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Black-box tests of the shipped executable. All state, accounts and mail
//! remain in this test's private directory / loopback network. No production
//! secrets, provider account, external SMTP or broker is read or contacted.
use candel_auth::{AccountManager, MailcowConfig, SmtpTlsMode};
use candel_sync::{QuantHubKind, QuantHubPackage, TearSheetBadge, WorkspaceCrdtDocument};
use reqwest::{header, Client, Response, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
const EMAIL: &str = "owner@example.test";
const PASSWORD: &str = "disposable-fixture-only";
const HISTORY: &str = "/api/v1/market/history?exchange=XNAS&ticker=AAPL&tf=1D&limit=5&currency=USD";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "candel-http-test-{}-{}-{id}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Node {
    child: Child,
    origin: String,
    http: Client,
}
impl Node {
    async fn start(dir: &Path, demo: bool) -> Self {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let authority = format!("127.0.0.1:{port}");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_candel-daemon"));
        cmd.env_clear();
        for name in ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR", "PATH"] {
            if let Some(val) = std::env::var_os(name) {
                cmd.env(name, val);
            }
        }
        cmd.env("CANDEL_DATA_DIR", dir)
            .env("CANDEL_BIND", &authority)
            .env("TOKIO_WORKER_THREADS", "2")
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if demo {
            // Deliberately never inherit the operator's entitlement or credentials.
            cmd.env("TWELVE_DATA_API_KEY", "demo");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut node = Self {
            child: cmd.spawn().expect("start isolated candel-daemon"),
            origin: format!("http://{authority}"),
            http: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(30))
                .build()
                .unwrap(),
        };
        for _ in 0..180 {
            assert!(
                node.child.try_wait().unwrap().is_none(),
                "private daemon exited before readiness"
            );
            if node
                .http
                .get(format!("{}/health", node.origin))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                return node;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("private daemon did not become ready");
    }
    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.get(format!("{}{path}", self.origin))
    }
    fn post<T: Serialize>(&self, path: &str, data: &T) -> reqwest::RequestBuilder {
        self.http.post(format!("{}{path}", self.origin)).json(data)
    }
    fn browser(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header(header::ORIGIN, &self.origin)
            .header("x-candel-session", "cookie")
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
async fn expect(req: reqwest::RequestBuilder, status: StatusCode) -> Response {
    let resp = req.send().await.expect("loopback request");
    // Auth endpoints can contain test secrets; do not dump bodies on failure.
    assert_eq!(
        resp.status(),
        status,
        "unexpected status for local endpoint {}",
        resp.url().path()
    );
    resp
}
async fn ok(req: reqwest::RequestBuilder) -> Value {
    expect(req, StatusCode::OK)
        .await
        .json()
        .await
        .expect("valid endpoint JSON")
}

async fn smtp_fixture(dir: &Path) -> tokio::task::JoinHandle<String> {
    smtp_fixture_gated(dir, None).await
}
type SmtpGate = (
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
);
async fn smtp_fixture_gated(
    dir: &Path,
    mut gate: Option<SmtpGate>,
) -> tokio::task::JoinHandle<String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    AccountManager::server(dir.join("accounts_v1.json"))
        .update_mailcow_config(
            MailcowConfig {
                enabled: true,
                smtp_host: "127.0.0.1".into(),
                smtp_port: port,
                tls_mode: SmtpTlsMode::Plain,
                smtp_username: String::new(),
                smtp_password: String::new(),
                from_name: "Fixture".into(),
                from_email: "fixture@example.test".into(),
                api_base_url: None,
                api_key: None,
            },
            false,
        )
        .unwrap();
    // Read exactly the normal one-recipient verification message using a local
    // SMTP wire peer, rather than taking the code from account storage.
    tokio::spawn(async move {
        let (stream, peer) = listener.accept().await.unwrap();
        assert!(peer.ip().is_loopback());
        let mut reader = BufReader::new(stream);
        reader
            .get_mut()
            .write_all(b"220 localhost fixture\r\n")
            .await
            .unwrap();
        let mut body = false;
        let mut code = None;
        let mut line = String::new();
        loop {
            line.clear();
            assert!(
                reader.read_line(&mut line).await.unwrap() > 0,
                "premature end of SMTP session"
            );
            let msg = line.trim_end();
            let reply = if body {
                if msg == "." {
                    if let Some((entered, release)) = gate.take() {
                        entered.send(()).unwrap();
                        tokio::time::timeout(Duration::from_secs(8), release)
                            .await
                            .unwrap()
                            .unwrap();
                    }
                    body = false;
                    "250 accepted\r\n"
                } else {
                    if let Some(recovery) = msg
                        .strip_prefix("Recovery code: ")
                        .filter(|v| v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()))
                    {
                        code = Some(recovery.to_owned());
                    }
                    if let Some(subject) = msg.strip_prefix("Subject: ") {
                        code = subject
                            .split_whitespace()
                            .next()
                            .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit()))
                            .map(str::to_owned);
                    }
                    continue;
                }
            } else if msg.starts_with("EHLO ")
                || msg.starts_with("MAIL FROM:")
                || msg.starts_with("RCPT TO:")
            {
                "250 OK\r\n"
            } else if msg == "DATA" {
                body = true;
                "354 send data\r\n"
            } else if msg == "QUIT" {
                let _ = reader.get_mut().write_all(b"221 bye\r\n").await;
                break;
            } else {
                panic!("unexpected SMTP command")
            };
            reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
        }
        code.expect("one-time code in fixture mail")
    })
}
#[tokio::test]
async fn local_account_status_cookie_restart_revoke_and_owned_sync() {
    let scratch = Scratch::new();
    let mut node = Node::start(&scratch.0, false).await;
    let health = ok(node.get("/health")).await;
    assert_eq!(health["status"], "ok");
    assert_eq!(health["capabilities"]["browser_cookie_sessions"], true);
    assert_eq!(health["capabilities"]["broker_execution"], false);
    assert_eq!(health["capabilities"]["market_entitlement_checked"], false);
    assert_eq!(health["capabilities"]["market_history_v1"], true);
    assert_eq!(health["capabilities"]["market_close_v1"], true);
    assert_eq!(health["capabilities"]["market_listings_v1"], true);
    for invalid in [
        "kind=bonds",
        "page_size=0",
        "page_size=101",
        "snapshot_id=invalid",
    ] {
        expect(
            node.get(&format!("/api/v1/market/listings?{invalid}")),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    for invalid in [
        "provider=twse&mic=XNAS&ticker=2330&currency=TWD&type=Common%20Stock",
        "provider=twse&mic=XTAI&ticker=2330&currency=USD&type=Common%20Stock",
        "provider=twse&mic=XTAI&ticker=0050&currency=TWD&type=Options",
        "provider=default&mic=XTAI&ticker=2330&currency=TWD&type=Common%20Stock",
        "provider=twse&reference=quiet-fallback&mic=XTAI&ticker=1623",
        "provider=twse&reference=openfigi&mic=XTAI&ticker=0050",
        "provider=twse&reference=openfigi&mic=ROCO&ticker=1623",
        "provider=twse&reference=openfigi&mic=XTAI&ticker=1623&currency=USD",
    ] {
        expect(
            node.get(&format!("/api/v1/market/close?{invalid}")),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let status = ok(node.get("/api/v1/mobile/status")).await;
    assert_eq!(status["account_connected"], false);
    for field in [
        "equity",
        "realized_pnl",
        "unrealized_pnl",
        "positions",
        "alerts",
    ] {
        assert!(status.get(field).unwrap().is_null(), "invented {field}");
    }
    let kill: Value = expect(
        node.post("/api/v1/mobile/kill-switch", &json!({})),
        StatusCode::NOT_IMPLEMENTED,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(kill["code"], "broker_control_unavailable");
    assert_eq!(ok(node.get("/api/v1/hub/packages")).await, json!([]));
    expect(node.get(HISTORY), StatusCode::SERVICE_UNAVAILABLE).await;
    let quote = "/api/v1/market/quote?exchange=XNGS&ticker=AAPL&currency=USD&type=Common%20Stock";
    expect(node.get(quote), StatusCode::SERVICE_UNAVAILABLE).await;
    expect(
        node.get(&quote.replace("XNGS", "NASDAQ")),
        StatusCode::BAD_REQUEST,
    )
    .await;
    expect(
        node.get(&format!("{quote}&source=cache")),
        StatusCode::BAD_REQUEST,
    )
    .await;

    expect(
        node.get(&format!("{HISTORY}&source=cache")),
        StatusCode::NOT_FOUND,
    )
    .await;
    expect(
        node.get("/api/v1/market/history?exchange=XNAS&ticker=AAPL&tf=1D&source=cache"),
        StatusCode::BAD_REQUEST,
    )
    .await;
    expect(node.get("/api/v1/auth/session"), StatusCode::UNAUTHORIZED).await;
    let login = json!({"email":EMAIL,"password":PASSWORD});
    let signup = json!({"email":EMAIL,"password":PASSWORD,"display_name":"Fixture Owner"});
    expect(
        node.browser(node.post("/api/v1/auth/register", &signup)),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert!(!scratch.0.join("accounts_v1.json").exists());
    let mail = smtp_fixture(&scratch.0).await;
    let reg = ok(node.browser(node.post("/api/v1/auth/register", &signup))).await;
    assert_eq!(reg["mailcow_sent"], true);
    assert!(reg["session_token"].is_null());
    let otp = tokio::time::timeout(Duration::from_secs(4), mail)
        .await
        .unwrap()
        .unwrap();
    assert!(!reg.to_string().contains(&otp));
    let verify = expect(
        node.browser(node.post("/api/v1/auth/verify", &json!({"email":EMAIL,"code":otp}))),
        StatusCode::OK,
    )
    .await;
    let set = verify
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        set.contains("HttpOnly")
            && set.contains("SameSite=Strict")
            && set.contains("Path=/api/v1")
            && !set.contains("Domain=")
    );
    let cookie = set.split(';').next().unwrap().to_owned();
    let profile: Value = verify.json().await.unwrap();
    assert!(profile["session_token"].is_null());
    assert_eq!(profile["mailcow_sent"], false);
    assert_eq!(profile["profile"]["email_verified"], true);
    let current = ok(node
        .get("/api/v1/auth/session")
        .header(header::COOKIE, &cookie))
    .await;
    assert_eq!(current["profile"]["email"], EMAIL);
    let expires = current["expires_at_ms"].as_i64().unwrap();
    assert!(
        expires
            > SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64
    );
    let native = ok(node.post("/api/v1/auth/login", &login)).await;
    let token = native["session_token"].as_str().unwrap();
    assert!(token.len() >= 32);
    let db = fs::read_to_string(scratch.0.join("accounts_v1.json")).unwrap();
    assert!(
        !db.contains(token)
            && !db.contains(cookie.split_once('=').unwrap().1)
            && !db.contains(PASSWORD)
    );
    let env = WorkspaceCrdtDocument::new("fixture-device")
        .seal_with_passphrase("disposable-workspace-fixture", 1)
        .unwrap();
    let pull = json!({"channel_id":env.channel_id});
    expect(
        node.post("/api/v1/sync/push", &env),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(
        ok(node.post("/api/v1/sync/push", &env).bearer_auth(token)).await["stored"],
        true
    );
    let published = QuantHubPackage::new_signed(
        "fixture-only",
        "Fixture only",
        "not the publisher",
        "1",
        QuantHubKind::CandelStrategy,
        "Private integration test",
        vec![],
        "plot(close)",
        TearSheetBadge {
            oos_sharpe: 0.,
            oos_return_pct: 0.,
            max_drawdown_pct: 0.,
            win_rate_pct: 0.,
            deflated_sharpe_pct: 0.,
            dataset_tag: "test fixture, no performance claim".into(),
        },
    );
    let ack = ok(node
        .post("/api/v1/hub/publish", &published)
        .bearer_auth(token))
    .await;
    assert_eq!(ack["author"], profile["profile"]["handle"]);
    assert_eq!(ack["returns_independently_verified"], false);
    assert_eq!(ack["publisher_identity_externally_verified"], false);
    drop(node);
    node = Node::start(&scratch.0, false).await;
    let resumed = ok(node
        .get("/api/v1/auth/session")
        .header(header::COOKIE, &cookie))
    .await;
    assert_eq!(resumed, current);
    let saved = ok(node.post("/api/v1/sync/pull", &pull).bearer_auth(token)).await;
    assert_eq!(saved["envelopes"][0], serde_json::to_value(&env).unwrap());
    assert_eq!(ok(node.get("/api/v1/hub/packages")).await[0], ack);
    let logout = expect(
        node.browser(node.post("/api/v1/auth/logout", &json!({})))
            .header(header::COOKIE, &cookie),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(logout
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    expect(
        node.get("/api/v1/auth/session")
            .header(header::COOKIE, &cookie),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let native_still_valid = expect(
        node.get("/api/v1/auth/session").bearer_auth(token),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        native_still_valid.headers()[header::CACHE_CONTROL],
        "no-store"
    );
    drop(node);
    let path = scratch.0.join("quant_hub_v3.json");
    fs::write(&path, b"fixture: unreadable saved registry").unwrap();
    node = Node::start(&scratch.0, false).await;
    let health = ok(node.get("/health")).await;
    assert_eq!(health["status"], "degraded");
    assert_eq!(
        health["capabilities"]["storage"]["registry_available"],
        false
    );
    expect(
        node.get("/api/v1/hub/packages"),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    expect(
        node.get("/api/v1/auth/session").bearer_auth(token),
        StatusCode::OK,
    )
    .await;
    expect(
        node.get("/api/v1/auth/session")
            .header(header::COOKIE, &cookie),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(
        fs::read(path).unwrap(),
        b"fixture: unreadable saved registry"
    );
}

#[tokio::test]
async fn password_recovery_does_not_confirm_membership_and_revokes_bound_sessions() {
    let scratch = Scratch::new();
    let node = Node::start(&scratch.0, false).await;
    let known = json!({"email":EMAIL});
    let unknown = json!({"email":"no-such-fixture@example.test"});
    expect(
        node.post("/api/v1/auth/recovery/request", &known),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    expect(
        node.post("/api/v1/auth/recovery/request", &unknown),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    let mail = smtp_fixture(&scratch.0).await;
    let register = json!({"email":EMAIL,"password":PASSWORD,"display_name":"Fixture"});
    ok(node.browser(node.post("/api/v1/auth/register", &register))).await;
    let otp = tokio::time::timeout(Duration::from_secs(8), mail)
        .await
        .unwrap()
        .unwrap();
    let verified = expect(
        node.browser(node.post("/api/v1/auth/verify", &json!({"email":EMAIL,"code":otp}))),
        StatusCode::OK,
    )
    .await;
    let old_cookie = verified.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let login = json!({"email":EMAIL,"password":PASSWORD});
    let native = ok(node.post("/api/v1/auth/login", &login)).await;
    let old_token = native["session_token"].as_str().unwrap();
    let recovered_mail = smtp_fixture(&scratch.0).await;
    let not_found: Value = expect(
        node.browser(node.post("/api/v1/auth/recovery/request", &unknown)),
        StatusCode::ACCEPTED,
    )
    .await
    .json()
    .await
    .unwrap();
    let found: Value = expect(
        node.browser(node.post("/api/v1/auth/recovery/request", &known)),
        StatusCode::ACCEPTED,
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(found, not_found);
    assert_eq!(found["accepted"], true);
    assert!(found.get("mailcow_sent").is_none());
    let recovery = tokio::time::timeout(Duration::from_secs(12), recovered_mail)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(recovery.len(), 8);
    assert!(!found.to_string().contains(&recovery));
    let new = "replacement for disposable fixture";
    let regular_code = json!({"email":EMAIL,"code":otp,"new_password":new});
    expect(
        node.browser(node.post("/api/v1/auth/recovery/confirm", &regular_code)),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let reset = json!({"email":EMAIL,"code":recovery,"new_password":new});
    let done = expect(
        node.browser(node.post("/api/v1/auth/recovery/confirm", &reset))
            .header(header::COOKIE, &old_cookie),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(done.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    expect(
        node.get("/api/v1/auth/session").bearer_auth(old_token),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    expect(
        node.get("/api/v1/auth/session")
            .header(header::COOKIE, &old_cookie),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    expect(
        node.browser(node.post("/api/v1/auth/recovery/confirm", &reset)),
        StatusCode::BAD_REQUEST,
    )
    .await;
    expect(
        node.post("/api/v1/auth/login", &login),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let logged = ok(node.post("/api/v1/auth/login", &json!({"email":EMAIL,"password":new}))).await;
    assert!(logged["session_token"].is_string());
}

#[tokio::test]
async fn self_hosted_pages_and_every_browser_module_are_served_with_their_actual_type() {
    let dir = Scratch::new();
    let n = Node::start(&dir.0, false).await;
    for path in ["/", "/app/", "/mobile/", "/docs/"] {
        let r = expect(n.get(path), StatusCode::OK).await;
        assert!(
            r.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .contains("text/html"),
            "{path}"
        );
        let html = r.text().await.unwrap();
        assert!(html.to_ascii_lowercase().contains("<html"), "{path}");
        if path == "/app/" || path == "/mobile/" {
            assert!(html.contains("data-candel-target=\"node\""), "{path}");
        }
    }
    for name in [
        "home",
        "desk",
        "market",
        "decimal",
        "chart",
        "import",
        "catalog",
        "catalog-worker",
        "node-source",
    ] {
        let r = expect(n.get(&format!("/js/{name}.mjs")), StatusCode::OK).await;
        assert!(r.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("javascript"));
        assert!(!r.text().await.unwrap().trim().is_empty());
    }
    let manifest = expect(n.get("/mobile/manifest.webmanifest"), StatusCode::OK).await;
    assert!(manifest.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("manifest"));
    assert!(manifest
        .json::<Value>()
        .await
        .unwrap()
        .get("start_url")
        .is_some());
}

// Only use for the public-price route whose error text is sanitized, not
// for account/token endpoints. This distinguishes entitlement and cache failures.
async fn public_history(req: reqwest::RequestBuilder, stage: &str) -> Value {
    let resp = req.send().await.expect("public stock smoke transport");
    let status = resp.status();
    if status != StatusCode::OK {
        let diagnostic = resp.text().await.unwrap_or_default();
        panic!(
            "public stock {stage}: {status}: {}",
            diagnostic.chars().take(240).collect::<String>()
        );
    }
    resp.json().await.expect("valid public price history")
}

#[tokio::test]
#[ignore = "uses the official Twelve Data public demo, explicitly opt in"]
async fn public_demo_aapl_history_and_offline_restart_are_the_same_provider_bars() {
    let dir = Scratch::new();
    let n = Node::start(&dir.0, true).await;
    // Select the exchange segment reported by the provider's current catalog.
    // The operator MIC and the listing's segment MIC are not interchangeable.
    let directory = ok(n
        .get("/api/v1/search?q=AAPL&limit=120")
        .timeout(Duration::from_secs(90)))
    .await;
    let selected = directory["matches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["symbol"]["ticker"] == "AAPL"
                && r["exchange_name"] == "NASDAQ"
                && r["currency"] == "USD"
                && r["kind"] == "Common Stock"
        })
        .expect("current USD NASDAQ AAPL listing");
    let mic = selected["symbol"]["exchange"].as_str().unwrap();
    let all = ok(n.get("/api/v1/market/listings?kind=stocks&q=AAPL&page=0&page_size=1")).await;
    assert_eq!(all["source"], "node_reference_catalog");
    assert_eq!(all["page"], 0);
    assert_eq!(all["listings"].as_array().unwrap().len(), 1);
    assert_eq!(all["universe_complete"], false);
    assert!(all["listings"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h.get("market_provider").is_some() && h.get("reference_provider").is_some()));
    assert!(all["total"].as_u64().unwrap() > 1);
    let snapshot = all["snapshot_id"]
        .as_str()
        .expect("public catalog has timestamped source");
    assert_eq!(snapshot.len(), 64);
    let next = ok(n.get(&format!(
        "/api/v1/market/listings?kind=stocks&q=AAPL&page=1&page_size=1&snapshot_id={snapshot}"
    )))
    .await;
    assert_eq!(next["previous_page"], 0);
    assert_ne!(all["listings"], next["listings"]);
    assert_eq!(next["total"], all["total"]);
    assert_eq!(next["sources"], all["sources"]);
    expect(
        n.get(&format!(
            "/api/v1/market/listings?kind=stocks&q=AAPL&page=1&page_size=1&snapshot_id={}",
            "0".repeat(64)
        )),
        StatusCode::CONFLICT,
    )
    .await;
    assert!(mic.len() == 4 && mic.bytes().all(|b| b.is_ascii_alphanumeric()));
    let quote_path =
        format!("/api/v1/market/quote?exchange={mic}&ticker=AAPL&currency=USD&type=Common%20Stock");
    let quote = public_history(n.get(&quote_path), "regular-session direct provider quote").await;
    assert_eq!(quote["source"], "regular_session_quote");
    assert_eq!(quote["provider"], "Twelve Data");
    assert_eq!(quote["listing"]["mic_code"], mic);
    assert_eq!(quote["listing"]["instrument_type"], "Common Stock");
    assert_eq!(quote["delayed_possible"], true);
    assert_ne!(quote["close"], "0.00000000");
    assert!(quote["close"]
        .as_str()
        .is_some_and(|s| s.parse::<f64>().is_ok_and(|v| v > 0.)));
    assert!(quote["reference_retrieved_at_ms"].as_u64().unwrap() > 0);
    assert_eq!(
        quote["state_expires_at_ms"].as_i64().unwrap() - quote["received_at_ms"].as_i64().unwrap(),
        60_000
    );
    assert!(
        quote["last_minute_at_ms"].is_null()
            || quote["last_minute_at_ms"].as_i64().is_some_and(|t| t > 0)
    );
    assert!(quote.get("bars").is_none());
    expect(
        n.get(&quote_path.replace("USD", "GBp")),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    expect(
        n.get(&quote_path.replace("ticker=AAPL", "ticker=aapl")),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let history =
        format!("/api/v1/market/history?exchange={mic}&ticker=AAPL&tf=1D&limit=5&currency=USD&type=Common%20Stock");
    let provider = public_history(n.get(&history), "provider").await;
    assert_eq!(provider["schema_version"], 1);
    assert_eq!(provider["source"], "provider");
    assert_eq!(provider["provider"], "Twelve Data");
    assert_eq!(provider["listing"]["symbol"], "AAPL");
    assert_eq!(provider["listing"]["currency"], "USD");
    assert_eq!(provider["listing"]["mic_code"], mic);
    assert_eq!(provider["interval"], "1day");
    assert!(provider["saved_at_ms"].as_i64().is_some_and(|v| v > 0));
    let bars = provider["bars"].as_array().unwrap();
    assert!((1..=5).contains(&bars.len()));
    assert_eq!(provider["as_of_ms"], bars.last().unwrap()["timestamp_ms"]);
    assert!(bars
        .windows(2)
        .all(|p| p[0]["timestamp_ms"].as_i64() < p[1]["timestamp_ms"].as_i64()));
    for bar in bars {
        for field in ["open", "high", "low", "close"] {
            assert!(
                bar[field]
                    .as_str()
                    .is_some_and(|v| v.split_once('.').is_some_and(|(_, d)| d.len() == 8)),
                "{field}"
            );
        }
    }
    drop(n);
    let n = Node::start(&dir.0, false).await;
    expect(n.get(&history), StatusCode::SERVICE_UNAVAILABLE).await;
    let cached = public_history(n.get(&format!("{history}&source=cache")), "offline cache").await;
    assert_eq!(cached["source"], "local_cache");
    for key in [
        "schema_version",
        "provider",
        "listing",
        "interval",
        "timestamp_kind",
        "as_of_ms",
        "saved_at_ms",
        "bars",
    ] {
        assert_eq!(cached[key], provider[key], "{key}");
    }
    expect(
        n.get(&format!(
            "{}&source=cache",
            history.replace("currency=USD", "currency=GBp")
        )),
        StatusCode::NOT_FOUND,
    )
    .await;
}
#[tokio::test]
#[ignore = "uses the official TWSE public reference and published closing data; explicitly opt in"]
async fn public_twse_returns_sourced_dated_closes_not_quotes_or_history() {
    let dir = Scratch::new();
    let node = Node::start(&dir.0, false).await;
    for (ticker, kind) in [("2330", "Common Stock"), ("0050", "ETF")] {
        let body = public_history(
            node.get("/api/v1/market/close").query(&[
                ("provider", "twse"),
                ("mic", "XTAI"),
                ("ticker", ticker),
                ("currency", "TWD"),
                ("type", kind),
            ]),
            "TWSE official close",
        )
        .await;
        assert_eq!(body["schema_version"], 1);
        assert_eq!(body["provider"], "TWSE");
        assert_eq!(body["source"], "official_session_close");
        assert_eq!(
            body["listing"],
            json!({"symbol":ticker,"exchange":"TWSE","mic_code":"XTAI","currency":"TWD","instrument_type":kind})
        );
        assert_eq!(body["is_intraday"], false);
        assert_eq!(
            body["session_observations"]["volume_unit"],
            if kind == "ETF" {
                "fund_units"
            } else {
                "shares"
            }
        );
        for field in ["open", "high", "low", "volume", "transactions"] {
            let observation = &body["session_observations"][field];
            assert!(
                observation.is_null()
                    || observation
                        .as_str()
                        .is_some_and(|s| s.parse::<f64>().is_ok_and(|v| v >= 0.0 && v.is_finite()))
            );
        }

        assert_eq!(body["timezone"], "Asia/Taipei");
        assert!(body["close"]
            .as_str()
            .is_some_and(|p| p.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.)));
        assert!(body["session_date"].as_str().is_some_and(|v| v.len() == 10));
        assert!(body["received_at_ms"].as_i64().is_some_and(|v| v > 0));
        assert!(body["reference_checked_at_ms"]
            .as_i64()
            .is_some_and(|v| v > 0));
        assert_eq!(body["attribution"], candel_feed::TWSE_ATTRIBUTION);
        assert_eq!(body["dataset_url"], candel_feed::TWSE_DATASET_URL);
        assert!(body["resource_url"]
            .as_str()
            .is_some_and(|s| s.starts_with("https://") && s.contains("twse.com.tw")));
        assert_eq!(body["license_url"], candel_feed::TWSE_LICENSE_URL);
        for omitted in ["bars", "change", "volume", "live"] {
            assert!(body.get(omitted).is_none());
        }
    }
}

#[tokio::test]
#[ignore = "uses the official TWSE publication and an explicit, read-only public OpenFIGI reference lookup"]
async fn public_twse_named_reference_price_is_from_exchange_not_openfigi() {
    let dir = Scratch::new();
    let node = Node::start(&dir.0, false).await;
    let v = public_history(
        node.get("/api/v1/market/close?provider=twse&reference=openfigi&mic=XTAI&ticker=1623"),
        "TWSE with OpenFIGI reference",
    )
    .await;
    assert_eq!(v["provider"], "TWSE");
    assert_eq!(v["reference_provider"], "openfigi");
    assert_eq!(v["source"], "official_session_close");
    assert_eq!(
        v["listing"],
        json!({"symbol":"1623","exchange":"TWSE","mic_code":"XTAI","currency":"TWD","instrument_type":"Common Stock"})
    );
    assert!(v["venue_figi"]
        .as_str()
        .is_some_and(|s| s.len() == 12 && s.starts_with("BBG")));
    for k in [
        "reference_name",
        "official_name",
        "reference_attribution",
        "attribution",
        "session_date",
    ] {
        assert!(v[k].as_str().is_some_and(|s| !s.trim().is_empty()));
    }
    assert_eq!(v["reference_url"], candel_feed::OPENFIGI_REFERENCE_URL);
    assert_eq!(v["reference_use_url"], candel_feed::OPENFIGI_USE_URL);
    assert_eq!(v["dataset_url"], candel_feed::TWSE_DATASET_URL);
    assert_eq!(v["is_intraday"], false);
    assert!(v["reference_checked_at_ms"].as_i64().is_some_and(|t| t > 0));
    assert!(v["close"]
        .as_str()
        .is_some_and(|p| p.parse::<f64>().is_ok_and(|v| v > 0. && v.is_finite())));
}

#[tokio::test]
#[ignore = "reads the public, dated official TWSE issuer registry; no price or broker endpoint"]
async fn public_registry_keeps_unclassified_issuers_source_only_and_pages_its_own_snapshot() {
    let dir = Scratch::new();
    let node = Node::start(&dir.0, false).await;
    let base = "/api/v1/market/listings?reference=twse&kind=all&page_size=5";
    let x = public_history(node.get(base), "TWSE official issuer directory").await;
    assert_eq!(x["reference"], "twse");
    assert_eq!(x["universe_complete"], false);
    assert!(x["total"].as_u64().unwrap() > 5);
    assert_eq!(x["sources"][0]["id"], "twse");
    assert_eq!(x["sources"][0]["state"], "fresh");
    assert!(x["sources"][0]["as_of_date"]
        .as_str()
        .is_some_and(|d| d.len() == 10));
    assert!(x["sources"][0]["retrieved_unix_ms"].as_u64().unwrap() > 0);
    let next = public_history(
        node.get(&format!(
            "{base}&page=1&snapshot_id={}",
            x["snapshot_id"].as_str().unwrap()
        )),
        "official page 2",
    )
    .await;
    assert_eq!(next["snapshot_id"], x["snapshot_id"]);
    assert_ne!(next["listings"], x["listings"]);
    let selected = public_history(
        node.get(&format!("{base}&q=XTAI%3A1623")),
        "official unpriced listing",
    )
    .await;
    let row = selected["listings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["symbol"] == "1623" && r["mic_code"] == "XTAI")
        .unwrap();
    assert_eq!(row["reference_provider"], "twse");
    assert_eq!(row["market_provider"], "reference");
    assert_eq!(row["classification"], "listed_issuer");
    assert!(row["currency"].is_null() && row["instrument_type"].is_null());
    let stocks = public_history(
        node.get("/api/v1/market/listings?reference=twse&kind=stocks&q=XTAI%3A1623"),
        "unclassified source filter",
    )
    .await;
    assert_eq!(stocks["total"], 0);
    assert!(stocks["warning"].as_str().is_some_and(|s| !s.is_empty()));
}

#[tokio::test]
async fn anonymous_public_socket_never_receives_private_chart_commands_or_claims_provider_connectivity(
) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{connect_async, tungstenite::Message};
    let temp = Scratch::new();
    let node = Node::start(&temp.0, false).await;
    let (mut socket, _) = connect_async(node.origin.replacen("http:", "ws:", 1) + "/api/v1/ws")
        .await
        .unwrap();
    let hello: Value =
        serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(hello["mode"], "public_market_subscription");
    assert!(hello["configured_upstream"].is_null());
    assert_eq!(hello["broker_connected"], false);
    assert_eq!(hello["private_commands"], false);
    assert_eq!(hello["upstream_state"], "not_yet_observed");
    let request = json!({"exchange":"XNGS","ticker":"AAPL","prompt":"Describe this local test chart","broadcast_commands":true});
    for endpoint in ["/api/v1/ai/analyze", "/api/v1/ai/council"] {
        expect(node.post(endpoint, &request), StatusCode::BAD_REQUEST).await;
    }
    socket.send(Message::Text("status".into())).await.unwrap();
    let reply: Value =
        serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(reply["code"], "subscription_read_only");
    socket.close(None).await.unwrap();
}

async fn fixture_pin_account(
    node: &Node,
    dir: &Path,
    email: &str,
    display: &str,
) -> (String, String) {
    let mail = smtp_fixture(dir).await;
    ok(node.post(
        "/api/v1/auth/register",
        &json!({"email":email,"password":PASSWORD,"display_name":display}),
    ))
    .await;
    let code = tokio::time::timeout(Duration::from_secs(8), mail)
        .await
        .unwrap()
        .unwrap();
    let user = ok(node.post("/api/v1/auth/verify", &json!({"email":email,"code":code}))).await;
    (
        user["profile"]["id"].as_str().unwrap().into(),
        user["session_token"].as_str().unwrap().into(),
    )
}
#[tokio::test]
async fn account_pin_preview_merge_conflict_restart_and_two_real_isolated_accounts() {
    let scratch = Scratch::new();
    let node = Node::start(&scratch.0, false).await;
    let path = "/api/v1/account/pins";
    expect(node.get(path), StatusCode::UNAUTHORIZED).await;
    let (a, t) = fixture_pin_account(&node, &scratch.0, "pin-a@example.test", "Pin first").await;
    let (b, bt) = fixture_pin_account(&node, &scratch.0, "pin-b@example.test", "Pin second").await;
    let first = ok(node.get(path).bearer_auth(&t)).await;
    assert_eq!(first["owner_id"], a);
    assert_eq!(first["exists"], false);
    assert_eq!(first["revision"], 0);
    assert!(first["updated_at_ms"].is_null() && first["pins"].as_array().unwrap().is_empty());
    let p = json!({"market_provider":"twelve","reference_provider":"twelve","symbol":"1AAPLm","exchange":"Example Exchange","mic_code":"BCXE","currency":"GBp","instrument_type":"Common Stock","classification":null});
    let reference = json!({"market_provider":"reference","reference_provider":"twse","symbol":"1623","exchange":"TWSE","mic_code":"XTAI","currency":null,"instrument_type":null,"classification":"listed_issuer"});
    let req = |owner: &str, n: u64, mode: &str, pins: Vec<Value>| json!({"owner_id":owner,"expected_revision":n,"mode":mode,"pins":pins});
    let put = |n: &Node, token: &str, data: Value| {
        n.http
            .put(format!("{}{path}", n.origin))
            .bearer_auth(token)
            .json(&data)
    };
    let add = req(&a, 0, "merge", vec![p.clone(), reference.clone()]);
    expect(put(&node, &bt, add.clone()), StatusCode::CONFLICT).await;
    let saved = ok(put(&node, &t, add.clone())).await;
    assert_eq!(saved["revision"], 1);
    assert_eq!(saved["pins"], json!([p.clone(), reference]));
    assert_eq!(saved["exists"], true);
    expect(put(&node, &t, add), StatusCode::CONFLICT).await;
    let other = ok(node.get(&format!("{path}?owner_id={a}")).bearer_auth(&bt)).await;
    assert_eq!(other["owner_id"], b);
    assert_eq!(other["exists"], false);
    let mut invalid = p.clone();
    invalid["caption"] = json!("a local file should never be uploaded");
    expect(
        put(&node, &t, req(&a, 1, "merge", vec![invalid])),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    expect(
        put(&node, &t, req(&a, 1, "merge", vec![])),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    // Signed-in browser cookie sees the same list. No bearer placed in JS storage.
    let login = expect(
        node.browser(node.post(
            "/api/v1/auth/login",
            &json!({"email":"pin-a@example.test","password":PASSWORD}),
        )),
        StatusCode::OK,
    )
    .await;
    let cookie = login
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    assert_eq!(
        ok(node.get(path).header(header::COOKIE, &cookie)).await,
        saved
    );
    drop(node);
    let next = Node::start(&scratch.0, false).await;
    assert_eq!(ok(next.get(path).bearer_auth(&t)).await, saved);
    let delta = req(&a, 1, "remove", vec![p]);
    let after = ok(next
        .browser(next.http.put(format!("{}{path}", next.origin)).json(&delta))
        .header(header::COOKIE, &cookie))
    .await;
    assert_eq!(after["revision"], 2);
    assert_eq!(after["pins"].as_array().unwrap().len(), 1);
    assert!(after["pins"][0]["currency"].is_null());
    let file = scratch.0.join("account-pins-v1").join(format!("{a}.json"));
    fs::write(&file, b"{\"schema_version\":99}").unwrap();
    expect(
        next.get(path).bearer_auth(&t),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(fs::read(&file).unwrap(), b"{\"schema_version\":99}");
    assert_eq!(ok(next.get(path).bearer_auth(&bt)).await["exists"], false);
}

#[tokio::test]
async fn compatibility_cache_never_calls_local_imports_provider_history() {
    // Fixture observations in a disposable store, not a quoted or live price.
    use candel_core::{Candle, Price, Quantity, Symbol, Timeframe};
    let d = Scratch::new();
    let store = candel_store::LocalCandleStore::new(&d.0).unwrap();
    let sample = Candle {
        timestamp_ns: 1_700_000_000_000_000_000,
        open: Price(100_000_000),
        high: Price(100_000_000),
        low: Price(100_000_000),
        close: Price(100_000_000),
        volume: Quantity(0),
    };
    for sym in [
        Symbol::new("LOCAL", "MYFILE"),
        Symbol::new("COINBASE", "BTC-USD"),
    ] {
        store
            .upsert(&sym, Timeframe::Days(1), std::slice::from_ref(&sample))
            .unwrap();
    }
    for _ in 0..2 {
        let n = Node::start(&d.0, false).await;
        let local = expect(
            n.get("/api/v1/candles?exchange=local&ticker=MYFILE&tf=1D&source=cache"),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert!(local.headers().get("x-candel-source").is_none());
        assert!(local
            .text()
            .await
            .unwrap()
            .contains("reopen the selected file"));
        let spot = expect(
            n.get("/api/v1/candles?exchange=coinbase&ticker=btc-usd&tf=1D&source=cache"),
            StatusCode::OK,
        )
        .await;
        assert_eq!(spot.headers()["x-candel-cache"], "offline");
        assert_eq!(spot.json::<Vec<Candle>>().await.unwrap(), vec![sample]);
    }
}

/// The files in this test are manufactured fixtures in private scratch
/// storage. No provider, external account, or user profile is contacted.
/// Test the actual versioned path and the process that an existing user runs.
#[tokio::test]
async fn stored_stock_history_qualifies_identity_and_session_against_original_save_time() {
    fn hex(s: &str) -> String {
        s.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }
    let d = Scratch::new();
    let dir =
        d.0.join("market-history-v2")
            .join(hex("BCXE"))
            .join(hex("1AAPLm"))
            .join(hex("GBp"));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{}.json", hex("1D")));
    let n = Node::start(&d.0, false).await;
    let q="/api/v1/market/history?exchange=BCXE&ticker=1AAPLm&currency=GBp&type=Common%20Stock&tf=1D&source=cache";
    let day = 86_400_000_000_000_i64;
    let stamp = 19_675_i64 * day;
    // The London session YYYY-MM-DD is represented as midnight UTC, not an
    // intraday quote or a fabricated last trade. The save was one hour later.
    let record = json!({"version":1,"saved_at_ms":stamp/1_000_000+3_600_000,
        "meta":{"symbol":"1AAPLm","exchange":"Cboe Europe","mic_code":"BCXE",
          "currency":"GBp","interval":"1day","type":"Common Stock","exchange_timezone":"Europe/London"},
        "tf":candel_core::Timeframe::Days(1),
        "bars":[{"timestamp_ns":stamp,"open":120000001_i64,"high":120000002_i64,"low":120000000_i64,
           "close":120000001_i64,"volume":null}]});
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    let body = ok(n.get(q)).await;
    assert_eq!(body["listing"]["symbol"], "1AAPLm");
    assert_eq!(body["listing"]["currency"], "GBp");
    assert_eq!(body["source"], "local_cache");
    assert_eq!(body["saved_at_ms"], record["saved_at_ms"]);
    assert_eq!(body["as_of_ms"], stamp / 1_000_000);
    assert_eq!(body["bars"][0]["close"], "1.20000001");
    assert!(body["bars"][0]["volume"].is_null());
    expect(n.get(&q.replace("1AAPLm", "1AAPLM")), StatusCode::NOT_FOUND).await;
    expect(n.get(&q.replace("GBp", "GBP")), StatusCode::NOT_FOUND).await;
    for (field, val) in [
        ("/bars/0/timestamp_ns", json!(stamp + day)),
        ("/bars/0/timestamp_ns", json!(stamp + 60_000_000_000_i64)),
        ("/meta/exchange_timezone", json!("Unknown/Fixture")),
        ("/meta/type", json!("Warrant")),
        ("/meta/interval", json!("1month")),
    ] {
        let mut bad = record.clone();
        *bad.pointer_mut(field).unwrap() = val;
        let bytes = serde_json::to_vec(&bad).unwrap();
        fs::write(&path, &bytes).unwrap();
        let err = expect(n.get(q), StatusCode::SERVICE_UNAVAILABLE).await;
        assert!(err
            .text()
            .await
            .unwrap()
            .contains("saved history is unreadable"));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[tokio::test]
async fn invalid_analysis_windows_never_become_another_request_or_consume_a_data_call() {
    let dir = Scratch::new();
    let node = Node::start(&dir.0, false).await;
    for (route, min, max) in [
        ("script/run", 20, 2000),
        ("backtest/run", 30, 2000),
        ("ai/analyze", 30, 1000),
        ("ai/council", 40, 1000),
        ("ai/strategy-lab", 60, 2000),
    ] {
        for limit in [min - 1, max + 1] {
            let req = json!({"exchange":"BCXE","ticker":"1AAPLm","source":"plot(close)","prompt":"Describe this chart","limit":limit});
            let error = expect(
                node.post(&format!("/api/v1/{route}"), &req),
                StatusCode::BAD_REQUEST,
            )
            .await;
            assert!(error
                .text()
                .await
                .unwrap()
                .contains("no history was requested"));
        }
        let valid = json!({"exchange":"BCXE","ticker":"1AAPLm","source":"plot(close)","prompt":"Describe this chart","limit":min});
        // No real provider credentials: valid requests reach the distinction,
        // but no external provider is contacted by this fixture.
        expect(
            node.post(&format!("/api/v1/{route}"), &valid),
            StatusCode::SERVICE_UNAVAILABLE,
        )
        .await;
    }
    for route in ["script/run", "backtest/run"] {
        let empty = json!({"exchange":"BCXE","ticker":"1AAPLm","source":"  "});
        expect(
            node.post(&format!("/api/v1/{route}"), &empty),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let listing = json!({"exchange":"BCXE","ticker":"1AAPLm"});
    for (tool, field, bad) in [
        ("candel_strategy_lab", "limit", json!(0)),
        ("candel_strategy_lab", "limit", json!(1501)),
        ("candel_strategy_lab", "limit", json!("300")),
        ("candel_strategy_lab", "limit", json!(299.5)),
        ("candel_strategy_lab", "limit", Value::Null),
        ("candel_strategy_lab", "tf", json!(15)),
        ("candel_run_backtest", "tf", Value::Null),
        ("candel_council_convene", "tf", json!(false)),
    ] {
        let mut args = listing.clone();
        args["prompt"] = json!("Describe this chart");
        args["source"] = json!("plot(close)");
        args[field] = bad;
        let req = json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":tool,"arguments":args}});
        let reply = ok(node.post("/mcp", &req)).await;
        assert_eq!(reply["error"]["code"], -32602);
        assert!(reply.get("result").is_none());
    }
    let valid = json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"candel_strategy_lab","arguments":listing}});
    let no_key = ok(node.post("/mcp", &valid)).await;
    assert_eq!(no_key["error"]["code"], -32000);
}

#[tokio::test]
async fn workspace_ack_is_revision_safe_and_mobile_status_exposes_only_own_activity() {
    // All credentials, workspaces and loopback mail are local disposable test
    // fixtures. No live broker, personal accounts or external services.
    let d = Scratch::new();
    let node = Node::start(&d.0, false).await;
    let (a, t) = fixture_pin_account(&node, &d.0, "workspace-a@example.test", "Device A").await;
    let (_, u) = fixture_pin_account(&node, &d.0, "workspace-b@example.test", "Device B").await;
    let path = d.0.join("e2ee_relay_v3.json");
    let route = "/api/v1/mobile/status";
    let mut doc = WorkspaceCrdtDocument::new("fixture-device");
    let previous = doc.seal_with_passphrase("local-test-only", 1).unwrap();
    doc.tick();
    let first = doc.seal_with_passphrase("local-test-only", 2).unwrap();
    let same_revision = doc.seal_with_passphrase("local-test-only", 3).unwrap();
    assert_eq!(first.lamport_clock, same_revision.lamport_clock);
    assert_ne!(first, same_revision);
    let pull = json!({"channel_id":first.channel_id});
    let prior = ok(node.post("/api/v1/sync/pull", &pull).bearer_auth(&t)).await;
    assert_eq!(prior["exists"], false);
    let push = |env: &candel_sync::EncryptedSyncEnvelope| {
        node.post("/api/v1/sync/push", env).bearer_auth(&t)
    };
    assert_eq!(ok(push(&first)).await["changed"], true);
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
        .unwrap();
    drop(file);
    let original = fs::read(&path).unwrap();
    let timestamp = fs::metadata(&path).unwrap().modified().unwrap();
    let repeated = ok(push(&first)).await;
    assert_eq!(repeated["changed"], false);
    assert_eq!(repeated["stored"], true);
    expect(push(&same_revision), StatusCode::CONFLICT).await;
    expect(push(&previous), StatusCode::CONFLICT).await;
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), timestamp);
    assert_eq!(
        ok(node.post("/api/v1/sync/pull", &pull).bearer_auth(&t)).await["envelopes"][0],
        serde_json::to_value(&first).unwrap()
    );
    assert_eq!(
        ok(node.get(route).bearer_auth(&t)).await["relay_channels"],
        1
    );
    assert_eq!(
        ok(node.get(route).bearer_auth(&u)).await["relay_channels"],
        0
    );
    let public = ok(node.get(route)).await;
    assert!(public["relay_channels"].is_null());
    assert_eq!(public["relay_scope"], "sign_in_for_account_count");
    expect(
        node.get(route).bearer_auth("invalid-test-session"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    doc.tick();
    let newer = doc.seal_with_passphrase("local-test-only", 4).unwrap();
    assert_eq!(ok(push(&newer)).await["changed"], true);
    drop(node);
    // Emulate restoring an older node file. An old lock note is not a real
    // broker guarantee, nor should a missing channel be reported as empty.
    let mut old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    old["emergency_kill_locked"] = json!(true);
    old["kill_lock_reason"] = json!("fixture legacy private note");
    let dangling = "ch_00000000000000000000";
    old["channel_owners"][dangling] = json!(a);
    let old_bytes = serde_json::to_vec(&old).unwrap();
    fs::write(&path, &old_bytes).unwrap();
    let node = Node::start(&d.0, false).await;
    let restored = ok(node.post("/api/v1/sync/pull", &pull).bearer_auth(&t)).await;
    assert_eq!(restored["exists"], true);
    assert_eq!(
        restored["envelopes"][0],
        serde_json::to_value(&newer).unwrap()
    );
    let owner = ok(node.get(route).bearer_auth(&t)).await;
    assert!(owner["relay_channels"].is_null());
    assert_eq!(owner["relay_scope"], "this_account_storage_incomplete");
    for status in [
        owner,
        ok(node.get(route).bearer_auth(&u)).await,
        ok(node.get(route)).await,
    ] {
        assert!(status["emergency_kill_locked"].is_null() && status["kill_lock_reason"].is_null());
        assert_eq!(status["broker_controls_available"], false);
        assert!(!status.to_string().contains("fixture legacy private note"));
    }
    let missing = json!({"channel_id":dangling});
    expect(
        node.post("/api/v1/sync/pull", &missing).bearer_auth(&t),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(fs::read(&path).unwrap(), old_bytes);
}

fn operator_process(cwd: &Path, args: &[&std::ffi::OsStr]) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_candel-daemon"));
    cmd.env_clear();
    for name in ["SystemRoot", "WINDIR", "TEMP", "TMP", "PATH"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    // Starting the service here would be an error, even if an old build
    // happened to stop by itself. A wrong bind makes a regression bounded.
    cmd.args(args)
        .env("CANDEL_BIND", "not-a-socket")
        .env("CANDEL_DATA_DIR", cwd.join("must-not-be-created"))
        .current_dir(cwd)
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.output().unwrap()
}

fn check_copied_core(path: &Path) -> (bool, Value) {
    let out = operator_process(
        path,
        &[std::ffi::OsStr::new("--check-core-state"), path.as_os_str()],
    );
    (
        out.status.success(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}
#[test]
fn operator_commands_do_not_start_a_listener_create_state_or_disclose_private_values() {
    use std::ffi::OsStr;
    let d = Scratch::new();
    let unused = d.0.join("must-not-be-created");
    let run = |args: &[&OsStr]| operator_process(&d.0, args);
    for arg in ["--help", "-h", "--version", "-V"] {
        let output = run(&[OsStr::new(arg)]);
        assert!(output.status.success());
        let out = String::from_utf8(output.stdout).unwrap();
        if matches!(arg, "--version" | "-V") {
            assert_eq!(
                out.trim(),
                format!("candel-daemon {}", env!("CARGO_PKG_VERSION"))
            );
        } else {
            assert!(out.contains("127.0.0.1:8787") && out.contains("--check-core-state"));
        }
    }
    assert!(!run(&[OsStr::new("--port"), OsStr::new("9999")])
        .status
        .success());
    assert!(!run(&[OsStr::new("--check-core-state")]).status.success());
    let check = |p: &Path| {
        let out = run(&[OsStr::new("--check-core-state"), p.as_os_str()]);
        let text = String::from_utf8(out.stdout).unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        for private in [
            d.0.to_string_lossy().as_ref(),
            "private-marker",
            "owner@example.test",
        ] {
            assert!(!text.contains(private) && !err.contains(private));
        }
        (
            out.status.success(),
            serde_json::from_str::<Value>(&text).unwrap(),
        )
    };
    assert_eq!(check(&unused).1["result"], "directory_not_readable");
    assert!(!unused.exists());
    let (ok, r) = check(&d.0);
    assert!(!ok && r["result"] == "no_core_database_files");
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
    let hub = d.0.join("quant_hub_v3.json");
    fs::write(&hub, br#"{"packages":[],"owners":{}}"#).unwrap();
    let (ok, r) = check(&d.0);
    assert!(ok && r["package_registry"] == "readable" && r["accounts"] == "not_present");
    let accounts = d.0.join("accounts_v1.json");
    let private = br#"{"private-marker":"owner@example.test"}"#;
    fs::write(&accounts, private).unwrap();
    let (ok, r) = check(&d.0);
    assert!(
        !ok && r["accounts"] == "unreadable_or_unrecognized" && r["package_registry"] == "readable"
    );
    assert_eq!(fs::read(accounts).unwrap(), private);
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 2);
    assert!(!unused.exists());
}

#[tokio::test]
async fn copied_workspace_restores_through_http_and_newer_private_schemas_stay_untouched() {
    let source = Scratch::new();
    let backup = Scratch::new();
    let node = Node::start(&source.0, false).await;
    let (owner, token) =
        fixture_pin_account(&node, &source.0, "copied@example.test", "Backup fixture").await;
    let pin = json!({"market_provider":"reference","reference_provider":"nasdaq_trader","symbol":"ABR$D",
        "exchange":"NYSE","mic_code":"XNYS","currency":null,"instrument_type":null,"classification":null});
    let pins = "/api/v1/account/pins";
    let pkgs = "/api/v1/hub/packages";
    let put = node
        .http
        .put(format!("{}{pins}", node.origin))
        .bearer_auth(&token)
        .json(&json!({
        "owner_id":owner,"expected_revision":0,"mode":"merge","pins":[pin]}));
    let before = ok(put).await;
    let package = QuantHubPackage::new_signed(
        "backup-fixture",
        "Saved local analysis",
        "Fixture owner",
        "1",
        QuantHubKind::CandelStrategy,
        "Private restore fixture",
        vec![],
        "plot(close)",
        TearSheetBadge {
            oos_sharpe: 0.,
            oos_return_pct: 0.,
            max_drawdown_pct: 0.,
            win_rate_pct: 0.,
            deflated_sharpe_pct: 0.,
            dataset_tag: "fixture only".into(),
        },
    );
    // A client cannot attest independent returns or publisher identity.
    let mut pkg = serde_json::to_value(package).unwrap();
    pkg["returns_independently_verified"] = json!(true);
    let published = ok(node.post(pkgs, &pkg).bearer_auth(&token)).await;
    assert_eq!(published["returns_independently_verified"], false);
    let snapshot = WorkspaceCrdtDocument::new("backup-device")
        .seal_with_passphrase("local-test-only", 1)
        .unwrap();
    let pull = json!({"channel_id":snapshot.channel_id});
    ok(node
        .post("/api/v1/sync/push", &snapshot)
        .bearer_auth(&token))
    .await;
    drop(node);
    // Copy private state only after the writer exits. These selected fixtures
    // prove the four checked surfaces, not completeness of every possible backup.
    fs::create_dir(backup.0.join("account-pins-v1")).unwrap();
    let accounts = PathBuf::from("accounts_v1.json");
    let relay = PathBuf::from("e2ee_relay_v3.json");
    let hub = PathBuf::from("quant_hub_v3.json");
    for name in [
        &accounts,
        &relay,
        &hub,
        &PathBuf::from(format!("account-pins-v1/{owner}.json")),
    ] {
        fs::copy(source.0.join(name), backup.0.join(name)).unwrap();
    }
    let (checked, report) = check_copied_core(&backup.0);
    assert!(checked);
    for field in ["accounts", "relay", "package_registry"] {
        assert_eq!(report[field], "readable");
    }
    let restored = Node::start(&backup.0, false).await;
    assert_eq!(
        ok(restored.get("/api/v1/auth/session").bearer_auth(&token)).await["profile"]["id"],
        owner
    );
    assert_eq!(ok(restored.get(pins).bearer_auth(&token)).await, before);
    assert_eq!(ok(restored.get(pkgs)).await[0], published);
    assert_eq!(
        ok(restored
            .post("/api/v1/sync/pull", &pull)
            .bearer_auth(&token))
        .await["envelopes"][0],
        serde_json::to_value(&snapshot).unwrap()
    );
    drop(restored);
    for (name, where_, label) in [
        (
            &accounts,
            "/users/copied@example.test",
            "accounts_available",
        ),
        (&accounts, "/mailcow", "accounts_available"),
        (&hub, "/packages/0/tear_sheet", "registry_available"),
        (&hub, "/packages/0", "registry_available"),
        (&hub, "", "registry_available"),
        (
            &relay,
            &format!("/channels/{}/0", snapshot.channel_id),
            "relay_available",
        ),
    ] {
        let original = fs::read(source.0.join(name)).unwrap();
        let mut future: Value = serde_json::from_slice(&original).unwrap();
        future
            .pointer_mut(where_)
            .expect("existing schema position")["unknown_new_schema"] =
            json!("fixture-private-future-metadata");
        let bytes = serde_json::to_vec(&future).unwrap();
        fs::write(backup.0.join(name), &bytes).unwrap();
        let (checked, report) = check_copied_core(&backup.0);
        assert!(!checked);
        assert_eq!(report["result"], "review_required");
        let node = Node::start(&backup.0, false).await;
        let health = ok(node.get("/health")).await;
        assert_eq!(health["status"], "degraded");
        assert_eq!(
            health["capabilities"]["storage"][label], false,
            "component {label}"
        );
        if name == &accounts {
            expect(
                node.get("/api/v1/auth/session").bearer_auth(&token),
                StatusCode::SERVICE_UNAVAILABLE,
            )
            .await;
            assert_eq!(ok(node.get(pkgs)).await[0], published);
        } else {
            assert_eq!(ok(node.get(pins).bearer_auth(&token)).await, before);
            if name == &hub {
                expect(
                    node.post(pkgs, &pkg).bearer_auth(&token),
                    StatusCode::SERVICE_UNAVAILABLE,
                )
                .await;
            } else {
                expect(
                    node.post("/api/v1/sync/push", &snapshot)
                        .bearer_auth(&token),
                    StatusCode::SERVICE_UNAVAILABLE,
                )
                .await;
            }
        }
        drop(node);
        assert_eq!(fs::read(backup.0.join(name)).unwrap(), bytes);
        fs::write(backup.0.join(name), &original).unwrap();
    }
    // A lost package must not free a recorded publisher identity for reuse.
    let broken = json!({"packages":[],"owners":{"backup-fixture":owner}});
    let held = serde_json::to_vec(&broken).unwrap();
    fs::write(backup.0.join(&hub), &held).unwrap();
    let (checked, report) = check_copied_core(&backup.0);
    assert!(!checked);
    assert_eq!(report["package_registry"], "incomplete_ownership");
    let node = Node::start(&backup.0, false).await;
    expect(node.get(pkgs), StatusCode::SERVICE_UNAVAILABLE).await;
    expect(
        node.post(pkgs, &pkg).bearer_auth(&token),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(fs::read(backup.0.join(&hub)).unwrap(), held);
    assert_eq!(ok(node.get(pins).bearer_auth(&token)).await, before);
}

#[cfg(unix)]
#[tokio::test]
async fn unix_service_stop_drains_inflight_registration_and_reopens_the_acknowledged_state() {
    let private = Scratch::new();
    let mut node = Node::start(&private.0, false).await;
    let (at_end, waiting) = tokio::sync::oneshot::channel();
    let (release, hold) = tokio::sync::oneshot::channel();
    let mail = smtp_fixture_gated(&private.0, Some((at_end, hold))).await;
    let email = "service-stop@example.test";
    let request = node.post(
        "/api/v1/auth/register",
        &json!({"email":email,"password":PASSWORD,"display_name":"Local service fixture"}),
    );
    let registration = tokio::spawn(async move { request.send().await.unwrap() });
    // The local SMTP fixture has the entire message; deliberately hold its
    // acceptance while systemd/Compose-style SIGTERM reaches this test child.
    tokio::time::timeout(Duration::from_secs(8), waiting)
        .await
        .unwrap()
        .unwrap();
    let pid = node.child.id().to_string();
    assert!(Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .unwrap()
        .success());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        node.child.try_wait().unwrap().is_none(),
        "child abandoned active HTTP registration"
    );
    release.send(()).unwrap();
    let response = registration.await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let account: Value = response.json().await.unwrap();
    assert_eq!(account["mailcow_sent"], true);
    let code = mail.await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if let Some(exit) = node.child.try_wait().unwrap() {
                break exit;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        end.code(),
        Some(0),
        "service killed instead of graceful exit"
    );
    drop(node);
    let restored = Node::start(&private.0, false).await;
    let verified =
        ok(restored.post("/api/v1/auth/verify", &json!({"email":email,"code":code}))).await;
    assert_eq!(verified["profile"]["email_verified"], true);
    let session = ok(restored
        .get("/api/v1/auth/session")
        .bearer_auth(verified["session_token"].as_str().unwrap()))
    .await;
    assert_eq!(session["profile"]["email"], email);
}

#[tokio::test]
async fn observed_only_routes_and_invalid_settings_never_require_provider_access() {
    let dir = Scratch::new();
    let node = Node::start(&dir.0, false).await;
    let h = ok(node.get("/health")).await;
    assert_eq!(h["capabilities"]["execution_simulation"], false);
    assert_eq!(h["capabilities"]["observed_bar_benchmarks_v1"], true);
    let price = |t: i64, px: i64, v: i64| json!({"timestamp_ns":t,"open":px,"high":px,"low":px,"close":px,"volume":v});
    let data = json!({"candles":[price(9007199254740992,1000000001,100000000),price(9007199254740993,2000000000,300000000)]});
    let r = ok(node.post("/api/v1/research/bar-benchmarks", &data)).await;
    assert_eq!(r["volume_weighted_bar_close"], "17.5");
    assert_eq!(r["first_timestamp_ns"], "9007199254740992");
    assert_eq!(r["last_timestamp_ns"], "9007199254740993");
    assert!(r["currency"].is_null() && r["symbol"].is_null());
    for (path, field, to) in [
        (
            "/api/v1/exec/simulate",
            "observed_bar_alternative",
            "/api/v1/research/bar-benchmarks",
        ),
        (
            "/api/v1/cluster/cube-sweep",
            "in_sample_grid_alternative",
            "/api/v1/cluster/sweep",
        ),
    ] {
        let r: Value = expect(node.post(path, &data), StatusCode::NOT_IMPLEMENTED)
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(r[field], to);
        assert!(r.get("slices").is_none() && r.get("sor_venues").is_none());
    }
    let cfg = candel_backtest::BacktestConfig {
        periods_per_year: Some(0.),
        ..Default::default()
    };
    expect(
        node.post(
            "/api/v1/backtest/run",
            &json!({"exchange":"XNYS","ticker":"EXAMPLE","source":"plot(close)","config":cfg}),
        ),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let cfg = candel_ai::StrategyLabConfig {
        train_split: 0.99,
        ..Default::default()
    };
    expect(
        node.post(
            "/api/v1/ai/strategy-lab",
            &json!({"exchange":"XNYS","ticker":"EXAMPLE","config":cfg}),
        ),
        StatusCode::BAD_REQUEST,
    )
    .await;
}

/// Fully isolated known-wrong-venue examples; the saved numbers are test fixtures,
/// not quotes. A prior file must not override official venue evidence or be rewritten.
#[tokio::test]
async fn known_taiwan_venue_conflicts_precede_all_prices_and_saved_history() {
    fn hex(s: &str) -> String {
        s.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }
    let dir = Scratch::new();
    let stamp = 19_675_i64 * 86_400_000_000_000;
    let mut fixtures = Vec::new();
    for code in [
        "6488", "5274", "8299", "006201", "00679B", "00687B", "8349A", "2330", "0050",
    ] {
        let path = dir
            .0
            .join("market-history-v2")
            .join(hex("XTAI"))
            .join(hex(code))
            .join(hex("TWD"))
            .join(format!("{}.json", hex("1D")));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let data = serde_json::to_vec(&json!({"version":1,"saved_at_ms":stamp/1_000_000+3_600_000,
            "meta":{"symbol":code,"exchange":"TWSE","mic_code":"XTAI","currency":"TWD","interval":"1day","type":"Common Stock","exchange_timezone":"Asia/Taipei"},
            "tf":candel_core::Timeframe::Days(1),"bars":[{"timestamp_ns":stamp,"open":120000001_i64,"high":120000001_i64,"low":120000001_i64,"close":120000001_i64,"volume":null}]})).unwrap();
        fs::write(&path, &data).unwrap();
        fixtures.push((path, data));
    }
    let node = Node::start(&dir.0, false).await;
    for code in [
        "6488", "5274", "8299", "006201", "00679B", "00687B", "8349A",
    ] {
        let identity = format!("exchange=xTaI&ticker={code}&currency=TWD&type=Common%20Stock");
        for url in [
            format!("/api/v1/market/quote?{identity}"),
            format!("/api/v1/market/history?{identity}&tf=1D"),
            format!("/api/v1/market/history?{identity}&tf=1D&source=cache"),
            format!("/api/v1/market/close?provider=twse&mic=xtAi&ticker={code}&currency=TWD&type=Common%20Stock"),
            format!("/api/v1/market/close?provider=twse&mic=xTai&ticker={code}&reference=openfigi"),
            format!("/api/v1/candles?exchange=twse&ticker={code}&tf=1D&source=provider"),
            format!("/api/v1/candles?exchange=XTAI&ticker={code}&tf=1D&source=cache"),
        ] {
            let refused=expect(node.get(&url),StatusCode::BAD_REQUEST).await.text().await.unwrap();
            assert!(refused.starts_with("Venue conflict:"),"{url}: {refused}");
        }
    }
    let control = "exchange=xTaI&ticker=2330&currency=TWD&type=Common%20Stock";
    let provider = expect(
        node.get(&format!("/api/v1/market/quote?{control}")),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await
    .text()
    .await
    .unwrap();
    assert!(provider.contains("TWELVE_DATA_API_KEY"));
    let ok_cache = ok(node.get(&format!(
        "/api/v1/market/history?{control}&tf=1D&source=cache"
    )))
    .await;
    assert_eq!(ok_cache["source"], "local_cache");
    assert_eq!(ok_cache["listing"]["symbol"], "2330");
    assert_eq!(ok_cache["bars"][0]["close"], "1.20000001");
    // A lower-case venue still finds an existing correctly keyed uppercase-MIC
    // record; a lower-case security suffix is NOT silently rewritten to the
    // otherwise-conflicting, uppercase official security.
    let wrong_case="/api/v1/market/history?exchange=xtai&ticker=00679b&currency=TWD&type=ETF&tf=1D&source=cache";
    expect(node.get(wrong_case), StatusCode::NOT_FOUND).await;
    let etf_control = "/api/v1/market/quote?exchange=xTaI&ticker=0050&currency=TWD&type=ETF";
    let etf = expect(node.get(etf_control), StatusCode::SERVICE_UNAVAILABLE)
        .await
        .text()
        .await
        .unwrap();
    assert!(etf.contains("TWELVE_DATA_API_KEY"));
    for (p, b) in fixtures {
        assert_eq!(fs::read(p).unwrap(), b);
    }
}
