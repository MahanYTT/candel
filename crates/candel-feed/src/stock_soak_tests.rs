// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! End-to-end transport tests with a deterministic local fake exchange. These
//! exercise the same paid-credential branches as production without network
//! access outside loopback, real credentials, provider credits, or price claims.

use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    History,
    Quote,
    NoMinute,
    ClosedHistorical,
    WrongListing,
    MissingVolume,
    BadBar,
    Duplicate,
    InvalidSession,
    Auth,
    Forbidden,
    NotFound,
    BadJson,
    Service,
    TooBig,
    Limited,
}
const CASES: [Case; 16] = [
    Case::History,
    Case::Quote,
    Case::NoMinute,
    Case::ClosedHistorical,
    Case::WrongListing,
    Case::MissingVolume,
    Case::BadBar,
    Case::Duplicate,
    Case::InvalidSession,
    Case::Auth,
    Case::Forbidden,
    Case::NotFound,
    Case::BadJson,
    Case::Service,
    Case::TooBig,
    Case::Limited,
];

fn listing() -> SearchHit {
    SearchHit {
        reference_provider: Some(crate::ReferenceProvider::TwelveData),
        symbol: Symbol::new("XTSE", "EXM"),
        exchange_name: "TSX".into(),
        name: "Synthetic local fixture only".into(),
        kind: "Common Stock".into(),
        currency: Some("CAD".into()),
        source: "Test fixture".into(),
    }
}

fn reply(n: usize, history: bool) -> (u16, String, String) {
    let c = CASES[n % CASES.len()];
    let mut body = if history {
        json!({"status":"ok","meta":{"symbol":"EXM","exchange":"TSX","mic_code":"XTSE","currency":"CAD","interval":"1day","type":"Common Stock","exchange_timezone":"America/Toronto"},"values":[
            {"datetime":"2024-01-03","open":"10","high":"12","low":"9","close":"11","volume":"200"},
            {"datetime":"2024-01-02","open":"9","high":"11","low":"8","close":"10","volume":"100"}]})
    } else {
        json!({"symbol":"EXM","exchange":"TSX","mic_code":"XTSE","currency":"CAD","datetime":"2024-01-03","last_quote_at":1704304500,
            "close":"12.00000001","previous_close":"10","is_market_open":true})
    };
    match c {
        Case::History | Case::Quote => {}
        Case::NoMinute => {
            body.as_object_mut().unwrap().remove("last_quote_at");
        }
        Case::ClosedHistorical => {
            body["is_market_open"] = json!(false);
            body["datetime"] = json!("2022-01-03");
            body["last_quote_at"] = json!(1641223800);
        }
        Case::WrongListing => body["symbol"] = json!("OTHER"),
        Case::MissingVolume => {
            body["values"][0].as_object_mut().unwrap().remove("volume");
        }
        Case::BadBar => body["values"][0]["high"] = json!("1"),
        Case::Duplicate => body["values"][0]["datetime"] = json!("2024-01-02"),
        Case::InvalidSession => body["datetime"] = json!("2024-02-31"),
        Case::Auth => return (401, "{}".into(), String::new()),
        Case::Forbidden => return (403, "{}".into(), String::new()),
        Case::NotFound => {
            return (
                200,
                r#"{"status":"error","code":404}"#.into(),
                String::new(),
            )
        }
        Case::BadJson => return (200, "not-json".into(), String::new()),
        Case::Service => return (503, "{}".into(), String::new()),
        Case::TooBig => return (200, "x".repeat(130 * 1024), String::new()),
        Case::Limited => return (429, "{}".into(), "Retry-After: 1\r\n".into()),
    }
    (200, body.to_string(), String::new())
}

