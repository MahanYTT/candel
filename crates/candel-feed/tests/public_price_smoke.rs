// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Optional manual read-only contract check. Uses only the vendor's publicly
//! documented AAPL demonstration access, never a user's key or brokerage API.
//! Not compiled into or used as a fallback by the application.

use candel_core::{Symbol, Timeframe};
use candel_feed::{MarketRouter, SearchHit};

#[tokio::test]
#[ignore = "explicit public provider smoke; no network during normal test runs"]
async fn public_aapl_history_and_quote_match_one_live_listing() {
    // Official examples: https://twelvedata.com/docs/market-data/quote and
    // https://twelvedata.com/docs/market-data/time-series . Never log prices as
    // fixtures, account data, keys or provider responses.
    let router = MarketRouter::new();
    router.set_stock_key(Some("demo")).unwrap();
    // Public, unauthenticated lookup verifies identity without assuming an old
    // sample MIC. Exact logic here serves only to select the US test listing.
    let indices: serde_json::Value = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap()
        .get("https://api.twelvedata.com/symbol_search")
        .query(&[("symbol", "AAPL"), ("outputsize", "15")])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let rows = indices["data"].as_array().expect("public directory list");
    let row = rows
        .iter()
        .find(|row| {
            row["symbol"] == "AAPL"
                && row["exchange"] == "NASDAQ"
                && row["currency"] == "USD"
                && row["instrument_type"] == "Common Stock"
        })
        .expect("public NASDAQ AAPL listing");
    let hit = SearchHit {
        reference_provider: Some(candel_feed::ReferenceProvider::TwelveData),
        symbol: Symbol::new(row["mic_code"].as_str().unwrap(), "AAPL"),
        exchange_name: "NASDAQ".into(),
        currency: Some("USD".into()),
        kind: "Common Stock".into(),
        name: row["instrument_name"].as_str().unwrap().into(),
        source: "Twelve Data".into(),
    };
    let history = router
        .fetch_listing(&hit, Timeframe::Days(1), 5)
        .await
        .unwrap();
    let quote = router.fetch_stock_quote(&hit).await.unwrap();
    assert_eq!(quote.symbol, history.symbol);
    assert_eq!(quote.mic_code, hit.symbol.exchange);
    assert_eq!(quote.currency, "USD");
    assert!(!history.is_live_source);
    assert!(!history.candles.is_empty() && history.candles.len() <= 5);
    assert!(history
        .candles
        .windows(2)
        .all(|p| p[0].timestamp_ns < p[1].timestamp_ns));
    assert!(quote.close.raw() > 0 && quote.last_quote_at_s.is_some());
    println!("Verified {} {} {}: {} daily bars, quote session {}, timestamp supplied; no claim of wider entitlement.",hit.symbol,quote.exchange_name,quote.currency,history.candles.len(),quote.session_date);
}
