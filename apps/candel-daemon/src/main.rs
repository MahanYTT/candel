mod mcp;

// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use candel_ai::{
    build_market_context, deterministic_structure_plan, AiProvider, ChartCopilot, CopilotPlan,
    CopilotRequest, CouncilVerdict, EnvKeyStore, KeyStore, MarketCouncil, ProviderConfig,
    StrategyLab, StrategyLabConfig, StrategyLabReport,
};
use candel_auth::{send_mailcow_verification_email, AccountManager, AuthError, PublicUserProfile};
use candel_backtest::{BacktestConfig, BacktestEngine, BacktestReport};
use candel_core::{Candle, ChartState, CommandBus, Symbol, Timeframe};
use candel_feed::{BinanceFeed, FeedEvent, MarketRouter};
use candel_script::{SandboxLimits, ScriptEngine, ScriptOutput};
use candel_store::LocalCandleStore;
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::sync::broadcast;
use tracing::info;

#[derive(Clone)]
struct AppState {
    cmd_tx: broadcast::Sender<String>,
    feed_tx: broadcast::Sender<FeedEvent>,
    command_schema: Arc<serde_json::Value>,
    store: Arc<LocalCandleStore>,
    router: MarketRouter,
    copilot: ChartCopilot,
    council: MarketCouncil,
    accounts: AccountManager,
}

#[derive(Serialize)]
struct HealthResponse {
    service: &'static str,
    version: &'static str,
    status: &'static str,
    license: &'static str,
    author: &'static str,
    feed_subscribers: usize,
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
    #[serde(default = "default_exchange")]
    exchange: String,
    #[serde(default = "default_ticker")]
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

#[derive(Deserialize)]
struct AiAnalyzeRequest {
    #[serde(default = "default_exchange")]
    exchange: String,
    #[serde(default = "default_ticker")]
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
    #[serde(default = "default_true")]
    broadcast_commands: bool,
}

#[derive(Deserialize)]
struct ScriptRunRequest {
    #[serde(default = "default_exchange")]
    exchange: String,
    #[serde(default = "default_ticker")]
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
    #[serde(default = "default_exchange")]
    exchange: String,
    #[serde(default = "default_ticker")]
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
    #[serde(default = "default_exchange")]
    exchange: String,
    #[serde(default = "default_ticker")]
    ticker: String,
    #[serde(default = "default_tf")]
    tf: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    config: StrategyLabConfig,
}

fn default_exchange() -> String {
    "BINANCE".into()
}
fn default_ticker() -> String {
    "BTCUSDT".into()
}
fn default_tf() -> String {
    "15m".into()
}
fn default_limit() -> usize {
    250
}
fn default_true() -> bool {
    true
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "candel_daemon=info,candel_feed=info,candel_ai=info".into()),
        )
        .init();

    let data_dir: PathBuf = std::env::var("CANDEL_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./candel_data"));
    let store = Arc::new(LocalCandleStore::new(&data_dir).expect("failed to init local store"));

    let (cmd_tx, _cmd_rx) = broadcast::channel::<String>(256);
    let (feed_tx, _feed_rx) = broadcast::channel::<FeedEvent>(1024);

    // Optional shared upstream symbol stream on startup (e.g. CANDEL_UPSTREAM_SYMBOL=BTCUSDT)
    if let Some(symbol) = std::env::var("CANDEL_UPSTREAM_SYMBOL")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        let tx_clone = feed_tx.clone();
        tokio::spawn(async move {
            BinanceFeed::stream_trades(symbol, tx_clone).await;
        });
    }

    let state = AppState {
        cmd_tx,
        feed_tx,
        command_schema: Arc::new(CommandBus::export_ai_tool_schema()),
        store,
        router: MarketRouter::new(),
        copilot: ChartCopilot::new(),
        council: MarketCouncil::new(),
        accounts: AccountManager::new(data_dir.join("accounts_v1.json")),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/v1/schema/commands", get(command_schema))
        .route("/api/v1/candles", get(get_candles))
        .route("/api/v1/ai/providers", get(list_ai_providers))
        .route("/api/v1/ai/analyze", post(ai_analyze))
        .route("/api/v1/script/run", post(run_script))
        .route("/api/v1/backtest/run", post(run_backtest))
        .route("/api/v1/ai/council", post(ai_council))
        .route("/api/v1/ai/strategy-lab", post(ai_strategy_lab))
        .route("/api/v1/auth/register", post(daemon_auth_register))
        .route("/api/v1/auth/verify", post(daemon_auth_verify))
        .route("/api/v1/auth/login", post(daemon_auth_login))
        .route("/api/v1/cluster/sweep", post(daemon_cluster_sweep))
        .route("/api/v1/cluster/portfolio", post(daemon_cluster_portfolio))
        .route("/mcp", post(mcp_handler))
        .route("/api/v1/ws", get(ws_handler))
        .with_state(state);

    let port: u16 = std::env::var("CANDEL_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8787);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    info!(
        "candel-daemon v{} listening on http://{addr} (data_dir={})",
        env!("CARGO_PKG_VERSION"),
        data_dir.display()
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server exited with error");
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        service: "candel-daemon",
        version: env!("CARGO_PKG_VERSION"),
        status: "ok",
        license: "AGPL-3.0-or-later",
        author: "MahanYTT",
        feed_subscribers: state.feed_tx.receiver_count(),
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

async fn fetch_or_load_candles(
    state: &AppState,
    symbol: &Symbol,
    tf: Timeframe,
    limit: usize,
) -> Result<Vec<Candle>, (StatusCode, String)> {
    if let Some(cached) = state
        .store
        .load_recent(symbol, tf, limit)
        .ok()
        .filter(|c| c.len() >= limit)
    {
        return Ok(cached);
    }

    let loaded = state
        .router
        .fetch_candles(symbol, tf, limit)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;

    let _ = state.store.upsert(symbol, tf, &loaded.candles);
    Ok(loaded.candles)
}

async fn get_candles(
    State(state): State<AppState>,
    Query(q): Query<CandlesQuery>,
) -> Result<Json<Vec<Candle>>, (StatusCode, String)> {
    let tf = parse_timeframe(&q.tf)
        .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("unsupported tf: {}", q.tf)))?;
    let symbol = Symbol::new(q.exchange.to_uppercase(), q.ticker.to_uppercase());
    let limit = q.limit.clamp(1, 2000);
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    Ok(Json(candles))
}

