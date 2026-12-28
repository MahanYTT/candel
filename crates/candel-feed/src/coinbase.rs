// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::{
    event::FeedError,
    stocks::request,
    validated::{candle, malformed},
    SearchHit,
};
use candel_core::{Candle, Price, Quantity, Tick, Timeframe};
use serde::Deserialize;
use std::time::Duration;

const COINBASE_REST_BASE: &str = "https://api.exchange.coinbase.com";

/// Coinbase Exchange REST & WebSocket market data adapter (pure-Rust TLS).
#[derive(Debug, Clone)]
pub struct CoinbaseFeed {
    client: reqwest::Client,
}

impl Default for CoinbaseFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl CoinbaseFeed {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Candel/0.2 (https://candel.app)")
            .build()
            .expect("reqwest client builds");
        Self { client }
    }

    pub fn granularity_secs(tf: Timeframe) -> Result<u32, FeedError> {
        match tf {
            Timeframe::Minutes(1) => Ok(60),
            Timeframe::Minutes(5) => Ok(300),
            Timeframe::Minutes(15) => Ok(900),
            Timeframe::Hours(1) => Ok(3600),
            Timeframe::Hours(6) => Ok(21600),
            Timeframe::Days(1) => Ok(86400),
            other => Err(FeedError::UnsupportedTimeframe(other.label())),
        }
    }

