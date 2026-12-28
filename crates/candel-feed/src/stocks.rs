// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Public SEC discovery, or opt-in Twelve Data search and market history.
//! No unofficial endpoints, impersonated user agents or automatic key retries.

use crate::{
    search::{
        currency_code, equity_kind, provider_search, valid_exchange, valid_mic, valid_ticker,
        Directory, Query,
    },
    validated::{as_of, chronological, malformed, parse_row},
    AssetClass, FeedError, LoadedSeries, SearchHit,
};
use candel_core::{Symbol, Timeframe};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION},
    Client, RequestBuilder,
};
use serde::Deserialize;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const SEC: &str = "SEC directory";
const SEC_URL: &str = "https://www.sec.gov/files/company_tickers_exchange.json";
const TD: &str = "Twelve Data";
const TD_SEARCH: &str = "https://api.twelvedata.com/symbol_search";
const TD_SERIES: &str = "https://api.twelvedata.com/time_series";
const KEY: &str = "TWELVE_DATA_API_KEY";
const DIRECTORY_TTL: Duration = Duration::from_secs(4 * 60 * 60);
const RETRY_DELAY: Duration = Duration::from_secs(30);

#[derive(Default, Debug)]
struct Cache {
    directory: Option<Directory>,
    retry_after: Option<Instant>,
    imported: Option<Directory>,
}

#[derive(Clone, Debug)]
pub struct StocksFeed {
    client: Client,
    cache: Arc<Mutex<Cache>>,
}

impl Default for StocksFeed {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn provider_error(provider: &'static str, code: u16) -> FeedError {
    match code {
        400 | 414 if provider != SEC => {
            FeedError::InvalidQuery("provider rejected the symbol, exchange or interval")
        }
        401 => FeedError::Authentication(provider),
        403 | 451 => FeedError::Forbidden(provider),
        404 if provider != SEC => FeedError::NoData(provider),
        429 | 418 => FeedError::RateLimited(provider),
        _ => FeedError::Unavailable(provider),
    }
}

/// Do not surface transport URLs, provider error bodies or request headers.
pub(crate) async fn request(
    builder: RequestBuilder,
    provider: &'static str,
    max: usize,
) -> Result<Vec<u8>, FeedError> {
    let mut res = builder
        .send()
        .await
        .map_err(|_| FeedError::Unavailable(provider))?;
    if !res.status().is_success() {
        if provider == SEC && res.status() == reqwest::StatusCode::FORBIDDEN {
            return Err(FeedError::SecRestricted);
        }
        return Err(provider_error(provider, res.status().as_u16()));
    }
    if res.content_length().is_some_and(|size| size > max as u64) {
        return Err(malformed("response too large"));
    }
    let mut raw = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| FeedError::Unavailable(provider))?
    {
        if chunk.len() > max - raw.len() {
            return Err(malformed("response too large"));
        }
        raw.extend_from_slice(&chunk);
    }
    Ok(raw)
}

fn key() -> Result<Option<HeaderValue>, FeedError> {
    match std::env::var(KEY) {
        Ok(value) if !value.trim().is_empty() => Ok(Some(auth_header(&value)?)),
        Err(std::env::VarError::NotUnicode(_)) => Err(FeedError::Authentication(TD)),
        _ => Ok(None),
    }
}
fn auth_header(secret: &str) -> Result<HeaderValue, FeedError> {
    let mut header = HeaderValue::from_str(&format!("apikey {}", secret.trim()))
        .map_err(|_| FeedError::Authentication(TD))?;
    header.set_sensitive(true);
    Ok(header)
}

