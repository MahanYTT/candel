// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Published session closes, not an intraday feed, exchange clock or history
//! entitlement. This provider is requested by name and can never be a fallback.
use crate::{
    public_access::{PublicAccess, Route},
    stocks::HttpFailure,
    validated::{fixed, malformed},
    FeedError, SearchHit,
};
use candel_core::{Price, Symbol};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const EXCHANGE: &str = "Taiwan Stock Exchange";
const REFERENCE: &str = "Twelve Data reference";
const DAY_ALL_CSV: &str = "https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data";
const DAY_ALL: &str = "https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL";
const TD_STOCKS: &str = "https://api.twelvedata.com/stocks";
const TD_ETFS: &str = "https://api.twelvedata.com/etf";
const TTL: Duration = Duration::from_secs(30 * 60);
pub const TWSE_DATASET_URL: &str = "https://data.gov.tw/en/datasets/11549";
pub const TWSE_LICENSE_URL: &str = "https://data.gov.tw/en/license";
pub const TWSE_ATTRIBUTION:&str="Taiwan Stock Exchange Corporation, Daily Trading Information of Listed Stocks; Taiwan Government Open Data Platform dataset 11549, Open Government Data License v1.0.";

/// A named security actually present in the official dated publication. This
/// reference supplies neither trading unit nor security class; values in another
/// currency/class are not interchangeable. No price is exported on this type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwsePublishedListing {
    pub code: String,
    pub name: String,
    pub session_date: String,
    /// The source also has a validated OHLC row with trades for this date.
    /// This is not a promise of price access or proof of its trading currency.
    pub has_published_close: bool,
    /// Specific government edition that supplied this dated row.
    pub resource_url: &'static str,
    pub received_at_s: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwsePublishedDirectory {
    pub rows: Vec<TwsePublishedListing>,
    /// Original retrieval time, including on an in-memory cache hit.
    pub received_at_s: i64,
}

/// Additional observations from the *same single dated official row*, not
/// intraday updates or a historical series. All values retain the source's
/// reported units and precision; absent observations stay absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedSession {
    pub open_decimal: Option<String>,
    pub high_decimal: Option<String>,
    pub low_decimal: Option<String>,
    /// 成交股數: number of shares/ETF units traded, not board lots or money.
    pub volume: Option<u64>,
    /// 成交筆數: count of transactions, not the number of shares.
    pub transactions: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct PublishedClose {
    pub symbol: Symbol,
    pub exchange_name: String,
    pub mic_code: String,
    pub currency: String,
    pub instrument_type: String,
    /// Date on the official row (Asia/Taipei), never the date of the request.
    pub session_date: String,
    pub close: Price,
    /// The exact spelling of the published closing value, suitable for display.
    pub close_decimal: String,
    pub session: PublishedSession,
    /// The exact open publication that supplied this row (not an archive URL).
    pub resource_url: &'static str,
    /// When the official session snapshot was retrieved, even on a cache hit.
    pub received_at_s: i64,
    pub reference_checked_at_s: i64,
}
impl PublishedClose {
    pub fn volume_unit(&self) -> Option<&'static str> {
        match self.instrument_type.as_str() {
            "Common Stock" => Some("shares"),
            "ETF" => Some("fund_units"),
            _ => None,
        }
    }

    pub fn source_label(&self) -> String {
        let checked = DateTime::<Utc>::from_timestamp(self.received_at_s, 0)
            .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
            .unwrap_or_else(|| "unknown".into());
        let edition = if self.resource_url == DAY_ALL_CSV {
            "government-linked CSV"
        } else {
            "official OpenAPI"
        };
        format!("Taiwan Stock Exchange | official session close {} (Asia/Taipei) | {edition} edition checked {} | not an intraday quote",self.session_date,checked)
    }
}

/// Result of an explicitly requested alternate reference verification. Only the
/// TWSE publication supplies the closing price. Units/type are corroborated by
/// OpenFIGI's active, currency-filtered, trading-venue-level mapping.
#[derive(Debug, Clone)]
pub struct OpenFigiTwseClose {
    pub published: PublishedClose,
    pub venue_figi: String,
    pub reference_provider: &'static str,
    pub reference_name: String,
    pub official_name: String,
}

/// UI eligibility only; unknown type or units are not assigned to a bookmark.
/// Eligibility means a verification can be *requested*, not that it will succeed.
pub fn twse_openfigi_eligible(hit: &SearchHit) -> bool {
    hit.reference_provider == Some(crate::ReferenceProvider::Twse)
        && hit.symbol.exchange == "XTAI"
        && hit.exchange_name == "TWSE"
        && hit.currency.is_none()
        && matches!(
            hit.kind.as_str(),
            "Listed issuer" | "TWSE reported instrument"
        )
        && crate::openfigi::common_code(&hit.symbol.ticker)
}