    fn product_id(raw: &str) -> Result<String, FeedError> {
        let valid = |s: &str| {
            !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        if !raw
            .split_once('-')
            .is_some_and(|(base, quote)| valid(base) && valid(quote))
        {
            return Err(FeedError::InvalidQuery(
                "expected a Coinbase product such as BTC-USD",
            ));
        }
        Ok(raw.to_ascii_uppercase())
    }

    pub(crate) async fn lookup_product(&self, ticker: &str) -> Result<SearchHit, FeedError> {
        let id = Self::product_id(ticker)?;
        let raw = request(
            self.client
                .get(format!("{COINBASE_REST_BASE}/products/{id}")),
            "Coinbase",
            64 * 1024,
        )
        .await?;
        Self::parse_product(&raw, &id)
    }

    fn parse_product(raw: &[u8], ticker: &str) -> Result<SearchHit, FeedError> {
        #[derive(Deserialize)]
        struct Product {
            id: String,
            base_currency: String,
            quote_currency: String,
            status: String,
            trading_disabled: bool,
        }
        let row: Product = serde_json::from_slice(raw)?;
        if row.id != ticker || format!("{}-{}", row.base_currency, row.quote_currency) != ticker {
            return Err(FeedError::IdentityMismatch("Coinbase"));
        }
        if row.status != "online" || row.trading_disabled {
            return Err(FeedError::NoData("Coinbase"));
        }
        Ok(SearchHit {
            symbol: candel_core::Symbol::new("COINBASE", ticker),
            exchange_name: "COINBASE".into(),
            name: format!("{} / {}", row.base_currency, row.quote_currency),
            kind: "Spot".into(),
            currency: Some(row.quote_currency),
            source: "Coinbase".into(),
        })
    }

    /// Fetches historical candles from Coinbase Exchange (`[time, low, high, open, close, volume]`).
    pub async fn fetch_historical_candles(
        &self,
        product_id: &str,
        timeframe: Timeframe,
    ) -> Result<Vec<Candle>, FeedError> {
        let product_id = Self::product_id(product_id)?;
        let granularity = Self::granularity_secs(timeframe)?;
        let url =
            format!("{COINBASE_REST_BASE}/products/{product_id}/candles?granularity={granularity}");
        let body = request(self.client.get(url), "Coinbase", 512 * 1024).await?;
        Self::parse_candles_json(
            std::str::from_utf8(&body).map_err(|_| malformed("invalid Coinbase response"))?,
        )
    }

    /// Parses Coinbase `/candles` response and returns candles sorted oldest-to-newest.
    pub fn parse_candles_json(raw: &str) -> Result<Vec<Candle>, FeedError> {
        let rows: Vec<[f64; 6]> = serde_json::from_str(raw)?;
        let mut candles = Vec::with_capacity(rows.len());
        for [stamp, low, high, open, close, volume] in rows {
            let ns = (stamp as i64)
                .checked_mul(1_000_000_000)
                .filter(|v| *v > 0 && stamp.fract() == 0.0)
                .ok_or_else(|| malformed("invalid Coinbase timestamp"))?;
            candles.push(candle(ns, [open, high, low, close, volume])?);
        }
        candles.sort_by_key(|c| c.timestamp_ns);
        Ok(candles)
    }

    /// Parses a Coinbase WebSocket `match` message into a canonical Tick.
    pub fn parse_match_json(raw: &str) -> Result<Option<Tick>, FeedError> {
        #[derive(Deserialize)]
        struct RawMatch {
            #[serde(rename = "type")]
            msg_type: String,
            price: Option<String>,
            size: Option<String>,
            side: Option<String>,
            time: Option<String>,
        }
        let parsed: RawMatch = serde_json::from_str(raw)?;
        if parsed.msg_type != "match" && parsed.msg_type != "last_match" {
            return Ok(None);
        }
        let price: f64 = parsed
            .price
            .as_deref()
            .ok_or_else(|| FeedError::MalformedPayload("missing match price".into()))?
            .parse()
            .map_err(|_| FeedError::MalformedPayload("bad match price".into()))?;
        let size: f64 = parsed
            .size
            .as_deref()
            .ok_or_else(|| FeedError::MalformedPayload("missing match size".into()))?
            .parse()
            .map_err(|_| FeedError::MalformedPayload("bad match size".into()))?;
        let is_buyer_maker = parsed.side.as_deref() == Some("buy");

        let stamp = parsed
            .time
            .as_deref()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
            .and_then(|dt| dt.timestamp_nanos_opt())
            .ok_or_else(|| malformed("missing trade timestamp"))?;
        candle(stamp, [price, price, price, price, size])?;
        Ok(Some(Tick {
            timestamp_ns: stamp,
            price: Price::from_f64(price),
            quantity: Quantity::from_f64(size),
            is_buyer_maker,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_venue_currency_and_actual_trade_time() {
        let row=br#"{"id":"BTC-USD","base_currency":"BTC","quote_currency":"USD","status":"online","trading_disabled":false}"#;
        assert!(CoinbaseFeed::parse_product(row, "BTC-USDT").is_err());
        assert!(CoinbaseFeed::parse_product(row, "BTC-USD").is_ok());
        assert!(CoinbaseFeed::product_id("BTC-USD?bad").is_err());
        assert!(CoinbaseFeed::parse_candles_json("[[1,2,3,4,3,1]]").is_err());
        let tick=CoinbaseFeed::parse_match_json(r#"{"type":"match","price":"1","size":"2","time":"2024-01-01T00:00:00Z","sequence":42}"#).unwrap().unwrap();
        assert_eq!(tick.timestamp_ns, 1_704_067_200_000_000_000);
    }
    #[test]
    fn parses_and_sorts_coinbase_candles() {
        // Coinbase returns newest-first: [time, low, high, open, close, volume]
        let raw = r#"[
            [1700000060, 94900.0, 95200.0, 95000.0, 95150.0, 12.5],
            [1700000000, 94800.0, 95050.0, 94850.0, 95000.0, 9.25]
        ]"#;
        let candles = CoinbaseFeed::parse_candles_json(raw).unwrap();
        assert_eq!(candles.len(), 2);
        assert!(candles[0].timestamp_ns < candles[1].timestamp_ns);
        assert_eq!(candles[0].open, Price::from_f64(94_850.0));
        assert_eq!(candles[1].close, Price::from_f64(95_150.0));
    }
}
