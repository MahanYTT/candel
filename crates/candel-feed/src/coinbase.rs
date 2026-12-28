// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::{
    event::FeedError,
    public_access::PublicAccess,
    validated::{chronological, exact_candle, fixed, malformed, past_timestamp_ns, wire_fixed},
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
    access: PublicAccess,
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
            .user_agent(concat!(
                "Candel/",
                env!("CARGO_PKG_VERSION"),
                " (+https://candel.app)"
            ))
            .build()
            .expect("reqwest client builds");
        Self {
            client,
            access: PublicAccess::new("Coinbase"),
        }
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
        let raw = self
            .access
            .get(
                self.client
                    .get(format!("{COINBASE_REST_BASE}/products/{id}")),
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
            reference_provider: Some(crate::ReferenceProvider::Coinbase),
            symbol: candel_core::Symbol::new("COINBASE", ticker),
            exchange_name: "COINBASE".into(),
            name: format!("{} / {}", row.base_currency, row.quote_currency),
            kind: "Spot".into(),
            currency: Some(row.quote_currency),
            source: "Coinbase".into(),
        })
    }

    /// Up to 300 actual Coinbase observations, with no synthetic gap fillers.
    pub async fn fetch_historical_candles(
        &self,
        id: &str,
        tf: Timeframe,
    ) -> Result<Vec<Candle>, FeedError> {
        self.fetch_windowed_candles(id, tf, 300).await
    }
    /// Request the latest N *intervals*. Coinbase can omit buckets without
    /// trades or pad before "start"; neither is an invitation to invent candles.
    pub async fn fetch_windowed_candles(
        &self,
        id: &str,
        tf: Timeframe,
        limit: usize,
    ) -> Result<Vec<Candle>, FeedError> {
        let id = Self::product_id(id)?;
        let step = i64::from(Self::granularity_secs(tf)?);
        if !(1..=5000).contains(&limit) {
            return Err(FeedError::InvalidQuery("choose 1 to 5000 intervals"));
        }
        let now = crate::quote::unix_now()?;
        let url = format!("{COINBASE_REST_BASE}/products/{id}/candles");
        let mut all = Vec::with_capacity(limit);
        for (page, (start, end)) in coinbase_windows(now, step, limit)?.into_iter().enumerate() {
            if page > 0 {
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            let iso = |t| {
                chrono::DateTime::<chrono::Utc>::from_timestamp(t, 0)
                    .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                    .ok_or_else(|| malformed("Coinbase request time out of range"))
            };
            let req = self.client.get(&url).query(&[
                ("granularity", step.to_string()),
                ("start", iso(start)?),
                ("end", iso(end)?),
            ]);
            let raw = self.access.get(req, 512 * 1024).await?;
            let bars = Self::parse_candles_json(
                std::str::from_utf8(&raw).map_err(|_| malformed("invalid Coinbase response"))?,
            )?;
            all.extend(coinbase_page(bars, start, end, step)?);
        }
        chronological(&mut all, "Coinbase")?;
        Ok(all)
    }

    /// Parses Coinbase `/candles` response and returns candles sorted oldest-to-newest.
    pub fn parse_candles_json(raw: &str) -> Result<Vec<Candle>, FeedError> {
        use serde_json::value::RawValue;
        let rows: Vec<[&RawValue; 6]> = serde_json::from_str(raw)?;
        if rows.len() > 1000 {
            return Err(malformed("excessive Coinbase candle response"));
        }
        let mut candles = Vec::with_capacity(rows.len());
        for [stamp, low, high, open, close, volume] in rows {
            let sec = stamp
                .get()
                .parse()
                .map_err(|_| malformed("invalid Coinbase epoch seconds"))?;
            candles.push(exact_candle(
                past_timestamp_ns(sec, 1_000_000_000)?,
                [
                    wire_fixed(open)?,
                    wire_fixed(high)?,
                    wire_fixed(low)?,
                    wire_fixed(close)?,
                    wire_fixed(volume)?,
                ],
            )?);
        }
        // A valid no-trades window may be empty; the final requested series
        // rejects an all-empty response, never drawing invented no-trade bars.
        if !candles.is_empty() {
            chronological(&mut candles, "Coinbase")?;
        }
        Ok(candles)
    }

    /// Parses a Coinbase WebSocket `match` message into a canonical Tick.
    pub fn parse_match_json(raw: &str) -> Result<Option<Tick>, FeedError> {
        Self::parse_match(raw, None)
    }
    /// For an active subscription, match both the message type and the product
    /// identity before delivering a trade into that symbol's series.
    pub fn parse_match_for_product(raw: &str, product: &str) -> Result<Option<Tick>, FeedError> {
        let expected = Self::product_id(product)?;
        Self::parse_match(raw, Some(&expected))
    }
    fn parse_match(raw: &str, expected: Option<&str>) -> Result<Option<Tick>, FeedError> {
        #[derive(Deserialize)]
        struct RawMatch {
            #[serde(rename = "type")]
            msg_type: String,
            product_id: Option<String>,
            price: Option<String>,
            size: Option<String>,
            side: Option<String>,
            time: Option<String>,
        }
        let parsed: RawMatch = serde_json::from_str(raw)?;
        // last_match is the initial subscription snapshot, not a new execution.
        if parsed.msg_type != "match" {
            return Ok(None);
        }
        let product = parsed
            .product_id
            .as_deref()
            .ok_or_else(|| malformed("missing Coinbase product ID"))?;
        if Self::product_id(product)? != product || expected.is_some_and(|s| s != product) {
            return Err(FeedError::IdentityMismatch("Coinbase"));
        }
        let price = Price(fixed(
            parsed
                .price
                .as_deref()
                .ok_or_else(|| malformed("missing match price"))?,
        )?);
        let quantity = Quantity(fixed(
            parsed
                .size
                .as_deref()
                .ok_or_else(|| malformed("missing match size"))?,
        )?);
        if price.0 <= 0 || quantity.0 <= 0 {
            return Err(malformed("trade price and quantity must be positive"));
        }
        // The Exchange match channel reports the maker side; absence is not a buy.
        let is_buyer_maker = match parsed.side.as_deref() {
            Some("buy") => true,
            Some("sell") => false,
            _ => return Err(malformed("missing or invalid Coinbase maker side")),
        };

        let stamp = parsed
            .time
            .as_deref()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
            .and_then(|dt| dt.timestamp_nanos_opt())
            .ok_or_else(|| malformed("missing trade timestamp"))?;
        let stamp = past_timestamp_ns(stamp, 1)?;
        Ok(Some(Tick {
            timestamp_ns: stamp,
            price,
            quantity,
            is_buyer_maker,
        }))
    }
}