async fn fixture() -> (
    StocksFeed,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let sock = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    let scenario = Arc::new(AtomicUsize::new(0));
    let check = scenario.clone();
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let handle = tokio::spawn(async move {
        loop {
            let (mut client, _) = sock.accept().await.unwrap();
            let mut reader = BufReader::new(&mut client);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            assert!(line.starts_with("GET /quote?") || line.starts_with("GET /time_series?"));
            assert!(
                line.contains("symbol=EXM")
                    && line.contains("mic_code=XTSE")
                    && line.contains("type=Common+Stock")
            );
            assert!(!line.contains("synthetic-local-fixture"));
            let history = line.starts_with("GET /time_series?");
            let mut auth = false;
            for _ in 0..32 {
                line.clear();
                reader.read_line(&mut line).await.unwrap();
                if line == "\r\n" {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("authorization:") {
                    assert_eq!(
                        line.trim_end().to_ascii_lowercase(),
                        "authorization: apikey synthetic-local-fixture"
                    );
                    auth = true;
                }
            }
            assert!(auth);
            count.fetch_add(1, Ordering::SeqCst);
            let (status, body, extra) = reply(check.load(Ordering::SeqCst), history);
            let hdr=format!("HTTP/1.1 {status} Fixture\r\nConnection: close\r\nContent-type: application/json\r\nContent-Length: {}\r\n{extra}\r\n",body.len());
            client.write_all(hdr.as_bytes()).await.unwrap();
            // The client may close before reading a deliberately oversized body.
            let _ = client.write_all(body.as_bytes()).await;
            let _ = client.shutdown().await;
        }
    });
    (
        StocksFeed::loopback_fixture(addr),
        scenario,
        requests,
        handle,
    )
}
async fn step(feed: &StocksFeed, hit: &SearchHit, c: Case) {
    if matches!(
        c,
        Case::History | Case::BadBar | Case::Duplicate | Case::MissingVolume
    ) {
        let data = feed
            .observed_history(&hit.symbol, Some(hit), Timeframe::Days(1), 5)
            .await;
        match c {
            Case::History => {
                let observed = data.unwrap();
                let m = &observed.identity;
                assert_eq!(m.mic_code, "XTSE");
                assert_eq!(m.instrument_type, "Common Stock");
                assert_eq!(m.exchange_timezone.as_deref(), Some("America/Toronto"));
                let s = observed.into_ohlcv().unwrap();
                assert_eq!(s.candles.len(), 2);
                assert!(!s.is_live_source);
            }
            Case::MissingVolume => {
                let observed = data.unwrap();
                assert_eq!(observed.missing_volumes(), 1);
                assert!(observed.bars[1].volume.is_none());
                assert!(matches!(
                    observed.into_ohlcv(),
                    Err(FeedError::MissingVolume)
                ));
            }
            _ => assert!(matches!(data, Err(FeedError::MalformedPayload(_))), "{c:?}"),
        }
    } else {
        let q = feed.quote(hit).await;
        match c {
            Case::Quote | Case::NoMinute | Case::ClosedHistorical => {
                let q = q.unwrap();
                assert_eq!(q.symbol, hit.symbol);
                assert_eq!(q.currency, "CAD");
                assert_eq!(q.close.raw(), 1_200_000_001);
                assert_eq!(q.last_quote_at_s.is_none(), c == Case::NoMinute);
                assert_eq!(
                    q.market_state_at(q.received_at_s),
                    Some(c != Case::ClosedHistorical)
                );
                assert_eq!(q.market_state_at(q.received_at_s + 60), None);
            }
            Case::WrongListing => assert!(matches!(q, Err(FeedError::IdentityMismatch(_)))),
            Case::Auth => assert!(matches!(q, Err(FeedError::Authentication(_)))),
            Case::Forbidden => assert!(matches!(q, Err(FeedError::Forbidden(_)))),
            Case::NotFound => assert!(matches!(q, Err(FeedError::NoData(_)))),
            Case::BadJson | Case::InvalidSession | Case::TooBig => {
                assert!(matches!(q, Err(FeedError::MalformedPayload(_))))
            }
            Case::Service => assert!(matches!(q, Err(FeedError::Unavailable(_)))),
            Case::Limited => {
                assert!(matches!(q, Err(FeedError::RateLimited(_))));
                assert!(matches!(
                    feed.clone().quote(hit).await,
                    Err(FeedError::Cooldown { .. })
                ));
            }
            _ => unreachable!(),
        }
    }
}

#[tokio::test]
async fn wire_contract_matrix_via_real_quote_and_history_entrypoints() {
    let (feed, state, count, server) = fixture().await;
    let hit = listing();
    for (n, c) in CASES.into_iter().enumerate() {
        state.store(n, Ordering::SeqCst);
        step(&feed, &hit, c).await;
    }
    assert_eq!(count.load(Ordering::SeqCst), CASES.len());
    server.abort();
}

#[tokio::test]
async fn router_selects_ohlcv_or_price_only_with_one_request_per_selection() {
    use crate::{ListingHistory, MarketRouter};
    let (feed, state, count, server) = fixture().await;
    let router = MarketRouter {
        stocks: feed,
        ..MarketRouter::default()
    };
    let h = listing();
    let tf = Timeframe::Days(1);
    let ListingHistory::Ohlcv(s) = router.fetch_listing_history(&h, tf, 2).await.unwrap() else {
        panic!("complete measured volume must remain canonical OHLCV")
    };
    assert_eq!(s.candles.len(), 2);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    state.store(
        CASES
            .iter()
            .position(|v| *v == Case::MissingVolume)
            .unwrap(),
        Ordering::SeqCst,
    );
    let ListingHistory::PriceOnly(s) = router.fetch_listing_history(&h, tf, 2).await.unwrap()
    else {
        panic!("missing volume must never become zero")
    };
    assert_eq!(s.symbol, h.symbol);
    assert_eq!(s.identity.currency, "CAD");
    assert_eq!(s.missing_volumes(), 1);
    assert!(s
        .source_label()
        .contains("TSX XTSE | CAD | session 2024-01-02 to session 2024-01-03"));
    assert_eq!(count.load(Ordering::SeqCst), 2);
    let mut unqualified = h.clone();
    unqualified.currency = None;
    assert!(matches!(
        router.fetch_listing_history(&unqualified, tf, 2).await,
        Err(FeedError::InvalidQuery(_))
    ));
    assert!(matches!(
        router.fetch_stock_quote(&unqualified).await,
        Err(FeedError::InvalidQuery(_))
    ));
    for nonvendor in [
        None,
        Some(crate::ReferenceProvider::Twse),
        Some(crate::ReferenceProvider::Sec),
        Some(crate::ReferenceProvider::NasdaqTrader),
        Some(crate::ReferenceProvider::Unknown),
        Some(crate::ReferenceProvider::Coinbase),
        Some(crate::ReferenceProvider::Binance),
    ] {
        let mut discovered_elsewhere = h.clone();
        discovered_elsewhere.reference_provider = nonvendor;
        discovered_elsewhere.source = "Twelve Data (untrusted display text)".into();
        assert!(matches!(
            router
                .fetch_listing_history(&discovered_elsewhere, tf, 1)
                .await,
            Err(FeedError::InvalidQuery(_))
        ));
        assert!(matches!(
            router.fetch_stock_quote(&discovered_elsewhere).await,
            Err(FeedError::InvalidQuery(_))
        ));
    }
    let mut regulatory = h;
    regulatory.kind = "SEC directory".to_owned();
    assert!(matches!(
        router.fetch_stock_quote(&regulatory).await,
        Err(FeedError::InvalidQuery(_))
    ));
    assert_eq!(count.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
#[ignore = "opt-in bounded low-load local transport soak; generated data only"]
async fn bounded_loopback_market_data_soak() {
    let duration = std::env::var("CANDEL_SOAK_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(2, 7200);
    let (feed, state, count, server) = fixture().await;
    let hit = listing();
    let start = Instant::now();
    let until = start + Duration::from_secs(duration);
    let mut latencies = Vec::new();
    let mut cases = [0usize; 16];
    while Instant::now() < until {
        let n = latencies.len();
        let c = CASES[n % CASES.len()];
        state.store(n, Ordering::SeqCst);
        let before = Instant::now();
        step(&feed, &hit, c).await;
        latencies.push(before.elapsed().as_micros());
        cases[n % 16] += 1;
        if (n + 1) % 256 == 0 {
            println!(
                "LOOPBACK synthetic scenario checks={} wire_requests={} elapsed={}s",
                n + 1,
                count.load(Ordering::SeqCst),
                start.elapsed().as_secs()
            );
        }
        let wake = (tokio::time::Instant::from_std(before) + Duration::from_millis(1500))
            .min(tokio::time::Instant::from_std(until));
        tokio::time::sleep_until(wake).await;
    }
    server.abort();
    assert_eq!(count.load(Ordering::SeqCst), latencies.len());
    latencies.sort_unstable();
    println!(
        "LOOPBACK ONLY seconds={} wire_requests={} all_cases={:?} p50_us={} p95_us={} max_us={}",
        start.elapsed().as_secs(),
        latencies.len(),
        cases,
        latencies[latencies.len() / 2],
        latencies[((latencies.len() - 1) * 95) / 100],
        latencies.last().unwrap()
    );
}
