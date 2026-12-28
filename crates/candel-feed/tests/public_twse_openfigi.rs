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
    assert_eq!(r.published.received_at_s, raw.received_at_s);
    assert!(r.published.received_at_s <= d.received_at_s);
    assert_eq!(r.published.resource_url, raw.resource_url);
    assert_eq!(
        r.venue_figi, "BBG01MZFC0C1",
        "review the published venue identity if listing changes"
    );
    assert!(r.published.close.raw() > 0);
    // The test only expects coherence, not an immutable trade value. New
    // sessions, holidays and incomplete source rows must never be hardcoded.
    assert_eq!(r.published.volume_unit(), Some("shares"));
    assert!(r.published.session.volume.is_some() || r.published.session.transactions.is_some());
    println!(
        "TWSE official same-session O/H/L: {:?}/{:?}/{:?}; volume {:?} {}, transactions {:?}",
        r.published.session.open_decimal,
        r.published.session.high_decimal,
        r.published.session.low_decimal,
        r.published.session.volume,
        r.published.volume_unit().unwrap(),
        r.published.session.transactions
    );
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

/// Example: CANDEL_TWSE_COVERAGE_CODES=1623,2072 with this individual --ignored
/// test. Performs at most 50 explicit, sequential two-job OpenFIGI verifications,
/// at most one per four seconds, using a single actual TWSE session snapshot.
#[tokio::test]
#[ignore = "opt-in audit of specifically named public Taiwan stock codes, at the feed rate limit"]
async fn audit_explicit_twse_codes_without_promoting_missing_mapping_to_fake_price() {
    use std::collections::BTreeSet;
    let Some(codes) = std::env::var("CANDEL_TWSE_COVERAGE_CODES")
        .ok()
        .filter(|s| !s.is_empty())
    else {
        eprintln!(
            "No coverage run: set CANDEL_TWSE_COVERAGE_CODES to an explicit comma-delimited list."
        );
        return;
    };
    let codes: Vec<_> = codes.split(',').map(str::trim).collect();
    assert!((1..=50).contains(&codes.len()), "1..50 explicit codes only");
    assert_eq!(
        codes.len(),
        codes.iter().collect::<BTreeSet<_>>().len(),
        "duplicate code"
    );
    assert!(codes
        .iter()
        .all(|c| c.len() == 4 && !c.starts_with('0') && c.bytes().all(|b| b.is_ascii_digit())));
    let rt = MarketRouter::new();
    let publication = rt
        .twse_published_directory()
        .await
        .expect("official TWSE publication must be reachable for this run");
    let (mut verified, mut unavailable, mut rejected) = (0, 0, 0);
    for code in codes {
        let sym = Symbol::new("XTAI", code);
        match rt.fetch_twse_close_via_openfigi(&sym).await {
            Ok(q)=> {
                assert_eq!(q.published.currency,"TWD");assert_eq!(q.published.instrument_type,"Common Stock");
                assert_eq!(q.published.symbol,sym);assert!(q.published.close.raw()>0);
                assert!(publication.rows.iter().any(|r|r.code==code && r.has_published_close && r.name==q.official_name && r.session_date==q.published.session_date));
                println!("OPENFIGI_AUDIT {}",serde_json::json!({"code":code,"status":"verified","date":q.published.session_date,
                    "value":q.published.close_decimal,"unit":q.published.currency,"venue_figi":q.venue_figi,
                    "reference_checked_at_s":q.published.reference_checked_at_s,"official_snapshot_at_s":q.published.received_at_s}));
                verified+=1;
            }
            Err(candel_feed::FeedError::NoData(p))=>{println!("OPENFIGI_AUDIT {}",serde_json::json!({"code":code,"status":"no_data","provider":p}));unavailable+=1;},
            Err(candel_feed::FeedError::IdentityMismatch(p))=>{println!("OPENFIGI_AUDIT {}",serde_json::json!({"code":code,"status":"ambiguous","provider":p}));rejected+=1;},
            Err(e)=>panic!("Stopped on provider error for {code}; this is not evidence the stock does not exist: {e}"),
        }
    }
    println!(
        "OPENFIGI_AUDIT_SUMMARY {}",
        serde_json::json!({"verified":verified,"no_data":unavailable,"ambiguous":rejected,
        "official_rows":publication.rows.len(),"official_snapshot_at_s":publication.received_at_s})
    );
}
