// Candel (https://candel.app), AGPL-3.0-or-later.
//! Dated exchange publications qualify provider venue claims; they are not
//! authority for class, trading currency, a paid history or a live quote.
use crate::{
    twse_archive::board::{parse_tpex_board, parse_twse_board, BoardRow, TwseBoard},
    FeedError,
};
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};
pub const TPEX_DATASET_URL: &str = "https://data.gov.tw/en/datasets/11370";
pub const TPEX_RESOURCE_URL:&str="https://www.tpex.org.tw/web/stock/aftertrading/DAILY_CLOSE_quotes/stk_quote_result.php?l=zh-tw&o=data";
const MAIN: &[u8] = include_bytes!("../../../apps/candel-site/open-data/twse-daily-report.json");
const OTC: &[u8] = include_bytes!("../../../apps/candel-site/open-data/tpex-venue-evidence.json");
const COMPLETE: &[u8] =
    include_bytes!("../../../apps/candel-site/open-data/tpex-complete-codes.json");

pub(crate) fn eligible_code(s: &str) -> bool {
    s.len() == 4 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}
fn applies(exchange: &str) -> bool {
    exchange.eq_ignore_ascii_case("XTAI") || exchange.eq_ignore_ascii_case("TWSE")
}

fn valid_code(code: &str) -> bool {
    let v = code.as_bytes();
    !v.is_empty()
        && v.len() <= 32
        && v[0].is_ascii_alphanumeric()
        && v.iter()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(c))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteIndex {
    schema_version: u32,
    session_date: String,
    retrieved_at: String,
    dataset_url: String,
    resource_url: String,
    license_url: String,
    source_sha256: String,
    source_bytes: usize,
    twse_source_sha256: String,
    source_row_count: usize,
    attribution: String,
    codes: Vec<String>,
}
struct Evidence {
    main: HashSet<String>,
    otc: TwseBoard,
    idx: HashMap<String, usize>,
    // Sorted, complete original code set. The heavier all-issues data is
    // available on request in the report, not necessary to qualify a price.
    all: Vec<String>,
}
fn parse(twse: &[u8], tpex: &[u8], full: &[u8], now: i64) -> Option<Evidence> {
    let main = parse_twse_board(twse, now).ok()?;
    let otc = parse_tpex_board(tpex, now).ok()?;
    if main.session_date != otc.session_date
        || otc.compared_twse_sha256.as_deref() != Some(main.source_sha256.as_str())
        || full.len() > 4_000_000
    {
        return None;
    }
    let complete: CompleteIndex = serde_json::from_slice(full).ok()?;
    if complete.schema_version != 1
        || complete.session_date != otc.session_date.to_string()
        || complete.retrieved_at != otc.retrieved_at
        || complete.dataset_url != TPEX_DATASET_URL
        || complete.resource_url != TPEX_RESOURCE_URL
        || complete.license_url != crate::TWSE_LICENSE_URL
        || complete.source_sha256 != otc.source_sha256
        || complete.source_bytes != otc.source_bytes
        || complete.twse_source_sha256 != main.source_sha256
        || complete.attribution.len() > 800
        || !complete.attribution.contains("Taipei Exchange")
        || !complete
            .attribution
            .contains("Open Government Data License, version 1.0")
        || complete.attribution.chars().any(|c| c.is_control())
        || Some(complete.source_row_count) != otc.source_row_count
        || complete.codes.len() != complete.source_row_count
        || complete.codes.iter().any(|s| !valid_code(s))
        || complete.codes.windows(2).any(|p| p[0] >= p[1])
    {
        return None;
    }
    let idx: HashMap<String, usize> = otc
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.code.clone(), i))
        .collect();
    let mut scoped_count = 0;
    for id in complete.codes.iter().filter(|s| eligible_code(s)) {
        if !idx.contains_key(id) {
            return None;
        }
        scoped_count += 1;
    }
    if scoped_count != idx.len() {
        return None;
    }
    Some(Evidence {
        main: main.rows.into_iter().map(|r| r.code).collect(),
        otc,
        idx,
        all: complete.codes,
    })
}
impl Evidence {
    fn has(&self, code: &str) -> bool {
        self.all.binary_search_by(|x| x.as_str().cmp(code)).is_ok()
    }
}
fn evidence() -> Option<&'static Evidence> {
    static E: OnceLock<Option<Evidence>> = OnceLock::new();
    E.get_or_init(|| parse(MAIN, OTC, COMPLETE, crate::quote::unix_now().ok()?))
        .as_ref()
}
/// Membership in the complete exchange publication does not establish a class or currency.
pub fn tpex_complete_code(code: &str) -> bool {
    evidence().is_some_and(|e| e.has(code))
}

