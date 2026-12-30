// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read-only listing verification. Neither price data nor an order endpoint.
//! Contract: https://www.openfigi.com/api/documentation
use crate::{public_access::PublicAccess, validated::malformed, FeedError};
use serde::Deserialize;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub const OPENFIGI_REFERENCE_URL: &str = "https://www.openfigi.com/api/documentation";
pub const OPENFIGI_USE_URL: &str = "https://www.openfigi.com/about/benefits";
pub const OPENFIGI_ATTRIBUTION:&str="Venue-level listing identity: OpenFIGI (Bloomberg). The closing price is from the Taiwan Stock Exchange, not OpenFIGI.";
pub(crate) const NAME: &str = "OpenFIGI";
const ENDPOINT: &str = "https://api.openfigi.com/v3/mapping";
const VENUE: &str = "TT (Taiwan Stock Exchange)";
const TTL: Duration = Duration::from_secs(15 * 60);
const PACE: Duration = Duration::from_secs(4);
const MAX_ENTRIES: usize = 160;

#[derive(Debug, Clone)]
pub(crate) struct Verified {
    pub ticker: String,
    pub figi: String,
    pub name: String,
    pub checked_at_s: i64,
}

#[derive(Debug, Default)]
struct Cache {
    last_request: Option<Instant>,
    entries: HashMap<String, (Instant, Option<Verified>)>,
}
impl Cache {
    fn lookup(&mut self, code: &str) -> Option<Option<Verified>> {
        self.entries.retain(|_, (when, _)| when.elapsed() < TTL);
        self.entries.get(code).map(|(_, value)| value.clone())
    }
    fn put(&mut self, code: &str, id: Option<Verified>) {
        if self.entries.len() >= MAX_ENTRIES {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, (when, _))| *when)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.entries.remove(&k);
            }
        }
        self.entries.insert(code.into(), (Instant::now(), id));
    }
}

#[derive(Debug)]
pub(crate) struct OpenFigi {
    quota: PublicAccess,
    cache: Mutex<Cache>,
}
impl Default for OpenFigi {
    fn default() -> Self {
        Self {
            quota: PublicAccess::new(NAME),
            cache: Mutex::new(Cache::default()),
        }
    }
}

pub(crate) fn common_code(code: &str) -> bool {
    code.len() == 4 && !code.starts_with('0') && code.bytes().all(|b| b.is_ascii_digit())
}
fn jobs(code: &str) -> serde_json::Value {
    // POST is the provider's read-only mapping operation. Only this public
    // ticker and the non-personal filters below are transmitted, never a key.
    let all = serde_json::json!({"idType":"TICKER","idValue":code,"micCode":"XTAI","marketSecDes":"Equity",
        "securityType":"Common Stock","securityType2":"Common Stock","includeUnlistedEquities":false});
    let mut twd = all.clone();
    twd["currency"] = serde_json::json!("TWD");
    serde_json::json!([twd, all])
}

#[derive(Deserialize)]
struct Mapping {
    data: Option<Vec<Row>>,
    warning: Option<String>,
    error: Option<String>,
}
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    figi: String,
    #[serde(rename = "compositeFIGI")]
    composite: String,
    #[serde(rename = "shareClassFIGI")]
    share_class: String,
    name: String,
    ticker: String,
    exch_code: String,
    market_sector: String,
    security_type: String,
    security_type2: String,
}

pub(crate) fn identifier(s: &str) -> bool {
    let a = s.as_bytes();
    if a.len() != 12
        || a[2] != b'G'
        || !a[0..2].iter().all(|b| b.is_ascii_uppercase())
        || !a[..11]
            .iter()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        || !a[11].is_ascii_digit()
    {
        return false;
    }
    // OpenFIGI's documented transport typo-check; a valid checksum alone
    // never establishes venue, ownership, currency, class or authenticity.
    let checksum = a[..11].iter().enumerate().fold(0u32, |sum, (ix, b)| {
        let n = if b.is_ascii_digit() {
            u32::from(*b - b'0')
        } else {
            u32::from(*b - b'A') + 10
        };
        let n = if ix % 2 == 1 { n * 2 } else { n };
        sum + n / 10 + n % 10
    });
    (10 - checksum % 10) % 10 == u32::from(a[11] - b'0')
}

