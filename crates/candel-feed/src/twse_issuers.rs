// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Government Open Data Platform dataset 18419. A company-code observation
//! from TWSE's listed-company registry is NOT a trading currency, security
//! classification, price, price entitlement or promise of present-day trading.
//! Only company identifiers, public names and source dates are retained.
use crate::{
    public_access::PublicAccess,
    search::{clean_optional, fold, page_range, ticker_key, valid_ticker, Query},
    validated::malformed,
    BrowseKind, DirectoryPage, DirectorySource, DirectorySourceState, FeedError, ReferenceProvider,
    SearchHit,
};
use candel_core::Symbol;
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub const TWSE_ISSUER_DATA_URL: &str = "https://data.gov.tw/en/datasets/18419";
pub const TWSE_ISSUER_CSV_URL: &str = "https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv";
pub const TWSE_ISSUER_JSON_URL: &str = "https://openapi.twse.com.tw/v1/opendata/t187ap03_L";
pub const TWSE_ISSUER_ATTRIBUTION:&str="Taiwan Stock Exchange Corporation, Basic Information of Listed Companies (Taiwan Government Open Data Platform dataset 18419), Open Government Data License v1.0.";
pub const TWSE_ISSUER_KIND: &str = "Listed issuer";
const SOURCE: &str = "Taiwan Stock Exchange listed-company registry";
const TTL: Duration = Duration::from_secs(3 * 60 * 60);
const BACKOFF: Duration = Duration::from_secs(5 * 60);
const MAX_FETCH_AGE: i64 = 7 * 24 * 60 * 60;
const MAX_REPORT_AGE_DAYS: i64 = 31;
const STALE_REPORT_DAYS: i64 = 7;
const CAP: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Issuer {
    code: String,
    name: String,
    short: String,
    english: String,
    report: NaiveDate,
    listed: NaiveDate,
    key: String,
    names: [String; 3],
}
#[derive(Debug)]
struct Registry {
    rows: Vec<Issuer>,
    raw: usize,
    invalid: usize,
    conflicts: usize,
    received: i64,
    earliest: NaiveDate,
    latest: NaiveDate,
    all_hits: std::sync::OnceLock<Arc<Vec<SearchHit>>>,
}
#[derive(Deserialize)]
struct WireIssuer {
    #[serde(rename = "公司代號")]
    code: Option<String>,
    #[serde(rename = "公司名稱")]
    name: Option<String>,
    #[serde(rename = "公司簡稱")]
    short: Option<String>,
    #[serde(rename = "英文簡稱")]
    english: Option<String>,
    #[serde(rename = "出表日期")]
    report: Option<String>,
    #[serde(rename = "上市日期")]
    listed: Option<String>,
}
fn taipei_today(epoch: i64) -> Option<NaiveDate> {
    let at = DateTime::<Utc>::from_timestamp(epoch, 0)?;
    Some(
        at.with_timezone(&FixedOffset::east_opt(8 * 3600)?)
            .date_naive(),
    )
}
fn roc(raw: &str) -> Option<NaiveDate> {
    if raw.len() != 7 || !raw.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(
        raw[..3].parse::<i32>().ok()?.checked_add(1911)?,
        raw[3..5].parse().ok()?,
        raw[5..].parse().ok()?,
    )
}
fn gregorian(raw: &str) -> Option<NaiveDate> {
    if raw.len() != 8 || !raw.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(
        raw[..4].parse().ok()?,
        raw[4..6].parse().ok()?,
        raw[6..].parse().ok()?,
    )
}
impl Registry {
    fn parse(raw: &[u8], received: i64) -> Result<Self, FeedError> {
        if raw.len() > CAP {
            return Err(malformed("oversized official TWSE issuer registry"));
        }
        let today =
            taipei_today(received).ok_or_else(|| malformed("invalid registry retrieval time"))?;
        let source: Vec<WireIssuer> =
            if raw.iter().copied().find(|c| !c.is_ascii_whitespace()) == Some(b'[') {
                serde_json::from_slice(raw)
                    .map_err(|_| malformed("invalid official TWSE issuer JSON"))?
            } else {
                // The government's listed download is UTF-8 CSV and currently
                // publishes earlier than the OpenAPI mirror. Parse only the six
                // fields we actually need. Do not retain contacts or officers.
                let mut reader = csv::ReaderBuilder::new().from_reader(raw);
                let headers = reader
                    .headers()
                    .map_err(|_| malformed("invalid official TWSE issuer CSV"))?;
                let wanted = [
                    "公司代號",
                    "公司名稱",
                    "公司簡稱",
                    "英文簡稱",
                    "出表日期",
                    "上市日期",
                ];
                if wanted
                    .iter()
                    .any(|k| headers.iter().filter(|v| v == k).count() != 1)
                {
                    return Err(malformed(
                        "unrecognized official TWSE listed-company CSV schema",
                    ));
                }
                let mut out = Vec::new();
                for record in reader.deserialize::<WireIssuer>() {
                    if out.len() >= 20000 {
                        return Err(malformed("unexpected TWSE issuer registry size"));
                    }
                    out.push(record.map_err(|_| {
                        malformed("malformed official TWSE listed-company CSV row")
                    })?);
                }
                out
            };
        let n = source.len();
        if !(1..=20000).contains(&n) {
            return Err(malformed("unexpected TWSE issuer registry size"));
        }
        let mut rows: BTreeMap<String, Option<Issuer>> = BTreeMap::new();
        let mut invalid = 0;
        let mut conflicts = 0;
        for r in source {
            let record = (|| {
                let code = r.code?;
                let name = r.name?;
                let short = r.short.unwrap_or_default();
                let english = r.english.unwrap_or_default();
                if !valid_ticker(&code)
                    || name.trim().is_empty()
                    || ![&name, &short, &english].iter().all(|s| clean_optional(s))
                {
                    return None;
                }
                let report = roc(r.report.as_deref()?)?;
                let listed = gregorian(r.listed.as_deref()?)?;
                if report > today
                    || listed > report
                    || today.signed_duration_since(report).num_days() > MAX_REPORT_AGE_DAYS
                {
                    return None;
                }
                let key = ticker_key(&code);
                let names = [fold(&name), fold(&short), fold(&english)];
                Some(Issuer {
                    code,
                    name,
                    short,
                    english,
                    report,
                    listed,
                    key,
                    names,
                })
            })();
            let Some(issuer) = record else {
                invalid += 1;
                continue;
            };
            match rows.entry(issuer.code.to_ascii_uppercase()) {
                std::collections::btree_map::Entry::Vacant(x) => {
                    x.insert(Some(issuer));
                }
                std::collections::btree_map::Entry::Occupied(mut x) => {
                    if x.get().as_ref().is_some_and(|v| v != &issuer) {
                        x.insert(None);
                        conflicts += 1;
                    }
                }
            }
        }
        let rows: Vec<_> = rows.into_values().flatten().collect();
        let earliest = rows.iter().map(|r| r.report).min().ok_or_else(|| {
            malformed("TWSE registry contains no verifiable listed issuer and report date")
        })?;
        let latest = rows.iter().map(|r| r.report).max().unwrap_or(earliest);
        Ok(Self {
            rows,
            raw: n,
            invalid,
            conflicts,
            received,
            earliest,
            latest,
            all_hits: Default::default(),
        })
    }
    fn usable(&self, now: i64) -> bool {
        now.checked_sub(self.received)
            .is_some_and(|s| (0..=MAX_FETCH_AGE).contains(&s))
            && taipei_today(now).is_some_and(|d| {
                d >= self.latest
                    && d.signed_duration_since(self.earliest).num_days() <= MAX_REPORT_AGE_DAYS
            })
    }
    fn received_label(&self) -> String {
        DateTime::<Utc>::from_timestamp(self.received, 0)
            .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
            .unwrap_or_default()
    }
    fn hit(r: &Issuer, received: &str) -> SearchHit {
        let mut label = format!(
            "TWSE listed-company registry 18419 · report {} · listed {} · retrieved {received}",
            r.report, r.listed
        );
        if !r.english.is_empty() {
            label.push_str(" · ");
            label.push_str(&r.english);
        }
        SearchHit {
            reference_provider: Some(ReferenceProvider::Twse),
            symbol: Symbol::new("XTAI", &r.code),
            exchange_name: "TWSE".into(),
            kind: TWSE_ISSUER_KIND.into(),
            name: r.name.clone(),
            currency: None,
            source: label,
        }
    }
    fn all_hits(&self) -> Arc<Vec<SearchHit>> {
        self.all_hits
            .get_or_init(|| {
                let at = self.received_label();
                Arc::new(self.rows.iter().map(|r| Self::hit(r, &at)).collect())
            })
            .clone()
    }
    fn page(
        &self,
        query: Option<&Query>,
        kind: BrowseKind,
        p: usize,
        size: usize,
        now: i64,
        fail: Option<String>,
    ) -> DirectoryPage {
        let stale = fail.is_some()
            || now - self.received >= TTL.as_secs() as i64
            || taipei_today(now).is_none_or(|d| {
                d.signed_duration_since(self.earliest).num_days() > STALE_REPORT_DAYS
            });
        let mut notices: Vec<String> = fail.into_iter().collect();
        if stale {
            notices.push("Saved or dated TWSE issuer information; do not treat it as current trading status.".into());
        }
        if self.conflicts != 0 || self.invalid != 0 {
            notices.push(format!(
                "{} unidentifiable records and {} conflicting company codes were withheld.",
                self.invalid, self.conflicts
            ));
        }
        let source_date = (self.earliest == self.latest).then(|| self.latest.to_string());
        if source_date.is_none() {
            notices.push(format!(
                "Source row reports have dates {} to {}.",
                self.earliest, self.latest
            ));
        }
        let received = self.received_label();
        let mut result = Vec::new();
        if kind != BrowseKind::All {
            notices.push("The official company registry does not classify the exact security as a stock or ETF. Choose All to inspect its listed issuers.".into());
        } else if let Some(q) = query {
            if q.matches_exchange("TWSE", "XTAI") {
                for r in &self.rows {
                    if let Some(score) = r
                        .names
                        .iter()
                        .filter_map(|name| q.score(&r.code, &r.key, name))
                        .min()
                    {
                        result.push((score, r));
                    }
                }
                result
                    .sort_unstable_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.code.cmp(&y.code)));
            }
        } else {
            result.extend(self.rows.iter().map(|r| (0, r)));
        }
        let total = result.len();
        let (page, range) = page_range(total, p, size);
        let hits = result[range]
            .iter()
            .map(|(_, r)| Self::hit(r, &received))
            .collect();
        let reason="Issuer names and company codes only; trading currency, security class, tradability and price availability are not supplied by this registry.";
        let mut src_notes = notices.clone();
        src_notes.push(reason.into());
        DirectoryPage {
            hits,
            total,
            page,
            page_size: size,
            scope: SOURCE,
            warning: (!notices.is_empty()).then(|| notices.join(" ")),
            partial: false,
            stale,
            sources: vec![DirectorySource {
                id: "twse",
                label: SOURCE,
                state: if stale {
                    DirectorySourceState::Stale
                } else {
                    DirectorySourceState::Fresh
                },
                retrieved_unix_ms: u64::try_from(self.received)
                    .ok()
                    .and_then(|s| s.checked_mul(1000)),
                as_of_date: source_date,
                retry_at_unix_ms: None,
                raw_rows: Some(self.raw),
                identifiable_rows: Some(self.rows.len()),
                warning: Some(src_notes.join(" ")),
            }],
        }
    }
}
#[derive(Debug, Clone)]
pub(crate) struct Supplement {
    pub rows: Arc<Vec<SearchHit>>,
    pub sources: Vec<DirectorySource>,
    pub warning: Option<String>,
}
#[derive(Debug, Clone)]
enum Failure {
    Network,
    Limited,
    Forbidden,
    Invalid(String),
    Cooldown(u64),
}
impl Failure {
    fn describe(e: FeedError) -> Self {
        match e {
            FeedError::RateLimited(_) => Self::Limited,
            FeedError::Cooldown { seconds, .. } => Self::Cooldown(seconds),
            FeedError::Forbidden(_) | FeedError::Authentication(_) => Self::Forbidden,
            FeedError::MalformedPayload(s) => Self::Invalid(s),
            _ => Self::Network,
        }
    }
    fn err(&self) -> FeedError {
        match self {
            Self::Limited => FeedError::RateLimited(SOURCE),
            Self::Forbidden => FeedError::Forbidden(SOURCE),
            Self::Cooldown(s) => FeedError::Cooldown {
                provider: SOURCE,
                seconds: *s,
            },
            Self::Invalid(s) => malformed(s),
            Self::Network => FeedError::Unavailable(SOURCE),
        }
    }
}
type Reply = Result<(Arc<Registry>, Option<Failure>), Failure>;
type Receiver = watch::Receiver<Option<Reply>>;
#[derive(Default, Debug)]
struct State {
    last: Option<Arc<Registry>>,
    pending: Option<Receiver>,
    failed: Option<(Instant, Failure)>,
}
#[derive(Debug, Clone)]
pub struct TwseIssuerFeed {
    state: Arc<Mutex<State>>,
    access: PublicAccess,
}
impl Default for TwseIssuerFeed {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            access: PublicAccess::new(SOURCE),
        }
    }
}
impl TwseIssuerFeed {
    async fn get(&self, now: i64) -> Result<(Arc<Registry>, Option<Failure>), FeedError> {
        let mut rx = {
            let mut slot = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let old = slot.last.as_ref().filter(|v| v.usable(now)).cloned();
            if let Some(r) = old
                .as_ref()
                .filter(|r| now - r.received < TTL.as_secs() as i64)
            {
                return Ok((r.clone(), None));
            }
            if let Some((_, e)) = slot.failed.as_ref().filter(|(t, _)| t.elapsed() < BACKOFF) {
                return old.map(|r| (r, Some(e.clone()))).ok_or_else(|| e.err());
            }
            if let Some(rx) = slot.pending.as_ref().filter(|rx| rx.has_changed().is_ok()) {
                rx.clone()
            } else {
                let (tx, rx) = watch::channel(None);
                slot.pending = Some(rx.clone());
                let feed = self.clone();
                tokio::spawn(async move {
                    let data = async {
                        let client = reqwest::Client::builder()
                            .https_only(true)
                            .redirect(reqwest::redirect::Policy::none())
                            .timeout(Duration::from_secs(18))
                            .user_agent("Candel/6.1 (https://candel.app)")
                            .build()
                            .map_err(|_| FeedError::Unavailable(SOURCE))?;
                        let bytes = feed
                            .access
                            .get(client.get(TWSE_ISSUER_CSV_URL), CAP)
                            .await?;
                        let received = crate::quote::unix_now()?;
                        tokio::task::spawn_blocking(move || {
                            Registry::parse(&bytes, received).map(Arc::new)
                        })
                        .await
                        .map_err(|_| FeedError::Unavailable(SOURCE))?
                    }
                    .await
                    .map_err(Failure::describe);
                    let mut state = feed
                        .state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let reply = match data {
                        Ok(s) => {
                            state.last = Some(s.clone());
                            state.failed = None;
                            Ok((s, None))
                        }
                        Err(e) => {
                            state.failed = Some((Instant::now(), e.clone()));
                            state
                                .last
                                .as_ref()
                                .filter(|v| crate::quote::unix_now().is_ok_and(|at| v.usable(at)))
                                .map(|r| (r.clone(), Some(e.clone())))
                                .ok_or(e)
                        }
                    };
                    tx.send_replace(Some(reply));
                    state.pending = None;
                });
                rx
            }
        };
        loop {
            if let Some(reply) = rx.borrow_and_update().clone() {
                return reply.map_err(|e| e.err());
            }
            if rx.changed().await.is_err() {
                return Err(FeedError::Unavailable(SOURCE));
            }
        }
    }

