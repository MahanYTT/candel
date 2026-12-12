// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use candel_core::{Candle, CommandBus, Symbol, Timeframe};
use candel_feed::{BinanceFeed, CoinbaseFeed, FeedEvent};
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
    binance: BinanceFeed,
    coinbase: CoinbaseFeed,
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

fn default_exchange() -> String {
    "BINANCE".into()
}
fn default_ticker() -> String {
    "BTCUSDT".into()
}
fn default_tf() -> String {
    "1m".into()
}
fn default_limit() -> usize {
    250
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "candel_daemon=info,candel_feed=info".into()),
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
        binance: BinanceFeed::new(),
        coinbase: CoinbaseFeed::new(),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/v1/schema/commands", get(command_schema))
        .route("/api/v1/candles", get(get_candles))
        .route("/api/v1/ws", get(ws_handler))
        .with_state(state);

    let port: u16 = std::env::var("CANDEL_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8787);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    info!(
        "candel-daemon v0.2 listening on http://{addr} (data_dir={})",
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

async fn get_candles(
    State(state): State<AppState>,
    Query(q): Query<CandlesQuery>,
) -> Result<Json<Vec<Candle>>, (StatusCode, String)> {
    let tf = parse_timeframe(&q.tf)
        .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("unsupported tf: {}", q.tf)))?;
    let symbol = Symbol::new(q.exchange.to_uppercase(), q.ticker.to_uppercase());
    let limit = q.limit.clamp(1, 2000);

    // 1. Check local RPi 5 binary cache first
    if let Some(cached) = state
        .store
        .load_recent(&symbol, tf, limit)
        .ok()
        .filter(|c| c.len() >= limit)
    {
        return Ok(Json(cached));
    }

    // 2. Fetch live historical candles from exchange REST API and cache locally
    let fetched = match symbol.exchange.as_str() {
        "BINANCE" => state
            .binance
            .fetch_historical_klines(&symbol.ticker, tf, limit)
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?,
        "COINBASE" => state
            .coinbase
            .fetch_historical_candles(&symbol.ticker, tf)
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?,
        other => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("unsupported exchange: {other}"),
            ))
        }
    };

    let _ = state.store.upsert(&symbol, tf, &fetched);
    Ok(Json(fetched))
}

fn parse_timeframe(raw: &str) -> Option<Timeframe> {
    match raw {
        "1s" => Some(Timeframe::Seconds(1)),
        "1m" => Some(Timeframe::Minutes(1)),
        "5m" => Some(Timeframe::Minutes(5)),
        "15m" => Some(Timeframe::Minutes(15)),
        "30m" => Some(Timeframe::Minutes(30)),
        "1h" => Some(Timeframe::Hours(1)),
        "4h" => Some(Timeframe::Hours(4)),
        "1D" | "1d" => Some(Timeframe::Days(1)),
        "1W" | "1w" => Some(Timeframe::Weeks(1)),
        _ => None,
    }
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut cmd_rx = state.cmd_tx.subscribe();
    let mut feed_rx = state.feed_tx.subscribe();

    let _ = socket
        .send(Message::Text(
            r#"{"event":"connected","service":"candel-daemon","version":"0.2.0"}"#.into(),
        ))
        .await;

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
