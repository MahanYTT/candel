// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! New clients use this exact-identity, precision-preserving history contract.
//! Unlike the legacy bare-array endpoint, it cannot represent data without
//! actual provider metadata, and never responds with requested metadata echoed
//! as if it were the provider's. Current scope: Twelve Data equities/ETFs.
use super::{parse_timeframe, provider_error, AppState};
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use candel_core::{Symbol, Timeframe};
use candel_feed::{ObservedStockBar, StockHistoryIdentity};
use candel_store::atomic_file;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistoryQuery {
    exchange: String,
    ticker: String,
    currency: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    source: Option<String>,
    #[serde(default = "super::default_tf")]
    tf: String,
    #[serde(default = "super::default_limit")]
    limit: usize,
}
#[derive(Serialize)]
struct WireBar {
    timestamp_ms: i64,
    open: String,
    high: String,
    low: String,
    close: String,
    volume: Option<String>,
}
pub(crate) fn decimal(raw: i64) -> String {
    let n = raw.unsigned_abs();
    format!(
        "{}{}.{:08}",
        if raw < 0 { "-" } else { "" },
        n / 100_000_000,
        n % 100_000_000
    )
}
impl From<&ObservedStockBar> for WireBar {
    fn from(c: &ObservedStockBar) -> Self {
        Self {
            timestamp_ms: c.timestamp_ns.div_euclid(1_000_000),
            open: decimal(c.open.raw()),
            high: decimal(c.high.raw()),
            low: decimal(c.low.raw()),
            close: decimal(c.close.raw()),
            volume: c.volume.map(|v| decimal(v.0)),
        }
    }
}
#[derive(Serialize)]
struct Listing {
    symbol: String,
    exchange: String,
    mic_code: String,
    currency: String,
    instrument_type: String,
}
#[derive(Serialize)]
struct HistoryResponse {
    schema_version: u8,
    provider: &'static str,
    source: &'static str,
    listing: Listing,
    interval: String,
    exchange_timezone: Option<String>,
    timezone: &'static str,
    timestamp_kind: &'static str,
    as_of_ms: i64,
    saved_at_ms: Option<i64>,
    delayed_possible: bool,
    bars: Vec<WireBar>,
}
fn encode(
    symbol: &Symbol,
    expected_currency: Option<&str>,
    tf: Timeframe,
    bars: &[ObservedStockBar],
    identity: StockHistoryIdentity,
) -> Result<HistoryResponse, (StatusCode, String)> {
    if symbol.ticker != identity.symbol
        || !(symbol.exchange.eq_ignore_ascii_case(&identity.exchange)
            || symbol.exchange.eq_ignore_ascii_case(&identity.mic_code))
        || expected_currency.is_some_and(|c| c != identity.currency.as_str())
    {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "provider listing or currency does not match the selection; history withheld".into(),
        ));
    }
    let bars: Vec<_> = bars.iter().map(WireBar::from).collect();
    let as_of_ms = bars
        .last()
        .ok_or((StatusCode::NOT_FOUND, "no provider bars".to_owned()))?
        .timestamp_ms;
    Ok(HistoryResponse {
        schema_version: 1,
        provider: "Twelve Data",
        source: "provider",
        listing: Listing {
            symbol: identity.symbol,
            exchange: identity.exchange,
            mic_code: identity.mic_code,
            currency: identity.currency,
            instrument_type: identity.instrument_type,
        },
        interval: identity.interval,
        exchange_timezone: identity.exchange_timezone,
        timezone: "UTC",
        timestamp_kind: if matches!(
            tf,
            Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_)
        ) {
            "session_date"
        } else {
            "bar_open"
        },
        as_of_ms,
        saved_at_ms: None,
        delayed_possible: true,
        bars,
    })
}
const HISTORY_BYTES: usize = 1024 * 1024;
const MAX_CACHED_BARS: usize = 2000;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CacheRecord {
    version: u8,
    saved_at_ms: i64,
    meta: StockHistoryIdentity,
    tf: Timeframe,
    bars: Vec<ObservedStockBar>,
}
fn cache_file(
    dir: &Path,
    symbol: &Symbol,
    unit: &str,
    tf: Timeframe,
) -> Result<PathBuf, io::Error> {
    cache_path(dir, symbol, unit, tf, false)
}
fn cache_path(
    dir: &Path,
    symbol: &Symbol,
    unit: &str,
    tf: Timeframe,
    legacy: bool,
) -> io::Result<PathBuf> {
    use std::fmt::Write as _;
    fn component(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() * 2);
        for b in raw.bytes() {
            let _ = write!(out, "{b:02x}");
        }
        out
    }
    if [&symbol.exchange, &symbol.ticker]
        .iter()
        .any(|s| s.is_empty() || s.len() > 96 || s.chars().any(char::is_control))
        || unit.len() != 3
        || !unit.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid cached listing identity",
        ));
    }
    Ok(dir
        .join(if legacy {
            "market-history-v1"
        } else {
            "market-history-v2"
        })
        .join(component(&symbol.exchange.to_ascii_uppercase()))
        .join(if legacy {
            component(&symbol.ticker.to_ascii_uppercase())
        } else {
            component(&symbol.ticker)
        })
        .join(component(unit))
        .join(format!("{}.json", component(&tf.label()))))
}
fn read_record(
    file: &Path,
    symbol: &Symbol,
    unit: &str,
    tf: Timeframe,
) -> io::Result<Option<CacheRecord>> {
    read_path(file, symbol, unit, tf, false)
}
// Older versions uppercased ticker names in their file keys. Preserve them on
// disk, but use an old record only if its provider metadata matches exactly.
// New writes always use case-preserving keys and never touch or replace v1.
fn read_saved(
    dir: &Path,
    symbol: &Symbol,
    unit: &str,
    tf: Timeframe,
) -> io::Result<Option<CacheRecord>> {
    if let Some(record) = read_record(&cache_file(dir, symbol, unit, tf)?, symbol, unit, tf)? {
        return Ok(Some(record));
    }
    read_path(
        &cache_path(dir, symbol, unit, tf, true)?,
        symbol,
        unit,
        tf,
        true,
    )
}
fn verified_interval(tf: Timeframe, raw: &str) -> bool {
    matches!(
        (tf, raw),
        (Timeframe::Minutes(1), "1min")
            | (Timeframe::Minutes(5), "5min")
            | (Timeframe::Minutes(15), "15min")
            | (Timeframe::Minutes(30), "30min")
            | (Timeframe::Minutes(45), "45min")
            | (Timeframe::Hours(1), "1h")
            | (Timeframe::Hours(2), "2h")
            | (Timeframe::Hours(4), "4h")
            | (Timeframe::Hours(8), "8h")
            | (Timeframe::Days(1), "1day")
            | (Timeframe::Weeks(1), "1week")
            | (Timeframe::Months(1), "1month")
    )
}
fn read_path(
    file: &Path,
    symbol: &Symbol,
    unit: &str,
    tf: Timeframe,
    legacy: bool,
) -> io::Result<Option<CacheRecord>> {
    let Some(raw) = atomic_file::read_bounded(file, HISTORY_BYTES)? else {
        return Ok(None);
    };
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "saved listing history is invalid; original file was not changed",
        )
    };
    let r: CacheRecord = serde_json::from_slice(&raw).map_err(|_| invalid())?;
    if legacy
        && r.meta.symbol != symbol.ticker
        && r.meta.symbol.eq_ignore_ascii_case(&symbol.ticker)
    {
        return Ok(None);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_millis();
    if r.version != 1
        || r.tf != tf
        || r.meta.currency != unit
        || r.meta.symbol != symbol.ticker
        || !(r.meta.mic_code.eq_ignore_ascii_case(&symbol.exchange)
            || r.meta.exchange.eq_ignore_ascii_case(&symbol.exchange))
        || r.bars.is_empty()
        || r.bars.len() > MAX_CACHED_BARS
        || r.saved_at_ms <= 0
        || r.meta.instrument_type.is_empty()
        || !verified_interval(tf, &r.meta.interval)
        || r.saved_at_ms as u128 > now.saturating_add(60_000)
        || r.meta.exchange.is_empty()
        || r.meta.mic_code.len() != 4
        || r.bars
            .windows(2)
            .any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
        || r.bars.iter().any(|b| {
            b.low.raw() <= 0
                || b.volume.is_some_and(|v| v.0 < 0)
                || b.low > b.open
                || b.low > b.close
                || b.high < b.open
                || b.high < b.close
        })
    {
        return Err(invalid());
    }
    Ok(Some(r))
}
fn save_record(
    dir: &Path,
    symbol: &Symbol,
    tf: Timeframe,
    meta: StockHistoryIdentity,
    bars: Vec<ObservedStockBar>,
) -> io::Result<i64> {
    let file = cache_file(dir, symbol, &meta.currency, tf)?;
    let _guard = atomic_file::lock(&file)?;
    let previous = read_saved(dir, symbol, &meta.currency, tf)?;
    let mut combined = BTreeMap::new();
    if let Some(old) = previous {
        // A venue alias changing MIC or instrument type is a new identity, not
        // a reason to append another instrument's historical prices.
        if old.meta.mic_code == meta.mic_code
            && old.meta.instrument_type == meta.instrument_type
            && old.meta.interval == meta.interval
        {
            combined.extend(old.bars.into_iter().map(|b| (b.timestamp_ns, b)));
        }
    }
    combined.extend(bars.into_iter().map(|b| (b.timestamp_ns, b)));
    if combined.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "no provider bars",
        ));
    }
    let skip = combined.len().saturating_sub(MAX_CACHED_BARS);
    let saved_at_ms = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis(),
    )
    .map_err(io::Error::other)?;
    let raw = serde_json::to_vec(&CacheRecord {
        version: 1,
        saved_at_ms,
        meta,
        tf,
        bars: combined.into_values().skip(skip).collect(),
    })
    .map_err(io::Error::other)?;
    if raw.len() > HISTORY_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "history exceeds storage limit",
        ));
    }
    atomic_file::replace(&file, &raw)?;
    Ok(saved_at_ms)
}
fn require_kind(
    kind: Option<&str>,
    meta: &StockHistoryIdentity,
) -> Result<(), (StatusCode, String)> {
    if kind.is_some_and(|k| k != meta.instrument_type) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "stock type mismatch; history withheld".to_owned(),
        ));
    }
    Ok(())
}
pub(crate) async fn history(
    State(state): State<AppState>,
    Query(q): Query<HistoryQuery>,
) -> Result<Response, (StatusCode, String)> {
    if !(1..=2000).contains(&q.limit) {
        return Err((
            StatusCode::BAD_REQUEST,
            "limit must be 1 through 2000".into(),
        ));
    }
    let tf =
        parse_timeframe(&q.tf).ok_or((StatusCode::BAD_REQUEST, "unsupported timeframe".into()))?;
    let symbol = Symbol::new(q.exchange.clone(), q.ticker.clone());
    if matches!(symbol.exchange.as_str(), "BINANCE" | "COINBASE" | "LOCAL") {
        return Err((
            StatusCode::BAD_REQUEST,
            "this endpoint supports exchange-listed stocks and ETFs only".into(),
        ));
    }
    if q.currency
        .as_deref()
        .is_some_and(|s| s.len() != 3 || !s.bytes().all(|c| c.is_ascii_alphabetic()))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "expected a three-letter currency".into(),
        ));
    }
    if q.kind
        .as_deref()
        .is_some_and(|k| k.is_empty() || k.len() > 96 || k.chars().any(char::is_control))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid expected instrument type".into(),
        ));
    }
    super::quote_api::validate_input(&symbol, q.currency.as_deref(), q.kind.as_deref())?;
    if matches!(tf, Timeframe::Seconds(_)) {
        return Err((
            StatusCode::BAD_REQUEST,
            "second histories are not supported for these stocks".into(),
        ));
    }
    let response = match q.source.as_deref().unwrap_or("provider") {
        "provider" => {
            // Validate/corroborate current reference before a key-backed user
            // request. Unclassified issuer rows are not price entitlements.
            let (hit, _) = super::quote_api::reference(
                &state,
                &symbol,
                q.currency.as_deref(),
                q.kind.as_deref(),
            )
            .await?;
            let loaded = state
                .router
                .stocks
                .observed_history(&symbol, Some(&hit), tf, q.limit)
                .await
                .map_err(provider_error)?;
            let meta = loaded.identity;
            require_kind(q.kind.as_deref(), &meta)?;
            let mut response = encode(
                &symbol,
                q.currency.as_deref(),
                tf,
                &loaded.bars,
                meta.clone(),
            )?;
            let dir = state.data_dir.clone();
            response.saved_at_ms = tokio::task::spawn_blocking(move || {
                save_record(&dir, &symbol, tf, meta, loaded.bars)
            })
            .await
            .ok()
            .and_then(Result::ok);
            response
        }
        "cache" => {
            let unit = q.currency.ok_or((
                StatusCode::BAD_REQUEST,
                "exact currency is required for offline history".to_owned(),
            ))?;
            let _key = cache_file(&state.data_dir, &symbol, &unit, tf)
                .map_err(|_| (StatusCode::BAD_REQUEST, "invalid cache identity".to_owned()))?;
            let read_dir = state.data_dir.clone();
            let read_symbol = symbol.clone();
            let read_unit = unit.clone();
            let saved = tokio::task::spawn_blocking(move || {
                read_saved(&read_dir, &read_symbol, &read_unit, tf)
            })
            .await
            .map_err(|_| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "cache read interrupted".to_owned(),
                )
            })?
            .map_err(|_| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "saved history is unreadable".to_owned(),
                )
            })?
            .ok_or((
                StatusCode::NOT_FOUND,
                "no saved provider history for this listing, currency and interval".to_owned(),
            ))?;
            require_kind(q.kind.as_deref(), &saved.meta)?;
            let start = saved.bars.len().saturating_sub(q.limit);
            let mut response = encode(&symbol, Some(&unit), tf, &saved.bars[start..], saved.meta)?;
            response.source = "local_cache";
            response.saved_at_ms = Some(saved.saved_at_ms);
            response
        }
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                "source must be provider or cache".into(),
            ))
        }
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(response)).into_response())
}
/// Deliberately separate from history and from any current quote. The query
/// identifies a candidate, not an observed listing or a price. The exchange
/// and current public reference are checked before the record is constructed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CloseQuery {
    provider: String,
    mic: String,
    ticker: String,
    reference: Option<String>,
    currency: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}
