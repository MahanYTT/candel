// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Anonymous reference metadata only. No account keys, user queries, prices or
//! provider error bodies are ever stored here. Each independently cached source
//! has a single refresh task, even if a typeahead request is canceled.

use crate::{
    catalog::{Book, BrowseIndex, Catalog},
    search::{
        BrowseKind, DirectoryPage, DirectorySource, DirectorySourceState, Query, SearchResults,
    },
    stocks::request,
    validated::malformed,
    FeedError,
};
use futures_util::future::join;
use reqwest::Client;
use std::{
    fs::File,
    future::Future,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

const TTL: Duration = Duration::from_secs(3 * 60 * 60);
const MAX_STALE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);
const MAGIC: &[u8; 8] = b"CNDRIDX1";

#[derive(Clone, Debug)]
struct Snapshot {
    catalog: Arc<Catalog>,
    stale_reason: Option<String>,
}
#[derive(Clone, Debug)]
enum Failure {
    RateLimited,
    Forbidden,
    Authentication,
    Unavailable,
    Invalid(String),
}
impl Failure {
    fn from_error(error: FeedError) -> Self {
        match error {
            FeedError::RateLimited(_) => Self::RateLimited,
            FeedError::Forbidden(_) => Self::Forbidden,
            FeedError::Authentication(_) => Self::Authentication,
            FeedError::MalformedPayload(s) => Self::Invalid(s),
            _ => Self::Unavailable,
        }
    }
    fn error(&self, book: Book) -> FeedError {
        match self {
            Self::RateLimited => FeedError::RateLimited(book.label()),
            Self::Forbidden => FeedError::Forbidden(book.label()),
            Self::Authentication => FeedError::Authentication(book.label()),
            Self::Unavailable => FeedError::Unavailable(book.label()),
            Self::Invalid(msg) => malformed(&format!("{}: {msg}", book.label())),
        }
    }
}
type Outcome = Result<Snapshot, Failure>;
type Receiver = watch::Receiver<Option<Outcome>>;

#[derive(Default, Debug)]
struct Slot {
    active: Option<(Instant, Receiver)>,
}
impl Slot {
    fn acquire<F>(&mut self, loader: F, now: Instant, wall: SystemTime) -> Receiver
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        if let Some((started, rx)) = &self.active {
            let recent_attempt = now.saturating_duration_since(*started) < RETRY_AFTER;
            let reusable = match &*rx.borrow() {
                None => rx.has_changed().is_ok(), // pending; a panicked sender must not poison the slot forever
                Some(Ok(s)) => wall.duration_since(s.catalog.fetched).is_ok_and(|age| {
                    if s.stale_reason.is_some() {
                        recent_attempt && age <= MAX_STALE
                    } else {
                        age < TTL
                    }
                }),
                Some(Err(_)) => recent_attempt,
            };
            if reusable {
                return rx.clone();
            }
        }
        let (tx, rx) = watch::channel(None);
        tokio::spawn(async move {
            tx.send_replace(Some(loader.await));
        });
        self.active = Some((now, rx.clone()));
        rx
    }
}
async fn result(mut rx: Receiver) -> Outcome {
    loop {
        if let Some(v) = rx.borrow_and_update().clone() {
            return v;
        }
        if rx.changed().await.is_err() {
            return Err(Failure::Unavailable);
        }
    }
}

fn read_raw(path: &Path, book: Book, now: SystemTime) -> Option<(Vec<u8>, SystemTime)> {
    // A corrupted, oversized, future-dated or older-than-seven-day cache is
    // unusable, never treated as fresh just because the process restarted.
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() || metadata.len() > book.max_bytes() as u64 + 16 {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut prelude = [0_u8; 16];
    file.read_exact(&mut prelude).ok()?;
    if &prelude[..8] != MAGIC {
        return None;
    }
    let fetched = UNIX_EPOCH.checked_add(Duration::from_secs(u64::from_le_bytes(
        prelude[8..].try_into().ok()?,
    )))?;
    if now.duration_since(fetched).ok()? > MAX_STALE {
        return None;
    }
    let mut raw = Vec::new();
    file.take(book.max_bytes() as u64 + 1)
        .read_to_end(&mut raw)
        .ok()?;
    (raw.len() <= book.max_bytes()).then_some((raw, fetched))
}
fn write_raw(dir: &Path, book: Book, raw: &[u8], at: SystemTime) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::Builder::new().prefix("dir-").tempfile_in(dir)?;
    let epoch = at
        .duration_since(UNIX_EPOCH)
        .map_err(std::io::Error::other)?
        .as_secs();
    temp.write_all(MAGIC)?;
    temp.write_all(&epoch.to_le_bytes())?;
    temp.write_all(raw)?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(book.cache_name()))?;
    Ok(())
}

