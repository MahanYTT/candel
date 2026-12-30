mod account_api;
mod account_pins;
mod bar_benchmarks;
mod directory_api;
mod market_api;
mod mcp;
mod operator;
mod persistence;
mod public_socket;
mod quote_api;
mod site;

// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use axum::{
    extract::{Query, Request, State},
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use candel_ai::{
    build_market_context, deterministic_structure_plan, AiProvider, ChartCopilot, CopilotRequest,
    EnvKeyStore, KeyStore, MarketCouncil, ProviderConfig, StrategyLab, StrategyLabConfig,
    StrategyLabReport,
};
use candel_auth::AccountManager;
use candel_backtest::{BacktestConfig, BacktestEngine, BacktestReport};
use candel_core::{Candle, ChartState, CommandBus, Symbol, Timeframe};
use candel_feed::{FeedEvent, MarketRouter};
use candel_script::{SandboxLimits, ScriptEngine, ScriptOutput};
use candel_store::LocalCandleStore;
use candel_stream::{
    pack_webgl2_viewport_instances, parse_exchange_ws_frame, WebGl2ViewportPackDto,
};
use candel_sync::{EncryptedSyncEnvelope, QuantHubPackage, QuantHubRegistry};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};

const MOBILE_HTML: &str = include_str!("../../candel-site/mobile/index.html");
const DOCS_HTML: &str = include_str!("../../candel-site/docs/index.html");
const MOBILE_MANIFEST: &str = include_str!("../../candel-site/mobile/manifest.webmanifest");

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DaemonRelayStore {
    /// Keyed by blinded `channel_id` (`ch_<20 hex>`). Daemon never knows passphrase or plaintext.
    channels: HashMap<String, Vec<EncryptedSyncEnvelope>>,
    #[serde(default)]
    channel_owners: HashMap<String, String>,
    emergency_kill_locked: bool,
    kill_lock_reason: String,
}
use tokio::sync::broadcast;
use tracing::info;

#[derive(Clone)]
struct AppState {
    public_feed: public_socket::Demand,
    socket_slots: Arc<tokio::sync::Semaphore>,
    feed_tx: broadcast::Sender<FeedEvent>,
    command_schema: Arc<serde_json::Value>,
    store: Arc<LocalCandleStore>,
    router: MarketRouter,
    copilot: ChartCopilot,
    council: MarketCouncil,
    accounts: AccountManager,
    auth_slots: Arc<tokio::sync::Semaphore>,
    pin_slots: Arc<tokio::sync::Semaphore>,
    mail_slots: Arc<tokio::sync::Semaphore>,
    directory_slots: Arc<tokio::sync::Semaphore>,
    recovery_requests: Arc<Mutex<account_api::RecoveryGate>>,
    relay: Option<Arc<Mutex<DaemonRelayStore>>>,
    quant_hub: Option<Arc<Mutex<QuantHubRegistry>>>,
    data_dir: PathBuf,
}

#[derive(Serialize)]
struct HealthResponse {
    service: &'static str,
    version: &'static str,
    status: &'static str,
    license: &'static str,
    author: &'static str,
    feed_subscribers: usize,
    capabilities: serde_json::Value,
}

#[derive(Serialize)]
struct ProviderInfo {
    id: &'static str,
    name: &'static str,
    default_model: &'static str,
    requires_api_key: bool,
    env_key_configured: bool,
}

#[derive(Deserialize)]
struct CandlesQuery {
    exchange: String,
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
    /// Historical cache is opt-in and explicitly labelled.
    source: Option<String>,
}

#[derive(Deserialize)]
struct AiAnalyzeRequest {
    exchange: String,
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
    prompt: String,
    /// Optional BYOK provider (`openai`, `anthropic`, `gemini`, `openrouter`, `ollama`).
    /// If omitted, runs the deterministic offline structure analyzer.
    provider: Option<AiProvider>,
    model: Option<String>,
    api_key: Option<String>,
    base_url: Option<String>,
    chart_image_png_base64: Option<String>,
    #[serde(default)]
    broadcast_commands: bool,
}

#[derive(Deserialize)]
struct ScriptRunRequest {
    exchange: String,
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
    source: String,
    #[serde(default)]
    limits: SandboxLimits,
}

#[derive(Deserialize)]
struct BacktestRunRequest {
    exchange: String,
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
    source: String,
    #[serde(default)]
    limits: SandboxLimits,
    #[serde(default)]
    config: BacktestConfig,
}

#[derive(Deserialize)]
struct StrategyLabRequest {
    exchange: String,
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    config: StrategyLabConfig,
}

fn analysis_limit(value: usize, min: usize, max: usize) -> Result<usize, (StatusCode, String)> {
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err((
            StatusCode::BAD_REQUEST,
            format!("limit must be {min} through {max}; no history was requested"),
        ))
    }
}

fn mcp_timeframe(args: &serde_json::Value) -> Option<Timeframe> {
    match args.get("tf") {
        None => parse_timeframe("15m"),
        Some(value) => value.as_str().and_then(parse_timeframe),
    }
}

fn default_tf() -> String {
    "15m".into()
}
fn default_limit() -> usize {
    250
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if operator::handle(std::env::args_os().skip(1))? {
        return Ok(());
    }
    serve()
}

