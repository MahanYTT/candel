// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::{
    event::{FeedError, FeedEvent},
    public_access::PublicAccess,
    validated::{chronological, exact_candle, fixed, malformed, past_timestamp_ns, wire_fixed},
    SearchHit,
};
use candel_core::{Candle, Price, Quantity, Symbol, Tick, Timeframe};
use futures_util::StreamExt;
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{info, warn};

const SPOT_PUBLIC: &str = "https://data-api.binance.vision";

/// Fixed public data-only host; no alternate route on provider restrictions.
pub const BINANCE_WS_BASES: [&str; 1] = ["wss://data-stream.binance.vision"];

/// Binance Spot REST & WebSocket market data adapter (pure-Rust TLS).
#[derive(Debug, Clone)]
pub struct BinanceFeed {
    client: reqwest::Client,
    access: PublicAccess,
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
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!(
                "Candel/",
                env!("CARGO_PKG_VERSION"),
                " (https://candel.app)"
            ))
            .build()
            .expect("reqwest client builds");
        Self {
            client,
            access: PublicAccess::new("Binance"),
        }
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
            Timeframe::Hours(6) => Ok("6h"),
            Timeframe::Hours(8) => Ok("8h"),
            Timeframe::Hours(12) => Ok("12h"),
            Timeframe::Days(1) => Ok("1d"),
            Timeframe::Days(3) => Ok("3d"),
            Timeframe::Weeks(1) => Ok("1w"),
            Timeframe::Months(1) => Ok("1M"),
            other => Err(FeedError::UnsupportedTimeframe(other.label())),
        }
    }

    pub(crate) async fn lookup_pair(&self, ticker: &str) -> Result<SearchHit, FeedError> {
        let pair = Self::pair(ticker)?;
        let request_builder = self
            .client
            .get(format!("{SPOT_PUBLIC}/api/v3/exchangeInfo"))
            .query(&[("symbol", pair.as_str())]);
        let raw = self.access.get(request_builder, 1024 * 1024).await?;
        Self::parse_pair(&raw, &pair)
    }

    fn pair(ticker: &str) -> Result<String, FeedError> {
        if ticker.is_empty()
            || ticker.len() > 40
            || !ticker.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(FeedError::InvalidQuery(
                "expected a Binance symbol such as BTCUSDT",
            ));
        }
        Ok(ticker.to_ascii_uppercase())
    }

    fn parse_pair(raw: &[u8], pair: &str) -> Result<SearchHit, FeedError> {
        #[derive(Deserialize)]
        struct Response {
            symbols: Vec<Pair>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Pair {
            symbol: String,
            base_asset: String,
            quote_asset: String,
            status: String,
            is_spot_trading_allowed: bool,
        }
        let parsed: Response = serde_json::from_slice(raw)?;
        let [row] = parsed.symbols.as_slice() else {
            return Err(FeedError::NoData("Binance"));
        };
        if row.symbol != pair
            || format!("{}{}", row.base_asset, row.quote_asset) != pair
            || row.base_asset.is_empty()
            || row.quote_asset.is_empty()
        {
            return Err(FeedError::IdentityMismatch("Binance"));
        }
        if row.status != "TRADING" || !row.is_spot_trading_allowed {
            return Err(FeedError::NoData("Binance"));
        }
        Ok(SearchHit {
            reference_provider: Some(crate::ReferenceProvider::Binance),
            symbol: Symbol::new("BINANCE", pair),
            exchange_name: "BINANCE".into(),
            name: format!("{} / {}", row.base_asset, row.quote_asset),
            kind: "Spot".into(),
            currency: Some(row.quote_asset.clone()),
            source: "Binance".into(),
        })
    }

    pub async fn fetch_historical_klines(
        &self,
        ticker: &str,
        timeframe: Timeframe,
        limit: usize,
    ) -> Result<Vec<Candle>, FeedError> {
        let interval = Self::interval_str(timeframe)?;
        let sym = Self::pair(ticker)?;
        if !(1..=5000).contains(&limit) {
            return Err(FeedError::InvalidQuery("choose 1 to 5000 intervals"));
        }
        let mut all = Vec::with_capacity(limit);
        let mut end: Option<i64> = None;
        while all.len() < limit {
            let width = (limit - all.len()).min(1000);
            let mut query = vec![
                ("symbol", sym.clone()),
                ("interval", interval.to_owned()),
                ("limit", width.to_string()),
            ];
            if let Some(t) = end {
                query.push(("endTime", t.to_string()));
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            let req = self
                .client
                .get(format!("{SPOT_PUBLIC}/api/v3/klines"))
                .query(&query);
            let raw = self.access.get(req, 2 * 1024 * 1024).await?;
            let mut page = Self::parse_klines(
                std::str::from_utf8(&raw).map_err(|_| malformed("invalid Binance response"))?,
                Some(timeframe),
            )?;
            if page.is_empty() {
                break;
            }
            if page.len() > width
                || end.is_some_and(|last| page.iter().any(|b| b.timestamp_ns / 1_000_000 > last))
            {
                return Err(malformed(
                    "Binance returned bars outside the requested page",
                ));
            }
            end = Some(page[0].timestamp_ns / 1_000_000 - 1);
            let complete = page.len() < width;
            all.append(&mut page);
            if complete {
                break;
            }
        }
        chronological(&mut all, "Binance")?;
        Ok(all)
    }

    /// Parses Binance `/api/v3/klines` JSON array into canonical fixed-point Candles.
    pub fn parse_klines_json(raw: &str) -> Result<Vec<Candle>, FeedError> {
        let candles = Self::parse_klines(raw, None)?;
        if candles.is_empty() {
            return Err(FeedError::NoData("Binance"));
        }
        Ok(candles)
    }
    fn parse_klines(raw: &str, tf: Option<Timeframe>) -> Result<Vec<Candle>, FeedError> {
        use serde_json::value::RawValue;
        let rows: Vec<[&RawValue; 12]> = serde_json::from_str(raw)?;
        if rows.len() > 1000 {
            return Err(malformed("Binance kline response exceeds 1000 rows"));
        }
        let mut candles = Vec::with_capacity(rows.len());
        for row in rows {
            let open_ms = row[0]
                .get()
                .parse::<i64>()
                .map_err(|_| malformed("invalid Binance kline open time"))?;
            let close_ms = row[6]
                .get()
                .parse::<i64>()
                .map_err(|_| malformed("invalid Binance kline close time"))?;
            if close_ms < open_ms || tf.is_some_and(|tf| !valid_bucket(open_ms, close_ms, tf)) {
                return Err(malformed(
                    "Binance kline boundaries do not match the requested interval",
                ));
            }
            let ns = past_timestamp_ns(open_ms, 1_000_000)?;
            candles.push(exact_candle(
                ns,
                [
                    wire_fixed(row[1])?,
                    wire_fixed(row[2])?,
                    wire_fixed(row[3])?,
                    wire_fixed(row[4])?,
                    wire_fixed(row[5])?,
                ],
            )?);
        }
        if !candles.is_empty() {
            chronological(&mut candles, "Binance")?;
        }
        Ok(candles)
    }

    /// Parses a single Binance `@trade` WebSocket JSON message (raw or combined `/stream?streams=` envelope)
    /// into a canonical Tick.
    pub fn parse_trade_json(raw: &str) -> Result<Tick, FeedError> {
        Self::parse_trade(raw, None)
    }
    fn parse_trade(raw: &str, expected: Option<&str>) -> Result<Tick, FeedError> {
        #[derive(Deserialize)]
        struct RawTrade {
            #[serde(rename = "e")]
            event: String,
            #[serde(rename = "s")]
            symbol: String,
            #[serde(rename = "T")]
            trade_time_ms: i64,
            #[serde(rename = "p")]
            price: String,
            #[serde(rename = "q")]
            qty: String,
            #[serde(rename = "m")]
            is_buyer_maker: bool,
        }

        #[derive(Deserialize)]
        struct CombinedEnvelope {
            stream: String,
            data: RawTrade,
        }

        let parsed: RawTrade = match serde_json::from_str::<RawTrade>(raw) {
            Ok(direct) => direct,
            Err(_) => {
                let value = serde_json::from_str::<CombinedEnvelope>(raw)?;
                if value.stream != format!("{}@trade", value.data.symbol.to_ascii_lowercase()) {
                    return Err(FeedError::IdentityMismatch("Binance"));
                }
                value.data
            }
        };
        if parsed.event != "trade" {
            return Err(malformed("expected a Binance trade event"));
        }
        if Self::pair(&parsed.symbol).is_err() || expected.is_some_and(|s| parsed.symbol != s) {
            return Err(FeedError::IdentityMismatch("Binance"));
        }
        let price = Price(fixed(&parsed.price)?);
        let quantity = Quantity(fixed(&parsed.qty)?);
        if price.0 <= 0 || quantity.0 <= 0 {
            return Err(malformed("trade price and quantity must be positive"));
        }
        Ok(Tick {
            timestamp_ns: past_timestamp_ns(parsed.trade_time_ms, 1_000_000)?,
            price,
            quantity,
            is_buyer_maker: parsed.is_buyer_maker,
        })
    }

    /// Reconnect to the same data-only endpoint on transient network failures.
    /// Authentication, regional restrictions and server throttling terminate
    /// the subscription rather than being retried on an alternate hostname.
    pub async fn stream_trades(ticker: String, tx: broadcast::Sender<FeedEvent>) {
        if Self::pair(&ticker).is_err() {
            return;
        }
        let symbol = Symbol::new("BINANCE", ticker.to_uppercase());
        let sym_lower = ticker.to_lowercase();
        let mut backoff_secs = 1_u64;

        loop {
            if tx.receiver_count() == 0 {
                return;
            }
            let ws_base = BINANCE_WS_BASES[0];
            let url = format!("{ws_base}/stream?streams={sym_lower}@trade");

            let connected = tokio::select! {
                _=tx.closed()=>return,
                result=tokio::time::timeout(Duration::from_secs(15),connect_async(&url))=>result,
            };
            match connected {
                Ok(Ok((ws_stream, _))) => {
                    backoff_secs = 1;
                    info!("Binance WS connected ({ws_base}): {symbol}");
                    let _ = tx.send(FeedEvent::Status {
                        exchange: "BINANCE".into(),
                        connected: true,
                        message: format!("Connected to {symbol} via {ws_base}"),
                    });

                    let (_, mut read) = ws_stream.split();
                    while let Some(msg) =
                        tokio::select! {_=tx.closed()=>return, msg=read.next()=>msg}
                    {
                        match msg {
                            Ok(Message::Text(txt)) => {
                                if let Ok(tick) = Self::parse_trade(&txt, Some(&symbol.ticker)) {
                                    let _ = tx.send(FeedEvent::Tick {
                                        symbol: symbol.clone(),
                                        tick,
                                    });
                                }
                            }
                            Ok(Message::Close(_)) => break,
                            Err(e) => {
                                warn!("Binance WS read error for {symbol} ({ws_base}): {e}");
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response)))
                    if response.status().is_client_error() =>
                {
                    let status = response.status().as_u16();
                    let _=tx.send(FeedEvent::Status {exchange:"BINANCE".into(),connected:false,
                        message:format!("Binance rejected this subscription (HTTP {status}). No alternate feed was used.")});
                    return;
                }
                Ok(Err(_)) => warn!("Binance WS connection failed for {symbol}"),
                Err(_) => warn!("Binance WS connection timed out for {symbol}"),
            }

            let _ = tx.send(FeedEvent::Status {
                exchange: "BINANCE".into(),
                connected: false,
                message: format!("Reconnecting {symbol} in {backoff_secs}s"),
            });
            tokio::select! {_=tx.closed()=>return,_=tokio::time::sleep(Duration::from_secs(backoff_secs))=>{}}
            backoff_secs = (backoff_secs * 2).min(30);
        }
    }
}
/// Binance's spot REST API defaults to UTC. The closing millisecond is the
/// final millisecond of the scheduled candle, even while the candle is open.
fn valid_bucket(open: i64, close: i64, tf: Timeframe) -> bool {
    use chrono::{DateTime, Datelike, Months, Timelike, Utc, Weekday};
    let (Some(t), Some(next)) = (
        DateTime::<Utc>::from_timestamp_millis(open),
        close.checked_add(1),
    ) else {
        return false;
    };
    if t.nanosecond() != 0 {
        return false;
    }
    match tf {
        Timeframe::Months(1) => {
            t.day() == 1
                && t.num_seconds_from_midnight() == 0
                && t.checked_add_months(Months::new(1))
                    .is_some_and(|dt| dt.timestamp_millis() == next)
        }
        Timeframe::Weeks(1) => {
            t.weekday() == Weekday::Mon
                && t.num_seconds_from_midnight() == 0
                && next.checked_sub(open) == Some(7 * 86_400_000)
        }
        Timeframe::Days(days) => {
            t.num_seconds_from_midnight() == 0
                && next.checked_sub(open) == Some(i64::from(days) * 86_400_000)
        }
        Timeframe::Hours(n) => {
            let d = i64::from(n) * 3_600_000;
            d > 0 && open.rem_euclid(d) == 0 && next.checked_sub(open) == Some(d)
        }
        Timeframe::Minutes(n) => {
            let d = i64::from(n) * 60_000;
            d > 0 && open.rem_euclid(d) == 0 && next.checked_sub(open) == Some(d)
        }
        Timeframe::Seconds(n) => {
            let d = i64::from(n) * 1000;
            d > 0 && open.rem_euclid(d) == 0 && next.checked_sub(open) == Some(d)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venue_buckets_follow_utc_grid_week_starts_and_calendar_months() {
        let t = |s: &str| {
            chrono::DateTime::parse_from_rfc3339(s)
                .unwrap()
                .timestamp_millis()
        };
        let monday = t("2024-01-01T00:00:00Z");
        let friday = t("2024-01-05T00:00:00Z");
        assert!(valid_bucket(
            monday,
            monday + 7 * 86_400_000 - 1,
            Timeframe::Weeks(1)
        ));
        assert!(!valid_bucket(
            friday,
            friday + 7 * 86_400_000 - 1,
            Timeframe::Weeks(1)
        ));
        let feb = t("2024-02-01T00:00:00Z");
        let march = t("2024-03-01T00:00:00Z");
        assert!(valid_bucket(feb, march - 1, Timeframe::Months(1)));
        assert!(!valid_bucket(
            feb,
            march - 86_400_000 - 1,
            Timeframe::Months(1)
        ));
        assert!(valid_bucket(monday, monday + 299999, Timeframe::Minutes(5)));
        assert!(!valid_bucket(
            monday + 1000,
            monday + 300999,
            Timeframe::Minutes(5)
        ));
        assert!(!valid_bucket(
            monday,
            monday + 300000,
            Timeframe::Minutes(5)
        ));
    }
    #[test]
    fn rejects_wrong_instrument_invalid_price_and_timestamp() {
        let row=br#"{"symbols":[{"symbol":"BTCUSDT","baseAsset":"BTC","quoteAsset":"USDT","isSpotTradingAllowed":true,"status":"TRADING"}]}"#;
        assert_eq!(
            BinanceFeed::parse_pair(row, "BTCUSDT")
                .unwrap()
                .currency
                .as_deref(),
            Some("USDT")
        );
        assert!(BinanceFeed::parse_pair(row, "BTCUSD").is_err());
        assert!(BinanceFeed::parse_klines_json("[[9223372036854775807,1,1,1,1,1]]").is_err());
        assert!(BinanceFeed::parse_klines_json("[[100,1,1,1,2,1]]").is_err());
        assert!(BinanceFeed::parse_trade(
            r#"{"s":"BTCUSDT","T":1700000001000,"p":"1","q":"1","m":false}"#,
            Some("ETHUSDT")
        )
        .is_err());
    }
    #[test]
    fn rejects_no_event_type_unrelated_stream_future_and_non_trade_shapes() {
        let raw = r#"{"stream":"btcusdt@trade","data":{"e":"trade","s":"BTCUSDT","T":1700000000000,"p":"123","q":"1","m":false}}"#;
        assert!(BinanceFeed::parse_trade(raw, Some("BTCUSDT")).is_ok());
        assert!(
            BinanceFeed::parse_trade(&raw.replace("btcusdt@trade", "ethusdt@trade"), None).is_err()
        );
        assert!(
            BinanceFeed::parse_trade(&raw.replace("1700000000000", "9000000000000"), None).is_err()
        );
        assert!(
            BinanceFeed::parse_trade(&raw.replace("\"trade\"", "\"bookTicker\""), None).is_err()
        );
        assert!(BinanceFeed::parse_klines_json("[[1700000000000,1,2,1,1,3]]").is_err());
    }
    #[test]
    fn parses_binance_klines_and_trade_payloads() {
        assert_eq!(SPOT_PUBLIC, "https://data-api.binance.vision");
        assert_eq!(BINANCE_WS_BASES[0], "wss://data-stream.binance.vision");

        let klines_json = r#"[
            [1700000000000, "95000.50", "95250.00", "94800.25", "95100.75", "124.5", 1700000059999, "11875000", 20, "50", "4750000", "0"]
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

        let combined_json = r#"{"stream":"btcusdt@trade","data":{"e":"trade","E":1700000002000,"s":"BTCUSDT","T":1700000002000,"p":"95135.50","q":"0.40","m":true}}"#;
        let combined_tick = BinanceFeed::parse_trade_json(combined_json).unwrap();
        assert_eq!(combined_tick.price, Price::from_f64(95_135.5));
        assert_eq!(combined_tick.quantity, Quantity::from_f64(0.40));
        assert!(combined_tick.is_buyer_maker);
    }
}
