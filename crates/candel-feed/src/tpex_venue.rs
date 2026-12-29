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
pub(crate) fn eligible_code(s: &str) -> bool {
    s.len() == 4 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}
fn applies(ex: &str, code: &str) -> bool {
    (ex.eq_ignore_ascii_case("XTAI") || ex.eq_ignore_ascii_case("TWSE")) && eligible_code(code)
}
struct Evidence {
    main: HashSet<String>,
    otc: TwseBoard,
    idx: HashMap<String, usize>,
}
fn parse(twse: &[u8], tpex: &[u8], now: i64) -> Option<Evidence> {
    let main = parse_twse_board(twse, now).ok()?;
    let otc = parse_tpex_board(tpex, now).ok()?;
    if main.session_date != otc.session_date
        || otc.compared_twse_sha256.as_deref() != Some(main.source_sha256.as_str())
    {
        return None;
    }
    let idx = otc
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.code.clone(), i))
        .collect();
    Some(Evidence {
        main: main.rows.into_iter().map(|r| r.code).collect(),
        otc,
        idx,
    })
}
fn evidence() -> Option<&'static Evidence> {
    static E: OnceLock<Option<Evidence>> = OnceLock::new();
    E.get_or_init(|| parse(MAIN, OTC, crate::quote::unix_now().ok()?))
        .as_ref()
}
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
    applies(exchange, code)
        && evidence().is_some_and(|e| e.idx.contains_key(code) && !e.main.contains(code))
}
/// Current provider lookup remains withheld for a dated contradiction until the
/// two qualified publications are deliberately refreshed. Never reroute a price.
pub fn guard_taiwan_venue(exchange: &str, code: &str) -> Result<(), FeedError> {
    if !applies(exchange, code) {
        return Ok(());
    }
    let e=evidence().ok_or(FeedError::InvalidQuery("Venue unverified: the two Taiwan exchange reports could not be matched. No price requested."))?;
    if e.idx.contains_key(code) {
        if e.main.contains(code) {
            return Err(FeedError::InvalidQuery("Venue ambiguous: both Taiwan exchange reports contain this code. No price requested."));
        }
        return Err(FeedError::InvalidQuery("Venue conflict: this code is reported by Taipei Exchange (ROCO), not in the same-date Taiwan Stock Exchange report (XTAI). No price requested. See the separate TPEx report at /reports/tpex/."));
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
            crate::quote::unix_now().unwrap()
        )
        .is_none());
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
