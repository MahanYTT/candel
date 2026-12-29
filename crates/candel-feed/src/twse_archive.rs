// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Validate Candel's bundled, independently sourced archive. Decoding a private
//! copy is not authority for any paid lookup, live quote or broker instrument.
#[path = "twse_board.rs"]
pub mod board;
use crate::{
    validated::{fixed, malformed},
    FeedError, OPENFIGI_REFERENCE_URL, OPENFIGI_USE_URL, TWSE_DATASET_URL, TWSE_ISSUER_CSV_URL,
    TWSE_ISSUER_DATA_URL, TWSE_LICENSE_URL,
};
use candel_core::Price;
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::Deserialize;
use std::collections::HashSet;

pub const ARCHIVE_CSV: &str =
    "https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data";
pub const ARCHIVE_API: &str = "https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL";

#[derive(Debug)]
pub struct TwseArchive {
    pub generated_at: String,
    pub attribution: String,
    pub reference_attribution: String,
    pub listings: Vec<ArchivedTwseStock>,
}
#[derive(Debug)]
pub struct ArchivedTwseStock {
    pub code: String,
    pub name: String,
    pub short_name_en: String,
    pub figi: String,
    pub issuer_date: NaiveDate,
    pub reference_checked_at: String,
    pub sessions: Vec<ArchivedTwseSession>,
}
#[derive(Debug, Clone)]
pub struct ArchivedPrice {
    /// Keep the publication's original decimal for display.
    pub decimal: String,
    pub value: Price,
}
#[derive(Debug)]
pub struct ArchivedTwseSession {
    pub date: NaiveDate,
    pub open: Option<ArchivedPrice>,
    pub high: Option<ArchivedPrice>,
    pub low: Option<ArchivedPrice>,
    pub close: ArchivedPrice,
    pub shares: Option<u64>,
    pub transactions: Option<u64>,
    pub retrieved_at: String,
    pub resource: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    schema_version: u32,
    source: String,
    dataset_url: String,
    issuer_dataset_url: String,
    issuer_resource_url: String,
    license_url: String,
    reference_url: String,
    reference_use_url: String,
    reference_attribution: String,
    listings: Vec<Listing>,
    generated_at: String,
    attribution: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    symbol: String,
    exchange: String,
    mic_code: String,
    currency: String,
    instrument_type: String,
    name: String,
    short_name: String,
    short_name_en: String,
    listed_on: String,
    issuer_report_date: String,
    issuer_checked_at: String,
    venue_figi: String,
    reference_checked_at: String,
    sessions: Vec<Session>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    date: String,
    open: Option<String>,
    high: Option<String>,
    low: Option<String>,
    close: String,
    volume: Option<String>,
    transactions: Option<String>,
    volume_unit: String,
    retrieved_at: String,
    dataset_url: String,
    resource_url: String,
}

fn invalid() -> FeedError {
    malformed("inconsistent or unattributed Taiwan open-data archive")
}
fn safe(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.trim() == s
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn day(s: &str) -> Result<NaiveDate, FeedError> {
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| invalid())?;
    if s.len() != 10 || d.to_string() != s {
        return Err(invalid());
    }
    Ok(d)
}
fn clock(s: &str) -> Result<DateTime<Utc>, FeedError> {
    let d = DateTime::parse_from_rfc3339(s)
        .map_err(|_| invalid())?
        .to_utc();
    if s.len() != 20 || d.format("%Y-%m-%dT%H:%M:%SZ").to_string() != s {
        return Err(invalid());
    }
    Ok(d)
}
fn local_day(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&FixedOffset::east_opt(8 * 3600).expect("Taipei offset"))
        .date_naive()
}
fn price(s: String) -> Result<ArchivedPrice, FeedError> {
    let value = fixed(&s)?;
    if value <= 0 || !s.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(invalid());
    }
    Ok(ArchivedPrice {
        decimal: s,
        value: Price(value),
    })
}
fn count(s: Option<String>) -> Result<Option<u64>, FeedError> {
    s.map(|s| {
        if s.is_empty() || !s.bytes().all(|x| x.is_ascii_digit()) {
            return Err(invalid());
        }
        s.parse::<u64>().map_err(|_| invalid())
    })
    .transpose()
}