#[tokio::main]
async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "candel_daemon=info,candel_feed=info,candel_ai=info".into()),
        )
        .init();

    let data_dir: PathBuf = std::env::var("CANDEL_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./candel_data"));
    let addr = listen_addr(
        std::env::var("CANDEL_BIND").ok().as_deref(),
        std::env::var("CANDEL_PORT").ok().as_deref(),
    )?;
    // Register the Unix service-manager termination handler before any client
    // can observe readiness, not after the first request.
    let shutdown = shutdown_signal()?;
    let store = Arc::new(LocalCandleStore::new(&data_dir)?);

    let (feed_tx, _) = broadcast::channel::<FeedEvent>(1024);

    // Single writer per directory. The descriptor remains alive through shutdown.
    let _owner = candel_store::atomic_file::try_lock(&data_dir.join("daemon-owner"))
        .map_err(|e| format!("cannot acquire daemon data directory: {e}"))?;
    let relay: Option<Arc<Mutex<DaemonRelayStore>>> =
        persistence::open_component(&data_dir.join("e2ee_relay_v3.json"));
    let quant_hub: Option<Arc<Mutex<QuantHubRegistry>>> =
        persistence::open_component::<QuantHubRegistry>(&data_dir.join("quant_hub_v3.json"))
            .filter(|m| {
                let ok = m
                    .lock()
                    .is_ok_and(|r| r.saved_ownership() != candel_sync::HubOwnership::Inconsistent);
                if !ok {
                    tracing::warn!(
                "package registry ownership is incomplete; original kept, registry disabled"
            );
                }
                ok
            });
    let accounts = AccountManager::server(data_dir.join("accounts_v1.json"));
    if accounts.check_storage().is_err() {
        tracing::warn!("account database unavailable; other local services remain available");
    }
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let public_feed = public_socket::Demand::new(std::env::var("CANDEL_UPSTREAM_SYMBOL").ok())?;
    let state = AppState {
        public_feed,
        pin_slots: Arc::new(tokio::sync::Semaphore::new(4)),
        socket_slots: Arc::new(tokio::sync::Semaphore::new(32)),
        feed_tx,
        command_schema: Arc::new(CommandBus::export_ai_tool_schema()),
        store,
        router: MarketRouter {
            // A self-hosted node owns its own reference cache. Independent nodes
            // and disposable integration tests never share a desktop user's cache.
            binance: Default::default(),
            coinbase: Default::default(),
            twse: Default::default(),
            twse_issuers: Default::default(),
            stocks: candel_feed::StocksFeed::with_reference_cache(Some(
                data_dir.join("market-directory-v1"),
            )),
        },
        copilot: ChartCopilot::new(),
        council: MarketCouncil::new(),
        accounts,
        auth_slots: Arc::new(tokio::sync::Semaphore::new(4)),
        mail_slots: Arc::new(tokio::sync::Semaphore::new(4)),
        directory_slots: Arc::new(tokio::sync::Semaphore::new(4)),
        recovery_requests: Default::default(),
        relay,
        quant_hub,
        data_dir: data_dir.clone(),
    };

    let app = Router::new()
        .merge(site::routes())
        .route("/health", get(health))
        .route("/api/v1/schema/commands", get(command_schema))
        .route("/api/v1/candles", get(get_candles))
        .route("/api/v1/search", get(search_listings))
        .route("/api/v1/market/history", get(market_api::history))
        .route("/api/v1/market/quote", get(quote_api::quote))
        .route("/api/v1/market/listings", get(directory_api::listings))
        .route("/api/v1/market/close", get(market_api::published_close))
        .route("/api/v1/ai/providers", get(list_ai_providers))
        .route("/api/v1/ai/analyze", post(ai_analyze))
        .route("/api/v1/script/run", post(run_script))
        .route("/api/v1/backtest/run", post(run_backtest))
        .route("/api/v1/ai/council", post(ai_council))
        .route("/api/v1/ai/strategy-lab", post(ai_strategy_lab))
        .route("/api/v1/auth/register", post(account_api::register))
        .route("/api/v1/auth/verify", post(account_api::verify))
        .route("/api/v1/auth/login", post(account_api::login))
        .route("/api/v1/auth/resend", post(account_api::resend))
        .route("/api/v1/auth/session", get(account_api::session))
        .route(
            "/api/v1/account/pins",
            get(account_pins::preview).put(account_pins::change).layer(
                axum::extract::DefaultBodyLimit::max(account_pins::MAX_BYTES),
            ),
        )
        .route(
            "/api/v1/auth/recovery/request",
            post(account_api::recovery_request),
        )
        .route(
            "/api/v1/auth/recovery/confirm",
            post(account_api::recovery_confirm),
        )
        .route("/api/v1/auth/logout", post(account_api::logout))
        .route("/api/v1/cluster/sweep", post(daemon_cluster_sweep))
        .route(
            "/api/v1/cluster/cube-sweep",
            post(bar_benchmarks::unavailable_cube),
        )
        .route("/api/v1/cluster/portfolio", post(daemon_cluster_portfolio))
        .route("/api/v1/lake/benchmark", post(unsupported_observations))
        .route("/api/v1/options/analyze", post(unsupported_observations))
        .route(
            "/api/v1/exec/simulate",
            post(bar_benchmarks::unavailable_execution),
        )
        .route(
            "/api/v1/research/bar-benchmarks",
            post(bar_benchmarks::observations)
                .layer(axum::extract::DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        .route("/api/v1/alpha/run", post(unsupported_observations))
        .route("/api/v1/macro/analyze", post(unsupported_observations))
        .route("/api/v1/fix/simulate", post(unsupported_observations))
        .route("/api/v1/stream/normalize", post(daemon_stream_normalize))
        .route(
            "/api/v1/stream/webgl2-pack",
            post(daemon_stream_webgl2_pack),
        )
        .route(
            "/api/v1/stream/intrabar-ticks",
            post(unsupported_observations),
        )
        .route("/api/v1/sync/push", post(daemon_sync_push))
        .route("/api/v1/sync/pull", post(daemon_sync_pull))
        .route(
            "/api/v1/hub/packages",
            get(daemon_hub_list).post(daemon_hub_publish),
        )
        .route("/api/v1/hub/publish", post(daemon_hub_publish))
        .route("/api/v1/mobile/status", get(daemon_mobile_status))
        .route("/api/v1/mobile/kill-switch", post(daemon_mobile_kill))
        .route("/mobile", get(serve_mobile_html))
        .route("/mobile/", get(serve_mobile_html))
        .route("/docs", get(serve_docs_html))
        .route("/docs/", get(serve_docs_html))
        .route("/mobile/manifest.webmanifest", get(serve_mobile_manifest))
        .route("/manifest.webmanifest", get(serve_mobile_manifest))
        .route("/mcp", post(mcp_handler))
        .route("/api/v1/ws", get(public_socket::ws))
        .layer(middleware::from_fn(cors_layer))
        .with_state(state);

    info!(
        "candel-daemon v{} listening on http://{} (data_dir={})",
        env!("CARGO_PKG_VERSION"),
        listener.local_addr()?,
        data_dir.display()
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;
    Ok(())
}

fn listen_addr(bind: Option<&str>, port: Option<&str>) -> Result<SocketAddr, String> {
    let addr: SocketAddr = if let Some(bind) = bind.filter(|s| !s.trim().is_empty()) {
        bind.parse()
            .map_err(|_| "CANDEL_BIND must be a loopback IP and port")?
    } else {
        SocketAddr::from((
            [127, 0, 0, 1],
            port.unwrap_or("8787")
                .parse::<u16>()
                .map_err(|_| "invalid CANDEL_PORT")?,
        ))
    };
    if !addr.ip().is_loopback() {
        return Err("this local daemon is not an authenticated public service; choose a loopback CANDEL_BIND".into());
    }
    Ok(addr)
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let account_store = state.accounts.clone();
    let accounts_ok = tokio::task::spawn_blocking(move || account_store.check_storage().is_ok())
        .await
        .unwrap_or(false);
    Json(HealthResponse {
        service: "candel-daemon",
        version: env!("CARGO_PKG_VERSION"),
        status: if accounts_ok && state.relay.is_some() && state.quant_hub.is_some() {
            "ok"
        } else {
            "degraded"
        },
        license: "AGPL-3.0-or-later",
        author: "MahanYTT",
        feed_subscribers: state.feed_tx.receiver_count(),
        capabilities: serde_json::json!({"market_history_v1":true,"market_search_v1":true,"market_listings_v1":true,
            "market_quote_v1":true,"market_quote_provider":"Twelve Data","market_close_v1":true,"market_close_sources":["twse"],"market_close_reference_sources":["openfigi"],
            "market_history_provider":"Twelve Data","market_history_asset_classes":["stock","etf"],
            "market_entitlement_checked":false,"broker_execution":false,"execution_simulation":false,"experimental_cube":false,"observed_bar_benchmarks_v1":true,"account_pins_v1":true,"account_sessions":true,"browser_cookie_sessions":true,"email_recovery_v1":true,
            "storage":{"accounts_available":accounts_ok,"relay_available":state.relay.is_some(),"registry_available":state.quant_hub.is_some()}}),
    })
}

async fn command_schema(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json((*state.command_schema).clone())
}

async fn list_ai_providers() -> Json<Vec<ProviderInfo>> {
    let ks = EnvKeyStore;
    let items = AiProvider::ALL
        .iter()
        .map(|&p| ProviderInfo {
            id: p.id(),
            name: p.display_name(),
            default_model: p.default_model(),
            requires_api_key: p.requires_api_key(),
            env_key_configured: ks.get_key(p).is_some(),
        })
        .collect();
    Json(items)
}

fn provider_error(error: candel_feed::FeedError) -> (StatusCode, String) {
    use candel_feed::FeedError::*;
    let code = match &error {
        InvalidQuery(_) | UnsupportedTimeframe(_) => StatusCode::BAD_REQUEST,
        NoData(_) => StatusCode::NOT_FOUND,
        // Missing volume is a valid price-only provider response, not a bad
        // gateway. An OHLCV-only consumer cannot use it, but a price view can.
        MissingVolume => StatusCode::UNPROCESSABLE_ENTITY,
        CredentialsChanged => StatusCode::CONFLICT,
        MissingKey | SecRestricted | Forbidden(_) | Authentication(_) | Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        ReferenceRetry {
            rate_limited: true, ..
        }
        | RateLimited(_)
        | Cooldown { .. }
        | Busy(_) => StatusCode::TOO_MANY_REQUESTS,
        ReferenceRetry {
            rate_limited: false,
            ..
        } => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::BAD_GATEWAY,
    };
    // reqwest errors may carry a provider URL containing a query-string key.
    let msg = match &error {
        Http(_) => "market provider request failed".to_owned(),
        _ => error.to_string(),
    };
    (code, msg)
}

// Typeahead may fold case for discovery, but once selected a stock's vendor
// ticker is an identifier. In particular 1AAPLm and 1AAPLM are not aliases.
// Retain legacy lowercase-input support for the two fixed crypto adapters.
fn listed_symbol(exchange: &str, ticker: &str) -> Symbol {
    // ISO market codes are ASCII identifiers. Security tickers and units are
    // case-sensitive provider identities and must never be folded with them.
    Symbol::new(exchange.to_ascii_uppercase(), ticker)
}

fn compatibility_symbol(exchange: &str, ticker: &str) -> Symbol {
    let exchange = exchange.trim().to_ascii_uppercase();
    let ticker = ticker.trim();
    if matches!(exchange.as_str(), "COINBASE" | "BINANCE") {
        Symbol::new(exchange, ticker.to_ascii_uppercase())
    } else {
        Symbol::new(exchange, ticker)
    }
}

/// A conflicting recorded venue is not an entitlement/availability failure.
/// Refuse before touching an old cache, credentials, or an external provider.
fn qualify_taiwan_venue(symbol: &Symbol) -> Result<(), (StatusCode, String)> {
    candel_feed::guard_taiwan_venue(&symbol.exchange, &symbol.ticker).map_err(|error| match error {
        candel_feed::FeedError::InvalidQuery(detail) => {
            (StatusCode::BAD_REQUEST, detail.to_owned())
        }
        other => provider_error(other),
    })
}

async fn fetch_provider(
    state: &AppState,
    symbol: &Symbol,
    tf: Timeframe,
    limit: usize,
) -> Result<(candel_feed::LoadedSeries, bool), (StatusCode, String)> {
    qualify_taiwan_venue(symbol)?;
    let loaded = state
        .router
        .fetch_candles(symbol, tf, limit)
        .await
        .map_err(provider_error)?;
    if loaded.symbol != *symbol || loaded.candles.is_empty() {
        return Err((
            StatusCode::BAD_GATEWAY,
            "provider did not return this listing; history withheld".into(),
        ));
    }
    // Caching is optional; do not throw away verified provider results on a
    // full disk, and do not claim they are saved when the write failed.
    if loaded.asset_class.is_equity() {
        // The bare compatibility route cannot bind currency metadata to a
        // bare candle file. Use /market/history for exact offline stock data.
        return Ok((loaded, false));
    }
    let store = state.store.clone();
    let key = symbol.clone();
    let bars = loaded.candles.clone();
    let saved = tokio::task::spawn_blocking(move || store.upsert(&key, tf, &bars))
        .await
        .is_ok_and(|r| r.is_ok());
    if !saved {
        tracing::warn!("fetched market history could not be cached");
    }
    Ok((loaded, saved))
}

async fn fetch_or_load_candles(
    state: &AppState,
    symbol: &Symbol,
    tf: Timeframe,
    limit: usize,
) -> Result<Vec<Candle>, (StatusCode, String)> {
    // All analytics and MCP calls obtain a new provider answer. Only the
    // explicit local-cache HTTP mode can return saved data.
    fetch_provider(state, symbol, tf, limit)
        .await
        .map(|(v, _)| v.candles)
}

async fn get_candles(
    State(state): State<AppState>,
    Query(q): Query<CandlesQuery>,
) -> Result<Response, (StatusCode, String)> {
    let tf =
        parse_timeframe(&q.tf).ok_or((StatusCode::BAD_REQUEST, "unsupported timeframe".into()))?;
    let symbol = compatibility_symbol(&q.exchange, &q.ticker);
    if !(1..=2000).contains(&q.limit) {
        return Err((
            StatusCode::BAD_REQUEST,
            "limit must be 1 through 2000".into(),
        ));
    }
    let limit = q.limit;
    let (bars, source, cache) = match q.source.as_deref().unwrap_or("provider") {
        "provider" => {
            let (loaded, saved) = fetch_provider(&state, &symbol, tf, limit).await?;
            (
                loaded.candles,
                loaded.source_label,
                if saved { "saved" } else { "not-saved" },
            )
        }
        "cache" => {
            qualify_taiwan_venue(&symbol)?;
            // LOCAL names belong to user imports. Even if a caller previously
            // stored a matching candle file, it is not verified provider data.
            if symbol.exchange == "LOCAL" {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "local files are not provider history; reopen the selected file".into(),
                ));
            }
            if candel_feed::classify_symbol(&symbol).is_equity() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "use /api/v1/market/history with source=cache and the exact stock currency"
                        .into(),
                ));
            }
            let store = state.store.clone();
            let bars = tokio::task::spawn_blocking(move || store.load_recent(&symbol, tf, limit))
                .await
                .map_err(|_| {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "cache read interrupted".into(),
                    )
                })?
                .map_err(|_| {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "saved history is unreadable".into(),
                    )
                })?;
            if bars.is_empty() {
                return Err((
                    StatusCode::NOT_FOUND,
                    "no saved provider history for this listing and interval".into(),
                ));
            }
            (
                bars,
                "Saved provider history (not refreshed)".to_owned(),
                "offline",
            )
        }
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                "source must be provider or cache".into(),
            ))
        }
    };
    let asof = bars
        .last()
        .expect("nonempty provider/cache result")
        .timestamp_ns;
    let mut response = Json(bars).into_response();
    let h = response.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    h.insert("x-candel-as-of-ns", header::HeaderValue::from(asof));
    h.insert("x-candel-cache", header::HeaderValue::from_static(cache));
    // HTTP response headers must be ASCII; preserve authentic text as far as
    // the transport permits rather than inventing a venue or currency.
    let source = source
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>();
    if let Ok(v) = header::HeaderValue::from_str(&source) {
        h.insert("x-candel-source", v);
    }
    Ok(response)
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    #[serde(default = "default_search_limit")]
    limit: usize,
}
fn default_search_limit() -> usize {
    30
}
async fn search_listings(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if !(1..=120).contains(&q.limit) {
        return Err((
            StatusCode::BAD_REQUEST,
            "limit must be 1 through 120".into(),
        ));
    }
    let mut discovery = state
        .router
        .discover(q.q.trim())
        .await
        .map_err(provider_error)?;
    let truncated = discovery.truncated || discovery.hits.len() > q.limit;
    discovery.hits.truncate(q.limit);
    // No claim of global completeness: a name lookup is a provider result
    // window, distinct from an authoritative full exchange inventory.
    Ok(Json(
        serde_json::json!({"matches":discovery.hits,"coverage":"provider_results","complete":false,
        "scope":discovery.scope,"indexed":discovery.indexed,"source_rows":discovery.source_rows,"truncated":truncated,"warning":discovery.warning}),
    ))
}

