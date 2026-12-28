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
    println!("{}", serde_json::to_string(&reports)?);
    Ok(())
}
