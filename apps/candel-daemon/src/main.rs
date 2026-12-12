// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use candel_core::CommandBus;
use serde::Serialize;
use std::{net::SocketAddr, sync::Arc};
use tokio::sync::broadcast;
use tracing::info;

#[derive(Clone)]
struct AppState {
    tx: broadcast::Sender<String>,
    command_schema: Arc<serde_json::Value>,
}

#[derive(Serialize)]
struct HealthResponse {
    service: &'static str,
    version: &'static str,
    status: &'static str,
    license: &'static str,
    author: &'static str,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "candel_daemon=info".into()),
        )
        .init();

    let (tx, _rx) = broadcast::channel::<String>(256);
    let state = AppState {
        tx,
        command_schema: Arc::new(CommandBus::export_ai_tool_schema()),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/v1/schema/commands", get(command_schema))
        .route("/api/v1/ws", get(ws_handler))
        .with_state(state);

    let port: u16 = std::env::var("CANDEL_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8787);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    info!("candel-daemon listening on http://{addr} (RPi 5 lean mode)");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server exited with error");
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        service: "candel-daemon",
        version: env!("CARGO_PKG_VERSION"),
        status: "ok",
        license: "AGPL-3.0-or-later",
        author: "MahanYTT",
    })
}

async fn command_schema(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json((*state.command_schema).clone())
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut rx = state.tx.subscribe();
    let _ = socket
        .send(Message::Text(
            r#"{"event":"connected","service":"candel-daemon","version":"0.1.0"}"#.into(),
        ))
        .await;

    loop {
        tokio::select! {
            Ok(msg) = rx.recv() => {
                if socket.send(Message::Text(msg)).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        let _ = state.tx.send(txt);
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
