// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

// Exercise the same public APIs as the GPUI file pickers. No provider, network,
// user profile or key is required; all temporary files live under Cargo target.
use candel_core::{Symbol, Timeframe};
use candel_feed::{read_daily_csv, AssetClass, FeedError, MarketRouter};
use std::path::PathBuf;

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str, bytes: &[u8]) -> Self {
        use std::{fs::File, io::Write};
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("{}-{name}", std::process::id()));
        File::create_new(&path).unwrap().write_all(bytes).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[tokio::test]
async fn import_reaches_router_clones_without_network_and_failed_reimport_preserves_last_good_index(
) {
    let router = MarketRouter::new();
    let ui = router.clone();
    let index = Fixture::new(
        "index.json",
        br#"{"fields":["cik","name","ticker","exchange"],"data":[
        [1181412,"Space Exploration Technologies Corp.","SPCX","Nasdaq"],
        [999,"SpaceX Exposure ETF","SPXETF","NYSE"],
        [99,"Unlisted",null,null]
    ]}"#,
    );
    assert_eq!(router.load_sec_directory(&index.0).await.unwrap(), 2);
    let broken = Fixture::new("bad-index.json", br#"{"fields":[],"data":[]}"#);
    assert!(router.load_sec_directory(&broken.0).await.is_err());
    let hits = ui
        .search("Space Exploration Technologies", 20)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].symbol, Symbol::new("NASDAQ", "SPCX"));
    assert!(hits[0].source.starts_with("Local SEC file"));
    assert!(hits[0].currency.is_none());
    // A brand query is not secretly rewritten to an inferred issuer or synthetic symbol.
    assert_eq!(
        ui.search("spaceX", 20).await.unwrap()[0].symbol.ticker,
        "SPXETF"
    );
    assert!(ui.search("MADEUP", 20).await.unwrap().is_empty());
    assert!(ui.search("NYSE:SPCX", 20).await.unwrap().is_empty());
    assert!(matches!(
        ui.search("?", 20).await,
        Err(FeedError::InvalidQuery(_))
    ));
    assert!(matches!(
        ui.fetch_listing(&hits[0], Timeframe::Seconds(2), 500).await,
        Err(FeedError::UnsupportedTimeframe(_))
    ));
}

#[tokio::test]
async fn local_csv_stays_local_even_when_requested_directly_by_ticker() {
    let file = Fixture::new(
        "ABC.csv",
        b"Date,Open,High,Low,Close,Volume\n2024-01-03,10,12,9,10,5\n2024-01-02,8,11,7,10,3\n",
    );
    let chart = read_daily_csv(&file.0).unwrap();
    assert_eq!(chart.asset_class, AssetClass::Local);
    assert_eq!(chart.symbol.exchange, "LOCAL");
    assert_eq!(chart.candles.len(), 2);
    assert!(!chart.is_live_source);
    assert!(chart.source_label.contains("currency unverified"));
    let router = MarketRouter::new();
    assert!(matches!(
        router
            .fetch_candles(&chart.symbol, Timeframe::Days(1), 5)
            .await,
        Err(FeedError::InvalidQuery(_))
    ));
}

#[test]
fn rejects_empty_oversized_and_binary_csv_files() {
    for (name, data) in [
        ("empty", vec![]),
        ("binary", vec![0xff, 0xff]),
        ("too-big", vec![0; 8 * 1024 * 1024 + 1]),
    ] {
        let file = Fixture::new(name, &data);
        assert!(matches!(
            read_daily_csv(&file.0),
            Err(FeedError::InvalidCsv(_))
        ));
    }
}
