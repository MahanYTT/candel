// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

// Opt-in differential test for an actual provider snapshot. No account data,
// prices or trades. First build identity-oracle.tsv using reference_oracle.py
// (stdlib Python CSV, independent eligibility predicate and identity map).
use candel_feed::{BrowseKind, MarketRouter, StocksFeed};
use std::io::Read;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::test]
#[ignore = "opt-in: freshly retrieved public catalog cache with independent reference_oracle.py manifest"]
async fn every_eligible_row_is_browsable_and_has_an_exact_reachable_identity() {
    let dir = PathBuf::from(
        std::env::var_os("CANDEL_REFERENCE_CORPUS_DIR").expect("set CANDEL_REFERENCE_CORPUS_DIR"),
    );
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for file in ["stocks-v1.cache", "etfs-v1.cache"] {
        let mut header = [0u8; 16];
        std::fs::File::open(dir.join(file))
            .unwrap()
            .read_exact(&mut header)
            .unwrap();
        assert_eq!(&header[..8], b"CNDRIDX1");
        let observed = u64::from_le_bytes(header[8..].try_into().unwrap());
        assert!(
            now.checked_sub(observed).is_some_and(|age| age < 7200),
            "use a fresh local snapshot"
        );
    }
    let mut oracle = csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .from_path(dir.join("identity-oracle.tsv"))
        .unwrap();
    let mut expected = oracle.records();
    let router = MarketRouter {
        stocks: StocksFeed::with_reference_cache(Some(dir)),
        ..MarketRouter::default()
    };
    let begin = std::time::Instant::now();
    let first = router
        .browse_directory(BrowseKind::All, 0, 100)
        .await
        .unwrap();
    let total = first.total;
    let pages = total.div_ceil(100);
    assert!(total > 0);
    let mut count = 0;
    let mut etfs = 0;
    let mut blank_names = 0;
    let suffixes = include_str!("fixtures/qualified-exchange-notation.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let (suffix, mic) = l.split_once('\t').unwrap();
            (mic, suffix)
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut by_venue = std::collections::BTreeMap::new();
    for page in 0..pages {
        let result = router
            .browse_directory(BrowseKind::All, page, 100)
            .await
            .unwrap();
        assert_eq!(
            (result.page, result.total),
            (page, total),
            "unstable reference snapshot"
        );
        for hit in result.hits {
            let row = expected
                .next()
                .expect("native produced an extra listing")
                .unwrap();
            let projected = [
                hit.symbol.ticker.as_str(),
                hit.symbol.exchange.as_str(),
                hit.exchange_name.as_str(),
                hit.currency.as_deref().expect("market quote unit"),
                hit.kind.as_str(),
                hit.name.as_str(),
            ];
            assert!(
                projected.iter().copied().eq(row.iter()),
                "native/oracle difference: {row:?} vs {projected:?}"
            );
            let exact = router.discover(&hit.symbol.to_string()).await.unwrap();
            assert!(
                exact.hits.contains(&hit),
                "confirmed listing not reachable by exact venue+ticker: {}",
                hit.symbol
            );
            if let Some(suffix) = suffixes.get(hit.symbol.exchange.as_str()) {
                let input = format!("{}.{}", hit.symbol.ticker, suffix);
                let found = router.discover(&input).await.unwrap();
                assert_eq!(
                    found.hits.as_slice(),
                    std::slice::from_ref(&hit),
                    "wrong listing from {input}"
                );
                *by_venue
                    .entry(hit.symbol.exchange.clone())
                    .or_insert(0usize) += 1;
            }
            count += 1;
            etfs += usize::from(hit.kind == "ETF");
            blank_names += usize::from(hit.name.is_empty());
        }
    }
    assert!(
        expected.next().is_none(),
        "oracle has listings missing from Candel"
    );
    assert_eq!(count, total);
    let actual_stocks = router
        .browse_directory(BrowseKind::Stocks, 0, 1)
        .await
        .unwrap()
        .total;
    let actual_etfs = router
        .browse_directory(BrowseKind::Etfs, 0, 1)
        .await
        .unwrap()
        .total;
    assert_eq!((actual_stocks, actual_etfs), (total - etfs, etfs));
    assert_eq!(
        by_venue.len(),
        suffixes.len(),
        "one of the checked reference venues stopped supplying identifiable rows"
    );
    eprintln!("Additional published suffix lookups: {} / {} exact-MIC markets; per-MIC totals {by_venue:?}",by_venue.values().sum::<usize>(),by_venue.len());
    eprintln!("Source-census match: {total} rows; {pages} pages; {actual_stocks} stock entries; {actual_etfs} ETFs; {blank_names} missing provider names retained; {count} exact qualified public-API lookups; elapsed {:?}",begin.elapsed());
}