    /// Remember a previously selected/loaded registry even when it expires.
    /// Forgetting participation at expiry would silently shrink All/search
    /// into a seemingly complete commercial-only result during an outage.
    pub(crate) fn participated(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last
            .is_some()
    }
    pub(crate) fn unavailable_source(&self, err: &FeedError) -> DirectorySource {
        let slot = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = crate::quote::unix_now().ok();
        let past = slot.last.as_ref().filter(|r| {
            now.is_some_and(|n| {
                r.received <= n && taipei_today(n).is_some_and(|day| r.latest <= day)
            })
        });
        let warning = if let Some(r) = past {
            format!("The Taiwan issuer registry is unavailable: {err} Its prior snapshot, retrieved {}, was not used; no previously reported issuer is claimed current.",r.received_label())
        } else {
            format!("The Taiwan issuer registry is unavailable: {err} No issuer records from it were used.")
        };
        DirectorySource {
            id: "twse",
            label: SOURCE,
            state: DirectorySourceState::Unavailable,
            retrieved_unix_ms: past.and_then(|r| u64::try_from(r.received).ok()?.checked_mul(1000)),
            as_of_date: past.and_then(|r| (r.earliest == r.latest).then(|| r.latest.to_string())),
            retry_at_unix_ms: None,
            raw_rows: None,
            identifiable_rows: None,
            warning: Some(warning),
        }
    }
    pub(crate) async fn page(
        &self,
        query: Option<&Query>,
        kind: BrowseKind,
        page: usize,
        size: usize,
    ) -> Result<DirectoryPage, FeedError> {
        let now = crate::quote::unix_now()?;
        let (r, f) = self.get(now).await?;
        let at = crate::quote::unix_now()?;
        if !r.usable(at) {
            return Err(FeedError::Unavailable(SOURCE));
        }
        Ok(r.page(query, kind, page, size, at, f.map(|e| e.err().to_string())))
    }
    pub(crate) async fn supplement(&self, q: Option<&Query>) -> Result<Supplement, FeedError> {
        let now = crate::quote::unix_now()?;
        let (r, f) = self.get(now).await?;
        let at = crate::quote::unix_now()?;
        if !r.usable(at) {
            return Err(FeedError::Unavailable(SOURCE));
        }
        let mut p = r.page(
            q,
            BrowseKind::All,
            0,
            100,
            at,
            f.map(|e| e.err().to_string()),
        );
        let rows = if q.is_none() {
            r.all_hits()
        } else {
            let mut rows = std::mem::take(&mut p.hits);
            for page in 1..p.total.div_ceil(100) {
                rows.extend(r.page(q, BrowseKind::All, page, 100, at, None).hits);
            }
            Arc::new(rows)
        };
        Ok(Supplement {
            rows,
            sources: p.sources,
            warning: p.warning,
        })
    }
    #[cfg(test)]
    pub(crate) fn seed_test_fixture(&self, raw: &[u8]) -> Result<(), FeedError> {
        let r = Arc::new(Registry::parse(raw, crate::quote::unix_now()?)?);
        self.state.lock().unwrap().last = Some(r);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MarketRouter, StocksFeed};
    use chrono::Datelike;
    use serde_json::{json, Value};
    fn today() -> String {
        let dt = taipei_today(crate::quote::unix_now().unwrap()).unwrap();
        format!("{:03}{:02}{:02}", dt.year() - 1911, dt.month(), dt.day())
    }
    fn rec(code: &str, name: &str, english: &str) -> Value {
        json!({"出表日期":today(),"公司代號":code,"公司名稱":name,"公司簡稱":name,"英文簡稱":english,"上市日期":"20100102",
            "電子郵件信箱":"must-not-survive-fixture","董事長":"ignored-officer-fixture","普通股每股面額":"must-not-be-assumed-trading-unit"})
    }
    fn cached(dir: &std::path::Path, file: &str, body: &str) {
        let now = crate::quote::unix_now().unwrap() as u64;
        let mut bytes = Vec::from(b"CNDRIDX1");
        bytes.extend_from_slice(&now.to_le_bytes());
        bytes.extend_from_slice(body.as_bytes());
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    #[tokio::test]
    async fn official_associations_are_findable_without_stealing_another_venue_or_inventing_a_trading_unit(
    ) {
        let dir = tempfile::tempdir().unwrap();
        cached(dir.path(),"stocks-v1.cache","symbol;name;currency;exchange;mic_code;country;type\n1623;A separate Japan-listed instrument;JPY;JPX;XJPX;Japan;Common Stock\n2330;Taiwan chip fixture;TWD;TWSE;XTAI;Taiwan;Common Stock\n");
        cached(dir.path(),"etfs-v1.cache","symbol;name;currency;exchange;mic_code;country\nF;Test fund;EUR;Euronext;XAMS;Netherlands\n");
        let router = MarketRouter {
            stocks: StocksFeed::with_reference_cache(Some(dir.path().into())),
            ..Default::default()
        };
        let raw = serde_json::to_vec(&vec![
            rec("1623", "大東電業廠股份有限公司", "TEWC"),
            rec("2330", "台灣積體電路製造股份有限公司", "TSMC"),
            rec("910322", "測試發行人", "Receipt issuer"),
        ])
        .unwrap();
        router.twse_issuers.seed_test_fixture(&raw).unwrap();
        for q in ["1623.TW", "XTAI:1623", "TWSE:1623", "TEWC", "大東電業廠"] {
            let d = router.discover(q).await.unwrap();
            let h = d
                .hits
                .iter()
                .find(|h| h.symbol.exchange == "XTAI" && h.symbol.ticker == "1623")
                .unwrap();
            assert_eq!(h.reference_provider, Some(ReferenceProvider::Twse));
            assert_eq!(h.name, "大東電業廠股份有限公司");
            assert!(h.currency.is_none());
            assert_eq!(h.kind, "Listed issuer");
            assert_eq!(h.market_provider_id(), Some("reference"));
            assert!(h.source.contains("TEWC"));
        }
        let all = router
            .query_directory("1623", BrowseKind::All, 0, 100)
            .await
            .unwrap();
        assert_eq!(all.total, 2);
        assert_eq!(all.sources.len(), 3);
        assert!(all
            .hits
            .iter()
            .any(|h| h.symbol.exchange == "XJPX" && h.currency.as_deref() == Some("JPY")));
        assert!(all
            .hits
            .iter()
            .any(|h| h.symbol.exchange == "XTAI" && h.currency.is_none()));
        let mut ids = Vec::new();
        for page in 0..5 {
            let p = router
                .browse_directory(BrowseKind::All, page, 1)
                .await
                .unwrap();
            assert_eq!(p.total, 5);
            ids.push(p.hits[0].symbol.to_string());
        }
        assert_eq!(
            ids,
            [
                "XJPX:1623",
                "XTAI:1623",
                "XTAI:2330",
                "XTAI:910322",
                "XAMS:F"
            ]
        );
        let primary = router.discover("2330.TW").await.unwrap();
        assert_eq!(primary.hits.len(), 1);
        assert_eq!(
            primary.hits[0].reference_provider,
            Some(ReferenceProvider::TwelveData)
        );
        let other = router.discover("XJPX:1623").await.unwrap();
        assert_eq!(other.hits.len(), 1);
        assert_eq!(other.hits[0].symbol.exchange, "XJPX");
        let source_only = router
            .twse_issuer_directory("TSMC", BrowseKind::All, 0, 20)
            .await
            .unwrap();
        assert_eq!(
            source_only.hits[0].reference_provider,
            Some(ReferenceProvider::Twse)
        );
        assert_eq!(source_only.sources[0].id, "twse");
        assert!(source_only.sources[0].as_of_date.is_some());
        assert!(source_only.sources[0].retrieved_unix_ms.is_some());
        let serialized = serde_json::to_string(&source_only).unwrap();
        assert!(!serialized.contains("must-not") && !serialized.contains("ignored-officer"));
        let filtered = router
            .query_directory("1623.TW", BrowseKind::Stocks, 0, 100)
            .await
            .unwrap();
        assert_eq!(filtered.total, 0);
        assert!(filtered.warning.unwrap().contains("Choose All"));
        let alternate = router
            .twse_issuer_directory("1623.TWO", BrowseKind::All, 0, 10)
            .await
            .unwrap();
        assert_eq!(alternate.total, 0);
    }
    #[tokio::test]
    async fn expired_previously_loaded_source_remains_visible_but_never_selectable() {
        let dir = tempfile::tempdir().unwrap();
        cached(dir.path(),"stocks-v1.cache","symbol;name;currency;exchange;mic_code;country;type\nPRIMARY;Primary fixture;USD;NYSE;XNYS;US;Common Stock\n");
        cached(dir.path(),"etfs-v1.cache","symbol;name;currency;exchange;mic_code;country\nF;Test fund;EUR;Euronext;XAMS;Netherlands\n");
        let router = MarketRouter {
            stocks: StocksFeed::with_reference_cache(Some(dir.path().into())),
            ..Default::default()
        };
        let baseline = router
            .browse_directory(BrowseKind::All, 0, 20)
            .await
            .unwrap();
        assert_eq!(baseline.sources.len(), 2);
        let now = crate::quote::unix_now().unwrap();
        let mut registry = Registry::parse(
            &serde_json::to_vec(&[rec("1623", "An issuer fixture", "AbsentCompany")]).unwrap(),
            now,
        )
        .unwrap();
        let previous = now - MAX_FETCH_AGE - 60;
        registry.received = previous;
        {
            let mut slot = router.twse_issuers.state.lock().unwrap();
            slot.last = Some(Arc::new(registry));
            slot.failed = Some((Instant::now(), Failure::Network));
        }
        let all = router
            .browse_directory(BrowseKind::All, 0, 20)
            .await
            .unwrap();
        assert_eq!(all.total, 2);
        assert!(all.partial);
        let official = all.sources.iter().find(|s| s.id == "twse").unwrap();
        assert_eq!(official.state, DirectorySourceState::Unavailable);
        assert_eq!(official.retrieved_unix_ms, Some(previous as u64 * 1000));
        assert!(official.as_of_date.is_some());
        assert!(official.identifiable_rows.is_none());
        assert!(all.warning.as_deref().unwrap().contains("was not used"));
        let english = router.discover("AbsentCompany").await.unwrap();
        assert!(english.hits.is_empty() && english.warning.unwrap().contains("unavailable"));
        let exact = router
            .query_directory("XTAI:1623", BrowseKind::All, 0, 10)
            .await
            .unwrap();
        assert_eq!(exact.total, 0);
        assert!(exact.partial);
        assert!(router
            .twse_issuer_directory("", BrowseKind::All, 0, 10)
            .await
            .is_err());
        assert!(!all
            .hits
            .iter()
            .any(|h| h.reference_provider == Some(ReferenceProvider::Twse)));
    }
    #[test]
    fn published_csv_schema_accepts_bom_quoted_fields_and_dates_without_importing_unneeded_columns()
    {
        let text=format!("\u{feff}出表日期,公司代號,公司名稱,公司簡稱,英文簡稱,上市日期,電子郵件信箱\r\n{},1623,\"測試,公司\",\"測試\",\"Short \"\"name\"\"\",20100102,not-retained\r\n",today());
        let now = crate::quote::unix_now().unwrap();
        let r = Registry::parse(text.as_bytes(), now).unwrap();
        let p = r.page(None, BrowseKind::All, 0, 10, now, None);
        assert_eq!(p.hits[0].name, "測試,公司");
        assert!(p.hits[0].source.contains("Short \"name\""));
        assert!(!serde_json::to_string(&p).unwrap().contains("not-retained"));
        let bad = text.replace("公司名稱,公司簡稱", "公司名稱,公司名稱");
        assert!(Registry::parse(bad.as_bytes(), now).is_err());
    }
    #[test]
    fn ambiguous_company_codes_future_reports_and_invalid_listing_dates_are_not_accepted() {
        let now = crate::quote::unix_now().unwrap();
        let mut future = rec("F", "Future", "F");
        future["出表日期"] = json!("2990101");
        let mut date = rec("D", "Unlisted", "D");
        date["上市日期"] = json!("29990101");
        let r = Registry::parse(
            &serde_json::to_vec(&[
                rec("A", "Good", "A"),
                rec("A", "Good", "A"),
                rec("B", "Conflicting one", "B"),
                rec("B", "Other issuer", "B"),
                future,
                date,
            ])
            .unwrap(),
            now,
        )
        .unwrap();
        assert_eq!((r.raw, r.invalid, r.conflicts, r.rows.len()), (6, 2, 1, 1));
        assert!(!r.usable(now + MAX_FETCH_AGE + 1) && !r.usable(now - 1));
        let page = r.page(None, BrowseKind::All, 0, 100, now, None);
        assert!(page.warning.unwrap().contains("conflicting"));
        assert_eq!(page.hits[0].symbol.ticker, "A");
        let mut old = rec("Z", "Old", "Z");
        old["出表日期"] = json!("0990101");
        assert!(Registry::parse(&serde_json::to_vec(&[old]).unwrap(), now).is_err());
    }
}