/// No network, filesystem, reference refresh or credentials access. The caller
/// embeds the same reviewed publication used by the static app. This function
/// validates coherence and attribution, not an arbitrary document's authenticity.
pub fn parse_twse_archive(bytes: &[u8], now_s: i64) -> Result<TwseArchive, FeedError> {
    if bytes.len() > 900_000 {
        return Err(invalid());
    }
    let r: Report = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let built = clock(&r.generated_at)?;
    if r.schema_version != 1
        || r.source != "twse_open_data"
        || r.dataset_url != TWSE_DATASET_URL
        || r.issuer_dataset_url != TWSE_ISSUER_DATA_URL
        || r.issuer_resource_url != TWSE_ISSUER_CSV_URL
        || r.license_url != TWSE_LICENSE_URL
        || r.reference_url != OPENFIGI_REFERENCE_URL
        || r.reference_use_url != OPENFIGI_USE_URL
        || !safe(&r.attribution, 1200)
        || !r.attribution.contains("Taiwan Stock Exchange")
        || !safe(&r.reference_attribution, 1200)
        || !r.reference_attribution.contains("OpenFIGI")
        || !(1..=20).contains(&r.listings.len())
        || built.timestamp() > now_s.saturating_add(300)
    {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    let mut figis = HashSet::new();
    let mut listings = Vec::with_capacity(r.listings.len());
    for x in r.listings {
        let listing_date = day(&x.listed_on)?;
        let issuer_date = day(&x.issuer_report_date)?;
        let issuer = clock(&x.issuer_checked_at)?;
        let reference = clock(&x.reference_checked_at)?;
        if !crate::openfigi::common_code(&x.symbol)
            || !ids.insert(x.symbol.clone())
            || x.exchange != "TWSE"
            || x.mic_code != "XTAI"
            || x.currency != "TWD"
            || x.instrument_type != "Common Stock"
            || !safe(&x.name, 512)
            || !safe(&x.short_name, 512)
            || !safe(&x.short_name_en, 512)
            || !crate::openfigi::identifier(&x.venue_figi)
            || !figis.insert(x.venue_figi.clone())
            || !(1..=1200).contains(&x.sessions.len())
            || listing_date > issuer_date
            || issuer_date > local_day(issuer)
            || issuer > built
            || reference > built
        {
            return Err(invalid());
        }
        let mut sessions = Vec::with_capacity(x.sessions.len());
        let mut previous = None;
        for s in x.sessions {
            let when = clock(&s.retrieved_at)?;
            let d = day(&s.date)?;
            if when > built
                || !(0..=14).contains(&local_day(when).signed_duration_since(d).num_days())
                || d < listing_date
                || previous.is_some_and(|p| d <= p)
                || s.volume_unit != "shares"
                || s.dataset_url != TWSE_DATASET_URL
            {
                return Err(invalid());
            }
            previous = Some(d);
            let resource = match s.resource_url.as_str() {
                ARCHIVE_CSV => ARCHIVE_CSV,
                ARCHIVE_API => ARCHIVE_API,
                _ => return Err(invalid()),
            };
            let shares = count(s.volume)?;
            let transactions = count(s.transactions)?;
            if shares == Some(0)
                || transactions == Some(0)
                || (shares.is_none() && transactions.is_none())
                || shares.zip(transactions).is_some_and(|(v, n)| n > v)
            {
                return Err(invalid());
            }
            let open = s.open.map(price).transpose()?;
            let high = s.high.map(price).transpose()?;
            let low = s.low.map(price).transpose()?;
            let close = price(s.close)?;
            if high.as_ref().is_some_and(|h| {
                h.value < close.value || open.as_ref().is_some_and(|o| h.value < o.value)
            }) || low.as_ref().is_some_and(|l| {
                l.value > close.value || open.as_ref().is_some_and(|o| l.value > o.value)
            }) {
                return Err(invalid());
            }
            sessions.push(ArchivedTwseSession {
                date: d,
                open,
                high,
                low,
                close,
                shares,
                transactions,
                retrieved_at: s.retrieved_at,
                resource,
            });
        }
        listings.push(ArchivedTwseStock {
            code: x.symbol,
            name: x.name,
            short_name_en: x.short_name_en,
            figi: x.venue_figi,
            issuer_date,
            reference_checked_at: x.reference_checked_at,
            sessions,
        });
    }
    Ok(TwseArchive {
        generated_at: r.generated_at,
        attribution: r.attribution,
        reference_attribution: r.reference_attribution,
        listings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const ARCHIVE: &[u8] =
        include_bytes!("../../../apps/candel-site/open-data/twse-observations.json");
    fn when() -> i64 {
        clock(
            serde_json::from_slice::<Value>(ARCHIVE).unwrap()["generated_at"]
                .as_str()
                .unwrap(),
        )
        .unwrap()
        .timestamp()
    }
    #[test]
    fn real_bundled_records_retain_distinct_sources_units_and_actual_session_dates() {
        let a = parse_twse_archive(ARCHIVE, when()).unwrap();
        let t = a.listings.iter().find(|x| x.code == "2330").unwrap();
        assert_eq!(t.figi, "BBG000BN2JD8");
        let s = t
            .sessions
            .iter()
            .find(|s| s.date.to_string() == "2026-12-24")
            .unwrap();
        assert_eq!(
            (
                s.close.decimal.as_str(),
                s.shares,
                s.transactions,
                s.resource
            ),
            ("2120.00", Some(14_879_244), Some(48_587), ARCHIVE_API)
        );
        let t = a.listings.iter().find(|x| x.code == "1623").unwrap();
        let s = t
            .sessions
            .iter()
            .find(|s| s.date.to_string() == "2026-12-28")
            .unwrap();
        assert_eq!(
            (
                s.close.decimal.as_str(),
                s.shares,
                s.transactions,
                s.resource
            ),
            ("177.00", Some(62_171), Some(111), ARCHIVE_CSV)
        );
        // A genuine dated archive remains readable next year, never promoted to a new close.
        assert!(parse_twse_archive(ARCHIVE, when() + 366 * 86_400).is_ok());
    }
    #[test]
    fn refuse_wrong_venue_currency_dates_or_conflicting_activity_but_keep_missing_ohl() {
        let base: Value = serde_json::from_slice(ARCHIVE).unwrap();
        for (path, value) in [
            ("/listings/0/currency", json!("USD")),
            ("/listings/0/mic_code", json!("ROCO")),
            ("/listings/0/venue_figi", json!("BBG000BN2JD9")),
            ("/listings/0/sessions/0/volume", json!("0")),
            ("/listings/0/sessions/0/transactions", json!("99999999")),
            ("/listings/0/sessions/0/open", json!("999999")),
            ("/listings/0/sessions/0/date", json!("2027-01-02")),
            (
                "/listings/0/sessions/0/resource_url",
                json!("https://example.invalid"),
            ),
            ("/license_url", json!("")),
        ] {
            let mut d = base.clone();
            *d.pointer_mut(path).unwrap() = value;
            assert!(
                parse_twse_archive(&serde_json::to_vec(&d).unwrap(), when()).is_err(),
                "{path}"
            );
        }
        let mut d = base;
        let row = d.pointer_mut("/listings/0/sessions/0").unwrap();
        row["open"] = Value::Null;
        row["volume"] = Value::Null;
        let a = parse_twse_archive(&serde_json::to_vec(&d).unwrap(), when()).unwrap();
        assert!(
            a.listings[0].sessions[0].open.is_none() && a.listings[0].sessions[0].shares.is_none()
        );
        assert!(parse_twse_archive(ARCHIVE, when() - 301).is_err());
    }
}
