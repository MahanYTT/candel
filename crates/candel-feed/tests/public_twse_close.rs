// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Opt-in genuine data check using only public open/reference datasets.
use candel_core::Symbol;
use candel_feed::{twse_eligibility, MarketRouter, SearchHit};
#[tokio::test]
#[ignore = "reads official TWSE latest-session open data and keyless exact public stock/ETF reference"]
async fn actual_taiwan_common_stock_and_etf_cross_check_against_the_dated_government_table() {
    let router = MarketRouter::new();
    let d = router
        .twse_published_directory()
        .await
        .expect("official session directory");
    assert!(d.rows.windows(2).all(|p| p[0].code < p[1].code));
    assert!(d
        .rows
        .iter()
        .all(|r| !r.name.trim().is_empty() && r.session_date.len() == 10));
    let sample=d.rows.iter().find(|r|r.code=="1623").expect("real November 2026 TWSE reference 1623; review the official publication if this security delists");
    eprintln!("Verified {} named, dated official TWSE publication rows. Official-only sample {} {}, session {}, has reported close: {} (unit not inferred).",d.rows.len(),sample.code,sample.name,sample.session_date,sample.has_published_close);
    for (code, kind) in [("2330", "Common Stock"), ("0050", "ETF")] {
        let selected = SearchHit {
            reference_provider: Some(candel_feed::ReferenceProvider::TwelveData),
            symbol: Symbol::new("XTAI", code),
            exchange_name: "TWSE".into(),
            currency: Some("TWD".into()),
            kind: kind.into(),
            name: "".into(),
            source: "explicit validation request; actual authority is independently fetched".into(),
        };
        assert!(twse_eligibility(&selected));
        let q = router
            .fetch_twse_close(&selected)
            .await
            .expect("verified TWSE record and reference");
        assert_eq!(q.symbol, selected.symbol);
        assert_eq!(q.currency, "TWD");
        assert_eq!(q.instrument_type, kind);
        assert_eq!(q.mic_code, "XTAI");
        assert!(q.close.raw() > 0);
        assert_eq!(q.session_date.len(), 10);
        let published = d
            .rows
            .iter()
            .find(|row| row.code == code)
            .expect("same official directory record");
        assert_eq!(q.received_at_s, published.received_at_s);
        assert_eq!(q.resource_url, published.resource_url);
        assert_eq!(q.session_date, published.session_date);
        assert!(d.received_at_s >= q.received_at_s);
        eprintln!(
            "Verified {} {} {} TWD, {}: {}",
            q.mic_code,
            code,
            q.close_decimal,
            kind,
            q.source_label()
        );
    }
}