async fn ai_analyze(
    State(state): State<AppState>,
    Json(req): Json<AiAnalyzeRequest>,
) -> Result<Json<CopilotPlan>, (StatusCode, String)> {
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = Symbol::new(req.exchange.to_uppercase(), req.ticker.to_uppercase());
    let limit = req.limit.clamp(30, 1000);
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;

    let chart_state = ChartState {
        symbol,
        timeframe: tf,
        ..Default::default()
    };
    let ctx = build_market_context(&chart_state, &candles, 80, req.chart_image_png_base64);

    let plan = match req.provider {
        Some(provider) => {
            let api_key = req.api_key.or_else(|| EnvKeyStore.get_key(provider));
            let mut cfg = ProviderConfig::new(provider, api_key);
            if let Some(m) = req.model.filter(|s| !s.trim().is_empty()) {
                cfg.model = m;
            }
            cfg.base_url = req.base_url;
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

    if req.broadcast_commands {
        for env in &plan.envelopes {
            if let Ok(serialized) = serde_json::to_string(env) {
                let _ = state.cmd_tx.send(serialized);
            }
        }
    }

    Ok(Json(plan))
}

fn parse_timeframe(raw: &str) -> Option<Timeframe> {
    match raw {
        "1s" => Some(Timeframe::Seconds(1)),
        "1m" => Some(Timeframe::Minutes(1)),
        "5m" => Some(Timeframe::Minutes(5)),
        "15m" => Some(Timeframe::Minutes(15)),
        "30m" => Some(Timeframe::Minutes(30)),
        "1h" | "1H" => Some(Timeframe::Hours(1)),
        "4h" | "4H" => Some(Timeframe::Hours(4)),
        "1D" | "1d" => Some(Timeframe::Days(1)),
        "1W" | "1w" => Some(Timeframe::Weeks(1)),
        _ => None,
    }
}

async fn run_script(
    State(state): State<AppState>,
    Json(req): Json<ScriptRunRequest>,
) -> Result<Json<ScriptOutput>, (StatusCode, String)> {
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = Symbol::new(req.exchange.to_uppercase(), req.ticker.to_uppercase());
    let limit = req.limit.clamp(20, 2000);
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
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = Symbol::new(req.exchange.to_uppercase(), req.ticker.to_uppercase());
    let limit = req.limit.clamp(30, 2000);
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    let report = BacktestEngine::run_script(&candles, &req.source, req.limits, &req.config)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(report))
}

async fn ai_council(
    State(state): State<AppState>,
    Json(req): Json<AiAnalyzeRequest>,
) -> Result<Json<CouncilVerdict>, (StatusCode, String)> {
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = Symbol::new(req.exchange.to_uppercase(), req.ticker.to_uppercase());
    let limit = req.limit.clamp(40, 1000);
    let candles = fetch_or_load_candles(&state, &symbol, tf, limit).await?;
    let chart_state = ChartState {
        symbol,
        timeframe: tf,
        ..Default::default()
    };
    let ctx = build_market_context(&chart_state, &candles, 80, req.chart_image_png_base64);

    let cfg_opt = req.provider.map(|provider| {
        let api_key = req.api_key.or_else(|| EnvKeyStore.get_key(provider));
        let mut cfg = ProviderConfig::new(provider, api_key);
        if let Some(m) = req.model.filter(|s| !s.trim().is_empty()) {
            cfg.model = m;
        }
        cfg.base_url = req.base_url;
        cfg
    });

    let verdict = state
        .council
        .convene(&ctx, &req.prompt, cfg_opt.as_ref())
        .await;

    if req.broadcast_commands {
        for env in &verdict.envelopes {
            if let Ok(serialized) = serde_json::to_string(env) {
                let _ = state.cmd_tx.send(serialized);
            }
        }
    }
    Ok(Json(verdict))
}

async fn ai_strategy_lab(
    State(state): State<AppState>,
    Json(req): Json<StrategyLabRequest>,
) -> Result<Json<StrategyLabReport>, (StatusCode, String)> {
    let tf = parse_timeframe(&req.tf).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("unsupported tf: {}", req.tf),
        )
    })?;
    let symbol = Symbol::new(req.exchange.to_uppercase(), req.ticker.to_uppercase());
    let limit = req.limit.clamp(60, 2000);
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
                        .unwrap_or("BINANCE");
                    let ticker = args
                        .get("ticker")
                        .and_then(|v| v.as_str())
                        .unwrap_or("BTCUSDT");
                    let tf_str = args.get("tf").and_then(|v| v.as_str()).unwrap_or("15m");
                    let prompt = args
                        .get("prompt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Evaluate structure and risk");
                    let Some(tf) = parse_timeframe(tf_str) else {
                        return Json(mcp::McpResponse::err(id, -32602, "invalid timeframe"));
                    };
                    let symbol = Symbol::new(exchange.to_uppercase(), ticker.to_uppercase());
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
                            let text = serde_json::to_string_pretty(&verdict).unwrap_or_default();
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
                        .unwrap_or("BINANCE");
                    let ticker = args
                        .get("ticker")
                        .and_then(|v| v.as_str())
                        .unwrap_or("BTCUSDT");
                    let tf_str = args.get("tf").and_then(|v| v.as_str()).unwrap_or("15m");
                    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(300) as usize;
                    let Some(tf) = parse_timeframe(tf_str) else {
                        return Json(mcp::McpResponse::err(id, -32602, "invalid timeframe"));
                    };
                    let symbol = Symbol::new(exchange.to_uppercase(), ticker.to_uppercase());
                    match fetch_or_load_candles(&state, &symbol, tf, limit.clamp(60, 1500)).await {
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
                        .unwrap_or("BINANCE");
                    let ticker = args
                        .get("ticker")
                        .and_then(|v| v.as_str())
                        .unwrap_or("BTCUSDT");
                    let tf_str = args.get("tf").and_then(|v| v.as_str()).unwrap_or("15m");
                    let source = args.get("source").and_then(|v| v.as_str()).unwrap_or("");
                    let Some(tf) = parse_timeframe(tf_str) else {
                        return Json(mcp::McpResponse::err(id, -32602, "invalid timeframe"));
                    };
                    let symbol = Symbol::new(exchange.to_uppercase(), ticker.to_uppercase());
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

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut cmd_rx = state.cmd_tx.subscribe();
    let mut feed_rx = state.feed_tx.subscribe();

    let hello = serde_json::json!({
        "event": "connected",
        "service": "candel-daemon",
        "version": env!("CARGO_PKG_VERSION")
    })
    .to_string();
    let _ = socket.send(Message::Text(hello)).await;

    loop {
        tokio::select! {
            Ok(msg) = cmd_rx.recv() => {
                if socket.send(Message::Text(msg)).await.is_err() {
                    break;
                }
            }
            Ok(ev) = feed_rx.recv() => {
                let Ok(json) = serde_json::to_string(&ev) else {
                    continue;
                };
                if socket.send(Message::Text(json)).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        let _ = state.cmd_tx.send(txt);
                    }
                    Some(Ok(Message::Ping(p))) => {
                        if socket.send(Message::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        }
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    info!("candel-daemon shutting down cleanly");
}

#[derive(Deserialize)]
struct DaemonRegisterReq {
    email: String,
    #[serde(default)]
    display_name: String,
    password: String,
}

#[derive(Serialize)]
struct DaemonAuthResp {
    profile: PublicUserProfile,
    session_token: Option<String>,
    mailcow_sent: bool,
    message: String,
}

async fn daemon_auth_register(
    State(state): State<AppState>,
    Json(req): Json<DaemonRegisterReq>,
) -> Result<Json<DaemonAuthResp>, (StatusCode, String)> {
    let (prof, otp) = state
        .accounts
        .register_pending(&req.email, &req.display_name, &req.password)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let mc = state.accounts.mailcow_config();
    let (sent, msg) =
        match send_mailcow_verification_email(&mc, &prof.email, &prof.display_name, &otp).await {
            Ok(_) => (
                true,
                format!(
                    "Verification email dispatched via Mailcow ({})",
                    mc.smtp_host
                ),
            ),
            Err(err) => (false, err.to_string()),
        };
    Ok(Json(DaemonAuthResp {
        profile: prof,
        session_token: None,
        mailcow_sent: sent,
        message: msg,
    }))
}

#[derive(Deserialize)]
struct DaemonVerifyReq {
    email: String,
    code: String,
}

async fn daemon_auth_verify(
    State(state): State<AppState>,
    Json(req): Json<DaemonVerifyReq>,
) -> Result<Json<DaemonAuthResp>, (StatusCode, String)> {
    let (prof, tok) = state
        .accounts
        .verify_email_otp(&req.email, &req.code)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(DaemonAuthResp {
        profile: prof,
        session_token: Some(tok),
        mailcow_sent: true,
        message: "Account email verified".into(),
    }))
}

#[derive(Deserialize)]
struct DaemonLoginReq {
    email: String,
    password: String,
}

async fn daemon_auth_login(
    State(state): State<AppState>,
    Json(req): Json<DaemonLoginReq>,
) -> Result<Json<DaemonAuthResp>, (StatusCode, String)> {
    let (prof, tok) = state
        .accounts
        .login(&req.email, &req.password)
        .map_err(|e| {
            let code = if matches!(e, AuthError::EmailNotVerified) {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNAUTHORIZED
            };
            (code, e.to_string())
        })?;
    Ok(Json(DaemonAuthResp {
        profile: prof,
        session_token: Some(tok),
        mailcow_sent: true,
        message: "Signed in".into(),
    }))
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