/// The smaller, four-digit attributed row set (not the whole venue).
pub fn tpex_published_row(code: &str) -> Option<&'static BoardRow> {
    let e = evidence()?;
    e.otc.rows.get(*e.idx.get(code)?)
}
/// The correctly attributed, dated raw observations, never a quote authority.
pub fn tpex_publication() -> Option<&'static TwseBoard> {
    Some(&evidence()?.otc)
}
pub fn tpex_report_date() -> Option<chrono::NaiveDate> {
    Some(evidence()?.otc.session_date)
}
/// True only if this code actually appeared at TPEx and not in the same-date
/// official TWSE publication. Absent in both is not evidence for either venue.
pub fn tpex_venue_conflict(exchange: &str, code: &str) -> bool {
    applies(exchange) && evidence().is_some_and(|e| e.has(code) && !e.main.contains(code))
}
/// Current provider lookup remains withheld for a dated contradiction until the
/// two qualified publications are deliberately refreshed. Never reroute a price.
pub fn guard_taiwan_venue(exchange: &str, code: &str) -> Result<(), FeedError> {
    if !applies(exchange) {
        return Ok(());
    }
    if !valid_code(code) {
        return Err(FeedError::InvalidQuery("Venue unverified: this exact identifier is not a valid published Taiwan code. No price requested."));
    }
    let e=evidence().ok_or(FeedError::InvalidQuery("Venue unverified: the two Taiwan exchange reports could not be matched. No price requested."))?;
    qualify(e, code)
}

