// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Public market updates only. A websocket connection is not a brokerage or
//! provider connection. Only one configured upstream is active while users
//! are listening. Private chart plans return only to the requesting client.
use super::{AppState, State};
use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use candel_feed::BinanceFeed;
use std::{
    future::Future,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::broadcast, task::JoinHandle};
#[derive(Default)]
struct Active {
    readers: usize,
    worker: Option<JoinHandle<()>>,
}
#[derive(Clone)]
pub(crate) struct Demand {
    symbol: Option<String>,
    active: Arc<Mutex<Active>>,
}
struct Reader(Arc<Mutex<Active>>);
impl Drop for Reader {
    fn drop(&mut self) {
        let mut s = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.readers = s.readers.saturating_sub(1);
        if s.readers == 0 {
            if let Some(h) = s.worker.take() {
                h.abort();
            }
        }
    }
}
impl Demand {
    pub(crate) fn new(raw: Option<String>) -> io::Result<Self> {
        let symbol=match raw.as_deref().map(str::trim).filter(|s|!s.is_empty()){
            None=>None,Some(s) if s.len()<=40&&s.bytes().all(|b|b.is_ascii_alphanumeric())=>Some(s.to_ascii_uppercase()),
            Some(_)=>return Err(io::Error::new(io::ErrorKind::InvalidInput,"CANDEL_UPSTREAM_SYMBOL must contain a valid Binance spot symbol, not a URL or command"))};
        Ok(Self {
            symbol,
            active: Default::default(),
        })
    }
    fn enter<F>(&self, start: impl FnOnce(String) -> F) -> Reader
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let mut s = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.readers += 1;
        if let Some(symbol) = self
            .symbol
            .as_ref()
            .filter(|_| s.worker.as_ref().is_none_or(|h| h.is_finished()))
        {
            s.worker = Some(tokio::spawn(start(symbol.clone())));
        }
        Reader(self.active.clone())
    }
}
pub(crate) async fn ws(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    let Ok(slot) = state.socket_slots.clone().try_acquire_owned() else {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "public market socket listener limit reached",
        )
            .into_response();
    };
    ws.max_message_size(8192)
        .max_frame_size(8192)
        .on_upgrade(move |sock| async move {
            let _slot = slot;
            handle(sock, state).await
        })
        .into_response()
}
async fn send(socket: &mut WebSocket, msg: Message) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(8), socket.send(msg)).await,
        Ok(Ok(()))
    )
}
async fn handle(mut socket: WebSocket, state: AppState) {
    let mut rx = state.feed_tx.subscribe();
    let tx = state.feed_tx.clone();
    let _reader = state
        .public_feed
        .enter(|symbol| BinanceFeed::stream_trades(symbol, tx));
    let hello = serde_json::json!({"event":"connected","service":"candel-daemon","version":env!("CARGO_PKG_VERSION"),"mode":"public_market_subscription",
        "configured_upstream":state.public_feed.symbol.as_deref().map(|ticker|serde_json::json!({"provider":"Binance","ticker":ticker})),
        "upstream_state":"not_yet_observed","private_commands":false,"broker_connected":false});
    if !send(&mut socket, Message::Text(hello.to_string())).await {
        return;
    }
    loop {
        tokio::select! {
            result=rx.recv()=>{let body=match result{
                Ok(event)=>match serde_json::to_string(&event){Ok(s)=>s,Err(_)=>return},
                Err(broadcast::error::RecvError::Lagged(n))=>serde_json::json!({"event":"gap","missed":n,"action":"reload provider history before relying on continuity"}).to_string(),
                Err(broadcast::error::RecvError::Closed)=>return,
            };if !send(&mut socket,Message::Text(body)).await{return;}}
            incoming=socket.recv()=>{match incoming{
                Some(Ok(Message::Ping(data)))=>if !send(&mut socket,Message::Pong(data)).await{return;},
                Some(Ok(Message::Pong(_)))=>{},
                Some(Ok(Message::Text(_)|Message::Binary(_)))=>if !send(&mut socket,Message::Text(serde_json::json!({"event":"error","code":"subscription_read_only"}).to_string())).await{return;},
                _=>return,
            }}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[tokio::test]
    async fn one_upstream_starts_on_demand_and_last_reader_closes_it() {
        let d = Demand::new(Some("btcusdt".into())).unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let join = || {
            let runs = runs.clone();
            d.enter(move |symbol| async move {
                assert_eq!(symbol, "BTCUSDT");
                runs.fetch_add(1, Ordering::SeqCst);
                std::future::pending::<()>().await;
            })
        };
        let a = join();
        let b = join();
        tokio::task::yield_now().await;
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        drop(a);
        assert!(d.active.lock().unwrap().worker.is_some());
        drop(b);
        assert!(d.active.lock().unwrap().worker.is_none());
        let c = join();
        tokio::task::yield_now().await;
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        drop(c);
        assert!(Demand::new(Some("https://example.test/".into())).is_err());
    }
}