fn response(raw: &[u8]) -> Result<serde_json::Value, FeedError> {
    let body: serde_json::Value =
        serde_json::from_slice(raw).map_err(|_| malformed("invalid Twelve Data JSON"))?;
    match body["status"].as_str() {
        Some("ok") if body.get("code").is_none() => Ok(body),
        Some("error") => Err(provider_error(
            TD,
            body["code"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(0),
        )),
        _ => Err(malformed("missing or inconsistent provider status")),
    }
}

impl StocksFeed {
    pub fn new() -> Self {
        let client = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent(concat!(
                "Candel/",
                env!("CARGO_PKG_VERSION"),
                " (+",
                env!("CARGO_PKG_REPOSITORY"),
                ")"
            ))
            .build()
            .expect("market data HTTPS client");
        Self {
            client,
            cache: Arc::default(),
        }
    }

    pub(crate) async fn load_sec_directory(
        &self,
        path: &std::path::Path,
    ) -> Result<usize, FeedError> {
        let path = path.to_owned();
        let directory = tokio::task::spawn_blocking(move || {
            use std::{fs::File, io::Read};
            const CAP: u64 = 8 * 1024 * 1024;
            let file = File::open(path).map_err(|_| malformed("cannot open SEC file"))?;
            let meta = file
                .metadata()
                .map_err(|_| malformed("cannot inspect SEC file"))?;
            if !meta.is_file() || meta.len() > CAP {
                return Err(malformed("expected SEC JSON up to 8 MiB"));
            }
            let mut raw = Vec::new();
            file.take(CAP + 1)
                .read_to_end(&mut raw)
                .map_err(|_| malformed("cannot read SEC file"))?;
            if raw.len() as u64 > CAP {
                return Err(malformed("SEC file exceeds 8 MiB"));
            }
            Directory::parse(&raw)
        })
        .await
        .map_err(|_| malformed("SEC import failed"))??;
        let size = directory.len();
        self.cache.lock().await.imported = Some(directory);
        Ok(size)
    }

    pub(crate) async fn search(
        &self,
        query: &Query,
        limit: usize,
    ) -> Result<Vec<SearchHit>, FeedError> {
        if let Some(directory) = self.cache.lock().await.imported.as_ref() {
            let mut hits = directory.search(query, limit)?;
            for hit in &mut hits {
                hit.source = "Local SEC file · unverified date and contents".into();
            }
            return Ok(hits);
        }
        if let Some(auth) = key()? {
            // One explicit query, never retries, even for an error within HTTP 200.
            let req = self
                .client
                .get(TD_SEARCH)
                .header(AUTHORIZATION, auth)
                .query(&[("symbol", query.provider_term()), ("outputsize", "120")]);
            let raw = request(req, TD, 1024 * 1024).await?;
            return provider_search(response(&raw)?, query, limit);
        }
        // Public SEC bulk metadata, cached in memory. Concurrent views share one
        // download. A stale directory never masks an outage as a missing listing.
        let mut cache = self.cache.lock().await;
        if let Some(dir) = cache.directory.as_ref().filter(|d| d.age() < DIRECTORY_TTL) {
            return dir.search(query, limit);
        }
        if cache
            .retry_after
            .is_some_and(|until| Instant::now() < until)
        {
            return Err(FeedError::Unavailable(SEC));
        }
        cache.retry_after = Some(Instant::now() + RETRY_DELAY);
        let raw = request(self.client.get(SEC_URL), SEC, 8 * 1024 * 1024).await?;
        let dir = Directory::parse(&raw)?;
        let matches = dir.search(query, limit);
        cache.directory = Some(dir);
        cache.retry_after = None;
        matches
    }

    pub async fn history(
        &self,
        symbol: &Symbol,
        hit: Option<&SearchHit>,
        tf: Timeframe,
        limit: usize,
    ) -> Result<LoadedSeries, FeedError> {
        if !valid_ticker(&symbol.ticker) || !valid_exchange(&symbol.exchange) || limit == 0 {
            return Err(FeedError::InvalidQuery(
                "select a valid listing and positive history length",
            ));
        }
        let interval = interval(tf)?;
        let auth = key()?.ok_or(FeedError::MissingKey)?;
        let venue = if valid_mic(&symbol.exchange)
            && !matches!(symbol.exchange.as_str(), "NYSE" | "AMEX" | "CBOE" | "BATS")
        {
            "mic_code"
        } else {
            "exchange"
        };
        let size = limit.min(5000).to_string();
        let req = self
            .client
            .get(TD_SERIES)
            .header(AUTHORIZATION, auth)
            .query(&[
                ("symbol", symbol.ticker.as_str()),
                (venue, symbol.exchange.as_str()),
                ("interval", interval),
                ("outputsize", size.as_str()),
                ("timezone", "UTC"),
                ("adjust", "none"),
            ]);
        let raw = request(req, TD, 4 * 1024 * 1024).await?;
        parse_history(response(&raw)?, symbol, hit, tf, limit.min(5000))
    }
}

fn interval(tf: Timeframe) -> Result<&'static str, FeedError> {
    match tf {
        Timeframe::Minutes(1) => Ok("1min"),
        Timeframe::Minutes(5) => Ok("5min"),
        Timeframe::Minutes(15) => Ok("15min"),
        Timeframe::Minutes(30) => Ok("30min"),
        Timeframe::Minutes(45) => Ok("45min"),
        Timeframe::Hours(1) => Ok("1h"),
        Timeframe::Hours(2) => Ok("2h"),
        Timeframe::Hours(4) => Ok("4h"),
        Timeframe::Hours(8) => Ok("8h"),
        Timeframe::Days(1) => Ok("1day"),
        Timeframe::Weeks(1) => Ok("1week"),
        Timeframe::Months(1) => Ok("1month"),
        _ => Err(FeedError::UnsupportedTimeframe(tf.label())),
    }
}