async fn ai_analyze(
    State(state): State<AppState>,
    Json(req): Json<AiAnalyzeRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if req.broadcast_commands {
        return Err((StatusCode::BAD_REQUEST,"private chart commands are returned only to this request; apply them in this chart, not a shared socket".into()));
    }
    if req.prompt.trim().is_empty() || req.prompt.len() > 8192 {
        return Err((
            StatusCode::BAD_REQUEST,
            "use a chart request of 1 through 8192 UTF-8 bytes".into(),
        ));
    }
    if req.base_url.is_some() {
        return Err((
            StatusCode::BAD_REQUEST,
            "custom provider URLs are not accepted by the daemon".into(),
        ));
    }
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = compatibility_symbol(&req.exchange, &req.ticker);
    let limit = analysis_limit(req.limit, 30, 1000)?;
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;

    let chart_state = ChartState {
        symbol,
        timeframe: tf,
        ..Default::default()
    };
    let ctx = build_market_context(&chart_state, &candles, 80, req.chart_image_png_base64);

    let mode = if req.provider.is_some() {
        "language_model"
    } else {
        "deterministic_rules"
    };
    let plan = match req.provider {
        Some(provider) => {
            let api_key = req.api_key.or_else(|| EnvKeyStore.get_key(provider));
            let mut cfg = ProviderConfig::new(provider, api_key);
            if let Some(m) = req.model.filter(|s| !s.trim().is_empty()) {
                cfg.model = m;
            }

            let copilot_req = CopilotRequest {
                prompt: req.prompt,
                context: ctx,
                provider_config: cfg,
            };
            state
                .copilot
                .run(&copilot_req)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?
        }
        None => deterministic_structure_plan(&ctx, &req.prompt),
    };

    let mut out = serde_json::to_value(plan).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "cannot encode plan".into(),
        )
    })?;
    out["analysis_mode"] = mode.into();
    Ok(Json(out))
}