fn qualify(e: &Evidence, code: &str) -> Result<(), FeedError> {
    if e.has(code) {
        if e.main.contains(code) {
            return Err(FeedError::InvalidQuery("Venue ambiguous: both Taiwan exchange reports contain this code. No price requested."));
        }
        return Err(FeedError::InvalidQuery("Venue conflict: this code is reported by Taipei Exchange (ROCO), not in the same-date Taiwan Stock Exchange report (XTAI). No price requested. See the complete separate TPEx report at /reports/tpex/?scope=all."));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn funds_and_collisions_are_not_invented_and_every_actual_tp_ex_observation_remains_offvenue() {
        let e = evidence().unwrap();
        for r in &e.otc.rows {
            assert_eq!(tpex_published_row(&r.code).unwrap().close, r.close);
            assert_eq!(
                tpex_venue_conflict("XTAI", &r.code),
                !e.main.contains(&r.code)
            );
            assert!(guard_taiwan_venue("TWSE", &r.code).is_err());
            assert!(guard_taiwan_venue("XNAS", &r.code).is_ok());
        }
        if e.main.contains("2330") && !e.idx.contains_key("2330") {
            assert!(guard_taiwan_venue("XTAI", "2330").is_ok());
        }
        assert!(guard_taiwan_venue("XTAI", "0050").is_ok());
        let mut b: serde_json::Value = serde_json::from_slice(OTC).unwrap();
        b["twse_source_sha256"] = serde_json::json!("0".repeat(64));
        assert!(parse(
            MAIN,
            &serde_json::to_vec(&b).unwrap(),
            COMPLETE,
            crate::quote::unix_now().unwrap()
        )
        .is_none());
    }
    #[test]
    fn complete_official_codes_qualify_every_issue_not_only_equities() {
        let e = evidence().unwrap();
        let now = crate::quote::unix_now().unwrap();
        let mut pair = parse(MAIN, OTC, COMPLETE, now).unwrap();
        assert!(e.all.len() > e.idx.len());
        for code in &e.all {
            assert!(tpex_complete_code(code));
            for venue in ["XTAI", "xtai", "TWSE"] {
                assert!(guard_taiwan_venue(venue, code).is_err());
                assert_eq!(tpex_venue_conflict(venue, code), !e.main.contains(code));
            }
            assert!(guard_taiwan_venue("XNYS", code).is_ok());
        }
        let extra = e
            .all
            .iter()
            .find(|code| !e.idx.contains_key(*code))
            .unwrap();
        assert!(tpex_published_row(extra).is_none());
        pair.main.insert(extra.clone());
        assert!(
            matches!(qualify(&pair, extra), Err(FeedError::InvalidQuery(t)) if t.starts_with("Venue ambiguous:"))
        );
        assert!(guard_taiwan_venue("XTAI", "bad code").is_err());
        for code in ["2330", "0050"] {
            if e.main.contains(code) && !e.has(code) {
                guard_taiwan_venue("XTAI", code).unwrap();
            }
        }
        let baseline: serde_json::Value = serde_json::from_slice(COMPLETE).unwrap();
        for case in 0..7 {
            let mut d = baseline.clone();
            match case {
                0 => d["source_sha256"] = serde_json::json!("0".repeat(64)),
                1 => d["twse_source_sha256"] = serde_json::json!("1".repeat(64)),
                2 => d["source_bytes"] = serde_json::json!(0),
                3 => d["source_row_count"] = serde_json::json!(5),
                4 => d["codes"].as_array_mut().unwrap().swap(0, 1),
                5 => {
                    let first = d["codes"][0].clone();
                    d["codes"][1] = first;
                }
                _ => d["session_date"] = serde_json::json!("1990-01-01"),
            }
            assert!(
                parse(MAIN, OTC, &serde_json::to_vec(&d).unwrap(), now).is_none(),
                "malformed complete index {case}"
            );
        }
    }

    #[tokio::test]
    async fn no_credentials_cached_fallback_or_provider_requests_for_a_genuine_wrong_venue() {
        let e = evidence().unwrap();
        let r = e
            .otc
            .rows
            .iter()
            .find(|r| r.close.is_some() && !e.main.contains(&r.code))
            .unwrap();
        let router = crate::MarketRouter::new();
        router.set_stock_key(None).unwrap();
        let h = crate::SearchHit {
            reference_provider: Some(crate::ReferenceProvider::TwelveData),
            symbol: candel_core::Symbol::new("XTAI", &r.code),
            name: r.name.clone(),
            exchange_name: "TWSE".into(),
            kind: "Common Stock".into(),
            currency: Some("TWD".into()),
            source: "Twelve Data".into(),
        };
        let matches = |e: FeedError| matches!(e,FeedError::InvalidQuery(m) if m.starts_with("Venue conflict:"));
        assert!(matches(router.fetch_stock_quote(&h).await.unwrap_err()));
        assert!(matches(
            router
                .fetch_listing_history(&h, candel_core::Timeframe::Days(1), 5)
                .await
                .unwrap_err()
        ));
        assert!(matches(
            router
                .fetch_candles(&h.symbol, candel_core::Timeframe::Days(1), 5)
                .await
                .unwrap_err()
        ));
        assert!(matches(router.fetch_twse_close(&h).await.unwrap_err()));
        assert!(matches(
            router
                .fetch_twse_close_via_openfigi(&h.symbol)
                .await
                .unwrap_err()
        ));
    }
}
