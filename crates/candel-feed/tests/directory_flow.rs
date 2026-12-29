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

#[tokio::test]
async fn filtered_directory_can_page_past_the_typeahead_cap_with_quantified_actual_sources() {
    use candel_feed::DirectorySourceState;
    let (dir, r) = router();
    let mut stocks = String::from("symbol;name;currency;exchange;mic_code;country;type\n");
    for i in 0..1103 {
        stocks.push_str(&format!(
            "EX{i:04};Example stock {i};USD;NYSE;XNYS;US;Common Stock\n"
        ));
    }
    cached(dir.path(), "stocks-v1.cache", &stocks);
    cached(
        dir.path(),
        "etfs-v1.cache",
        "symbol;name;currency;exchange;mic_code;country\nFUND;Example index fund;GBp;LSE;XLON;UK\n",
    );
    let typeahead = r.discover("Example").await.unwrap();
    assert!(typeahead.truncated);
    assert_eq!(typeahead.hits.len(), 1000);
    let mut visited = std::collections::BTreeSet::new();
    for page in 0..12 {
        let p = r
            .query_directory("Example", BrowseKind::All, page, 100)
            .await
            .unwrap();
        assert_eq!((p.page, p.page_size, p.total), (page, 100, 1104));
        assert_eq!(p.sources.len(), 2);
        assert!(!p.partial);
        assert!(!p.stale);
        assert_eq!(
            (
                p.sources[0].id,
                p.sources[0].state,
                p.sources[0].raw_rows,
                p.sources[0].identifiable_rows
            ),
            (
                "stocks",
                DirectorySourceState::Fresh,
                Some(1103),
                Some(1103)
            )
        );
        assert_eq!((p.sources[1].id, p.sources[1].raw_rows), ("etf", Some(1)));
        assert!(p
            .sources
            .iter()
            .all(|s| s.retrieved_unix_ms.is_some_and(|ms| ms > 0)));
        assert!(p
            .hits
            .into_iter()
            .all(|h| visited.insert(h.symbol.to_string())));
    }
    assert_eq!(visited.len(), 1104);
    assert!(visited.contains("XNYS:EX1102"));
    let e = r
        .query_directory("Example", BrowseKind::Etfs, 20, 20)
        .await
        .unwrap();
    assert_eq!(
        (e.total, e.page, e.hits[0].symbol.ticker.as_str()),
        (1, 0, "FUND")
    );
    let report = r
        .query_directory("XNYS:EX1102", BrowseKind::Stocks, 0, 1)
        .await
        .unwrap();
    assert_eq!(report.hits[0].symbol.ticker, "EX1102");
    assert_eq!(
        r.query_directory("  ", BrowseKind::All, 0, 100)
            .await
            .unwrap()
            .total,
        1104
    );
    assert!(r
        .query_directory("foo", BrowseKind::All, 0, 0)
        .await
        .is_err());
    let json = serde_json::to_value(report.sources).unwrap();
    assert_eq!(json[0]["state"], "fresh");
    assert!(json[0]["retrieved_unix_ms"].is_u64());
}
#[tokio::test]
async fn sec_import_preserves_other_associations_and_does_not_invent_source_time_or_security_type()
{
    use candel_feed::DirectorySourceState;
    let (dir, r) = router();
    let path = dir.path().join("mixed.json");
    std::fs::write(&path,br#"{"fields":["cik","name","ticker","exchange"],"data":[[1,"Usable","OK","NYSE"],[2,"First","BAD","Nasdaq"],[3,"Other","BAD","Nasdaq"],[2,"First","BAD","Nasdaq"],[1,"Usable","OK","NYSE"],[4,"No association",null,null],["wrong","Invalid CIK","A","NYSE"],[5,"Blank venue","XX",""]]}"#).unwrap();
    assert_eq!(r.load_sec_directory(&path).await.unwrap(), 1);
    let doc = r
        .query_directory("Usable", BrowseKind::All, 0, 10)
        .await
        .unwrap();
    assert_eq!((doc.total, doc.hits[0].symbol.ticker.as_str()), (1, "OK"));
    assert!(!doc.partial);
    assert!(!doc.stale);
    assert_eq!(doc.sources.len(), 1);
    let source = &doc.sources[0];
    assert_eq!(
        (
            source.id,
            source.state,
            source.raw_rows,
            source.identifiable_rows,
            source.retrieved_unix_ms
        ),
        (
            "sec",
            DirectorySourceState::Imported,
            Some(8),
            Some(1),
            None
        )
    );
    assert!(doc.warning.unwrap().contains("1 conflicting"));
    assert!(source.warning.as_deref().unwrap().contains("unverified"));
    assert!(r
        .query_directory("First", BrowseKind::All, 0, 10)
        .await
        .unwrap()
        .hits
        .is_empty());
    assert!(r.discover("NASDAQ:BAD").await.unwrap().hits.is_empty());
    let typed = r
        .query_directory("Usable", BrowseKind::Stocks, 0, 10)
        .await
        .unwrap();
    assert_eq!(typed.total, 0);
    assert!(typed
        .warning
        .unwrap()
        .contains("does not report instrument types"));
    let only_conflicts = dir.path().join("conflict-only.json");
    std::fs::write(&only_conflicts,br#"{"fields":["cik","name","ticker","exchange"],"data":[[1,"A","BAD","NYSE"],[2,"B","BAD","NYSE"]]}"#).unwrap();
    assert!(r.load_sec_directory(&only_conflicts).await.is_err());
    assert_eq!(r.discover("OK").await.unwrap().hits.len(), 1);
}

#[tokio::test]
async fn incomplete_venue_and_unrecognized_suffix_are_not_false_positive_or_silent_proof_of_absence(
) {
    let (_files, r) = router();
    let no = r
        .query_directory("Euronext:UNKNOWN", BrowseKind::All, 0, 100)
        .await
        .unwrap();
    assert_eq!(no.total, 0);
    assert!(no
        .warning
        .as_deref()
        .is_some_and(|x| x.contains("no verified venue")));
    let dir = tempfile::tempdir().unwrap();
    cached(dir.path(),"stocks-v1.cache","symbol;name;currency;exchange;mic_code;country;type\nOTHER;My Air ZZ Holdings;USD;Example;XNYS;US;Common Stock\nEX-QQ;Distinct literal;USD;Example;XNYS;US;Common Stock\nREAL.QQ;A literal class;USD;Example;XNYS;US;Common Stock\n");
    cached(dir.path(), "etfs-v1.cache", ETFS);
    let r = MarketRouter {
        stocks: StocksFeed::with_reference_cache(Some(dir.path().into())),
        ..Default::default()
    };
    for q in ["AIR.ZZ", "EX.QQ"] {
        let x = r.discover(q).await.unwrap();
        assert!(x.hits.is_empty() && x.warning.unwrap().contains("MIC:TICKER"));
    }
    assert_eq!(
        r.discover("REAL.QQ").await.unwrap().hits[0].symbol.ticker,
        "REAL.QQ"
    );
    assert_eq!(
        r.discover("Air ZZ").await.unwrap().hits[0].symbol.ticker,
        "OTHER"
    );
}