fn parse_timeframe(raw: &str) -> Option<Timeframe> {
    match raw {
        "1s" => Some(Timeframe::Seconds(1)),
        "1m" => Some(Timeframe::Minutes(1)),
        "5m" => Some(Timeframe::Minutes(5)),
        "15m" => Some(Timeframe::Minutes(15)),
        "30m" => Some(Timeframe::Minutes(30)),
        "45m" => Some(Timeframe::Minutes(45)),
        "1h" | "1H" => Some(Timeframe::Hours(1)),
        "4h" | "4H" => Some(Timeframe::Hours(4)),
        "2h" | "2H" => Some(Timeframe::Hours(2)),
        "8h" | "8H" => Some(Timeframe::Hours(8)),
        "1M" | "1month" => Some(Timeframe::Months(1)),
        "1D" | "1d" => Some(Timeframe::Days(1)),
        "1W" | "1w" => Some(Timeframe::Weeks(1)),
        _ => None,
    }
}

async fn run_script(
    State(state): State<AppState>,
    Json(req): Json<ScriptRunRequest>,
) -> Result<Json<ScriptOutput>, (StatusCode, String)> {
    if req.source.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "nonempty strategy source required; no history was requested".into(),
        ));
    }
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = compatibility_symbol(&req.exchange, &req.ticker);
    let limit = analysis_limit(req.limit, 20, 2000)?;
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    let engine = ScriptEngine::new(req.limits);
    let output = engine
        .run(&req.source, &candles)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(output))
}

