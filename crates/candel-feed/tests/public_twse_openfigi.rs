// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Optional keyless read-only provider qualification. This uses a true TWSE
//! publication and the documented OpenFIGI listed-equity mapping operation.
use candel_core::Symbol;
use candel_feed::{twse_openfigi_eligible, MarketRouter, ReferenceProvider, SearchHit};

#[tokio::test]
#[ignore = "explicit genuine Taiwan Stock Exchange session and OpenFIGI trading-venue identity (no credentials)"]
async fn actual_official_only_missing_reference_1623_resolves_real_unit_and_dated_close() {
    let rt = MarketRouter::new();
    let hit = SearchHit {
        reference_provider: Some(ReferenceProvider::Twse),
        symbol: Symbol::new("XTAI", "1623"),
        exchange_name: "TWSE".into(),
        kind: "Listed issuer".into(),
        currency: None,
        name: "".into(),
        source: "official reference selection".into(),
    };
    assert!(twse_openfigi_eligible(&hit));
    let d = rt.twse_published_directory().await.unwrap();
    let raw = d
        .rows
        .iter()
        .find(|r| r.code == "1623" && r.has_published_close)
        .expect("actual dated record in TWSE publication");
    let r = rt.fetch_twse_close_via_openfigi(&hit.symbol).await.unwrap();
    assert_eq!(r.published.symbol, hit.symbol);
    assert_eq!(r.published.mic_code, "XTAI");
    assert_eq!(r.published.currency, "TWD");
    assert_eq!(r.published.instrument_type, "Common Stock");
    assert_eq!(r.reference_provider, "OpenFIGI");
    assert_eq!(r.official_name, raw.name);
    assert_eq!(r.published.session_date, raw.session_date);
    assert_eq!(r.published.received_at_s, d.received_at_s);
    assert_eq!(
        r.venue_figi, "BBG01MZFC0C1",
        "review the published venue identity if listing changes"
    );
    assert!(r.published.close.raw() > 0);
    let rr = rt
        .clone()
        .fetch_twse_close_via_openfigi(&hit.symbol)
        .await
        .unwrap();
    assert_eq!(
        (rr.venue_figi, rr.published.reference_checked_at_s),
        (r.venue_figi.clone(), r.published.reference_checked_at_s)
    );
    println!("TWSE official {} ({}) {} : {} {} | source session {} | OpenFIGI venue {} {} | reference checked {}",
        r.official_name,r.reference_name,r.published.symbol,r.published.close_decimal,r.published.currency,r.published.session_date,
        r.reference_provider,r.venue_figi,r.published.reference_checked_at_s);
}
