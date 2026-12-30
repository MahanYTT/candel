// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Opt-in public network checks. No account, payment, order, fallback hosts,
//! persistent state or application data. A venue refusal is not a pass.
use candel_core::{Symbol, Timeframe};
use candel_feed::MarketRouter;

#[tokio::test]
#[ignore = "reads official public Coinbase spot product and history"]
async fn public_coinbase_selected_unit_and_two_disjoint_windows() {
    let r = MarketRouter::new();
    let s = Symbol::new("COINBASE", "BTC-USD");
    let n = 420;
    let x = r
        .fetch_candles(&s, Timeframe::Minutes(5), n)
        .await
        .expect("Coinbase actual data");
    assert_eq!(x.symbol, s);
    assert!(!x.is_live_source);
    assert!(x.source_label.contains("quote unit USD"));
    assert!(x.candles.len() > 300 && x.candles.len() <= n);
    assert!(x
        .candles
        .windows(2)
        .all(|p| p[0].timestamp_ns < p[1].timestamp_ns));
    assert!(x
        .candles
        .iter()
        .all(|c| c.timestamp_ns % 300_000_000_000 == 0));
    eprintln!(
        "Verified {} source bars: {}",
        x.candles.len(),
        x.source_label
    );
}
#[tokio::test]
#[ignore = "reads official public Binance spot product and history"]
async fn public_binance_selected_unit_and_two_disjoint_pages() {
    let r = MarketRouter::new();
    let s = Symbol::new("BINANCE", "BTCUSDT");
    let n = 1101;
    let x = r
        .fetch_candles(&s, Timeframe::Minutes(5), n)
        .await
        .expect("Binance actual data");
    assert_eq!(x.symbol, s);
    assert!(!x.is_live_source);
    assert!(x.source_label.contains("quote unit USDT"));
    assert_eq!(x.candles.len(), n);
    assert!(x
        .candles
        .windows(2)
        .all(|p| p[0].timestamp_ns < p[1].timestamp_ns));
    assert!(x
        .candles
        .iter()
        .all(|c| c.timestamp_ns % 300_000_000_000 == 0));
    eprintln!(
        "Verified {} source bars: {}",
        x.candles.len(),
        x.source_label
    );
}
