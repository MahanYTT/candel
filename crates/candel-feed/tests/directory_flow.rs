// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

// Exercise native entry points against disposable local reference snapshots.
// These fixtures contain no downloaded data or account information.
use candel_feed::{BrowseKind, FeedError, MarketRouter, StocksFeed};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const STOCKS:&str="symbol;name;currency;exchange;mic_code;country;type\nB;B Ltd;EUR;Euronext;XAMS;NL;Common Stock\nA;A PLC;GBp;LSE;XLON;UK;Common Stock\nA;A PLC;GBp;LSE;XLON;UK;Common Stock\nC;C Preferred;USD;NYSE;XNYS;US;Preferred Stock\nCONFLICT;Two securities;CAD;TSX;XTSE;CA;Trust\n";
const ETFS:&str="symbol;name;currency;exchange;mic_code;country\nA;A funds;CAD;TSX;XTSE;CA\nBF;B fund;EUR;Euronext;XAMS;NL\nCONFLICT;Two securities;CAD;TSX;XTSE;CA\nUNKNOWN;No MIC;EUR;Euronext;;NL\n";
fn cached(dir: &Path, name: &str, body: &str) {
    let mut f = std::fs::File::create(dir.join(name)).unwrap();
    f.write_all(b"CNDRIDX1").unwrap();
    f.write_all(
        &SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_le_bytes(),
    )
    .unwrap();
    f.write_all(body.as_bytes()).unwrap();
}
fn router() -> (tempfile::TempDir, MarketRouter) {
    let dir = tempfile::Builder::new()
        .prefix("discovery-flow-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap();
    cached(dir.path(), "stocks-v1.cache", STOCKS);
    cached(dir.path(), "etfs-v1.cache", ETFS);
    let stocks = StocksFeed::with_reference_cache(Some(dir.path().to_owned()));
    (
        dir,
        MarketRouter {
            stocks,
            ..MarketRouter::default()
        },
    )
}

#[tokio::test]
async fn actual_native_tabs_seek_stable_nonoverlapping_pages_without_default_watchlist() {
    let (_files, r) = router();
    let mut ids = Vec::new();
    for page in 0..3 {
        let p = r.browse_directory(BrowseKind::All, page, 2).await.unwrap();
        assert_eq!((p.total, p.page, p.page_size), (5, page, 2));
        assert!(p.warning.as_deref().unwrap().contains("cannot be selected"));
        ids.extend(p.hits.into_iter().map(|h| h.symbol.to_string()));
    }
    assert_eq!(ids, ["XLON:A", "XTSE:A", "XAMS:B", "XAMS:BF", "XNYS:C"]);
    let last = r
        .browse_directory(BrowseKind::All, usize::MAX, 2)
        .await
        .unwrap();
    assert_eq!(last.page, 2);
    assert_eq!(last.hits[0].symbol.ticker, "C");
    let stocks = r.browse_directory(BrowseKind::Stocks, 0, 10).await.unwrap();
    assert_eq!(stocks.total, 3);
    assert!(stocks.hits.iter().all(|h| h.kind != "ETF"));
    let etfs = r.browse_directory(BrowseKind::Etfs, 0, 10).await.unwrap();
    assert_eq!(etfs.total, 2);
    assert!(etfs.hits.iter().all(|h| h.kind == "ETF"));
    let conflict = r.discover("XTSE:CONFLICT").await.unwrap();
    assert!(conflict.hits.is_empty());
    assert!(conflict.warning.unwrap().contains("conflicting"));
    assert!(matches!(
        r.browse_directory(BrowseKind::All, 0, 0).await,
        Err(FeedError::InvalidQuery(_))
    ));
    assert!(matches!(
        r.browse_directory(BrowseKind::All, 0, 101).await,
        Err(FeedError::InvalidQuery(_))
    ));
}
#[tokio::test]
async fn choosing_and_leaving_an_import_affects_all_cloned_views_without_inventing_types() {
    let (dir, router) = router();
    let another = router.clone();
    let local = dir.path().join("import.json");
    std::fs::write(&local,br#"{"fields":["cik","name","ticker","exchange"],"data":[[1,"Two","B","OTC"],[2,"One","A","Nasdaq"]]}"#).unwrap();
    router.load_sec_directory(&local).await.unwrap();
    let all = another
        .browse_directory(BrowseKind::All, 0, 20)
        .await
        .unwrap();
    assert_eq!(all.total, 2);
    assert_eq!(all.hits[0].symbol.ticker, "A");
    assert!(all.hits[0].currency.is_none());
    for kind in [BrowseKind::Stocks, BrowseKind::Etfs] {
        let p = another.browse_directory(kind, 9, 20).await.unwrap();
        assert_eq!((p.total, p.page), (0, 0));
        assert!(p
            .warning
            .unwrap()
            .contains("does not report instrument types"));
    }
    assert!(another.clear_local_directory().await);
    assert!(!router.clear_local_directory().await);
    assert_eq!(
        router
            .browse_directory(BrowseKind::All, 0, 2)
            .await
            .unwrap()
            .total,
        5
    );
    assert_eq!(
        router.discover("XLON:A").await.unwrap().hits[0]
            .currency
            .as_deref(),
        Some("GBp")
    );
}

#[tokio::test]
async fn name_queries_cannot_reinstate_a_quarantined_security_and_literal_beats_punctuation() {
    let (dir, router) = router();
    cached(dir.path(),"stocks-v1.cache","symbol;name;currency;exchange;mic_code;country;type\nCL.A;Dot ticker;USD;NYSE;XNYS;US;Common Stock\nCL-A;Hyphen ticker;USD;NYSE;XNYS;US;Common Stock\nR;First incompatible issuer;CAD;TSX;XTSE;CA;Trust\n");
    cached(dir.path(),"etfs-v1.cache","symbol;name;currency;exchange;mic_code;country\nR;Second unique issuer name;CAD;TSX;XTSE;CA\n");
    for q in [
        "First incompatible issuer",
        "Second unique issuer name",
        "TSX:R",
        "RRRR",
    ] {
        let r = router.discover(q).await.unwrap();
        assert_eq!(r.indexed, 2);
        assert!(r.hits.is_empty());
        if q != "RRRR" {
            assert!(r.warning.unwrap().contains("conflicting"));
        }
    }
    let h = router.discover("NYSE:CL-A").await.unwrap();
    assert_eq!(h.hits.len(), 1);
    assert_eq!(h.hits[0].name, "Hyphen ticker");
    let d = router.discover("NYSE:CL.A").await.unwrap();
    assert_eq!(d.hits.len(), 1);
    assert_eq!(d.hits[0].name, "Dot ticker");
}