impl CloseQuery {
    fn validate(&self) -> Result<bool, (StatusCode, String)> {
        let bad = |m: &str| (StatusCode::BAD_REQUEST, m.to_owned());
        if self.provider != "twse" || self.mic != "XTAI" {
            return Err(bad("select the explicit XTAI TWSE published-close source"));
        }
        match self.reference.as_deref() {
            None => {
                if self.currency.as_deref() != Some("TWD")
                    || !matches!(self.kind.as_deref(), Some("Common Stock" | "ETF"))
                {
                    return Err(bad(
                        "select the exact instrument type and TWD unit for this TWSE source",
                    ));
                }
                Ok(false)
            }
            Some("openfigi") => {
                if self.ticker.len() != 4
                    || self.ticker.starts_with('0')
                    || !self.ticker.bytes().all(|b| b.is_ascii_digit())
                    || self.currency.as_deref().is_some_and(|s| s != "TWD")
                    || self.kind.as_deref().is_some_and(|s| s != "Common Stock")
                {
                    return Err(bad("OpenFIGI verification is offered only for exact XTAI four-digit ordinary-stock codes without an alternate type/unit"));
                }
                Ok(true)
            }
            _ => Err(bad(
                "unknown reference source; no alternate source was requested",
            )),
        }
    }
}
pub(crate) fn timestamp_ms(seconds: i64) -> Result<i64, (StatusCode, String)> {
    seconds.checked_mul(1000).filter(|v| *v > 0).ok_or((
        StatusCode::BAD_GATEWAY,
        "source timestamp is invalid".to_owned(),
    ))
}
pub(crate) async fn published_close(
    State(state): State<AppState>,
    Query(q): Query<CloseQuery>,
) -> Result<Response, (StatusCode, String)> {
    let use_figi = q.validate()?;
    let symbol = Symbol::new(q.mic.clone(), q.ticker.clone());
    let (result, extra) = if use_figi {
        let verified = state
            .router
            .fetch_twse_close_via_openfigi(&symbol)
            .await
            .map_err(provider_error)?;
        if verified.reference_provider != "OpenFIGI" || verified.venue_figi.is_empty() {
            return Err((
                StatusCode::BAD_GATEWAY,
                "independent venue reference is unavailable".into(),
            ));
        }
        (
            verified.published,
            Some(
                serde_json::json!({"reference_provider":"openfigi","reference_name":verified.reference_name,"official_name":verified.official_name,"venue_figi":verified.venue_figi,
         "reference_attribution":candel_feed::OPENFIGI_ATTRIBUTION,"reference_url":candel_feed::OPENFIGI_REFERENCE_URL,"reference_use_url":candel_feed::OPENFIGI_USE_URL}),
            ),
        )
    } else {
        // Submitted metadata is not accepted as proof: the source rechecks exchange reference independently.
        let candidate = candel_feed::SearchHit {
            reference_provider: None,
            symbol: symbol.clone(),
            exchange_name: "TWSE".into(),
            kind: q.kind.clone().unwrap_or_default(),
            currency: q.currency.clone(),
            name: String::new(),
            source: "request".into(),
        };
        if !candel_feed::twse_eligibility(&candidate) {
            return Err((
                StatusCode::BAD_REQUEST,
                "select an exact XTAI TWSE common stock or ETF".into(),
            ));
        }
        (
            state
                .router
                .fetch_twse_close(&candidate)
                .await
                .map_err(provider_error)?,
            None,
        )
    };
    if result.symbol != symbol
        || result.exchange_name != "TWSE"
        || result.mic_code != q.mic
        || result.currency != "TWD"
        || q.currency.as_deref().is_some_and(|c| c != result.currency)
        || q.kind
            .as_deref()
            .is_some_and(|k| k != result.instrument_type)
        || (use_figi && result.instrument_type != "Common Stock")
    {
        return Err((
            StatusCode::BAD_GATEWAY,
            "requested TWSE listing and official record did not match".into(),
        ));
    }
    let volume_unit = result.volume_unit();
    let mut body = serde_json::json!({"schema_version":1,"provider":"TWSE","source":"official_session_close",
        "listing":{"symbol":result.symbol.ticker,"exchange":result.exchange_name,"mic_code":result.mic_code,
        "currency":result.currency,"instrument_type":result.instrument_type},
        "session_date":result.session_date,"timezone":"Asia/Taipei","close":result.close_decimal,
        "session_observations":{"open":result.session.open_decimal,"high":result.session.high_decimal,"low":result.session.low_decimal,
        "volume":result.session.volume.map(|v|v.to_string()),"volume_unit":volume_unit,"transactions":result.session.transactions.map(|v|v.to_string())},
        "received_at_ms":timestamp_ms(result.received_at_s)?,"reference_checked_at_ms":timestamp_ms(result.reference_checked_at_s)?,
        "is_intraday":false,"attribution":candel_feed::TWSE_ATTRIBUTION,
        "resource_url":result.resource_url,"dataset_url":candel_feed::TWSE_DATASET_URL,"license_url":candel_feed::TWSE_LICENSE_URL});
    if let (Some(map), Some(serde_json::Value::Object(reference))) = (body.as_object_mut(), extra) {
        map.extend(reference);
    }
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Price, Quantity};
    fn meta() -> StockHistoryIdentity {
        StockHistoryIdentity {
            symbol: "XYZ".into(),
            exchange: "Test Ex".into(),
            mic_code: "XTST".into(),
            currency: "EUR".into(),
            interval: "1day".into(),
            instrument_type: "Common Stock".into(),
            exchange_timezone: None,
        }
    }
    fn bar() -> ObservedStockBar {
        ObservedStockBar {
            timestamp_ns: 1700000000000000000,
            open: Price(120000001),
            high: Price(120000002),
            low: Price(120000000),
            close: Price(120000001),
            volume: Some(Quantity(9007199254740993)),
        }
    }
    #[test]
    fn exact_source_identity_and_decimal_wire_values() {
        let bars = [bar()];
        let body = encode(
            &Symbol::new("XTST", "XYZ"),
            Some("EUR"),
            Timeframe::Days(1),
            &bars,
            meta(),
        )
        .unwrap();
        let json = serde_json::to_value(body).unwrap();
        assert_eq!(json["listing"]["exchange"], "Test Ex");
        assert_eq!(json["listing"]["mic_code"], "XTST");
        assert_eq!(json["bars"][0]["volume"], "90071992.54740993");
        assert_eq!(json["bars"][0]["open"], "1.20000001");
        assert_eq!(json["as_of_ms"], 1700000000000i64);
        assert!(json["exchange_timezone"].is_null());
        for (venue, ccy) in [("XBAD", "EUR"), ("XTST", "USD")] {
            assert!(encode(
                &Symbol::new(venue, "XYZ"),
                Some(ccy),
                Timeframe::Days(1),
                &bars,
                meta()
            )
            .is_err());
        }
        assert!(encode(
            &Symbol::new("XTST", "XYZ"),
            None,
            Timeframe::Days(1),
            &[],
            meta()
        )
        .is_err());
    }
    #[test]
    fn price_only_bars_round_trip_null_without_inventing_zero_or_breaking_older_numeric_records() {
        let dir = std::env::temp_dir().join(format!(
            "candel-price-only-cache-test-{}",
            std::process::id()
        ));
        let mut sparse = bar();
        sparse.volume = None;
        let mut zero = sparse;
        zero.timestamp_ns += 86_400_000_000_000;
        zero.volume = Some(Quantity(0));
        let sym = Symbol::new("XTST", "XYZ");
        let tf = Timeframe::Days(1);
        save_record(&dir, &sym, tf, meta(), vec![sparse, zero]).unwrap();
        let file = cache_file(&dir, &sym, "EUR", tf).unwrap();
        let rec = read_record(&file, &sym, "EUR", tf).unwrap().unwrap();
        assert_eq!(rec.bars[0].volume, None);
        assert_eq!(rec.bars[1].volume, Some(Quantity(0)));
        let wire =
            serde_json::to_value(encode(&sym, Some("EUR"), tf, &rec.bars, rec.meta).unwrap())
                .unwrap();
        assert!(wire["bars"][0].get("volume").unwrap().is_null());
        assert_eq!(wire["bars"][1]["volume"], "0.00000000");
        assert!(require_kind(Some("ETF"), &meta()).is_err());
        let old = candel_core::Candle {
            timestamp_ns: zero.timestamp_ns,
            open: zero.open,
            high: zero.high,
            low: zero.low,
            close: zero.close,
            volume: Quantity(0),
        };
        let round: ObservedStockBar =
            serde_json::from_value(serde_json::to_value(old).unwrap()).unwrap();
        assert_eq!(round, zero);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn saved_history_merges_windows_and_keeps_minor_unit_distinct() {
        let d = std::env::temp_dir().join(format!(
            "candel-verified-history-test-{}",
            std::process::id()
        ));
        let sym = Symbol::new("XTST", "XYZ");
        let tf = Timeframe::Days(1);
        let mut m = meta();
        m.currency = "GBp".into();
        let a = bar();
        let mut b = a;
        b.timestamp_ns += 86_400_000_000_000;
        save_record(&d, &sym, tf, m.clone(), vec![a, b]).unwrap();
        save_record(&d, &sym, tf, m.clone(), vec![a]).unwrap();
        let file = cache_file(&d, &sym, "GBp", tf).unwrap();
        assert_eq!(
            read_record(&file, &sym, "GBp", tf).unwrap().unwrap().bars,
            vec![a, b]
        );
        assert!(
            read_record(&cache_file(&d, &sym, "GBP", tf).unwrap(), &sym, "GBP", tf)
                .unwrap()
                .is_none()
        );
        assert!(encode(&sym, Some("GBP"), tf, &[a], m.clone()).is_err());
        atomic_file::replace(&file, b"broken").unwrap();
        assert!(save_record(&d, &sym, tf, m, vec![a]).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"broken");
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn exact_ticker_case_is_stable_across_new_caches_and_legacy_migration() {
        let d = std::env::temp_dir().join(format!("candel-market-case-{}", std::process::id()));
        let sym = Symbol::new("BCXE", "1AAPLm");
        let other = Symbol::new("BCXE", "1AAPLM");
        let tf = Timeframe::Days(1);
        let mut m = meta();
        m.mic_code = "BCXE".into();
        m.symbol = sym.ticker.clone();
        let legacy = cache_path(&d, &sym, "EUR", tf, true).unwrap();
        let old = serde_json::to_vec(&CacheRecord {
            version: 1,
            saved_at_ms: 17,
            tf,
            meta: m.clone(),
            bars: vec![bar()],
        })
        .unwrap();
        atomic_file::replace(&legacy, &old).unwrap();
        assert_ne!(
            cache_file(&d, &sym, "EUR", tf).unwrap(),
            cache_file(&d, &other, "EUR", tf).unwrap()
        );
        assert!(read_saved(&d, &other, "EUR", tf).unwrap().is_none());
        assert_eq!(
            read_saved(&d, &sym, "EUR", tf)
                .unwrap()
                .unwrap()
                .saved_at_ms,
            17
        );
        let mut b = bar();
        b.timestamp_ns += 86_400_000_000_000;
        save_record(&d, &sym, tf, m.clone(), vec![b]).unwrap();
        assert_eq!(
            read_saved(&d, &sym, "EUR", tf).unwrap().unwrap().bars.len(),
            2
        );
        assert_eq!(std::fs::read(&legacy).unwrap(), old);
        assert!(encode(&other, Some("EUR"), tf, &[b], m.clone()).is_err());
        let file = cache_file(&d, &sym, "EUR", tf).unwrap();
        let mut rec = read_record(&file, &sym, "EUR", tf).unwrap().unwrap();
        rec.meta.interval = "1min".into();
        atomic_file::replace(&file, &serde_json::to_vec(&rec).unwrap()).unwrap();
        assert!(read_saved(&d, &sym, "EUR", tf).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn fixed_point_preserves_extremes() {
        assert_eq!(decimal(i64::MIN), "-92233720368.54775808");
        assert_eq!(decimal(i64::MAX), "92233720368.54775807");
        assert_eq!(decimal(-1), "-0.00000001");
    }
}