async fn load(client: Client, dir: Option<PathBuf>, book: Book) -> Outcome {
    let candidate = dir.as_deref().map(|d| d.join(book.cache_name()));
    let local = if let Some(path) = candidate {
        tokio::task::spawn_blocking(move || {
            let now = SystemTime::now();
            let (raw, stamp) = read_raw(&path, book, now)?;
            if now.duration_since(stamp).ok()? < TTL {
                Catalog::parse(book, &raw, stamp)
                    .ok()
                    .map(|cat| Local::Fresh(Arc::new(cat)))
            } else {
                Some(Local::Stale(raw, stamp))
            }
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };
    if let Some(Local::Fresh(catalog)) = local {
        return Ok(Snapshot {
            catalog,
            stale_reason: None,
        });
    }
    let fetch = async {
        // Both metadata files are public and requested directly from the
        // provider; there is no shared key, demo token or paid-quote request.
        let raw = request(
            client.get(book.url()).timeout(Duration::from_secs(60)),
            book.label(),
            book.max_bytes(),
        )
        .await?;
        // Providers may return a JSON 4xx/5xx envelope under HTTP 200.
        if raw.iter().copied().find(|c| !c.is_ascii_whitespace()) == Some(b'{') {
            let doc: serde_json::Value = serde_json::from_slice(&raw)
                .map_err(|_| malformed("invalid directory response"))?;
            let code = doc
                .get("code")
                .and_then(|n| n.as_u64())
                .and_then(|n| u16::try_from(n).ok());
            return Err(match code {
                Some(401) => FeedError::Authentication(book.label()),
                Some(403 | 451) => FeedError::Forbidden(book.label()),
                Some(418 | 429) => FeedError::RateLimited(book.label()),
                Some(500..=599) => FeedError::Unavailable(book.label()),
                _ => malformed("expected a stock or ETF directory"),
            });
        }
        tokio::task::spawn_blocking(move || {
            let at = SystemTime::now();
            let catalog = Catalog::parse(book, &raw, at)?;
            if let Some(cache) = dir {
                // A read-only disk, full disk or concurrent cache writer must
                // not discard a valid in-memory directory or its as-of time.
                let _ = write_raw(&cache, book, &raw, at);
            }
            Ok(Snapshot {
                catalog: Arc::new(catalog),
                stale_reason: None,
            })
        })
        .await
        .map_err(|_| FeedError::Unavailable(book.label()))?
    }
    .await;
    match (fetch, local) {
        (Ok(s), _) => Ok(s),
        (Err(e), Some(Local::Stale(raw, at))) => {
            let failure = Failure::from_error(e);
            let stale = tokio::task::spawn_blocking(move || Catalog::parse(book, &raw, at)).await;
            if let Ok(Ok(catalog)) = stale {
                let date = chrono::DateTime::<chrono::Utc>::from(at).format("%Y-%m-%d %H:%M UTC");
                Ok(Snapshot {
                    catalog: Arc::new(catalog),
                    stale_reason: Some(format!(
                        "{} Refresh failed; using listing metadata retrieved {date}.",
                        failure.error(book)
                    )),
                })
            } else {
                Err(failure)
            }
        }
        (Err(e), _) => Err(Failure::from_error(e)),
    }
}
enum Local {
    Fresh(Arc<Catalog>),
    Stale(Vec<u8>, SystemTime),
}

#[derive(Default, Debug)]
pub(crate) struct ReferenceCache {
    stock: Slot,
    etf: Slot,
    browse: SharedBrowse,
}
type SharedBrowse = Arc<std::sync::Mutex<Option<Arc<BrowseIndex>>>>;
pub(crate) struct Receivers(Receiver, Receiver, SharedBrowse);
impl ReferenceCache {
    pub fn start(&mut self, client: &Client, dir: Option<&Path>) -> Receivers {
        let now = Instant::now();
        let wall = SystemTime::now();
        Receivers(
            self.stock.acquire(
                load(client.clone(), dir.map(Path::to_path_buf), Book::Stocks),
                now,
                wall,
            ),
            self.etf.acquire(
                load(client.clone(), dir.map(Path::to_path_buf), Book::Etfs),
                now,
                wall,
            ),
            self.browse.clone(),
        )
    }
}
struct Resolved {
    books: Vec<Arc<Catalog>>,
    notes: Vec<String>,
    sources: Vec<DirectorySource>,
    shared: SharedBrowse,
}
impl Receivers {
    async fn resolve(self) -> Result<Resolved, FeedError> {
        let (stocks, etfs) = join(result(self.0), result(self.1)).await;
        let mut books = Vec::new();
        let mut notes = Vec::new();
        let mut sources = Vec::new();
        let mut first_error = None;
        let now = SystemTime::now();
        for (r, book) in [(stocks, Book::Stocks), (etfs, Book::Etfs)] {
            // Validate at delivery as well as at read time. A clock rollback
            // or an in-flight refresh crossing the stale limit cannot grant an
            // extra five minutes/hours of apparently usable metadata.
            let r = r.and_then(|s| {
                if now
                    .duration_since(s.catalog.fetched)
                    .is_ok_and(|age| age <= MAX_STALE)
                {
                    Ok(s)
                } else {
                    Err(Failure::Unavailable)
                }
            });
            match r {
                Ok(snapshot) => {
                    let cat = snapshot.catalog;
                    let age = now.duration_since(cat.fetched).unwrap_or_default();
                    let warning = snapshot.stale_reason.or_else(|| {
                        (age >= TTL).then(|| {
                            format!("{} metadata is stale; a refresh is due.", book.label())
                        })
                    });
                    let state = if warning.is_some() {
                        DirectorySourceState::Stale
                    } else {
                        DirectorySourceState::Fresh
                    };
                    if let Some(reason) = &warning {
                        notes.push(reason.clone());
                    }
                    let retrieved_unix_ms = cat
                        .fetched
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .and_then(|d| u64::try_from(d.as_millis()).ok());
                    sources.push(DirectorySource {
                        id: book.id(),
                        label: book.label(),
                        state,
                        retrieved_unix_ms,
                        as_of_date: None,
                        raw_rows: Some(cat.received),
                        identifiable_rows: Some(cat.hit_count()),
                        warning,
                    });
                    books.push(cat);
                }
                Err(f) => {
                    let err = f.error(book);
                    let warning = err.to_string();
                    notes.push(warning.clone());
                    sources.push(DirectorySource {
                        id: book.id(),
                        label: book.label(),
                        state: DirectorySourceState::Unavailable,
                        retrieved_unix_ms: None,
                        as_of_date: None,
                        raw_rows: None,
                        identifiable_rows: None,
                        warning: Some(warning),
                    });
                    first_error.get_or_insert(err);
                }
            }
        }
        if books.is_empty() {
            return Err(first_error.unwrap_or(FeedError::Unavailable("Market directories")));
        }
        Ok(Resolved {
            books,
            notes,
            sources,
            shared: self.2,
        })
    }
    fn prepared(available: Vec<Arc<Catalog>>, shared: &SharedBrowse) -> Arc<BrowseIndex> {
        let mut slot = shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(view) = slot.as_ref().filter(|v| v.for_books(&available)) {
            return view.clone();
        }
        let view = Arc::new(BrowseIndex::build(available));
        *slot = Some(view.clone());
        view
    }
    pub async fn search(self, query: Query) -> Result<SearchResults, FeedError> {
        let r = self.resolve().await?;
        tokio::task::spawn_blocking(move || {
            Self::prepared(r.books, &r.shared).search(&query, r.notes)
        })
        .await
        .map_err(|_| FeedError::Unavailable("Market directories"))
    }
    pub async fn browse(
        self,
        query: Option<Query>,
        kind: BrowseKind,
        page: usize,
        size: usize,
        extra: Option<crate::twse_issuers::Supplement>,
    ) -> Result<DirectoryPage, FeedError> {
        let r = self.resolve().await?;
        tokio::task::spawn_blocking(move || {
            let view = Self::prepared(r.books, &r.shared);
            let mut output = view.page(query.as_ref(), kind, page, size, r.notes, extra.as_ref());
            let mut sources = r.sources;
            if let Some(e) = extra {
                sources.extend(e.sources);
            }
            output.set_sources(sources);
            output
        })
        .await
        .map_err(|_| FeedError::Unavailable("Market directories"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    const RAW:&[u8]=b"symbol;name;currency;exchange;mic_code;country;type\nTEST;Test fixture;USD;NASDAQ;XNGS;US;Common Stock\n";
    fn snapshot(at: SystemTime) -> Snapshot {
        Snapshot {
            catalog: Arc::new(Catalog::parse(Book::Stocks, RAW, at).unwrap()),
            stale_reason: None,
        }
    }
    fn ready(r: Outcome) -> Receiver {
        let (tx, rx) = watch::channel(Some(r));
        drop(tx);
        rx
    }
    #[tokio::test]
    async fn cancellation_and_many_callers_share_the_same_bounded_refresh() {
        let mut slot = Slot::default();
        let wall = SystemTime::now();
        let now = Instant::now();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let (go, start) = tokio::sync::oneshot::channel::<()>();
        let r = slot.acquire(
            async move {
                count.fetch_add(1, Ordering::Relaxed);
                start.await.unwrap();
                Ok(snapshot(wall))
            },
            now,
            wall,
        );
        drop(r); // A typeahead client canceled its await.
        let mut readers = vec![];
        for _ in 0..24 {
            let c = calls.clone();
            readers.push(slot.acquire(
                async move {
                    c.fetch_add(1, Ordering::Relaxed);
                    Err(Failure::Unavailable)
                },
                now,
                wall,
            ));
        }
        go.send(()).unwrap();
        for rx in readers {
            assert_eq!(result(rx).await.unwrap().catalog.hit_count(), 1);
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
    #[tokio::test]
    async fn cache_expiry_and_failure_backoff_are_independent() {
        let mut slot = Slot::default();
        let t = SystemTime::now();
        let now = Instant::now();
        assert!(result(slot.acquire(async move { Ok(snapshot(t)) }, now, t))
            .await
            .is_ok());
        let expiry = t + TTL;
        let got =
            result(slot.acquire(async { Err(Failure::RateLimited) }, now + TTL, expiry)).await;
        assert!(matches!(got, Err(Failure::RateLimited)));
        let got = result(slot.acquire(
            async move { Ok(snapshot(expiry)) },
            now + TTL + Duration::from_secs(1),
            expiry,
        ))
        .await;
        assert!(matches!(got, Err(Failure::RateLimited)));
        let got = result(slot.acquire(
            async move { Ok(snapshot(expiry)) },
            now + TTL + RETRY_AFTER,
            expiry,
        ))
        .await;
        assert!(got.is_ok());
    }
    #[tokio::test]
    async fn fail_partial_and_stale_are_not_the_same_as_no_match() {
        let t = SystemTime::now();
        let q = Query::parse("MISSING").unwrap();
        let r = Receivers(
            ready(Ok(snapshot(t))),
            ready(Err(Failure::RateLimited)),
            Default::default(),
        )
        .search(q.clone())
        .await
        .unwrap();
        assert!(r.hits.is_empty());
        assert_eq!(r.scope, Book::Stocks.label());
        assert!(r.warning.unwrap().contains("limit"));
        let e = Receivers(
            ready(Err(Failure::RateLimited)),
            ready(Err(Failure::Unavailable)),
            Default::default(),
        )
        .search(q.clone())
        .await
        .unwrap_err();
        assert!(matches!(e, FeedError::RateLimited(_)));
        let mut cached = snapshot(t);
        cached.stale_reason = Some("Last known stock directory is stale".to_string());
        let r = Receivers(
            ready(Ok(cached)),
            ready(Err(Failure::Unavailable)),
            Default::default(),
        )
        .search(q)
        .await
        .unwrap();
        assert!(r.warning.unwrap().contains("stale"));
    }
    #[tokio::test]
    async fn paged_data_reports_each_source_independently_and_rejects_expired_or_future_metadata() {
        let now = SystemTime::now();
        let stale = now - TTL - Duration::from_secs(30);
        let mut data = snapshot(stale);
        data.stale_reason = Some("Refresh failed; saved metadata only.".into());
        let p = Receivers(
            ready(Ok(data)),
            ready(Err(Failure::RateLimited)),
            Default::default(),
        )
        .browse(
            Some(Query::parse("TEST").unwrap()),
            BrowseKind::All,
            0,
            10,
            None,
        )
        .await
        .unwrap();
        assert!(p.stale && p.partial);
        assert_eq!(p.total, 1);
        assert_eq!(p.sources[0].state, DirectorySourceState::Stale);
        assert_eq!(
            p.sources[0].retrieved_unix_ms,
            Some(stale.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64)
        );
        assert_eq!(p.sources[1].state, DirectorySourceState::Unavailable);
        assert!(p.sources[1].retrieved_unix_ms.is_none() && p.sources[1].raw_rows.is_none());
        assert!(p.sources[1].warning.as_deref().unwrap().contains("limit"));
        for bad in [
            now - MAX_STALE - Duration::from_secs(1),
            now + Duration::from_secs(60),
        ] {
            let r = Receivers(
                ready(Ok(snapshot(bad))),
                ready(Err(Failure::Unavailable)),
                Default::default(),
            )
            .browse(None, BrowseKind::All, 0, 10, None)
            .await;
            assert!(
                r.is_err(),
                "future or expired source must not produce selectable listings"
            );
        }
    }

    #[test]
    fn persisted_cache_obeys_recorded_source_time_not_filesystem_mtime() {
        let d = tempfile::tempdir().unwrap();
        let book = Book::Stocks;
        let path = d.path().join(book.cache_name());
        let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        write_raw(d.path(), book, RAW, now).unwrap();
        let (raw, stamp) = read_raw(&path, book, now).unwrap();
        assert_eq!(raw, RAW);
        assert_eq!(stamp, now);
        assert!(read_raw(&path, book, now - Duration::from_secs(1)).is_none());
        assert!(read_raw(&path, book, now + MAX_STALE + Duration::from_secs(1)).is_none());
        std::fs::write(&path, b"not a directory cache").unwrap();
        assert!(read_raw(&path, book, now).is_none());
    }
}