async fn run_backtest(
    State(state): State<AppState>,
    Json(req): Json<BacktestRunRequest>,
) -> Result<Json<BacktestReport>, (StatusCode, String)> {
    if req.source.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "nonempty strategy source required; no history was requested".into(),
        ));
    }
    req.config
        .validate()
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = compatibility_symbol(&req.exchange, &req.ticker);
    let limit = analysis_limit(req.limit, 30, 2000)?;
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    let report = BacktestEngine::run_script(&candles, &req.source, req.limits, &req.config)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(report))
}

async fn ai_council(
    State(state): State<AppState>,
    Json(req): Json<AiAnalyzeRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if req.broadcast_commands {
        return Err((StatusCode::BAD_REQUEST,"private chart commands are returned only to this request; apply them in this chart, not a shared socket".into()));
    }
    if req.prompt.trim().is_empty() || req.prompt.len() > 8192 {
        return Err((
            StatusCode::BAD_REQUEST,
            "use a chart request of 1 through 8192 UTF-8 bytes".into(),
        ));
    }
    if req.provider.is_some() || req.base_url.is_some() {
        return Err((StatusCode::NOT_IMPLEMENTED,"provider council result provenance is unavailable; use individual /ai/analyze or deterministic council without a provider".into()));
    }
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = compatibility_symbol(&req.exchange, &req.ticker);
    let limit = analysis_limit(req.limit, 40, 1000)?;
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    let chart_state = ChartState {
        symbol,
        timeframe: tf,
        ..Default::default()
    };
    let ctx = build_market_context(&chart_state, &candles, 80, req.chart_image_png_base64);

    let verdict = state.council.convene(&ctx, &req.prompt, None).await;

    let mut out = serde_json::to_value(verdict).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "cannot encode council".into(),
        )
    })?;
    out["analysis_mode"] = "deterministic_rules".into();
    out["model_calls"] = 0.into();
    Ok(Json(out))
}

async fn ai_strategy_lab(
    State(state): State<AppState>,
    Json(req): Json<StrategyLabRequest>,
) -> Result<Json<StrategyLabReport>, (StatusCode, String)> {
    req.config
        .validate()
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = compatibility_symbol(&req.exchange, &req.ticker);
    let limit = analysis_limit(req.limit, 60, 2000)?;
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    Ok(Json(StrategyLab::evolve(&candles, &req.config)))
}

