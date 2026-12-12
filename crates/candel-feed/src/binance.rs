// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::event::{FeedError, FeedEvent};
use candel_core::{Candle, Price, Quantity, Symbol, Tick, Timeframe};
use futures_util::StreamExt;
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{info, warn};

const BINANCE_REST_BASE: &str = "https://api.binance.com";
const BINANCE_WS_BASE: &str = "wss://stream.binance.com:9443/ws";

/// Binance Spot REST & WebSocket market data adapter (pure-Rust TLS).
#[derive(Debug, Clone)]
pub struct BinanceFeed {
    client: reqwest::Client,
}

impl Default for BinanceFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl BinanceFeed {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("Candel/0.2 (https://candel.app)")
            .build()
            .expect("reqwest client builds");
        Self { client }
    }

    pub fn interval_str(tf: Timeframe) -> Result<&'static str, FeedError> {
        match tf {
            Timeframe::Seconds(1) => Ok("1s"),
            Timeframe::Minutes(1) => Ok("1m"),
            Timeframe::Minutes(3) => Ok("3m"),
            Timeframe::Minutes(5) => Ok("5m"),
            Timeframe::Minutes(15) => Ok("15m"),
            Timeframe::Minutes(30) => Ok("30m"),
            Timeframe::Hours(1) => Ok("1h"),
            Timeframe::Hours(2) => Ok("2h"),
            Timeframe::Hours(4) => Ok("4h"),
            Timeframe::Hours(12) => Ok("12h"),
            Timeframe::Days(1) => Ok("1d"),
            Timeframe::Weeks(1) => Ok("1w"),
            Timeframe::Months(1) => Ok("1M"),
            other => Err(FeedError::UnsupportedTimeframe(other.label())),
        }
    }

    /// Fetches historical OHLCV candles via Binance public REST API.
    pub async fn fetch_historical_klines(
        &self,
        ticker: &str,
        timeframe: Timeframe,
        limit: usize,
    ) -> Result<Vec<Candle>, FeedError> {
        let interval = Self::interval_str(timeframe)?;
        let clamped = limit.clamp(1, 1000);
        let sym = ticker.to_uppercase();
        let url = format!(
            "{BINANCE_REST_BASE}/api/v3/klines?symbol={sym}&interval={interval}&limit={clamped}"
        );
        let body = self
            .client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        Self::parse_klines_json(&body)
    }

    /// Parses Binance `/api/v3/klines` JSON array into canonical fixed-point Candles.
    pub fn parse_klines_json(raw: &str) -> Result<Vec<Candle>, FeedError> {
        let rows: Vec<Vec<serde_json::Value>> = serde_json::from_str(raw)?;
        let mut candles = Vec::with_capacity(rows.len());
        for row in rows {
            if row.len() < 6 {
                return Err(FeedError::MalformedPayload(
                    "kline row has fewer than 6 columns".into(),
                ));
            }
            let open_ms = row[0]
                .as_i64()
                .ok_or_else(|| FeedError::MalformedPayload("missing kline open time".into()))?;
            let open = parse_json_f64(&row[1], "open")?;
            let high = parse_json_f64(&row[2], "high")?;
            let low = parse_json_f64(&row[3], "low")?;
            let close = parse_json_f64(&row[4], "close")?;
            let volume = parse_json_f64(&row[5], "volume")?;

            candles.push(Candle {
                timestamp_ns: open_ms * 1_000_000,
                open: Price::from_f64(open),
                high: Price::from_f64(high),
                low: Price::from_f64(low),
                close: Price::from_f64(close),
                volume: Quantity::from_f64(volume),
            });
        }
        Ok(candles)
    }

    /// Parses a single Binance `@trade` WebSocket JSON message into a canonical Tick.
    pub fn parse_trade_json(raw: &str) -> Result<Tick, FeedError> {
        #[derive(Deserialize)]
        struct RawTrade {
            #[serde(rename = "T")]
            trade_time_ms: i64,
            #[serde(rename = "p")]
            price: String,
            #[serde(rename = "q")]
            qty: String,
            #[serde(rename = "m")]
            is_buyer_maker: bool,
        }
        let parsed: RawTrade = serde_json::from_str(raw)?;
        let price: f64 = parsed
            .price
            .parse()
            .map_err(|_| FeedError::MalformedPayload("invalid trade price".into()))?;
        let qty: f64 = parsed
            .qty
            .parse()
            .map_err(|_| FeedError::MalformedPayload("invalid trade qty".into()))?;

        Ok(Tick {
            timestamp_ns: parsed.trade_time_ms * 1_000_000,
            price: Price::from_f64(price),
            quantity: Quantity::from_f64(qty),
            is_buyer_maker: parsed.is_buyer_maker,
        })
    }

    /// Resilient live trade stream loop with exponential backoff reconnection.
    pub async fn stream_trades(ticker: String, tx: broadcast::Sender<FeedEvent>) {
        let symbol = Symbol::new("BINANCE", ticker.to_uppercase());
        let stream_name = format!("{}@trade", ticker.to_lowercase());
        let url = format!("{BINANCE_WS_BASE}/{stream_name}");
        let mut backoff_secs = 1_u64;

        loop {
            match connect_async(&url).await {
                Ok((ws_stream, _)) => {
                    backoff_secs = 1;
                    info!("Binance WS connected: {symbol}");
                    let _ = tx.send(FeedEvent::Status {
                        exchange: "BINANCE".into(),
                        connected: true,
                        message: format!("Connected to {symbol}"),
                    });

                    let (_, mut read) = ws_stream.split();
                    while let Some(msg) = read.next().await {
                        match msg {
                            Ok(Message::Text(txt)) => {
                                if let Ok(tick) = Self::parse_trade_json(&txt) {
                                    let _ = tx.send(FeedEvent::Tick {
                                        symbol: symbol.clone(),
                                        tick,
                                    });
                                }
                            }
                            Ok(Message::Close(_)) => break,
                            Err(e) => {
                                warn!("Binance WS read error for {symbol}: {e}");
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                Err(e) => {
                    warn!("Binance WS connect failed for {symbol}: {e}");
                }
            }

            let _ = tx.send(FeedEvent::Status {
                exchange: "BINANCE".into(),
                connected: false,
                message: format!("Reconnecting {symbol} in {backoff_secs}s"),
            });
            tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
            backoff_secs = (backoff_secs * 2).min(30);
        }
    }
}

fn parse_json_f64(val: &serde_json::Value, field: &str) -> Result<f64, FeedError> {
    if let Some(s) = val.as_str() {
        s.parse::<f64>()
            .map_err(|_| FeedError::MalformedPayload(format!("invalid float string for {field}")))
    } else if let Some(n) = val.as_f64() {
        Ok(n)
    } else {
        Err(FeedError::MalformedPayload(format!(
            "unexpected JSON type for {field}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_binance_klines_and_trade_payloads() {
        let klines_json = r#"[
            [1700000000000, "95000.50", "95250.00", "94800.25", "95100.75", "124.5"]
        ]"#;
        let candles = BinanceFeed::parse_klines_json(klines_json).unwrap();
        assert_eq!(candles.len(), 1);
        assert_eq!(candles[0].open, Price::from_f64(95_000.50));
        assert_eq!(candles[0].close, Price::from_f64(95_100.75));
        assert_eq!(candles[0].volume, Quantity::from_f64(124.5));

        let trade_json = r#"{"e":"trade","E":1700000001000,"s":"BTCUSDT","T":1700000001000,"p":"95120.00","q":"0.25","m":false}"#;
        let tick = BinanceFeed::parse_trade_json(trade_json).unwrap();
        assert_eq!(tick.price, Price::from_f64(95_120.0));
        assert_eq!(tick.quantity, Quantity::from_f64(0.25));
        assert!(!tick.is_buyer_maker);
    }
}
