// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Offline QA of *user-supplied* official-format files through the public native router.
//! No external requests, desktop/broker access, implicit paths or bundled security master.
use candel_feed::{BrowseKind, MarketRouter, ReferenceProvider, StocksFeed};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::Path;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() || args.len() > 3 {
        return Err("Usage: verify_us_import [--emit-identities] FILE [FILE] (offline, files you select only)".into());
    }
    if args.first().is_some_and(|x| x == "--check-qualified") {
        use std::io::Read;
        if args.len() != 3 {
            return Err("--check-qualified requires both local directory files".into());
        }
        let paths = args[1..]
            .iter()
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        let router = MarketRouter {
            stocks: StocksFeed::with_reference_cache(None),
            ..MarketRouter::default()
        };
        router.load_listing_directories(&paths).await?;
        // Accompanying offline source-parity tool supplies an independent expected
        // answer per published spelling; nothing is fetched, enclosed or bundled.
        let mut input = Vec::new();
        std::io::stdin()
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut input)?;
        if input.len() > 8 * 1024 * 1024 {
            return Err("query manifest exceeds 8 MiB".into());
        }
        let cases: Vec<(String, Option<String>)> = serde_json::from_slice(&input)?;
        if cases.is_empty() || cases.len() > 100_000 {
            return Err("choose 1 to 100,000 qualified spellings".into());
        }
        let mut resolved = 0;
        let mut ambiguous = 0;
        for (q, id) in &cases {
            let discovery = router.discover(q).await?;
            let page = router.query_directory(q, BrowseKind::All, 0, 100).await?;
            assert_eq!(discovery.hits, page.hits, "inconsistent exact lookup {q}");
            if let Some(id) = id {
                assert_eq!(page.total, 1, "{q} should select one official issue");
                let hit = &page.hits[0];
                assert_eq!(hit.symbol.to_string(), *id, "wrong official issue for {q}");
                assert!(hit.currency.is_none() && hit.market_provider_id() == Some("reference"));
                resolved += 1;
            } else {
                assert!(
                    page.hits.is_empty()
                        && page
                            .warning
                            .as_deref()
                            .is_some_and(|s| s.contains("capitalization")),
                    "ambiguous {q} not withheld/explained"
                );
                ambiguous += 1;
            }
        }
        println!(
            "{}",
            json!({"native_verified":cases.len(),"resolved":resolved,"ambiguous_withheld":ambiguous})
        );
        return Ok(());
    }
    let emit = args.first().is_some_and(|x| x == "--emit-identities");
    let paths = if emit { &args[1..] } else { &args[..] };
    if paths.is_empty() || paths.len() > 2 {
        return Err("Choose one or two local official-format directory files.".into());
    }
    let router = MarketRouter {
        stocks: StocksFeed::with_reference_cache(None),
        ..MarketRouter::default()
    };
    let mut reports = Vec::new();
    let mut union = BTreeSet::new();
    for path in paths {
        let n = router.load_listing_directory(Path::new(path)).await?;
        let mut identities = BTreeSet::new();
        let mut by_venue = BTreeMap::<String, usize>::new();
        let mut by_class = BTreeMap::<String, usize>::new();
        let mut data = Vec::new();
        let first = router.browse_directory(BrowseKind::All, 0, 100).await?;
        assert_eq!(n, first.total);
        assert!(first.sources.len() == 1 && first.sources[0].retrieved_unix_ms.is_none());
        let Some(source) = first.sources[0].identifiable_rows else {
            return Err("missing imported source accounting".into());
        };
        assert_eq!(n, source);
        for page_no in 0..n.div_ceil(100) {
            let page = if page_no == 0 {
                first.clone()
            } else {
                router
                    .browse_directory(BrowseKind::All, page_no, 100)
                    .await?
            };
            assert_eq!(page.page, page_no);
            assert_eq!(page.total, n);
            for row in page.hits {
                if row.currency.is_some()
                    || row.reference_provider != Some(ReferenceProvider::NasdaqTrader)
                    || row.market_provider_id() != Some("reference")
                {
                    return Err("local metadata unexpectedly qualified as priced or assigned invented currency".into());
                }
                let identity = (row.symbol.exchange.clone(), row.symbol.ticker.clone());
                assert!(
                    identities.insert(identity),
                    "duplicate selectable official identifier"
                );
                *by_venue.entry(row.symbol.exchange.clone()).or_default() += 1;
                *by_class.entry(row.kind.clone()).or_default() += 1;
                if emit {
                    data.push(json!([
                        row.symbol.exchange,
                        row.symbol.ticker,
                        row.name,
                        row.kind
                    ]));
                }
            }
        }
        assert_eq!(n, identities.len());
        union.extend(identities);
        let stocks = router
            .browse_directory(BrowseKind::Stocks, 0, 100)
            .await?
            .total;
        let etfs = router
            .browse_directory(BrowseKind::Etfs, 0, 100)
            .await?
            .total;
        assert_eq!(stocks, *by_class.get("Stock (security name)").unwrap_or(&0));
        assert_eq!(etfs, *by_class.get("ETF").unwrap_or(&0));
        let mut report = json!({"source":first.sources[0].id,"warning":first.warning,"input_rows":first.sources[0].raw_rows,"selectable":n,"by_venue":by_venue,"class":by_class,"null_currencies":n,"price_eligible":0});
        if emit {
            report["identities"] = Value::Array(data);
        }
        reports.push(report);
    }
    if paths.len() == 2 {
        let paths = paths
            .iter()
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>();
        let count = router.load_listing_directories(&paths).await?;
        assert_eq!(count, union.len());
        let mut both = BTreeSet::new();
        for p in 0..count.div_ceil(100) {
            let b = router.browse_directory(BrowseKind::All, p, 100).await?;
            assert_eq!(b.sources.len(), 2);
            assert_eq!(b.total, count);
            for h in b.hits {
                assert_eq!(h.market_provider_id(), Some("reference"));
                assert!(h.currency.is_none() && both.insert((h.symbol.exchange, h.symbol.ticker)));
            }
        }
        assert_eq!(union, both);
        // Reject two snapshots of the same file without replacing current combined result.
        assert!(router
            .load_listing_directories(&[paths[0].clone(), paths[0].clone()])
            .await
            .is_err());
        assert_eq!(
            router
                .browse_directory(BrowseKind::All, 0, 100)
                .await?
                .total,
            count
        );
        for report in &mut reports {
            report["pair_union_verified"] = json!(count);
        }
    }
    println!("{}", serde_json::to_string(&reports)?);
    Ok(())
}