async fn mcp_handler(
    State(state): State<AppState>,
    Json(req): Json<mcp::McpRequest>,
) -> Json<mcp::McpResponse> {
    let id = req.id.unwrap_or(serde_json::Value::Null);
    match req.method.as_str() {
        "initialize" => Json(mcp::McpResponse::ok(id, mcp::server_capabilities())),
        "tools/list" => Json(mcp::McpResponse::ok(id, mcp::tool_definitions())),
        "tools/call" => {
            let name = req
                .params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let args = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            if matches!(
                name,
                "candel_council_convene" | "candel_strategy_lab" | "candel_run_backtest"
            ) && ["exchange", "ticker"].iter().any(|k| {
                args.get(k)
                    .and_then(|v| v.as_str())
                    .is_none_or(|s| s.trim().is_empty())
            }) {
                return Json(mcp::McpResponse::err(
                    id,
                    -32602,
                    "explicit exchange and ticker required",
                ));
            }
            if name == "candel_council_convene"
                && args
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .is_none_or(|s| s.trim().is_empty())
            {
                return Json(mcp::McpResponse::err(
                    id,
                    -32602,
                    "nonempty prompt required",
                ));
            }
            if name == "candel_run_backtest"
                && args
                    .get("source")
                    .and_then(|v| v.as_str())
                    .is_none_or(|s| s.trim().is_empty())
            {
                return Json(mcp::McpResponse::err(
                    id,
                    -32602,
                    "nonempty strategy source required",
                ));
            }
            match name {
                "candel_get_command_schema" => Json(mcp::McpResponse::ok(
                    id,
                    serde_json::json!({
                        "content": [{ "type": "text", "text": state.command_schema.to_string() }]
                    }),
                )),
                "candel_council_convene" => {
                    let exchange = args
                        .get("exchange")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let ticker = args
                        .get("ticker")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let prompt = args
                        .get("prompt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Evaluate structure and risk");
                    let Some(tf) = mcp_timeframe(&args) else {
                        return Json(mcp::McpResponse::err(id, -32602, "invalid timeframe"));
                    };
                    let symbol = compatibility_symbol(exchange, ticker);
                    match fetch_or_load_candles(&state, &symbol, tf, 150).await {
                        Ok(candles) => {
                            let ctx = build_market_context(
                                &ChartState {
                                    symbol,
                                    timeframe: tf,
                                    ..Default::default()
                                },
                                &candles,
                                80,
                                None,
                            );
                            let verdict = state.council.convene(&ctx, prompt, None).await;
                            let text = serde_json::json!({"analysis_mode":"deterministic_rules","model_calls":0,"report":verdict}).to_string();
                            Json(mcp::McpResponse::ok(
                                id,
                                serde_json::json!({ "content": [{ "type": "text", "text": text }] }),
                            ))
                        }
                        Err((_, e)) => Json(mcp::McpResponse::err(id, -32000, e)),
                    }
                }
                "candel_strategy_lab" => {
                    let exchange = args
                        .get("exchange")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let ticker = args
                        .get("ticker")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let limit = match args.get("limit") {
                        None => 300,
                        Some(value) => match value.as_u64().and_then(|v| usize::try_from(v).ok()) {
                            Some(v @ 60..=1500) => v,
                            _ => return Json(mcp::McpResponse::err(id,-32602,"limit must be an integer from 60 through 1500; no history was requested")),
                        },
                    };
                    let Some(tf) = mcp_timeframe(&args) else {
                        return Json(mcp::McpResponse::err(id, -32602, "invalid timeframe"));
                    };
                    let symbol = compatibility_symbol(exchange, ticker);
                    match fetch_or_load_candles(&state, &symbol, tf, limit).await {
                        Ok(candles) => {
                            let rep = StrategyLab::evolve(&candles, &StrategyLabConfig::default());
                            let text = serde_json::to_string_pretty(&rep).unwrap_or_default();
                            Json(mcp::McpResponse::ok(
                                id,
                                serde_json::json!({ "content": [{ "type": "text", "text": text }] }),
                            ))
                        }
                        Err((_, e)) => Json(mcp::McpResponse::err(id, -32000, e)),
                    }
                }
                "candel_run_backtest" => {
                    let exchange = args
                        .get("exchange")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let ticker = args
                        .get("ticker")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let source = args.get("source").and_then(|v| v.as_str()).unwrap_or("");
                    let Some(tf) = mcp_timeframe(&args) else {
                        return Json(mcp::McpResponse::err(id, -32602, "invalid timeframe"));
                    };
                    let symbol = compatibility_symbol(exchange, ticker);
                    match fetch_or_load_candles(&state, &symbol, tf, 300).await {
                        Ok(candles) => match BacktestEngine::run_script(
                            &candles,
                            source,
                            SandboxLimits::default(),
                            &BacktestConfig::default(),
                        ) {
                            Ok(rep) => {
                                let text = serde_json::to_string_pretty(&rep).unwrap_or_default();
                                Json(mcp::McpResponse::ok(
                                    id,
                                    serde_json::json!({ "content": [{ "type": "text", "text": text }] }),
                                ))
                            }
                            Err(e) => Json(mcp::McpResponse::err(id, -32000, e.to_string())),
                        },
                        Err((_, e)) => Json(mcp::McpResponse::err(id, -32000, e)),
                    }
                }
                other => Json(mcp::McpResponse::err(
                    id,
                    -32601,
                    format!("unknown MCP tool: {other}"),
                )),
            }
        }
        other => Json(mcp::McpResponse::err(
            id,
            -32601,
            format!("unsupported MCP method: {other}"),
        )),
    }
}

fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = ()>> {
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    Ok(async move {
        #[cfg(unix)]
        tokio::select! {
            _=tokio::signal::ctrl_c()=>{},
            _=terminate.recv()=>{},
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
        info!("candel-daemon draining active HTTP requests before shutdown");
    })
}

#[derive(Deserialize)]
struct DaemonClusterSweepReq {
    candles: Vec<Candle>,
    request: candel_backtest::ParameterSweepRequest,
}

async fn daemon_cluster_sweep(
    Json(req): Json<DaemonClusterSweepReq>,
) -> Result<Json<candel_backtest::ParameterSweepReport>, (StatusCode, String)> {
    let mut report = candel_backtest::run_parameter_sweep(&req.candles, &req.request, None)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    report.execution_backend = format!("lan-daemon-rayon ({} threads)", report.worker_threads);
    Ok(Json(report))
}

#[derive(Deserialize)]
struct DaemonClusterPortfolioReq {
    assets: Vec<candel_backtest::PortfolioAssetSeries>,
    script_source: String,
    #[serde(default)]
    config: candel_backtest::PortfolioBacktestConfig,
}

async fn daemon_cluster_portfolio(
    Json(req): Json<DaemonClusterPortfolioReq>,
) -> Result<Json<candel_backtest::PortfolioBacktestReport>, (StatusCode, String)> {
    let report =
        candel_backtest::run_portfolio_backtest(&req.assets, &req.script_source, &req.config)
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(report))
}

// The daemon serves its own local web clients. Do not opt arbitrary websites
// into reads or writes on a running user's localhost service.
fn local_authority(value: &str) -> bool {
    let Ok(a) = value.parse::<axum::http::uri::Authority>() else {
        return false;
    };
    let host = a.host().trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}