fn parse_history(
    body: serde_json::Value,
    symbol: &Symbol,
    hit: Option<&SearchHit>,
    tf: Timeframe,
    limit: usize,
) -> Result<LoadedSeries, FeedError> {
    #[derive(Deserialize)]
    struct Series {
        meta: Meta,
        values: Vec<Bar>,
    }
    #[derive(Deserialize)]
    struct Meta {
        symbol: String,
        exchange: String,
        mic_code: String,
        currency: String,
        interval: String,
        #[serde(rename = "type")]
        kind: String,
    }
    #[derive(Deserialize)]
    struct Bar {
        datetime: String,
        open: String,
        high: String,
        low: String,
        close: String,
        volume: String,
    }
    let Series { meta, values } =
        serde_json::from_value(body).map_err(|_| malformed("missing stock metadata or OHLCV"))?;
    if !meta.symbol.eq_ignore_ascii_case(&symbol.ticker)
        || !valid_exchange(&meta.exchange)
        || !valid_mic(&meta.mic_code)
        || !currency_code(&meta.currency)
        || (!meta.mic_code.eq_ignore_ascii_case(&symbol.exchange)
            && !meta.exchange.eq_ignore_ascii_case(&symbol.exchange))
        || meta.interval != interval(tf)?
        || !equity_kind(&meta.kind)
        || hit.is_some_and(|h| {
            h.symbol != *symbol
                || !h.exchange_name.eq_ignore_ascii_case(&meta.exchange)
                || h.currency.as_ref().is_some_and(|c| c != &meta.currency)
                || (h.kind != "SEC directory"
                    && (h.kind != meta.kind || h.symbol.exchange != meta.mic_code))
        })
    {
        return Err(FeedError::IdentityMismatch(TD));
    }
    let daily = matches!(
        tf,
        Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_)
    );
    let mut bars = Vec::with_capacity(values.len());
    for row in values {
        bars.push(parse_row(
            &row.datetime,
            daily,
            [&row.open, &row.high, &row.low, &row.close, &row.volume],
        )?);
    }
    chronological(&mut bars, TD)?;
    if bars.len() > limit {
        bars.drain(..bars.len() - limit);
    }
    Ok(LoadedSeries {
        symbol: symbol.clone(),
        asset_class: if meta.kind == "ETF" {
            AssetClass::Etf
        } else {
            AssetClass::Stock
        },
        source_label: format!(
            "Twelve Data · {} {} · {} · {} · may be delayed",
            meta.exchange,
            meta.mic_code,
            meta.currency,
            as_of(&bars, daily)?
        ),
        candles: bars,
        is_live_source: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::Price;
    use serde_json::json;

    fn sample() -> serde_json::Value {
        json!({"status":"ok","meta":{
            "symbol":"EXM","exchange":"NASDAQ","mic_code":"XNAS","interval":"1day","currency":"USD","type":"Common Stock"
        },"values":[
            {"datetime":"2024-01-03","open":"10","high":"12","low":"9","close":"11","volume":"200"},
            {"datetime":"2024-01-02","open":"9","high":"11","low":"8","close":"10","volume":"100"}
        ]})
    }
    fn hit() -> SearchHit {
        SearchHit {
            symbol: Symbol::new("XNAS", "EXM"),
            exchange_name: "NASDAQ".into(),
            name: "Example".into(),
            kind: "Common Stock".into(),
            currency: Some("USD".into()),
            source: "Twelve Data".into(),
        }
    }
    fn parse(body: serde_json::Value) -> Result<LoadedSeries, FeedError> {
        let hit = hit();
        parse_history(body, &hit.symbol, Some(&hit), Timeframe::Days(1), 5)
    }
    #[test]
    fn quote_identity_and_snapshot_time_preserved_without_live_claim() {
        let series = parse(sample()).unwrap();
        assert_eq!(series.symbol, hit().symbol);
        assert_eq!(series.candles[0].close, Price::from_f64(10.0));
        assert_eq!(series.candles[1].close, Price::from_f64(11.0));
        assert!(!series.is_live_source);
        for term in [
            "Twelve Data",
            "NASDAQ",
            "XNAS",
            "USD",
            "session 2024-01-03",
            "may be delayed",
        ] {
            assert!(series.source_label.contains(term))
        }
        let mut body = sample();
        body["meta"]["interval"] = json!("15min");
        body["values"][0]["datetime"] = json!("2024-01-03 14:30:00");
        body["values"][1]["datetime"] = json!("2024-01-03 14:15:00");
        let h = hit();
        let s = parse_history(body, &h.symbol, Some(&h), Timeframe::Minutes(15), 1).unwrap();
        assert_eq!(s.candles.len(), 1);
        assert!(s.source_label.contains("bar 2024-01-03 14:30 UTC"));
    }
    #[test]
    fn rejects_wrong_returned_symbol_venue_currency_type_or_interval() {
        for (field, value) in [
            ("symbol", "XYZ"),
            ("exchange", "NYSE"),
            ("mic_code", "XNYS"),
            ("currency", "CAD"),
            ("type", "ETF"),
            ("interval", "1week"),
        ] {
            let mut s = sample();
            s["meta"][field] = json!(value);
            assert!(
                matches!(parse(s), Err(FeedError::IdentityMismatch(_))),
                "{field}"
            );
        }
        let mut s = sample();
        s["meta"]["exchange"] = json!("NYSE");
        assert!(matches!(
            parse_history(
                s,
                &Symbol::new("NASDAQ", "EXM"),
                None,
                Timeframe::Days(1),
                1
            ),
            Err(FeedError::IdentityMismatch(_))
        ));
    }
    #[test]
    fn never_repairs_invalid_prices_times_or_missing_volume() {
        for (field, value) in [
            ("datetime", "2024-01-02"),
            ("datetime", "2100-01-03"),
            ("datetime", "2024-02-31"),
            ("high", "9"),
            ("low", "11"),
            ("volume", "-2"),
            ("open", "NaN"),
            ("close", "0"),
            ("high", "1e999"),
        ] {
            let mut s = sample();
            s["values"][0][field] = json!(value);
            assert!(parse(s).is_err(), "{field}: {value}");
        }
        let mut s = sample();
        s["values"][1]["volume"] = json!(null);
        assert!(parse(s).is_err());
        let mut empty = sample();
        empty["values"] = json!([]);
        assert!(matches!(parse(empty), Err(FeedError::NoData(_))));
    }
    #[test]
    fn no_credentials_leak_and_errors_are_distinct() {
        let token = auth_header("test-key").unwrap();
        assert!(token.is_sensitive());
        assert!(!format!("{token:?}").contains("test-key"));
        assert!(auth_header("bad\nkey").is_err());
        let err = |code| {
            let raw = json!({"status":"error","code":code,"message":"key must never be shown"})
                .to_string();
            let e = response(raw.as_bytes()).unwrap_err();
            assert!(!e.to_string().contains("must never"));
            e
        };
        assert!(matches!(err(401), FeedError::Authentication(_)));
        assert!(matches!(err(403), FeedError::Forbidden(_)));
        assert!(matches!(err(404), FeedError::NoData(_)));
        assert!(matches!(err(429), FeedError::RateLimited(_)));
        assert!(matches!(err(503), FeedError::Unavailable(_)));
        assert!(response(b"bad gateway").is_err());
        assert!(response(br#"{"status":"ok","code":503}"#).is_err());
        assert!(matches!(
            interval(Timeframe::Seconds(15)),
            Err(FeedError::UnsupportedTimeframe(_))
        ));
    }
}