/// A UI eligibility hint only, not evidence that the instrument or price
/// exists. The request independently verifies a fresh reference entry and a
/// unique government dataset row. Numeric IDs deliberately exclude alternate-
/// currency ETF legs and type suffixes that this implementation cannot verify.
pub fn twse_eligibility(hit: &SearchHit) -> bool {
    hit.symbol.exchange == "XTAI"
        && hit.exchange_name == "TWSE"
        && hit.currency.as_deref() == Some("TWD")
        && matches!(hit.kind.as_str(), "Common Stock" | "ETF")
        && numeric_id(&hit.symbol.ticker)
}
fn numeric_id(id: &str) -> bool {
    (4..=6).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

#[derive(Debug, Clone, Default)]
pub struct TwseFeed {
    inner: Arc<OnceLock<Result<Inner, ()>>>,
}
#[derive(Debug)]
struct Inner {
    client: reqwest::Client,
    market: PublicAccess,
    reference: PublicAccess,
    openfigi: crate::openfigi::OpenFigi,
    snapshot: Mutex<Option<(Instant, Arc<Snapshot>)>>,
}
impl Inner {
    fn build() -> Result<Self, ()> {
        let c = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .user_agent(concat!(
                "Candel/",
                env!("CARGO_PKG_VERSION"),
                " (+https://candel.app)"
            ))
            .build()
            .map_err(|_| ())?;
        Ok(Self {
            client: c,
            market: PublicAccess::new(EXCHANGE),
            reference: PublicAccess::new(REFERENCE),
            openfigi: crate::openfigi::OpenFigi::default(),
            snapshot: Mutex::new(None),
        })
    }
}
#[derive(Debug)]
struct Snapshot {
    retrieved: i64,
    rows: HashMap<String, LocatedRow>,
    directory: Vec<TwsePublishedListing>,
}
#[derive(Debug)]
struct LocatedRow {
    date: Option<NaiveDate>,
    name: Option<String>,
    resource: &'static str,
    received: i64,
    observation: Row,
}

#[derive(Debug)]
enum Row {
    Close {
        date: NaiveDate,
        raw: String,
        price: Price,
        session: PublishedSession,
    },
    Unavailable,
    Invalid,
    Ambiguous,
    Revision,
}

#[derive(Deserialize)]
struct Identity {
    symbol: String,
    exchange: String,
    mic_code: String,
    currency: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}
#[cfg(test)]
fn validate_reference(raw: &[u8], hit: &SearchHit) -> Result<Identity, FeedError> {
    decode_reference(raw, hit, None).map_err(|f| f.kind)
}
fn decode_reference(
    raw: &[u8],
    hit: &SearchHit,
    hint: Option<Duration>,
) -> Result<Identity, HttpFailure> {
    #[derive(Deserialize)]
    struct Response {
        status: String,
        data: Option<Vec<Identity>>,
        code: Option<u16>,
    }
    let body: Response =
        serde_json::from_slice(raw).map_err(|_| malformed("invalid listing-reference response"))?;
    if body.status != "ok" || body.code.is_some() {
        let code = body.code.unwrap_or(500);
        return Err(HttpFailure {
            kind: crate::stocks::provider_error(REFERENCE, code),
            retry_after: matches!(code, 418 | 429 | 503).then_some(hint).flatten(),
        });
    }
    let mut entries = body
        .data
        .ok_or_else(|| malformed("missing listing-reference data"))?;
    if entries.is_empty() {
        return Err(FeedError::NoData(REFERENCE).into());
    }
    if entries.len() != 1 {
        return Err(FeedError::IdentityMismatch(REFERENCE).into());
    }
    let id = entries.pop().ok_or(FeedError::NoData(REFERENCE))?;
    // The dedicated ETF directory may omit a repetitive type column. It
    // describes only ETFs; the Stocks directory must supply "Common Stock".
    if id.symbol != hit.symbol.ticker
        || id.exchange != "TWSE"
        || id.mic_code != "XTAI"
        || id.currency != "TWD"
        || (id.kind.as_deref() != Some(hit.kind.as_str())
            && !(hit.kind == "ETF" && id.kind.is_none()))
    {
        return Err(FeedError::IdentityMismatch(REFERENCE).into());
    }
    Ok(id)
}

fn roc_date(s: &str, as_of: NaiveDate) -> Option<NaiveDate> {
    // ROC 115 is Gregorian 2026. Never use a two-year guess, system date or
    // response HTTP Date / Last-Modified header as a trading session date.
    if s.len() != 7 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let year = s[..3].parse::<i32>().ok()?.checked_add(1911)?;
    let dt = NaiveDate::from_ymd_opt(year, s[3..5].parse().ok()?, s[5..7].parse().ok()?)?;
    (dt <= as_of && year >= 2000).then_some(dt)
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct WireRow {
    date: Option<String>,
    code: Option<String>,
    name: Option<String>,
    opening_price: Option<String>,
    highest_price: Option<String>,
    lowest_price: Option<String>,
    closing_price: Option<String>,
    trade_volume: Option<String>,
    transaction: Option<String>,
}
fn amount(s: Option<String>) -> Result<Option<(String, i64)>, ()> {
    let Some(s) = s.filter(|s| !s.is_empty() && s != "--") else {
        return Ok(None);
    };
    let p = fixed(&s).map_err(|_| ())?;
    if p <= 0 {
        return Err(());
    }
    Ok(Some((s, p)))
}
fn count(s: Option<String>) -> Result<Option<u64>, ()> {
    let Some(s) = s.filter(|s| !s.is_empty() && s != "--") else {
        return Ok(None);
    };
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    s.parse().map(Some).map_err(|_| ())
}
fn decode_row(row: WireRow, current_day: NaiveDate) -> Row {
    let Some(date) = row.date.as_deref().and_then(|d| roc_date(d, current_day)) else {
        return Row::Invalid;
    };
    let (Ok(q), Ok(n)) = (count(row.trade_volume), count(row.transaction)) else {
        return Row::Invalid;
    };
    // At least one measured positive activity field must corroborate the
    // published close, neither may explicitly contradict trading. Do not
    // assume a board lot, share-count multiplier, or source default.
    if q == Some(0) || n == Some(0) || (q.is_none() && n.is_none()) {
        return Row::Unavailable;
    }
    if q.zip(n)
        .is_some_and(|(volume, transactions)| transactions > volume)
    {
        return Row::Invalid;
    }
    let (Ok(o), Ok(h), Ok(l), Ok(c)) = (
        amount(row.opening_price),
        amount(row.highest_price),
        amount(row.lowest_price),
        amount(row.closing_price),
    ) else {
        return Row::Invalid;
    };
    let Some((raw, close)) = c else {
        return Row::Unavailable;
    };
    let opening = o.as_ref().map(|(_, p)| *p);
    if h.as_ref()
        .is_some_and(|(_, p)| *p < close || opening.is_some_and(|o| o > *p))
        || l.as_ref()
            .is_some_and(|(_, p)| *p > close || opening.is_some_and(|o| o < *p))
    {
        return Row::Invalid;
    }
    let session = PublishedSession {
        open_decimal: o.map(|(s, _)| s),
        high_decimal: h.map(|(s, _)| s),
        low_decimal: l.map(|(s, _)| s),
        volume: q,
        transactions: n,
    };
    Row::Close {
        date,
        raw,
        price: Price(close),
        session,
    }
}
fn parse_snapshot(raw: &[u8], retrieved: i64) -> Result<Snapshot, FeedError> {
    let values: Vec<WireRow> =
        serde_json::from_slice(raw).map_err(|_| malformed("invalid TWSE OpenAPI publication"))?;
    from_wire(values, DAY_ALL, retrieved)
}

fn parse_csv_snapshot(raw: &[u8], retrieved: i64) -> Result<Snapshot, FeedError> {
    // Official resource linked by the government portal (dataset 11549).
    // Only observed trades from this publication, never the monthly report.
    let mut reader = csv::ReaderBuilder::new().flexible(false).from_reader(raw);
    let headers = reader
        .headers()
        .map_err(|_| malformed("invalid TWSE CSV header"))?;
    let unique: std::collections::HashSet<_> = headers.iter().collect();
    if unique.len() != headers.len() {
        return Err(malformed("duplicate TWSE CSV columns"));
    }
    let columns = [
        "日期",
        "證券代號",
        "證券名稱",
        "開盤價",
        "最高價",
        "最低價",
        "收盤價",
        "成交股數",
        "成交筆數",
    ]
    .map(|column| headers.iter().position(|k| k == column));
    let [Some(d), Some(c), Some(n), Some(o), Some(h), Some(l), Some(x), Some(q), Some(t)] = columns
    else {
        return Err(malformed("missing required TWSE CSV columns"));
    };
    let mut values = Vec::new();
    for record in reader.records() {
        if values.len() == 20_000 {
            return Err(malformed("too many TWSE CSV records"));
        }
        let r = record.map_err(|_| malformed("invalid TWSE CSV record"))?;
        let get = |i| r.get(i).map(str::to_string);
        values.push(WireRow {
            date: get(d),
            code: get(c),
            name: get(n),
            opening_price: get(o),
            highest_price: get(h),
            lowest_price: get(l),
            closing_price: get(x),
            trade_volume: get(q),
            transaction: get(t),
        });
    }
    from_wire(values, DAY_ALL_CSV, retrieved)
}

fn from_wire(
    values: Vec<WireRow>,
    resource: &'static str,
    retrieved: i64,
) -> Result<Snapshot, FeedError> {
    if values.is_empty() || values.len() > 20_000 {
        return Err(malformed("invalid TWSE open-data row count"));
    }
    let today = DateTime::<Utc>::from_timestamp(retrieved, 0)
        .and_then(|d| FixedOffset::east_opt(8 * 3600).map(|z| d.with_timezone(&z).date_naive()))
        .ok_or_else(|| malformed("invalid exchange snapshot retrieval time"))?;
    let mut rows: HashMap<String, LocatedRow> = HashMap::with_capacity(values.len().min(3000));
    for mut item in values {
        let Some(id) = item.code.take().filter(|s| {
            !s.is_empty()
                && s.len() <= 32
                && s.bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        }) else {
            continue;
        };
        let name = item
            .name
            .take()
            .filter(|s| !s.trim().is_empty() && s.len() <= 384 && !s.chars().any(char::is_control));
        let date = item.date.as_deref().and_then(|d| roc_date(d, today));
        use std::collections::hash_map::Entry;
        match rows.entry(id) {
            Entry::Occupied(mut old) => {
                let v = old.get_mut();
                v.observation = Row::Ambiguous;
                v.name = None;
                // Two coded records in one edition cannot establish unique identity,
                // even if the visible prices or printed dates happen to match.
            }
            Entry::Vacant(slot) => {
                slot.insert(LocatedRow {
                    date,
                    name,
                    resource,
                    received: retrieved,
                    observation: decode_row(item, today),
                });
            }
        }
    }
    if rows.is_empty() {
        return Err(malformed("no recognizable instruments in TWSE snapshot"));
    }
    Ok(make_snapshot(rows, retrieved))
}

fn make_snapshot(rows: HashMap<String, LocatedRow>, retrieved: i64) -> Snapshot {
    let mut directory: Vec<_> = rows
        .iter()
        .filter_map(|(code, r)| {
            if matches!(r.observation, Row::Ambiguous) {
                return None;
            }
            Some(TwsePublishedListing {
                code: code.clone(),
                name: r.name.clone()?,
                session_date: r.date?.to_string(),
                resource_url: r.resource,
                received_at_s: r.received,
                has_published_close: matches!(r.observation, Row::Close { .. }),
            })
        })
        .collect();
    directory.sort_unstable_by(|a, b| a.code.cmp(&b.code));
    Snapshot {
        retrieved,
        rows,
        directory,
    }
}

fn equal_observations(a: &Row, b: &Row) -> bool {
    match (a, b) {
        (
            Row::Close {
                price: p,
                session: s,
                ..
            },
            Row::Close {
                price: q,
                session: t,
                ..
            },
        ) => {
            let amt = |v: &Option<String>| v.as_deref().and_then(|p| fixed(p).ok());
            p == q
                && amt(&s.open_decimal) == amt(&t.open_decimal)
                && amt(&s.high_decimal) == amt(&t.high_decimal)
                && amt(&s.low_decimal) == amt(&t.low_decimal)
                && s.volume == t.volume
                && s.transactions == t.transactions
        }
        (Row::Unavailable, Row::Unavailable) => true,
        _ => false,
    }
}

fn joined_row(a: LocatedRow, mut b: LocatedRow) -> LocatedRow {
    // Same code with an unverified name, source date or duplicate is not
    // sufficient to join records from two publications, regardless of price.
    if matches!(a.observation, Row::Ambiguous)
        || matches!(b.observation, Row::Ambiguous)
        || a.name.is_none()
        || a.name != b.name
    {
        b.name = None;
        b.observation = Row::Ambiguous;
        return b;
    }
    let (Some(ad), Some(bd)) = (a.date, b.date) else {
        b.observation = Row::Invalid;
        return b;
    };
    match ad.cmp(&bd) {
        std::cmp::Ordering::Greater => a,
        std::cmp::Ordering::Less => b, // A newer no-trade row does not inherit an older close.
        std::cmp::Ordering::Equal => {
            if !equal_observations(&a.observation, &b.observation) {
                b.observation = Row::Revision;
            }
            b
        }
    }
}

fn merge_editions(mut first: Snapshot, mut second: Snapshot) -> Result<Snapshot, FeedError> {
    // A code absent from a newer edition must not silently acquire an old
    // price. A newly published official code in the later edition remains usable.
    // The date for each accepted value always comes from that particular row.
    fn newest(s: &Snapshot) -> Result<NaiveDate, FeedError> {
        s.rows
            .values()
            .filter(|r| r.name.is_some() && !matches!(r.observation, Row::Ambiguous))
            .filter_map(|r| r.date)
            .max()
            .ok_or_else(|| malformed("official edition contains no valid dated identity"))
    }
    let ad = newest(&first)?;
    let bd = newest(&second)?;
    let checked = first.retrieved.max(second.retrieved);
    let mut out = HashMap::with_capacity(first.rows.len().max(second.rows.len()));
    for (code, a) in first.rows.drain() {
        if let Some(b) = second.rows.remove(&code) {
            out.insert(code, joined_row(a, b));
        } else if a.date.is_some_and(|d| d >= bd) {
            out.insert(code, a);
        }
    }
    for (code, b) in second.rows.drain() {
        if b.date.is_some_and(|d| d >= ad) {
            out.insert(code, b);
        }
    }
    if out.is_empty() {
        return Err(malformed(
            "no current instruments in official TWSE editions",
        ));
    }
    Ok(make_snapshot(out, checked))
}

fn validate_current_mapping_date(session_date: &str, now: i64) -> Result<(), FeedError> {
    let today = DateTime::<Utc>::from_timestamp(now, 0)
        .and_then(|d| FixedOffset::east_opt(8 * 3600).map(|z| d.with_timezone(&z).date_naive()))
        .ok_or_else(|| malformed("invalid TWSE reference clock"))?;
    let day = NaiveDate::parse_from_str(session_date, "%Y-%m-%d")
        .map_err(|_| malformed("invalid official listing session date"))?;
    if !(0..=14).contains(&today.signed_duration_since(day).num_days()) {
        return Err(FeedError::NoData(
            "TWSE publication within 14 days of current venue identity",
        ));
    }
    Ok(())
}

fn extract(
    symbol: &Symbol,
    kind: &str,
    id: &Identity,
    snapshot: &Snapshot,
    verified: i64,
) -> Result<PublishedClose, FeedError> {
    let selected = snapshot
        .rows
        .get(&id.symbol)
        .ok_or(FeedError::NoData(EXCHANGE))?;
    match &selected.observation {
        Row::Close {
            date,
            raw,
            price,
            session,
        } => {
            if selected.name.is_none() {
                return Err(FeedError::IdentityMismatch(EXCHANGE));
            }
            validate_current_mapping_date(&date.to_string(), verified)?;
            Ok(PublishedClose {
                symbol: symbol.clone(),
                exchange_name: id.exchange.clone(),
                mic_code: id.mic_code.clone(),
                currency: id.currency.clone(),
                instrument_type: kind.to_owned(),
                session_date: date.to_string(),
                close: *price,
                close_decimal: raw.clone(),
                session: session.clone(),
                received_at_s: selected.received,
                resource_url: selected.resource,
                reference_checked_at_s: verified,
            })
        }
        Row::Ambiguous => Err(FeedError::IdentityMismatch(EXCHANGE)),
        Row::Revision => Err(malformed(
            "the official editions disagree for this session; no close selected",
        )),
        Row::Invalid => Err(malformed(
            "invalid or future TWSE session date or official trading figures",
        )),
        Row::Unavailable => Err(FeedError::NoData(EXCHANGE)),
    }
}
// Production passes one of the two fixed public catalog URLs below, never a
// credential or a user-controlled origin. Each successful body still has to
// identify exactly the selected stock/ETF and TWD unit.
async fn exact_reference(
    gate: &PublicAccess,
    client: &reqwest::Client,
    url: &str,
    hit: &SearchHit,
) -> Result<Identity, FeedError> {
    let req = client
        .get(url)
        .query(&[("symbol", hit.symbol.ticker.as_str()), ("mic_code", "XTAI")]);
    let route = if hit.kind == "ETF" {
        Route::ExactEtf
    } else {
        Route::ExactStock
    };
    gate.get_decoded(req, 128 * 1024, route, |raw, hint| {
        decode_reference(&raw, hit, hint)
    })
    .await
}
impl TwseFeed {
    fn source(&self) -> Result<&Inner, FeedError> {
        self.inner
            .get_or_init(Inner::build)
            .as_ref()
            .map_err(|_| FeedError::Unavailable(EXCHANGE))
    }

    /// The same official publication used for eligible closes, including
    /// instruments not covered by the commercial vendor. Never requests a
    /// commercial reference or sends an API key to discover these entries.
    pub async fn published_directory(&self) -> Result<TwsePublishedDirectory, FeedError> {
        let snapshot = self.snapshot().await?;
        if snapshot.directory.is_empty() {
            return Err(malformed(
                "no named and dated instruments in TWSE publication",
            ));
        }
        Ok(TwsePublishedDirectory {
            rows: snapshot.directory.clone(),
            received_at_s: snapshot.retrieved,
        })
    }

    async fn snapshot(&self) -> Result<Arc<Snapshot>, FeedError> {
        let f = self.source()?;
        // One opt-in refresh for all clones: both documented editions are
        // checked exactly once. No switching hosts after a restriction; if
        // either endpoint fails we cannot assert which publication is newer.
        let mut slot = f
            .snapshot
            .try_lock()
            .map_err(|_| FeedError::Busy(EXCHANGE))?;
        if let Some((_, s)) = slot.as_ref().filter(|(t, _)| t.elapsed() < TTL) {
            return Ok(s.clone());
        }
        let raw = f.market.get(f.client.get(DAY_ALL), 2 * 1024 * 1024).await?;
        let oas = parse_snapshot(&raw, crate::quote::unix_now()?)?;
        drop(raw);
        let csv = f
            .market
            .get(f.client.get(DAY_ALL_CSV), 2 * 1024 * 1024)
            .await?;
        let published = parse_csv_snapshot(&csv, crate::quote::unix_now()?)?;
        let result = Arc::new(merge_editions(oas, published)?);
        *slot = Some((Instant::now(), result.clone()));
        Ok(result)
    }

    pub async fn fetch_close_via_openfigi(
        &self,
        symbol: &Symbol,
    ) -> Result<OpenFigiTwseClose, FeedError> {
        crate::guard_taiwan_venue(&symbol.exchange, &symbol.ticker)?;
        if symbol.exchange != "XTAI" || !crate::openfigi::common_code(&symbol.ticker) {
            return Err(FeedError::InvalidQuery(
                "only an exact primary TWSE/XTAI four-digit common-stock candidate is supported",
            ));
        }
        let snapshot = self.snapshot().await?;
        // Never send candidate codes which are absent from this official dated
        // publication, ambiguous, or untraded, to the mapping service.
        let row = snapshot
            .directory
            .binary_search_by(|v| v.code.as_str().cmp(&symbol.ticker))
            .ok()
            .map(|pos| &snapshot.directory[pos])
            .ok_or(FeedError::NoData(EXCHANGE))?;
        if !row.has_published_close {
            return Err(FeedError::NoData(EXCHANGE));
        }
        // A current reference does not establish historical identity through
        // symbol reuse. Reject an outdated publication (or a backward clock)
        // instead of cross-joining a much older close to a current instrument.
        validate_current_mapping_date(&row.session_date, crate::quote::unix_now()?)?;
        let f = self.source()?;
        let verified = f.openfigi.verify(&f.client, &row.code).await?;
        let id = Identity {
            symbol: verified.ticker,
            exchange: "TWSE".into(),
            mic_code: "XTAI".into(),
            currency: "TWD".into(),
            kind: Some("Common Stock".into()),
        };
        let published = extract(
            symbol,
            "Common Stock",
            &id,
            &snapshot,
            verified.checked_at_s,
        )?;
        Ok(OpenFigiTwseClose {
            published,
            venue_figi: verified.figi,
            reference_provider: crate::openfigi::NAME,
            reference_name: verified.name,
            official_name: row.name.clone(),
        })
    }

    pub async fn fetch_close(&self, hit: &SearchHit) -> Result<PublishedClose, FeedError> {
        self.fetch_close_with_ref(hit, None).await
    }
    /// In a market router, the commercial *reference* check shares public
    /// catalog/price quotas. Official TWSE and OpenFIGI remain independent.
    pub(crate) async fn fetch_close_with_ref(
        &self,
        hit: &SearchHit,
        access: Option<&PublicAccess>,
    ) -> Result<PublishedClose, FeedError> {
        crate::guard_taiwan_venue(&hit.symbol.exchange, &hit.symbol.ticker)?;
        if !twse_eligibility(hit) {
            return Err(FeedError::InvalidQuery(
                "choose an eligible numeric TWSE/XTAI TWD common stock or ETF",
            ));
        }
        let f = self.source()?;
        let url = if hit.kind == "ETF" {
            TD_ETFS
        } else {
            TD_STOCKS
        };
        // No API key, account details, or custom network destination, including
        // when a paid Twelve Data key is separately configured for price history.
        let id = exact_reference(access.unwrap_or(&f.reference), &f.client, url, hit).await?;
        let checked = crate::quote::unix_now()?;
        let snapshot = self.snapshot().await?;
        extract(&hit.symbol, &hit.kind, &id, &snapshot, checked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const CHECKED: i64 = 1_704_304_800;
    fn hit() -> SearchHit {
        SearchHit {
            reference_provider: Some(crate::ReferenceProvider::TwelveData),
            symbol: Symbol::new("XTAI", "2330"),
            exchange_name: "TWSE".into(),
            kind: "Common Stock".into(),
            name: "example".into(),
            currency: Some("TWD".into()),
            source: "directory fixture".into(),
        }
    }
    fn identity() -> Value {
        json!({"status":"ok","data":[{"symbol":"2330","exchange":"TWSE","mic_code":"XTAI","currency":"TWD","type":"Common Stock"}]})
    }
    fn price() -> Value {
        json!({"Date":"1130102","Code":"2330","Name":"test fixture","OpeningPrice":"8.1","HighestPrice":"9",
            "LowestPrice":"7.75","ClosingPrice":"8.5000","TradeVolume":"220","Transaction":"11","Change":"10000"})
    }
    fn deliver(rows: Vec<Value>) -> Result<PublishedClose, FeedError> {
        let h = hit();
        let id = validate_reference(&serde_json::to_vec(&identity()).unwrap(), &h)?;
        let snap = parse_snapshot(&serde_json::to_vec(&rows).unwrap(), CHECKED)?;
        extract(&h.symbol, &h.kind, &id, &snap, CHECKED + 10)
    }
    #[tokio::test]
    async fn anonymous_stock_and_etf_price_verification_honours_real_and_enveloped_limits() {
        use tokio::{
            io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
            net::TcpListener,
        };
        async fn response(
            path: &'static str,
            code: &'static str,
            http: u16,
            body: String,
        ) -> (String, tokio::task::JoinHandle<()>) {
            let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = server.local_addr().unwrap();
            let job = tokio::spawn(async move {
                let (mut client, _) = server.accept().await.unwrap();
                let mut rd = BufReader::new(&mut client);
                let mut line = String::new();
                rd.read_line(&mut line).await.unwrap();
                assert!(line.starts_with(&format!("GET /{path}?symbol={code}&mic_code=XTAI ")));
                for _ in 0..32 {
                    line.clear();
                    rd.read_line(&mut line).await.unwrap();
                    assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
                    if line == "\r\n" {
                        break;
                    }
                }
                let msg=format!("HTTP/1.1 {http} Fixture\r\nRetry-After: 86400\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len());
                client.write_all(msg.as_bytes()).await.unwrap();
                client.shutdown().await.unwrap();
            });
            (format!("http://{addr}/{path}"), job)
        }
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let stock = hit();
        let mut etf = hit();
        etf.symbol = Symbol::new("XTAI", "0050");
        etf.kind = "ETF".into();
        for http in [false, true] {
            for code in [418, 429, 503, 500, 403] {
                let g = PublicAccess::new(REFERENCE);
                let body=serde_json::json!({"status":"error","code":code,"message":"never expose private provider text"}).to_string();
                let (url, job) =
                    response("stocks", "2330", if http { code } else { 200 }, body).await;
                let result = exact_reference(&g, &client, &url, &stock).await;
                job.await.unwrap();
                assert!(result.is_err());
                if matches!(code, 418 | 429) {
                    assert!(matches!(result, Err(FeedError::RateLimited(_))));
                    assert!(matches!(
                        exact_reference(&g.clone(), &client, &url, &etf).await,
                        Err(FeedError::Cooldown {
                            seconds: 86399..=86400,
                            ..
                        })
                    ));
                } else {
                    if code == 503 {
                        assert!(matches!(
                            exact_reference(&g.clone(), &client, &url, &stock).await,
                            Err(FeedError::Cooldown {
                                seconds: 86399..=86400,
                                ..
                            })
                        ));
                    }
                    // A header on a 403/500 is not a vendor-wide blackout; a
                    // scoped 503 on /stocks must not take down the healthy /etf.
                    let ok=serde_json::json!({"status":"ok","data":[{"symbol":"0050","exchange":"TWSE","mic_code":"XTAI","currency":"TWD"}]}).to_string();
                    let (url, job) = response("etf", "0050", 200, ok).await;
                    let verified = exact_reference(&g, &client, &url, &etf).await.unwrap();
                    job.await.unwrap();
                    assert_eq!(verified.symbol, "0050");
                }
            }
        }
    }
    #[test]
    fn published_close_uses_exact_roc_source_date_and_reported_price_never_change_as_previous_close(
    ) {
        let x = deliver(vec![price()]).unwrap();
        assert_eq!(x.session_date, "2024-01-02");
        assert_eq!(x.close.raw(), 850_000_000);
        assert_eq!(x.close_decimal, "8.5000");
        assert_eq!(x.received_at_s, CHECKED);
        assert_eq!(x.reference_checked_at_s, CHECKED + 10);
        assert_eq!(x.currency, "TWD");
        assert!(x
            .source_label()
            .contains("official session close 2024-01-02"));
        // Closed holiday / vendor lag may mean an older *published* date.
        let mut old = price();
        old["Date"] = json!("1121222");
        assert_eq!(deliver(vec![old]).unwrap().session_date, "2023-12-22");
    }
    #[test]
    fn data_unavailable_when_no_transaction_duplicate_wrong_listing_or_untrusted_figures() {
        for (f, v) in [
            ("Date", "1130230"),
            ("Date", "1130105"),
            ("Date", "20240102"),
            ("Date", "2024-01-02"),
            ("ClosingPrice", "1,250.0"),
            ("ClosingPrice", "--"),
            ("ClosingPrice", "0"),
            ("ClosingPrice", "9.01"),
            ("Transaction", "0"),
            ("TradeVolume", "0"),
            ("TradeVolume", "-1"),
        ] {
            let mut r = price();
            r[f] = json!(v);
            assert!(deliver(vec![r]).is_err(), "{f} {v}");
        }
        assert!(matches!(
            deliver(vec![price(), price()]),
            Err(FeedError::IdentityMismatch(_))
        ));
        let mut other = price();
        other["Code"] = json!("2233");
        assert!(matches!(deliver(vec![other]), Err(FeedError::NoData(_))));
        let mut no = price();
        no.as_object_mut().unwrap().remove("Date");
        assert!(deliver(vec![no]).is_err());
    }
    #[test]
    fn published_directory_is_exact_stable_and_not_a_price_or_currency_catalogue() {
        let refs = [
            ("1623", "actual source name fixture", "1130102", "220"),
            ("00635U", "currency unknown", "1130102", "900"),
            ("1699", "no actual trades", "1130102", "0"),
            ("3190", "ambiguous first", "1130102", "900"),
            ("3190", "second", "1130102", "480"),
            ("4195", "future reference", "1130110", "2"),
            ("ABC!", "invalid code", "1130102", "7"),
            ("1122", "", "1130102", "3"),
        ];
        let rows: Vec<_> = refs
            .iter()
            .map(|(id, name, date, qty)| {
                let mut r = price();
                r["Code"] = json!(id);
                r["Name"] = json!(name);
                r["Date"] = json!(date);
                r["TradeVolume"] = json!(qty);
                r
            })
            .collect();
        let data = parse_snapshot(&serde_json::to_vec(&rows).unwrap(), CHECKED).unwrap();
        let projected: Vec<_> = data
            .directory
            .iter()
            .map(|r| {
                (
                    r.code.as_str(),
                    r.session_date.as_str(),
                    r.has_published_close,
                )
            })
            .collect();
        assert_eq!(
            projected,
            [
                ("00635U", "2024-01-02", true),
                ("1623", "2024-01-02", true),
                ("1699", "2024-01-02", false)
            ]
        );
        assert!(matches!(
            data.rows.get("3190").map(|r| &r.observation),
            Some(Row::Ambiguous)
        ));
        assert_eq!(data.directory[1].name, "actual source name fixture");
    }

    #[test]
    fn opt_in_alternate_reference_never_hijacks_etfs_foreign_units_other_venues_or_paid_selections()
    {
        let mut h = hit();
        h.currency = None;
        h.kind = "Listed issuer".into();
        h.reference_provider = Some(crate::ReferenceProvider::Twse);
        assert!(twse_openfigi_eligible(&h));
        for (venue, code, provider, unit, kind) in [
            (
                "ROCO",
                "2330",
                Some(crate::ReferenceProvider::Twse),
                None,
                "Listed issuer",
            ),
            (
                "XTAI",
                "0050",
                Some(crate::ReferenceProvider::Twse),
                None,
                "Listed issuer",
            ),
            (
                "XTAI",
                "2330",
                Some(crate::ReferenceProvider::Twse),
                Some("CNY"),
                "Listed issuer",
            ),
            (
                "XTAI",
                "2330",
                Some(crate::ReferenceProvider::TwelveData),
                None,
                "Listed issuer",
            ),
            ("XTAI", "2330", None, None, "Listed issuer"),
            (
                "XTAI",
                "2330",
                Some(crate::ReferenceProvider::Twse),
                None,
                "ETF",
            ),
        ] {
            let mut q = h.clone();
            q.symbol = Symbol::new(venue, code);
            q.currency = unit.map(ToOwned::to_owned);
            q.kind = kind.into();
            q.reference_provider = provider;
            assert!(!twse_openfigi_eligible(&q));
        }
    }

    #[test]
    fn source_join_age_measures_calendar_days_in_taipei_and_refuses_future_or_ancient_rows() {
        let now = DateTime::parse_from_rfc3339("2024-01-15T16:01:00Z")
            .unwrap()
            .timestamp();
        assert!(validate_current_mapping_date("2024-01-16", now).is_ok());
        assert!(validate_current_mapping_date("2024-01-02", now).is_ok());
        for v in ["2024-01-17", "2024-01-01", "2023-01-16", "2024-02-31"] {
            assert!(validate_current_mapping_date(v, now).is_err());
        }
    }
    #[test]
    fn dated_session_preserves_optional_actual_ohl_and_counts_no_lot_or_change_inference() {
        let q = deliver(vec![price()]).unwrap();
        assert_eq!(q.volume_unit(), Some("shares"));
        assert_eq!(
            q.session,
            PublishedSession {
                open_decimal: Some("8.1".into()),
                high_decimal: Some("9".into()),
                low_decimal: Some("7.75".into()),
                volume: Some(220),
                transactions: Some(11)
            }
        );
        let mut partial = price();
        partial["OpeningPrice"] = json!("");
        partial["HighestPrice"] = Value::Null;
        partial["LowestPrice"] = json!("--");
        partial["Transaction"] = Value::Null;
        let q = deliver(vec![partial.clone()]).unwrap();
        assert_eq!(
            q.session,
            PublishedSession {
                open_decimal: None,
                high_decimal: None,
                low_decimal: None,
                volume: Some(220),
                transactions: None
            }
        );
        partial["TradeVolume"] = Value::Null;
        assert!(deliver(vec![partial.clone()]).is_err());
        partial["Transaction"] = json!("2");
        assert_eq!(deliver(vec![partial.clone()]).unwrap().session.volume, None);
        for (f, v) in [
            ("OpeningPrice", "NaN"),
            ("HighestPrice", "0"),
            ("LowestPrice", "15.5"),
            ("HighestPrice", "7"),
            ("TradeVolume", "1"),
            ("TradeVolume", "1.5"),
            ("TradeVolume", "+100"),
            ("Transaction", "-2"),
        ] {
            let mut r = partial.clone();
            r[f] = json!(v);
            assert!(deliver(vec![r]).is_err(), "{f}={v}");
        }
        let mut absence = price();
        absence["ClosingPrice"] = json!("--");
        assert!(matches!(deliver(vec![absence]), Err(FeedError::NoData(_))));
        let mut q = q;
        q.instrument_type = "ETF".into();
        assert_eq!(q.volume_unit(), Some("fund_units"));
        q.instrument_type = "unverified".into();
        assert_eq!(q.volume_unit(), None);
    }

    #[test]
    fn underlying_unit_exchange_and_instrument_kind_are_not_accessible_by_guessing_an_identifier() {
        let h = hit();
        for (field, val) in [
            ("exchange", "TWSE OTC"),
            ("mic_code", "ROCO"),
            ("currency", "CNY"),
            ("currency", "USD"),
            ("symbol", "02330"),
            ("type", "ETF"),
        ] {
            let mut d = identity();
            d["data"][0][field] = json!(val);
            assert!(validate_reference(&serde_json::to_vec(&d).unwrap(), &h).is_err());
        }
        let mut duplicate = identity();
        duplicate["data"]
            .as_array_mut()
            .unwrap()
            .push(identity()["data"][0].clone());
        assert!(validate_reference(&serde_json::to_vec(&duplicate).unwrap(), &h).is_err());
        for (market, code, currency, kind) in [
            ("XJPX", "2330", "TWD", "Common Stock"),
            ("XTAI", "00635U", "TWD", "ETF"),
            ("XTAI", "00646K", "TWD", "ETF"),
            ("XTAI", "0050", "CNY", "ETF"),
            ("XTAI", "2330", "TWD", "Warrant"),
            ("XTAI", "2330", "twd", "Common Stock"),
        ] {
            let mut wrong = h.clone();
            wrong.symbol = Symbol::new(market, code);
            wrong.currency = Some(currency.to_owned());
            wrong.kind = kind.to_owned();
            assert!(!twse_eligibility(&wrong));
        }
        let mut etf = h.clone();
        etf.symbol = Symbol::new("XTAI", "0050");
        etf.kind = "ETF".into();
        assert!(twse_eligibility(&etf));
        let g = json!({"status":"ok","data":[{"symbol":"0050","exchange":"TWSE","mic_code":"XTAI","currency":"TWD"}]});
        assert!(validate_reference(&serde_json::to_vec(&g).unwrap(), &etf).is_ok());
    }
    fn csv_edition(rows: &[&str], checked: i64) -> Result<Snapshot, FeedError> {
        let mut payload =
            "日期,證券代號,證券名稱,開盤價,最高價,最低價,收盤價,成交股數,成交筆數\n".to_owned();
        for r in rows {
            payload.push_str(r);
            payload.push('\n');
        }
        parse_csv_snapshot(payload.as_bytes(), checked)
    }
    const EQUAL: &str = "1130102,2330,test fixture,8.10,9.0,7.750,8.50,220,11";
    const JAN3: &str = "1130103,2330,test fixture,8.0,10,7,9.5,300,21";
    fn combined(rows: &[Value], csvs: &[&str]) -> Snapshot {
        let a = parse_snapshot(&serde_json::to_vec(rows).unwrap(), CHECKED).unwrap();
        let b = csv_edition(csvs, CHECKED + 60).unwrap();
        merge_editions(a, b).unwrap()
    }
    fn selected(data: &Snapshot) -> Result<PublishedClose, FeedError> {
        let h = hit();
        let id = validate_reference(&serde_json::to_vec(&identity()).unwrap(), &h)?;
        extract(&h.symbol, &h.kind, &id, data, CHECKED + 300)
    }
    #[test]
    fn csv_resource_checks_real_columns_and_rejects_malformed_or_ambiguous_schema() {
        let x = csv_edition(&[EQUAL], CHECKED).unwrap();
        let s = selected(&x).unwrap();
        assert_eq!(s.resource_url, DAY_ALL_CSV);
        assert!(s.source_label().contains("government-linked CSV"));
        assert_eq!(s.session.volume, Some(220));
        assert_eq!(s.session.transactions, Some(11));
        assert!(parse_csv_snapshot(b"Date,Code,Close\nx,2330,9\n", CHECKED).is_err());
        assert!(parse_csv_snapshot(
            "日期,證券代號,證券名稱,開盤價,最高價,最低價,收盤價,成交股數,成交筆數,成交股數\n"
                .as_bytes(),
            CHECKED
        )
        .is_err());
        assert!(csv_edition(&["1130102,2330,too few columns"], CHECKED).is_err());
        assert!(matches!(
            selected(&csv_edition(&[EQUAL, EQUAL], CHECKED).unwrap()),
            Err(FeedError::IdentityMismatch(_))
        ));
    }
    #[test]
    fn chooses_most_recent_actual_publication_in_either_direction_and_preserves_receipt_clock() {
        let a = selected(&combined(&[price()], &[JAN3])).unwrap();
        assert_eq!(a.resource_url, DAY_ALL_CSV);
        assert_eq!(a.received_at_s, CHECKED + 60);
        assert_eq!(a.session_date, "2024-01-03");
        assert_eq!(a.close_decimal, "9.5");
        let later = "1130101,2330,test fixture,8.10,9.0,7.75,8.50,220,11";
        let a = selected(&combined(&[price()], &[later])).unwrap();
        assert_eq!(a.resource_url, DAY_ALL);
        assert_eq!(a.received_at_s, CHECKED);
        assert_eq!(a.session_date, "2024-01-02");
        assert_eq!(a.close_decimal, "8.5000");
    }
    #[test]
    fn equal_dates_tolerate_decimal_spelling_but_not_unexplained_revision_or_missing_volume() {
        let a = selected(&combined(&[price()], &[EQUAL])).unwrap();
        assert_eq!(a.resource_url, DAY_ALL_CSV);
        assert_eq!(a.close_decimal, "8.50");
        for bad in [
            "1130102,2330,test fixture,8.10,9.0,7.750,8.55,220,11",
            "1130102,2330,test fixture,8.10,9.0,7.750,8.50,220,12",
            "1130102,2330,test fixture,8.10,9.0,7.750,8.50,,11",
            "1130102,2330,test fixture,8.10,9.0,7.750,8.50,0,0",
        ] {
            let x = combined(&[price()], &[bad]);
            assert!(selected(&x).is_err());
            assert!(!x.directory[0].has_published_close);
        }
    }
    #[test]
    fn newer_no_trade_or_missing_listing_does_not_inherit_the_previous_price() {
        let no = "1130103,2330,test fixture,--,--,--,--,0,0";
        let x = combined(&[price()], &[no]);
        assert!(matches!(selected(&x), Err(FeedError::NoData(_))));
        assert_eq!(x.directory[0].session_date, "2024-01-03");
        assert!(!x.directory[0].has_published_close);
        let y = combined(
            &[price()],
            &["1130103,1623,new company,8.1,9,7.75,8.5,220,11"],
        );
        assert!(matches!(selected(&y), Err(FeedError::NoData(_))));
        assert_eq!(y.directory.len(), 1);
        assert_eq!(y.directory[0].code, "1623");
        let z = combined(
            &[price()],
            &["1130103,2330,different issuer,8.1,9,7.75,8.5,220,11"],
        );
        assert!(matches!(selected(&z), Err(FeedError::IdentityMismatch(_))));
    }

    #[test]
    fn roc_accepts_real_leap_days_and_is_capped_by_taipei_day_not_utc_today() {
        let t = DateTime::parse_from_rfc3339("2024-02-28T16:01:00Z")
            .unwrap()
            .timestamp();
        let mut r = price();
        r["Date"] = json!("1130229");
        let s = parse_snapshot(&serde_json::to_vec(&vec![r]).unwrap(), t).unwrap();
        assert!(matches!(
            s.rows.get("2330").map(|r| &r.observation),
            Some(Row::Close { .. })
        ));
        let bd = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        assert!(roc_date("1120229", bd).is_none());
    }
}