fn allowed_request_origin(host: Option<&str>, origin: Option<&str>) -> bool {
    let Some(host) = host.filter(|h| local_authority(h)) else {
        return false;
    };
    let Some(origin) = origin else { return true };
    let Ok(uri) = origin.parse::<axum::http::Uri>() else {
        return false;
    };
    matches!(uri.scheme_str(), Some("http" | "https"))
        && uri
            .authority()
            .is_some_and(|o| o.as_str().eq_ignore_ascii_case(host))
        && uri.path_and_query().is_none_or(|p| p.as_str() == "/")
}
async fn cors_layer(req: Request, next: Next) -> Response {
    let h = req.headers();
    let origin = h.get(header::ORIGIN).map(|v| v.to_str().unwrap_or(""));
    let cookie_mutation = req.method() != Method::GET
        && req.method() != Method::HEAD
        && req.method() != Method::OPTIONS
        && (h.contains_key(header::COOKIE)
            || h.get("x-candel-session").is_some_and(|v| v == "cookie"));
    let cross_site = h.get("sec-fetch-site").is_some_and(|v| v == "cross-site");
    if (cookie_mutation && origin.is_none())
        || cross_site
        || !allowed_request_origin(h.get(header::HOST).and_then(|v| v.to_str().ok()), origin)
    {
        return (
            StatusCode::FORBIDDEN,
            "only this daemon's local origin is allowed",
        )
            .into_response();
    }
    if req.method() == Method::OPTIONS {
        return StatusCode::NO_CONTENT.into_response();
    }
    let mut res = next.run(req).await;
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    res
}

async fn serve_mobile_html() -> Response {
    site::document(MOBILE_HTML)
}

async fn serve_mobile_manifest() -> Response {
    (
        [(
            header::CONTENT_TYPE,
            "application/manifest+json; charset=utf-8",
        )],
        MOBILE_MANIFEST,
    )
        .into_response()
}

#[derive(Serialize)]
struct SyncRelayPushResp {
    stored: bool,
    changed: bool,
    channel_id: String,
    envelopes_in_channel: usize,
}

fn valid_channel_id(channel: &str) -> bool {
    channel.len() == 23
        && channel
            .strip_prefix("ch_")
            .is_some_and(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A missing owner in an old relay is not transferable ownership. Conversely
/// an ownership record without its data must not become an acknowledged empty
/// workspace or be claimed by the next writer.
fn channel_exists_for(
    relay: &DaemonRelayStore,
    channel: &str,
    owner: &str,
) -> Result<bool, persistence::ApiError> {
    match (relay.channels.contains_key(channel),relay.channel_owners.get(channel)) {
        (false,None)=>Ok(false),
        (true,Some(saved)) if saved==owner=>Ok(true),
        (false,Some(saved)) if saved==owner=>Err((StatusCode::SERVICE_UNAVAILABLE,"saved relay channel data is incomplete; original retained".into())),
        _=>Err((StatusCode::FORBIDDEN,"channel unavailable to this account; ownerless files are preserved for offline recovery".into()))
    }
}

async fn daemon_sync_push(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(env): Json<EncryptedSyncEnvelope>,
) -> Result<Json<SyncRelayPushResp>, (StatusCode, String)> {
    if !valid_channel_id(&env.channel_id) || env.ciphertext_b64.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid blinded XChaCha20-Poly1305 sync envelope".into(),
        ));
    }
    let (owner, _) = account_api::who(&state, &headers).await?;
    let owner = owner.id.to_string();
    let sender = &env.sender_device_id;
    if sender.is_empty()
        || sender.len() > 128
        || env.ciphertext_b64.len() > 256 * 1024
        || env.nonce_b64.len() > 128
        || env.tag_b64.len() > 128
        || env.cipher.len() > 128
        || env.payload_bytes > 192 * 1024
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "sync envelope exceeds supported bounds".into(),
        ));
    }
    tokio::task::spawn_blocking(move || {
        let mut store=persistence::require(&state.relay)?.lock()
            .map_err(|_|(StatusCode::SERVICE_UNAVAILABLE,"relay state unavailable".to_string()))?;
        let ch=env.channel_id.clone();
        let exists=channel_exists_for(&store,&ch,&owner)?;
        let ack=|changed:bool,count:usize| Json(SyncRelayPushResp{
            stored:true,changed,channel_id:ch.clone(),envelopes_in_channel:count});
        let rows=store.channels.get(&ch).map(Vec::as_slice).unwrap_or_default();
        let prior=rows.iter().position(|v|v.sender_device_id==env.sender_device_id);
        if let Some(i)=prior {
            let current=&rows[i];
            if current==&env {
                // Already durably acknowledged: don't clone, re-encode or write the database.
                return Ok(ack(false,rows.len()));
            }
            if env.lamport_clock<=current.lamport_clock {
                return Err((StatusCode::CONFLICT,
                    "an equal or newer sender revision is already stored; pull and reconcile before saving".into()));
            }
        } else if rows.len()>=16 || (!exists && store.channels.len()>=256) {
            return Err((StatusCode::INSUFFICIENT_STORAGE,"relay channel or device limit reached".into()));
        }
        persistence::stage_and_save(&mut *store,&state.data_dir.join("e2ee_relay_v3.json"),|relay|{
            relay.channel_owners.insert(ch.clone(),owner);
            let rows=relay.channels.entry(ch.clone()).or_default();
            if let Some(i)=prior {rows[i]=env;}else{rows.push(env);}
            Ok(ack(true,rows.len()))
        })
    }).await.map_err(|_|(StatusCode::SERVICE_UNAVAILABLE,"relay update interrupted".into()))?
}

#[derive(Deserialize)]
struct SyncRelayPullReq {
    channel_id: String,
}

#[derive(Serialize)]
struct SyncRelayPullResp {
    exists: bool,
    channel_id: String,
    envelopes: Vec<EncryptedSyncEnvelope>,
}

