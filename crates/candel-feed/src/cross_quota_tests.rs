// Candel (https://candel.app), AGPL-3.0-or-later.
// All active requests in these tests can address only a disposable local TCP listener.
// A deliberately closed loopback port distinguishes "blocked before transport" from a sent request.
use super::*;
use crate::{catalog::Book, public_access::Route};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
const DENIED: &str = "http://127.0.0.1:0/never-on-wire";
const RAW:&str="symbol;name;currency;exchange;mic_code;country;type\nTEST;Test fixture;USD;NASDAQ;XNGS;US;Common Stock\n";
fn local() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
}
async fn reply(
    status: &'static str,
    seconds: Option<u32>,
    body: &'static str,
) -> (String, tokio::task::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let u = format!("http://{}/market", l.local_addr().unwrap());
    let job = tokio::spawn(async move {
        let (mut stream, _) = l.accept().await.unwrap();
        let mut buf = [0; 1024];
        let size = stream.read(&mut buf).await.unwrap();
        assert!(!String::from_utf8_lossy(&buf[..size])
            .to_ascii_lowercase()
            .contains("authorization:"));
        let hint = seconds.map_or(String::new(), |s| format!("Retry-After: {s}\r\n"));
        let msg = format!(
            "HTTP/1.1 {status}\r\n{hint}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(msg.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
    });
    (u, job)
}
async fn directory(
    f: &StocksFeed,
    c: &Client,
    u: &str,
    book: Book,
    cache: Option<std::path::PathBuf>,
) -> Result<usize, FeedError> {
    f.cache
        .lock()
        .await
        .reference
        .test_load(c.get(u), book, cache)
        .await
}
async fn paid(
    f: &StocksFeed,
    c: &Client,
    u: &str,
    quote: bool,
) -> Result<serde_json::Value, FeedError> {
    let (_, v) = f.prices.header()?;
    f.price_payload(c.get(u), 8192, quote, v).await
}
async fn exact(f: &StocksFeed, c: &Client, u: &str, route: Route) -> Result<Vec<u8>, FeedError> {
    f.twse_reference
        .get_decoded(c.get(u), 8192, route, |raw, _| Ok(raw))
        .await
}
fn router() -> crate::MarketRouter {
    let f = StocksFeed::with_reference_cache(None);
    f.set_session_key(Some("synthetic-no-provider-secret"))
        .unwrap();
    crate::MarketRouter {
        stocks: f,
        ..Default::default()
    }
}
fn blocked<T: std::fmt::Debug>(r: Result<T, FeedError>, seconds: u64) {
    match r.unwrap_err() {
        FeedError::Cooldown { seconds: s, .. } | FeedError::ReferenceRetry { seconds: s, .. } => {
            assert!((seconds - 2..=seconds).contains(&s), "{s} vs {seconds}")
        }
        e => panic!("expected a local delay, got {e}"),
    }
}
#[tokio::test]
async fn true_and_http_200_quota_from_each_surface_holds_all_three_without_spending_another_request(
) {
    let c = local();
    for origin in 0..3 {
        let r = router();
        let f = &r.stocks;
        // Do not touch the user's configured key or account.
        let (url, server) = match origin {
            0 => reply("200 OK", Some(500), r#"{"status":"error","code":429}"#).await,
            1 => reply("418 I'm a teapot", None, "").await,
            _ => reply("200 OK", Some(500), r#"{"status":"error","code":429}"#).await,
        };
        match origin {
            0 => {
                assert!(directory(f, &c, &url, Book::Stocks, None).await.is_err());
            }
            1 => {
                assert!(matches!(
                    exact(f, &c, &url, Route::ExactEtf).await,
                    Err(FeedError::RateLimited(_))
                ));
            }
            _ => {
                assert!(matches!(
                    paid(f, &c, &url, true).await,
                    Err(FeedError::RateLimited(_))
                ));
            }
        }
        server.await.unwrap();
        let secs = if origin == 1 { 60 } else { 500 };
        r.set_stock_key(Some("different-synthetic-local-session"))
            .unwrap();
        let clone = r.clone();
        for q in [true, false] {
            blocked(paid(&clone.stocks, &c, DENIED, q).await, secs)
        }
        for (book, route) in [
            (Book::Etfs, Route::ExactEtf),
            (Book::Stocks, Route::ExactStock),
        ] {
            blocked(exact(&clone.stocks, &c, DENIED, route).await, secs);
            blocked(directory(&clone.stocks, &c, DENIED, book, None).await, secs);
        }
        // An independently constructed node/user is not part of this router.
        let (url, server) = reply("200 OK", None, r#"{"status":"ok"}"#).await;
        assert!(paid(&router().stocks, &c, &url, false).await.is_ok());
        server.await.unwrap();
    }
}
#[tokio::test]
async fn service_retry_is_shared_for_the_identical_metadata_method_only_and_fresh_disk_is_still_available(
) {
    let c = local();
    for origin in 0..2 {
        let r = router();
        let f = &r.stocks;
        let cache = tempfile::tempdir().unwrap();
        let d = Some(cache.path().to_owned());
        let (url, sv) = reply("200 OK", None, RAW).await;
        assert_eq!(
            directory(f, &c, &url, Book::Stocks, d.clone())
                .await
                .unwrap(),
            1
        );
        sv.await.unwrap();
        let (url, sv) = reply("503 Unavailable", Some(220), "").await;
        if origin == 0 {
            assert!(directory(f, &c, &url, Book::Stocks, None).await.is_err());
        } else {
            assert!(matches!(
                exact(f, &c, &url, Route::ExactStock).await,
                Err(FeedError::Unavailable(_))
            ));
        }
        sv.await.unwrap();
        blocked(exact(f, &c, DENIED, Route::ExactStock).await, 220);
        blocked(directory(f, &c, DENIED, Book::Stocks, None).await, 220);
        assert_eq!(directory(f, &c, DENIED, Book::Stocks, d).await.unwrap(), 1);
        let (url, sv) = reply("200 OK", None, "metadata").await;
        assert_eq!(
            exact(f, &c, &url, Route::ExactEtf).await.unwrap(),
            b"metadata"
        );
        sv.await.unwrap();
        let (url, sv) = reply("200 OK", None, r#"{"status":"ok"}"#).await;
        assert!(paid(f, &c, &url, false).await.is_ok());
        sv.await.unwrap();
    }
    let r = router();
    let f = &r.stocks;
    let (url, sv) = reply("503 Unavailable", Some(128), "").await;
    assert!(matches!(
        paid(f, &c, &url, true).await,
        Err(FeedError::Unavailable(_))
    ));
    sv.await.unwrap();
    blocked(paid(f, &c, DENIED, true).await, 128);
    let (url, sv) = reply("200 OK", None, RAW).await;
    assert_eq!(directory(f, &c, &url, Book::Stocks, None).await.unwrap(), 1);
    sv.await.unwrap();
}

/// No simulated clock: the service quota can expire while a longer outage
/// for only /stocks is still active; the user can resume allowed operations.
#[tokio::test]
async fn shorter_shared_quota_expires_without_extending_or_releasing_the_other_methods_wait() {
    let r = router();
    let f = &r.stocks;
    let c = local();
    let (u, sv) = reply("503 Unavailable", Some(86400), "").await;
    assert!(matches!(
        exact(f, &c, &u, Route::ExactStock).await,
        Err(FeedError::Unavailable(_))
    ));
    sv.await.unwrap();
    let (u, sv) = reply("429 Too Many Requests", Some(1), "").await;
    assert!(matches!(
        paid(f, &c, &u, true).await,
        Err(FeedError::RateLimited(_))
    ));
    sv.await.unwrap();
    assert!(matches!(
        exact(f, &c, DENIED, Route::ExactEtf).await,
        Err(FeedError::Cooldown { seconds: 1, .. })
    ));
    tokio::time::sleep(Duration::from_millis(1150)).await;
    let (u, sv) = reply("200 OK", None, r#"{"status":"ok"}"#).await;
    assert!(paid(f, &c, &u, true).await.is_ok());
    sv.await.unwrap();
    assert!(matches!(
        exact(f, &c, DENIED, Route::ExactStock).await,
        Err(FeedError::Cooldown {
            seconds: 1..=86400,
            ..
        })
    ));
    let (u, sv) = reply("200 OK", None, "independent method").await;
    assert!(exact(f, &c, &u, Route::ExactEtf).await.is_ok());
    sv.await.unwrap();
}