fn coinbase_windows(end: i64, step: i64, count: usize) -> Result<Vec<(i64, i64)>, FeedError> {
    if end <= 0 || step <= 0 || !(1..=5000).contains(&count) {
        return Err(malformed("invalid Coinbase history window"));
    }
    let mut through = end;
    let mut left = count;
    let mut windows = Vec::with_capacity(count.div_ceil(300));
    while left > 0 {
        let width = left.min(300);
        let aligned = through - through.rem_euclid(step);
        let start = aligned
            .checked_sub((width as i64 - 1) * step)
            .filter(|x| *x >= 0)
            .ok_or_else(|| malformed("Coinbase window before supported epoch"))?;
        windows.push((start, through));
        left -= width;
        through = start - 1;
    }
    Ok(windows)
}
fn coinbase_page(
    bars: Vec<Candle>,
    start: i64,
    end: i64,
    step: i64,
) -> Result<Vec<Candle>, FeedError> {
    let mut result = Vec::with_capacity(bars.len().min(300));
    for c in bars {
        let sec = c.timestamp_ns / 1_000_000_000;
        if c.timestamp_ns % 1_000_000_000 != 0 || sec % step != 0 || sec > end {
            return Err(malformed(
                "Coinbase bar outside the requested interval or end",
            ));
        }
        if sec >= start {
            result.push(c);
        }
    }
    if result.len() > 300 {
        return Err(malformed("too many Coinbase bars in requested window"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicitly_bounded_pages_preserve_gaps_and_remove_prestart_padding() {
        let end = 1_704_102_999;
        let windows = coinbase_windows(end, 300, 601).unwrap();
        assert_eq!(windows.len(), 3);
        assert!(windows.windows(2).all(|p| p[0].0 == p[1].1 + 1));
        assert_eq!(windows[0].1, end);
        let mut bucket_count = 0;
        for &(start, stop) in &windows {
            let width = (stop / 300 - start / 300) + 1;
            assert!((1..=300).contains(&width));
            bucket_count += width;
        }
        assert_eq!(bucket_count, 601);
        let start = windows[0].0;
        let candle = |s| Candle {
            timestamp_ns: s * 1_000_000_000,
            open: Price(1),
            high: Price(1),
            low: Price(1),
            close: Price(1),
            volume: Quantity(0),
        };
        let out = coinbase_page(
            vec![candle(start - 300), candle(start), candle(start + 600)],
            start,
            start + 899,
            300,
        )
        .unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].timestamp_ns - out[0].timestamp_ns, 600_000_000_000);
        assert!(coinbase_page(vec![candle(start + 601)], start, start + 899, 300).is_err());
        assert!(coinbase_page(vec![candle(start + 900)], start, start + 899, 300).is_err());
        assert!(coinbase_windows(end, 300, 5001).is_err());
    }
    #[test]
    fn a_subscription_initial_match_is_not_counted_as_an_additional_execution() {
        assert!(CoinbaseFeed::parse_match_json(r#"{"type":"last_match","product_id":"BTC-USD","time":"2024-01-01T01:00:00Z","side":"buy","size":"2","price":"4"}"#).unwrap().is_none());
    }
    #[test]
    fn validates_venue_currency_and_actual_trade_time() {
        let row=br#"{"id":"BTC-USD","base_currency":"BTC","quote_currency":"USD","status":"online","trading_disabled":false}"#;
        assert!(CoinbaseFeed::parse_product(row, "BTC-USDT").is_err());
        assert!(CoinbaseFeed::parse_product(row, "BTC-USD").is_ok());
        assert!(CoinbaseFeed::product_id("BTC-USD?bad").is_err());
        assert!(CoinbaseFeed::parse_candles_json("[[1,2,3,4,3,1]]").is_err());
        let tick=CoinbaseFeed::parse_match_json(r#"{"type":"match","product_id":"BTC-USD","price":"1","size":"2","side":"buy","time":"2024-01-01T00:00:00Z","sequence":42}"#).unwrap().unwrap();
        assert_eq!(tick.timestamp_ns, 1_704_067_200_000_000_000);
    }
    #[test]
    fn raw_numeric_precision_time_and_identity_are_checked() {
        let px = "90071992.54740993";
        let data = format!("[[1700000000,{px},{px},{px},{px},1.00000001]]");
        let bars = CoinbaseFeed::parse_candles_json(&data).unwrap();
        assert_eq!(bars[0].close.raw(), 9_007_199_254_740_993);
        for bad in [
            "[[9999999999,1,1,1,1,2]]",
            "[[1700000000,1,1,1,1,0.000000001]]",
            "[[1,1,1,1,1,2],[1,1,1,1,1,2]]",
        ] {
            assert!(CoinbaseFeed::parse_candles_json(bad).is_err());
        }
        let valid = r#"{"type":"match","product_id":"BTC-USD","price":"123","size":"1","side":"sell","time":"2024-01-03T11:00:00Z"}"#;
        assert!(CoinbaseFeed::parse_match_for_product(valid, "ETH-USD").is_err());
        assert!(CoinbaseFeed::parse_match_for_product(valid, "BTC-USD")
            .unwrap()
            .is_some());
        assert!(CoinbaseFeed::parse_match_json(&valid.replace("sell", "other")).is_err());
        assert!(CoinbaseFeed::parse_match_json(&valid.replace("2024", "2199")).is_err());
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
