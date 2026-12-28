// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Optional independent snapshot audit. The offline comparator in scripts/
//! produced details.json from the official exchange + commercial directories.
//! No fixture symbols are compiled into production. Reads public metadata
//! only, never a quote, account key, private source or trading endpoint.
use candel_feed::{BrowseKind, MarketRouter, ReferenceProvider, StocksFeed};
use chrono::DateTime;
use serde_json::Value;
use std::path::PathBuf;
#[tokio::test]
#[ignore = "reads official TWSE government issuer registry; provide fresh raw comparison files in CANDEL_TWSE_COVERAGE_DIR"]
async fn actual_missing_exchange_codes_resolve_to_official_issuers_without_price_substitution() {
    let root = PathBuf::from(
        std::env::var_os("CANDEL_TWSE_COVERAGE_DIR").expect("set CANDEL_TWSE_COVERAGE_DIR"),
    );
    let dir = tempfile::tempdir().unwrap();
    for (wire, cache) in [("stocks", "stocks-v1.cache"), ("etf", "etfs-v1.cache")] {
        let meta: Value =
            serde_json::from_slice(&std::fs::read(root.join(format!("{wire}.json"))).unwrap())
                .unwrap();
        let at = DateTime::parse_from_rfc3339(meta["utc"].as_str().unwrap())
            .unwrap()
            .timestamp() as u64;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(
            now.checked_sub(at).is_some_and(|s| s < 7200),
            "use a current independent comparison snapshot"
        );
        let mut bytes = Vec::from(b"CNDRIDX1");
        bytes.extend_from_slice(&at.to_le_bytes());
        bytes.extend_from_slice(&std::fs::read(root.join(format!("{wire}.wire"))).unwrap());
        std::fs::write(dir.path().join(cache), bytes).unwrap();
    }
    let report: Value =
        serde_json::from_slice(&std::fs::read(root.join("details.json")).unwrap()).unwrap();
    let expected = report["benchmarks"]["twse"]["examples"]["no_same_venue_symbol"]
        .as_array()
        .unwrap();
    let n = report["benchmarks"]["twse"]["no_same_venue_symbol"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(
        expected.len(),
        n,
        "the independent comparison must provide *all* missing codes, not a few examples"
    );
    let router = MarketRouter {
        stocks: StocksFeed::with_reference_cache(Some(dir.path().into())),
        ..Default::default()
    };
    // Build an independent union of genuinely selectable commercial listings and
    // official venue/company codes. Verify the entire merged page sequence, not
    // merely the extra counted total or first page.
    let mut union = std::collections::BTreeMap::new();
    let base = router
        .browse_directory(BrowseKind::All, 0, 100)
        .await
        .unwrap();
    for page in 0..base.total.div_ceil(100) {
        let data = router
            .browse_directory(BrowseKind::All, page, 100)
            .await
            .unwrap();
        for hit in data.hits {
            assert!(union
                .insert(
                    (hit.symbol.ticker.to_ascii_lowercase(), hit.symbol.exchange),
                    ReferenceProvider::TwelveData
                )
                .is_none());
        }
    }
    let first = router
        .twse_issuer_directory("", BrowseKind::All, 0, 100)
        .await
        .unwrap();
    assert!(first.total > 0);
    let dates = first.sources[0].as_of_date.clone();
    let mut verified = 0;
    for x in expected {
        let code = x.as_str().unwrap();
        let q = format!("{code}.TW");
        let off = router
            .twse_issuer_directory(&q, BrowseKind::All, 0, 10)
            .await
            .unwrap();
        assert_eq!(
            off.total, 1,
            "official company registry did not confirm {code}; report this separately"
        );
        let descriptor = &off.hits[0];
        let ds = router.discover(&q).await.unwrap();
        assert!(
            ds.hits.iter().any(|h| h == descriptor),
            "{q} missing on the actual native search route"
        );
        let node = router
            .query_directory(&q, BrowseKind::All, 0, 10)
            .await
            .unwrap();
        assert_eq!(node.total, 1);
        assert_eq!(node.hits[0], *descriptor);
        assert_eq!(descriptor.reference_provider, Some(ReferenceProvider::Twse));
        assert_eq!(descriptor.market_provider_id(), Some("reference"));
        assert!(descriptor.currency.is_none() && !descriptor.name.is_empty());
        verified += 1;
    }
    for page in 0..first.total.div_ceil(100) {
        let data = router
            .twse_issuer_directory("", BrowseKind::All, page, 100)
            .await
            .unwrap();
        for hit in data.hits {
            union
                .entry((hit.symbol.ticker.to_ascii_lowercase(), hit.symbol.exchange))
                .or_insert(ReferenceProvider::Twse);
        }
    }
    let mut expected_pages = union.iter();
    let mut seen = 0;
    for page in 0..union.len().div_ceil(100) {
        let data = router
            .browse_directory(BrowseKind::All, page, 100)
            .await
            .unwrap();
        assert_eq!(data.total, union.len());
        for hit in data.hits {
            let (id, source) = expected_pages.next().unwrap();
            assert_eq!(
                id,
                &(hit.symbol.ticker.to_ascii_lowercase(), hit.symbol.exchange)
            );
            assert_eq!(hit.reference_provider, Some(*source));
            seen += 1;
        }
    }
    assert_eq!(seen, union.len());
    assert!(expected_pages.next().is_none());
    let combined = router
        .browse_directory(BrowseKind::All, 0, 100)
        .await
        .unwrap();
    println!("Actual official TWSE report {dates:?}: {} issuer associations; {verified}/{n} independently unrepresented positive-close codes now discoverable with original issuer names, no invented quote units or prices. Combined loaded reference scope {} distinct rows.",first.total,combined.total);
}
