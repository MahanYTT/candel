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
    stocks::{request_with_hint, HttpFailure},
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
    retry: Option<Failure>,
}
/// Keep the HTTP receipt's wall/monotonic clocks separate: a user clock
/// adjustment cannot shorten the provider's requested quiet period.
#[derive(Clone, Debug)]
struct RetryWindow {
    received: Instant,
    at: SystemTime,
    delay: Duration,
}
impl RetryWindow {
    fn new(delay: Duration) -> Self {
        Self {
            received: Instant::now(),
            at: SystemTime::now(),
            delay: delay.max(Duration::from_secs(1)),
        }
    }
    fn left(&self, now: Instant) -> Duration {
        self.delay
            .saturating_sub(now.saturating_duration_since(self.received))
    }
    fn active(&self, now: Instant) -> bool {
        !self.left(now).is_zero()
    }
    fn deadline(&self) -> Option<u64> {
        self.at
            .checked_add(self.delay)?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis()
            .try_into()
            .ok()
    }
    fn seconds(&self, now: Instant) -> u64 {
        let d = self.left(now);
        d.as_secs().saturating_add(u64::from(d.subsec_nanos() != 0))
    }
}
/// Private to one StocksFeed and all of its clones. Keep transport policy per
/// service, not per UI command or credential. This contains no keys or queries.
#[derive(Clone, Debug, Default)]
pub(crate) struct SharedPause(Arc<std::sync::Mutex<[Option<Failure>; 3]>>);

