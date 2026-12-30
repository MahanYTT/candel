// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Read-only smoke test of the same discovery entry point as the native app.
//! No account/quote access. Pass a dedicated cache directory for a cold test.
//! cargo run -p candel-feed --example catalog_check -- --cache-dir PATH ASML.AS "NYSE:BRK-B"

use candel_feed::{MarketRouter, StocksFeed};
use std::path::PathBuf;
use std::time::Instant;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let mut terms = Vec::new();
    let mut cache = None;
    while let Some(arg) = args.next() {
        if arg == "--cache-dir" {
            let Some(dir) = args.next() else {
                eprintln!("--cache-dir requires a path");
                std::process::exit(2)
            };
            cache = Some(PathBuf::from(dir));
        } else {
            terms.push(arg);
        }
    }
    if terms.is_empty() {
        eprintln!("Usage: catalog_check [--cache-dir PATH] TICKER_OR_NAME [...]");
        std::process::exit(2);
    }
    let router = MarketRouter {
        stocks: StocksFeed::with_reference_cache(cache),
        ..MarketRouter::default()
    };
    let mut failed = false;
    for term in terms {
        let start = Instant::now();
        match router.discover(&term).await {
            Ok(r) => {
                let elapsed = start.elapsed().as_millis();
                let result = serde_json::json!({
                    "query":term,"source":r.scope,"catalog_rows":r.source_rows,"indexed_listing_rows":r.indexed,"hits_in_window":r.hits.len(),
                    "window_limited":r.truncated,"warning":r.warning,"elapsed_ms":elapsed,
                    "first_five":r.hits.iter().take(5).collect::<Vec<_>>(),
                });
                println!("{result}");
            }
            Err(err) => {
                failed = true;
                eprintln!("{term}: {err}");
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