fn one(mut job: Mapping) -> Result<Option<Row>, FeedError> {
    if job.error.is_some() {
        return Err(FeedError::Unavailable(NAME));
    }
    if let Some(w) = job.warning {
        return if w == "No identifier found." && job.data.as_ref().is_none_or(|v| v.is_empty()) {
            Ok(None)
        } else {
            Err(malformed(
                "unrecognized or conflicting OpenFIGI mapping warning",
            ))
        };
    }
    let mut records = job
        .data
        .take()
        .ok_or_else(|| malformed("missing OpenFIGI mapping records"))?;
    match records.len() {
        0 => Ok(None),
        1 => Ok(records.pop()),
        _ => Err(FeedError::IdentityMismatch(NAME)),
    }
}
/// The API documents the currency filter but does not echo it in JSON.
/// Require identical unique candidates with and without the TWD filter.
/// Discard composite and share-class identifiers as substitutes.
fn parse(raw: &[u8], code: &str, checked: i64) -> Result<Option<Verified>, FeedError> {
    let v: Vec<Mapping> =
        serde_json::from_slice(raw).map_err(|_| malformed("invalid OpenFIGI mapping envelope"))?;
    let [twd, all]: [Mapping; 2] = v
        .try_into()
        .map_err(|_| malformed("OpenFIGI returned the wrong number of mapping jobs"))?;
    let (twd, any) = (one(twd)?, one(all)?);
    let Some(twd) = twd else { return Ok(None) };
    let any = any.ok_or(FeedError::IdentityMismatch(NAME))?;
    if twd != any
        || twd.ticker != code
        || twd.exch_code != VENUE
        || twd.market_sector != "Equity"
        || twd.security_type != "Common Stock"
        || twd.security_type2 != "Common Stock"
        || twd.name.trim().is_empty()
        || twd.name.len() > 256
        || twd.name.chars().any(char::is_control)
        || !identifier(&twd.figi)
        || !identifier(&twd.composite)
        || !identifier(&twd.share_class)
        || twd.figi == twd.composite
        || twd.figi == twd.share_class
        || twd.composite == twd.share_class
    {
        return Err(FeedError::IdentityMismatch(NAME));
    }
    Ok(Some(Verified {
        ticker: twd.ticker,
        figi: twd.figi,
        name: twd.name,
        checked_at_s: checked,
    }))
}
impl OpenFigi {
    pub(crate) async fn verify(
        &self,
        client: &reqwest::Client,
        code: &str,
    ) -> Result<Verified, FeedError> {
        if !common_code(code) {
            return Err(FeedError::InvalidQuery(
                "choose an exact TWSE common-stock code from the official directory",
            ));
        }
        let mut c = self.cache.try_lock().map_err(|_| FeedError::Busy(NAME))?;
        if let Some(v) = c.lookup(code) {
            return v.ok_or(FeedError::NoData(NAME));
        }
        // Their public mapping limit: 25 requests/minute, 10 jobs/request.
        // Our process attempts no more than 15/minute, two jobs each.
        // Single flight; respect actual Retry-After independently. No retries.
        if let Some(last) = c.last_request {
            let remaining = PACE.saturating_sub(last.elapsed());
            if !remaining.is_zero() {
                tokio::time::sleep(remaining).await;
            }
        }
        c.last_request = Some(Instant::now());
        let reply = self
            .quota
            .get(client.post(ENDPOINT).json(&jobs(code)), 64 * 1024)
            .await?;
        let verified = parse(&reply, code, crate::quote::unix_now()?)?;
        c.put(code, verified.clone());
        verified.ok_or(FeedError::NoData(NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    // Real public identifiers in a deliberately synthetic test record.
    // These records are never available to a consumer or a market-data call.
    fn example() -> Value {
        json!({"figi":"BBG01MZFC0C1","compositeFIGI":"BBG003QV82J3","shareClassFIGI":"BBG003QV82K1",
            "ticker":"1623","name":"fixture company","exchCode":"TT (Taiwan Stock Exchange)","marketSector":"Equity",
            "securityType":"Common Stock","securityType2":"Common Stock"})
    }
    fn encode(rows: Value) -> Vec<u8> {
        serde_json::to_vec(&rows).unwrap()
    }
    #[test]
    fn exact_twd_currency_filter_and_unfiltered_currency_must_return_same_single_active_venue_id() {
        let r = example();
        let data = encode(json!([{"data":[r]},{"data":[r]}]));
        let p = parse(&data, "1623", 42).unwrap().unwrap();
        assert_eq!(p.figi, "BBG01MZFC0C1");
        assert_eq!(p.checked_at_s, 42);
        assert!(parse(&data, "2330", 42).is_err());
        let q = jobs("1623");
        assert_eq!(q[0]["currency"], "TWD");
        assert!(q[1].get("currency").is_none());
        for b in q.as_array().unwrap() {
            assert_eq!(b["idType"], "TICKER");
            assert_eq!(b["micCode"], "XTAI");
            assert_eq!(b["idValue"], "1623");
            assert_eq!(b["securityType"], "Common Stock");
            assert_eq!(b["securityType2"], "Common Stock");
            assert_eq!(b["marketSecDes"], "Equity");
            assert_eq!(b["includeUnlistedEquities"], false);
        }
        let other = json!([{"warning":"No identifier found."},{"data":[r]}]);
        assert!(parse(&encode(other), "1623", 42).unwrap().is_none());
        for v in [
            json!([{"data":[r]},{"warning":"No identifier found."}]),
            json!([{"data":[r,r]},{"data":[r]}]),
            json!([{"data":[r]},{"data":[r,r]}]),
            json!([{"data":[r]},{"data":[r],"warning":"No identifier found."}]),
            json!({"data":[r]}),
            json!([{"error":"Mapping error"}]),
            json!([{"data":[r]},{"warning":"Service unavailable."}]),
        ] {
            assert!(parse(&encode(v), "1623", 42).is_err());
        }
        for (f, v) in [
            ("ticker", "01623"),
            ("exchCode", "TT"),
            ("exchCode", "TT (Taipei Exchange)"),
            ("marketSector", "Index"),
            ("securityType2", "Mutual Fund"),
            ("securityType", "Depository Receipt"),
            ("name", ""),
            ("figi", "BBG01MZFC0C2"),
            ("figi", "BBG003QV82J3"),
            ("shareClassFIGI", "BBG01MZFC0C1"),
        ] {
            let mut mutated = r.clone();
            mutated[f] = json!(v);
            assert!(
                parse(
                    &encode(json!([{"data":[mutated]},{"data":[mutated]}])),
                    "1623",
                    42
                )
                .is_err(),
                "{f} {v}"
            );
            assert!(parse(
                &encode(json!([{"data":[mutated]},{"data":[r]}])),
                "1623",
                42
            )
            .is_err());
        }
    }

    #[test]
    fn bounded_cache_preserves_original_check_time_does_not_cross_symbols_or_reuse_expiry() {
        let mut c = Cache::default();
        let v = Verified {
            figi: "BBG01MZFC0C1".into(),
            ticker: "1623".into(),
            name: "fixture".into(),
            checked_at_s: 42,
        };
        c.put("1623", Some(v.clone()));
        c.put("2330", None);
        assert_eq!(c.lookup("1623").unwrap().unwrap().checked_at_s, 42);
        assert!(matches!(c.lookup("2330"), Some(None)));
        assert!(c.lookup("2237").is_none());
        let stamp = c.entries.get_mut("1623").unwrap();
        stamp.0 = stamp.0.checked_sub(TTL + Duration::from_secs(1)).unwrap();
        assert!(c.lookup("1623").is_none());
        for n in 1000..1350 {
            c.put(&n.to_string(), None);
        }
        assert!(c.entries.len() <= MAX_ENTRIES);
        assert!(c.lookup("1000").is_none());
        for code in [
            "0050",
            "0",
            "1623R",
            "01623",
            "23302",
            "AAPL",
            "163/0",
            "１６２３",
        ] {
            assert!(!common_code(code));
        }
    }
}