async fn daemon_sync_pull(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<SyncRelayPullReq>,
) -> Result<Json<SyncRelayPullResp>, (StatusCode, String)> {
    let (owner, _) = account_api::who(&state, &headers).await?;
    let owner = owner.id.to_string();
    let channel = req.channel_id.trim();
    if !valid_channel_id(channel) {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid relay channel identifier".into(),
        ));
    }
    let (exists, envelopes) = {
        let guard = persistence::require(&state.relay)?.lock().map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "relay state unavailable".to_string(),
            )
        })?;
        let exists = channel_exists_for(&guard, channel, &owner)?;
        (
            exists,
            guard.channels.get(channel).cloned().unwrap_or_default(),
        )
    };
    Ok(Json(SyncRelayPullResp {
        exists,
        channel_id: channel.to_owned(),
        envelopes,
    }))
}

async fn daemon_hub_list(
    State(state): State<AppState>,
) -> Result<Json<Vec<QuantHubPackage>>, (StatusCode, String)> {
    let guard = persistence::require(&state.quant_hub)?
        .lock()
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "hub mutex".into()))?;
    Ok(Json(guard.list()))
}

async fn daemon_hub_publish(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(mut pkg): Json<QuantHubPackage>,
) -> Result<Json<QuantHubPackage>, (StatusCode, String)> {
    let (user, _) = account_api::who(&state, &headers).await?;
    pkg.author = user.handle;
    let owner = user.id.to_string();
    tokio::task::spawn_blocking(move || {
        persistence::commit(
            persistence::require(&state.quant_hub)?,
            &state.data_dir.join("quant_hub_v3.json"),
            |registry| {
                registry
                    .publish_owned(&owner, pkg)
                    .map(Json)
                    .map_err(|e| (StatusCode::BAD_REQUEST, e))
            },
        )
    })
    .await
    .map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "registry update interrupted".into(),
        )
    })?
}

async fn daemon_mobile_status(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let owner = if account_api::has_session_credentials(&headers) {
        Some(account_api::who(&state, &headers).await?.0.id.to_string())
    } else {
        None
    };
    let (scope, count) = match (owner.as_deref(), state.relay.as_deref()) {
        (_, None) => ("unavailable", None),
        (None, Some(_)) => ("sign_in_for_account_count", None),
        (Some(owner), Some(component)) => {
            let relay = component.lock().map_err(|_| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "relay state unavailable".to_string(),
                )
            })?;
            let mut count = 0usize;
            let complete = relay
                .channel_owners
                .iter()
                .filter(|(_, saved)| saved.as_str() == owner)
                .all(|(channel, _)| {
                    count += 1;
                    relay.channels.contains_key(channel)
                });
            if complete {
                ("this_verified_account", Some(count))
            } else {
                ("this_account_storage_incomplete", None)
            }
        }
    };
    Ok(Json(serde_json::json!({
        "service":"candel-daemon","version":env!("CARGO_PKG_VERSION"),
        "account_mode":"unconnected","account_connected":false,"broker_controls_available":false,
        "equity":null,"unrealized_pnl":null,"realized_pnl":null,"positions":null,"alerts":null,
        "relay_available":state.relay.is_some(),"relay_channels":count,"relay_scope":scope,
        "emergency_kill_locked":null,"kill_lock_reason":null,
    })))
}

async fn daemon_mobile_kill() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "ok":false,"code":"broker_control_unavailable",
            "message":"No broker execution connection. No orders were cancelled and no positions were closed."
        })),
    )
}

async fn unsupported_observations() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(serde_json::json!({
            "ok":false,"code":"required_data_source_unavailable",
            "message":"This endpoint has no verified source for the requested observations. No data or executions were simulated."
        })),
    )
}

#[derive(Deserialize)]
struct DaemonWsFrameReq {
    raw_json: String,
}

async fn daemon_stream_normalize(
    Json(req): Json<DaemonWsFrameReq>,
) -> Result<Response, (StatusCode, String)> {
    let ticks = parse_exchange_ws_frame(&req.raw_json).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok((
        [
            ("x-candel-input-source", "caller-supplied-frame"),
            ("x-candel-live", "false"),
        ],
        Json(ticks),
    )
        .into_response())
}

#[derive(Deserialize)]
struct DaemonWebGlPackReq {
    candles: Vec<Candle>,
    #[serde(default)]
    start_idx: usize,
    end_idx: Option<usize>,
    #[serde(default = "default_max_gpu_instances")]
    max_gpu_instances: usize,
}

fn default_max_gpu_instances() -> usize {
    4096
}

async fn daemon_stream_webgl2_pack(
    Json(req): Json<DaemonWebGlPackReq>,
) -> Json<WebGl2ViewportPackDto> {
    let end = req.end_idx.unwrap_or(req.candles.len());
    Json(pack_webgl2_viewport_instances(
        &req.candles,
        req.start_idx,
        end,
        req.max_gpu_instances,
    ))
}

async fn serve_docs_html() -> Response {
    site::document(DOCS_HTML)
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;
    #[test]
    fn absence_of_volume_is_not_an_upstream_failure() {
        use candel_feed::FeedError;
        assert_eq!(
            provider_error(FeedError::MissingVolume).0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            provider_error(FeedError::CredentialsChanged).0,
            StatusCode::CONFLICT
        );
    }

    #[test]
    fn stock_ticker_spelling_is_exact_but_known_spot_venues_keep_their_legacy_input() {
        assert_eq!(
            compatibility_symbol(" bCxE ", " 1AAPLm "),
            Symbol::new("BCXE", "1AAPLm")
        );
        assert_ne!(
            compatibility_symbol("BCXE", "1AAPLM"),
            compatibility_symbol("BCXE", "1AAPLm")
        );
        assert_eq!(
            compatibility_symbol("coinbase", "btc-usd"),
            Symbol::new("COINBASE", "BTC-USD")
        );
        assert_eq!(
            compatibility_symbol("binance", "btcusdt"),
            Symbol::new("BINANCE", "BTCUSDT")
        );
    }
}