impl SharedPause {
    fn slot(book: Option<Book>) -> usize {
        match book {
            None => 0,
            Some(Book::Stocks) => 1,
            Some(Book::Etfs) => 2,
        }
    }
    fn current(&self, book: Option<Book>) -> Option<Failure> {
        let now = Instant::now();
        let mut p = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Return the original provider window, not a repeatedly extended copy.
        for item in p.iter_mut() {
            if item
                .as_ref()
                .and_then(Failure::wait)
                .is_some_and(|w| !w.active(now))
            {
                *item = None;
            }
        }
        let i = Self::slot(book);
        [p[0].as_ref(), p[i].as_ref()]
            .into_iter()
            .flatten()
            .max_by_key(|f| f.wait().map(|w| w.left(now)))
            .cloned()
    }
    fn remember(&self, book: Option<Book>, f: &Failure) {
        let Failure::Deferred { reason, wait } = f else {
            return;
        };
        let slot = if matches!(**reason, Failure::RateLimited) {
            0
        } else {
            Self::slot(book)
        };
        if slot == 0 && !matches!(**reason, Failure::RateLimited) {
            return;
        }
        let mut p = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        if p[slot]
            .as_ref()
            .and_then(Failure::wait)
            .is_none_or(|old| old.left(now) < wait.left(now))
        {
            p[slot] = Some(f.clone());
        }
    }
    pub(crate) fn remaining(&self, book: Option<Book>) -> Duration {
        self.current(book)
            .and_then(|f| f.wait().map(|w| w.left(Instant::now())))
            .unwrap_or_default()
    }
    pub(crate) fn note(&self, book: Option<Book>, quota: bool, delay: Duration) {
        if !quota && book.is_none() {
            return;
        }
        let reason = if quota {
            Failure::RateLimited
        } else {
            Failure::Unavailable
        };
        self.remember(
            book,
            &Failure::Deferred {
                reason: Box::new(reason),
                wait: RetryWindow::new(delay),
            },
        );
    }
}
#[derive(Clone, Debug)]
enum Failure {
    RateLimited,
    Forbidden,
    Authentication,
    Unavailable,
    Invalid(String),
    Deferred {
        reason: Box<Failure>,
        wait: RetryWindow,
    },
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
    fn from_http(e: HttpFailure) -> Self {
        let reason = Self::from_error(e.kind);
        let delay = e
            .retry_after
            .or_else(|| matches!(reason, Self::RateLimited).then_some(Duration::from_secs(60)));
        match delay {
            Some(delay) => Self::Deferred {
                reason: Box::new(reason),
                wait: RetryWindow::new(delay),
            },
            None => reason,
        }
    }
    fn wait(&self) -> Option<&RetryWindow> {
        if let Self::Deferred { wait, .. } = self {
            Some(wait)
        } else {
            None
        }
    }
    fn notice(&self, book: Book) -> String {
        let mut s = self.error(book).to_string();
        if let Some(ms) = self
            .wait()
            .filter(|w| w.active(Instant::now()))
            .and_then(RetryWindow::deadline)
        {
            if let Some(at) = i64::try_from(ms)
                .ok()
                .and_then(chrono::DateTime::<chrono::Utc>::from_timestamp_millis)
            {
                s.push_str(&format!(
                    " Earliest provider retry: {}.",
                    at.format("%Y-%m-%d %H:%M:%S UTC")
                ));
            }
        }
        s
    }
    fn error(&self, book: Book) -> FeedError {
        match self {
            Self::RateLimited => FeedError::RateLimited(book.label()),
            Self::Forbidden => FeedError::Forbidden(book.label()),
            Self::Authentication => FeedError::Authentication(book.label()),
            Self::Unavailable => FeedError::Unavailable(book.label()),
            Self::Invalid(msg) => malformed(&format!("{}: {msg}", book.label())),
            Self::Deferred { reason, wait } => FeedError::ReferenceRetry {
                provider: book.label(),
                rate_limited: matches!(**reason, Self::RateLimited),
                cause: if matches!(**reason, Self::RateLimited) {
                    "rate limited"
                } else {
                    "service unavailable"
                },
                seconds: wait.seconds(Instant::now()),
            },
        }
    }
}
impl From<FeedError> for Failure {
    fn from(e: FeedError) -> Self {
        Self::from_error(e)
    }
}
#[cfg(test)]
fn held(pause: &SharedPause) -> Option<Failure> {
    pause.current(None)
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
                Some(Ok(s))
                    if s.retry
                        .as_ref()
                        .and_then(Failure::wait)
                        .is_some_and(|r| r.active(now)) =>
                {
                    true
                }
                Some(Ok(s)) => wall.duration_since(s.catalog.fetched).is_ok_and(|age| {
                    if s.stale_reason.is_some() {
                        s.retry
                            .as_ref()
                            .and_then(Failure::wait)
                            .map_or(recent_attempt, |r| r.active(now))
                            && age <= MAX_STALE
                    } else {
                        age < TTL
                    }
                }),
                Some(Err(f)) => f.wait().map_or(recent_attempt, |r| r.active(now)),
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

async fn load(client: Client, dir: Option<PathBuf>, book: Book, pause: SharedPause) -> Outcome {
    let req = client.get(book.url()).timeout(Duration::from_secs(60));
    load_request(req, dir, book, pause).await
}
async fn load_request(
    req: reqwest::RequestBuilder,
    dir: Option<PathBuf>,
    book: Book,
    pause: SharedPause,
) -> Outcome {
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
            retry: None,
        });
    }
    let fetch = async {
        // Both metadata files are public and requested directly from the
        // provider; there is no shared key, demo token or paid-quote request.
        if let Some(f) = pause.current(Some(book)) {
            return Err(f);
        }
        let (raw, retry_hint) = request_with_hint(req, book.label(), book.max_bytes())
            .await
            .map_err(Failure::from_http)?;
        // Providers may return a JSON 4xx/5xx envelope under HTTP 200.
        if raw.iter().copied().find(|c| !c.is_ascii_whitespace()) == Some(b'{') {
            let doc: serde_json::Value = serde_json::from_slice(&raw)
                .map_err(|_| malformed("invalid directory response"))?;
            let code = doc
                .get("code")
                .and_then(|n| n.as_u64())
                .and_then(|n| u16::try_from(n).ok());
            let kind = match code {
                Some(401) => FeedError::Authentication(book.label()),
                Some(403 | 451) => FeedError::Forbidden(book.label()),
                Some(418 | 429) => FeedError::RateLimited(book.label()),
                Some(500..=599) => FeedError::Unavailable(book.label()),
                _ => malformed("expected a stock or ETF directory"),
            };
            let retry_after = matches!(code, Some(418 | 429 | 503))
                .then_some(retry_hint)
                .flatten();
            return Err(Failure::from_http(HttpFailure { kind, retry_after }));
        }
        let parsed = tokio::task::spawn_blocking(move || {
            let at = SystemTime::now();
            let catalog = Catalog::parse(book, &raw, at)?;
            if let Some(cache) = dir {
                // A read-only disk, full disk or concurrent cache writer must
                // not discard a valid in-memory directory or its as-of time.
                let _ = write_raw(&cache, book, &raw, at);
            }
            Ok::<_, FeedError>(Snapshot {
                catalog: Arc::new(catalog),
                stale_reason: None,
                retry: None,
            })
        })
        .await
        .map_err(|_| FeedError::Unavailable(book.label()))??;
        Ok::<Snapshot, Failure>(parsed)
    }
    .await;
    if let Err(f) = &fetch {
        pause.remember(Some(book), f);
    }
    match (fetch, local) {
        (Ok(s), _) => Ok(s),
        (Err(failure), Some(Local::Stale(raw, at))) => {
            let stale = tokio::task::spawn_blocking(move || Catalog::parse(book, &raw, at)).await;
            if let Ok(Ok(catalog)) = stale {
                let date = chrono::DateTime::<chrono::Utc>::from(at).format("%Y-%m-%d %H:%M UTC");
                Ok(Snapshot {
                    catalog: Arc::new(catalog),
                    stale_reason: Some(format!(
                        "Refresh failed; using listing metadata retrieved {date}."
                    )),
                    retry: Some(failure),
                })
            } else {
                Err(failure)
            }
        }
        (Err(f), _) => Err(f),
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
    pause: SharedPause,
}
type SharedBrowse = Arc<std::sync::Mutex<Option<Arc<BrowseIndex>>>>;
pub(crate) struct Receivers(Receiver, Receiver, SharedBrowse);
impl ReferenceCache {
    pub(crate) fn with_pause(pause: SharedPause) -> Self {
        Self {
            pause,
            ..Self::default()
        }
    }
    #[cfg(test)]
    pub(crate) async fn test_load(
        &self,
        req: reqwest::RequestBuilder,
        book: Book,
        dir: Option<PathBuf>,
    ) -> Result<usize, FeedError> {
        load_request(req, dir, book, self.pause.clone())
            .await
            .map(|s| s.catalog.received)
            .map_err(|f| f.error(book))
    }
    pub fn start(&mut self, client: &Client, dir: Option<&Path>) -> Receivers {
        let now = Instant::now();
        let wall = SystemTime::now();
        Receivers(
            self.stock.acquire(
                load(
                    client.clone(),
                    dir.map(Path::to_path_buf),
                    Book::Stocks,
                    self.pause.clone(),
                ),
                now,
                wall,
            ),
            self.etf.acquire(
                load(
                    client.clone(),
                    dir.map(Path::to_path_buf),
                    Book::Etfs,
                    self.pause.clone(),
                ),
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
                    Err(s.retry.unwrap_or(Failure::Unavailable))
                }
            });
            match r {
                Ok(snapshot) => {
                    let cat = snapshot.catalog;
                    let age = now.duration_since(cat.fetched).unwrap_or_default();
                    let warning = snapshot
                        .stale_reason
                        .map(|s| {
                            if let Some(reason) = snapshot.retry.as_ref() {
                                format!("{} {}", reason.notice(book), s)
                            } else {
                                s
                            }
                        })
                        .or_else(|| {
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
                        retry_at_unix_ms: snapshot
                            .retry
                            .as_ref()
                            .and_then(Failure::wait)
                            .filter(|r| r.active(Instant::now()))
                            .and_then(RetryWindow::deadline),
                        raw_rows: Some(cat.received),
                        identifiable_rows: Some(cat.hit_count()),
                        warning,
                    });
                    books.push(cat);
                }
                Err(f) => {
                    let err = f.error(book);
                    let warning = f.notice(book);
                    notes.push(warning.clone());
                    sources.push(DirectorySource {
                        id: book.id(),
                        label: book.label(),
                        state: DirectorySourceState::Unavailable,
                        retrieved_unix_ms: None,
                        as_of_date: None,
                        retry_at_unix_ms: f
                            .wait()
                            .filter(|r| r.active(Instant::now()))
                            .and_then(RetryWindow::deadline),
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
            retry: None,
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

    async fn fixture_request(
        status: &str,
        body: &[u8],
        hint: Option<&str>,
    ) -> (reqwest::RequestBuilder, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let message = format!(
            "HTTP/1.1 {status}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
            hint.map_or(String::new(), |v| format!("Retry-After: {v}\r\n")),
            body.len()
        );
        let body = body.to_vec();
        let job = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut headers = [0u8; 1024];
            let n = socket.read(&mut headers).await.unwrap();
            assert!(!String::from_utf8_lossy(&headers[..n])
                .to_ascii_lowercase()
                .contains("authorization:"));
            socket.write_all(message.as_bytes()).await.unwrap();
            socket.write_all(&body).await.unwrap();
            socket.shutdown().await.unwrap();
        });
        (
            Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(format!("http://{addr}/reference")),
            job,
        )
    }

    #[tokio::test]
    async fn reference_429_holds_all_books_beyond_five_minutes_then_releases() {
        let hold: SharedPause = Default::default();
        let (req, reply) = fixture_request(
            "429 Too Many Requests",
            b"provider body is private",
            Some("172800"),
        )
        .await;
        let failure = load_request(req, None, Book::Stocks, hold.clone())
            .await
            .unwrap_err();
        reply.await.unwrap();
        assert!(matches!(
            failure.error(Book::Stocks),
            FeedError::ReferenceRetry {
                rate_limited: true,
                seconds: 172799..=172800,
                ..
            }
        ));
        assert!(!failure.notice(Book::Stocks).contains("private"));
        let wait = failure.wait().unwrap().clone();
        let actual = load_request(
            Client::new().get("http://127.0.0.1:0/must-not-request"),
            None,
            Book::Etfs,
            hold,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            actual.error(Book::Etfs),
            FeedError::ReferenceRetry {
                rate_limited: true,
                ..
            }
        ));
        assert_eq!(actual.wait().unwrap().deadline(), wait.deadline());
        let mut slot = Slot::default();
        let wall = SystemTime::now();
        result(slot.acquire(async move { Err(failure) }, wait.received, wall))
            .await
            .unwrap_err();
        let calls = Arc::new(AtomicUsize::new(0));
        for offset in [301, 7000, 86400, 172799, 172800] {
            let count = calls.clone();
            let result = result(slot.acquire(
                async move {
                    count.fetch_add(1, Ordering::Relaxed);
                    Ok(snapshot(wall))
                },
                wait.received + Duration::from_secs(offset),
                wall + Duration::from_secs(offset),
            ))
            .await;
            assert_eq!(result.is_ok(), offset == 172800);
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn real_503_wait_keeps_stale_source_timestamp_and_does_not_limit_other_book() {
        let cache = tempfile::tempdir().unwrap();
        let old = SystemTime::now() - TTL - Duration::from_secs(60);
        let old_ms = (old.duration_since(UNIX_EPOCH).unwrap().as_secs()) * 1000;
        write_raw(cache.path(), Book::Stocks, RAW, old).unwrap();
        let hold: SharedPause = Default::default();
        // Exercise an actual HTTP-date, independently from numeric Retry-After.
        let when =
            chrono::DateTime::<chrono::Utc>::from(SystemTime::now()) + chrono::Duration::days(2);
        let date = when.format("%a, %d %b %Y %H:%M:%S GMT").to_string();
        let (req, reply) =
            fixture_request("503 Service Unavailable", b"private", Some(&date)).await;
        let stale = load_request(req, Some(cache.path().into()), Book::Stocks, hold.clone())
            .await
            .unwrap();
        reply.await.unwrap();
        assert!(held(&hold).is_none());
        let snapshot = stale.clone();
        let p = Receivers(
            ready(Ok(stale)),
            ready(Err(Failure::Unavailable)),
            Default::default(),
        )
        .browse(None, BrowseKind::All, 0, 20, None)
        .await
        .unwrap();
        assert!(p.partial && p.stale);
        assert_eq!(p.total, 1);
        assert_eq!(p.sources[0].retrieved_unix_ms, Some(old_ms));
        assert!(p.sources[0]
            .warning
            .as_deref()
            .unwrap()
            .contains("Earliest provider retry"));
        assert!(
            p.sources[0]
                .retry_at_unix_ms
                .unwrap()
                .abs_diff(when.timestamp_millis() as u64)
                < 2000
        );
        let mut expired = snapshot;
        expired.catalog = Arc::new(
            Catalog::parse(
                Book::Stocks,
                RAW,
                SystemTime::now() - MAX_STALE - Duration::from_secs(1),
            )
            .unwrap(),
        );
        let err = Receivers(
            ready(Ok(expired)),
            ready(Err(Failure::Unavailable)),
            Default::default(),
        )
        .browse(None, BrowseKind::All, 0, 20, None)
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            FeedError::ReferenceRetry {
                rate_limited: false,
                seconds: 172797..=172800,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn provider_200_error_envelopes_honor_hints_but_successful_csv_does_not_trigger_one() {
        for (code, shared) in [(418, true), (429, true), (503, false)] {
            let pause: SharedPause = Default::default();
            let body = format!(
                "{{\"code\":{code},\"message\":\"private account text\",\"status\":\"error\"}}"
            );
            let (req, job) = fixture_request("200 OK", body.as_bytes(), Some("90000")).await;
            let f = load_request(req, None, Book::Stocks, pause.clone())
                .await
                .unwrap_err();
            job.await.unwrap();
            assert!(
                matches!(f.error(Book::Stocks),FeedError::ReferenceRetry{rate_limited,seconds:89999..=90000,..} if rate_limited==shared)
            );
            assert_eq!(held(&pause).is_some(), shared);
            assert!(!f.notice(Book::Stocks).contains("account"));
        }
        let pause: SharedPause = Default::default();
        let (req, job) = fixture_request("200 OK", RAW, Some("90000")).await;
        let result = load_request(req, None, Book::Stocks, pause.clone())
            .await
            .unwrap();
        job.await.unwrap();
        assert!(result.retry.is_none() && held(&pause).is_none());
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
