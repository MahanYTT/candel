// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Public stock/ETF reference catalogs, local SEC imports and opt-in market history.
//! No unofficial endpoints, impersonated user agents or automatic key retries.

use crate::{
    catalog_cache::{ReferenceCache, SharedPause},
    public_access::PublicAccess,
    search::{
        currency_code, equity_kind, valid_exchange, valid_mic, valid_ticker, Query, SearchResults,
    },
    us_reference::LocalDirectory,
    validated::malformed,
    FeedError, LoadedSeries, ObservedStockHistory, SearchHit,
};
use candel_core::{Symbol, Timeframe};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION},
    Client, RequestBuilder,
};
use serde::Deserialize;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const SEC: &str = "SEC directory";
const TD: &str = "Twelve Data";
const TD_QUOTE: &str = "https://api.twelvedata.com/quote";
const TD_SERIES: &str = "https://api.twelvedata.com/time_series";
const KEY: &str = "TWELVE_DATA_API_KEY";

#[derive(Default, Debug)]
struct Cache {
    reference: ReferenceCache,
    imported: Option<Arc<LocalDirectory>>,
    import_generation: u64,
}

#[derive(Clone, Debug)]
pub struct StocksFeed {
    client: Client,
    cache: Arc<Mutex<Cache>>,
    prices: Arc<PriceGate>,
    pub(crate) twse_reference: PublicAccess,
    reference_cache_dir: Option<std::path::PathBuf>,
    // No production endpoint override: user credentials can only leave for
    // the fixed HTTPS provider URLs. Loopback fixture exists in unit tests only.
    #[cfg(test)]
    test_origin: Option<std::net::SocketAddr>,
}

impl Default for StocksFeed {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn provider_error(provider: &'static str, code: u16) -> FeedError {
    match code {
        400 | 414 if provider != SEC => {
            FeedError::InvalidQuery("provider rejected the symbol, exchange or interval")
        }
        401 => FeedError::Authentication(provider),
        403 | 451 => FeedError::Forbidden(provider),
        404 if provider != SEC => FeedError::NoData(provider),
        429 | 418 => FeedError::RateLimited(provider),
        _ => FeedError::Unavailable(provider),
    }
}

/// Only the origin is exposed. There is intentionally no API that returns,
/// serializes or logs a stored key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StockKeySource {
    NotConfigured,
    Environment,
    Session,
}

#[derive(Default)]
enum KeyMode {
    #[default]
    Environment,
    Disabled,
    Session(HeaderValue),
}
// HeaderValue is already sensitive. Avoid including even its presence/value
// in a containing router's Debug output or diagnostic dump.
impl std::fmt::Debug for KeyMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<private>")
    }
}

#[derive(Default, Debug)]
struct Credential {
    mode: KeyMode,
    revision: u64,
}

#[derive(Debug)]
struct PriceGate {
    shared: SharedPause,
    credentials: std::sync::Mutex<Credential>,
    // [provider-wide quota, quote endpoint outage, time-series endpoint outage].
    // Price credentials can change; active provider limits must not disappear.
    cooldown: std::sync::Mutex<[Option<(Instant, Duration)>; 3]>,
    permits: tokio::sync::Semaphore,
}
impl Default for PriceGate {
    fn default() -> Self {
        Self {
            shared: Default::default(),
            credentials: Default::default(),
            cooldown: Default::default(),
            permits: tokio::sync::Semaphore::new(2),
        }
    }
}
impl PriceGate {
    fn credentials(&self) -> std::sync::MutexGuard<'_, Credential> {
        self.credentials
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn configure(&self, mode: KeyMode) {
        let mut current = self.credentials();
        current.mode = mode;
        current.revision = current.revision.wrapping_add(1);
        // Do not reset a provider's request limits when credentials change.
    }
    fn header(&self) -> Result<(HeaderValue, u64), FeedError> {
        let current = self.credentials();
        let k = match &current.mode {
            KeyMode::Environment => key()?,
            KeyMode::Session(h) => Some(h.clone()),
            KeyMode::Disabled => None,
        }
        .ok_or(FeedError::MissingKey)?;
        Ok((k, current.revision))
    }
    fn current(&self, revision: u64) -> Result<(), FeedError> {
        if self.credentials().revision == revision {
            Ok(())
        } else {
            Err(FeedError::CredentialsChanged)
        }
    }
    fn until(&self) -> std::sync::MutexGuard<'_, [Option<(Instant, Duration)>; 3]> {
        self.cooldown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn check(&self, quote: bool) -> Result<(), FeedError> {
        let mut holds = self.until();
        let mut longest = self.shared.remaining(None);
        for i in [0, if quote { 1 } else { 2 }] {
            if let Some((start, delay)) = holds[i] {
                let left = delay.saturating_sub(start.elapsed());
                if left.is_zero() {
                    holds[i] = None;
                } else {
                    longest = longest.max(left);
                }
            }
        }
        if longest.is_zero() {
            Ok(())
        } else {
            Err(FeedError::Cooldown {
                provider: TD,
                seconds: longest
                    .as_secs()
                    .saturating_add(u64::from(longest.subsec_nanos() != 0)),
            })
        }
    }
    fn pause(&self, scope: Option<bool>, delay: Duration) {
        let mut current = self.until();
        let index = match scope {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        };
        if current[index].is_none_or(|(start, old)| old.saturating_sub(start.elapsed()) < delay) {
            current[index] = Some((Instant::now(), delay));
        }
    }
    fn record_failure(&self, quote: bool, failure: &HttpFailure) {
        if matches!(failure.kind, FeedError::RateLimited(_)) {
            self.shared.note(
                None,
                true,
                failure.retry_after.unwrap_or(Duration::from_secs(60)),
            );
            self.pause(
                None,
                failure
                    .retry_after
                    .unwrap_or(Duration::from_secs(60))
                    .max(Duration::from_secs(1)),
            );
        } else if let Some(wait) = failure.retry_after {
            // HTTP/JSON 503 is the only non-quota error permitted to carry
            // this hint. Keep unrelated user-requested endpoints usable.
            self.pause(Some(quote), wait.max(Duration::from_secs(1)));
        }
    }
}

fn retry_after(
    value: &reqwest::header::HeaderValue,
    now: std::time::SystemTime,
) -> Option<Duration> {
    let v = value.to_str().ok()?.trim();
    if !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()) {
        return v.parse::<u64>().ok().map(Duration::from_secs);
    }
    let retry = chrono::DateTime::parse_from_rfc2822(v).ok()?.timestamp();
    let remaining = retry.saturating_sub(chrono::DateTime::<chrono::Utc>::from(now).timestamp());
    Some(Duration::from_secs(u64::try_from(remaining).unwrap_or(0)))
}

pub(crate) struct HttpFailure {
    pub(crate) kind: FeedError,
    pub(crate) retry_after: Option<Duration>,
}
impl From<FeedError> for HttpFailure {
    fn from(kind: FeedError) -> Self {
        Self {
            kind,
            retry_after: None,
        }
    }
}
/// Successful HTTP responses can still contain a provider-level 429/503
/// envelope. Retain the hint for callers that validate those envelopes.
pub(crate) async fn request_with_hint(
    builder: RequestBuilder,
    provider: &'static str,
    max: usize,
) -> Result<(Vec<u8>, Option<Duration>), HttpFailure> {
    let mut res = builder
        .send()
        .await
        .map_err(|_| FeedError::Unavailable(provider))?;
    let hint = res
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| retry_after(v, std::time::SystemTime::now()));
    if !res.status().is_success() {
        let kind = if provider == SEC && res.status() == reqwest::StatusCode::FORBIDDEN {
            FeedError::SecRestricted
        } else {
            provider_error(provider, res.status().as_u16())
        };
        let retry_after = matches!(res.status().as_u16(), 418 | 429 | 503)
            .then_some(hint)
            .flatten();
        return Err(HttpFailure { kind, retry_after });
    }
    if res.content_length().is_some_and(|size| size > max as u64) {
        return Err(malformed("response too large").into());
    }
    let mut raw = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| FeedError::Unavailable(provider))?
    {
        if chunk.len() > max - raw.len() {
            return Err(malformed("response too large").into());
        }
        raw.extend_from_slice(&chunk);
    }
    Ok((raw, hint))
}
fn key() -> Result<Option<HeaderValue>, FeedError> {
    match std::env::var(KEY) {
        Ok(value) if !value.trim().is_empty() => Ok(Some(auth_header(&value)?)),
        Err(std::env::VarError::NotUnicode(_)) => Err(FeedError::Authentication(TD)),
        _ => Ok(None),
    }
}
fn auth_header(secret: &str) -> Result<HeaderValue, FeedError> {
    let value = secret.trim();
    if value.is_empty()
        || value.len() > 512
        || !value.bytes().all(|b| b.is_ascii_graphic())
        || secret.chars().any(|c| c.is_control())
    {
        return Err(FeedError::InvalidQuery(
            "enter a nonempty Twelve Data key without whitespace or control characters",
        ));
    }
    let mut header = HeaderValue::from_str(&format!("apikey {value}"))
        .map_err(|_| FeedError::Authentication(TD))?;
    header.set_sensitive(true);
    Ok(header)
}

#[cfg(test)]
fn response(raw: &[u8]) -> Result<serde_json::Value, FeedError> {
    decode_payload(raw, false, None).map_err(|error| error.kind)
}

fn decode_payload(
    raw: &[u8],
    quote: bool,
    hint: Option<Duration>,
) -> Result<serde_json::Value, HttpFailure> {
    let body: serde_json::Value =
        serde_json::from_slice(raw).map_err(|_| malformed("invalid Twelve Data JSON"))?;
    match body["status"].as_str() {
        // Unlike time_series, a successful /quote normally omits "status".
        // Required quote fields and all identity checks still apply downstream.
        None if quote
            && body.is_object()
            && ["status", "code", "error", "message"]
                .iter()
                .all(|key| body.get(*key).is_none()) =>
        {
            Ok(body)
        }
        Some("ok") if body.get("code").is_none() && body.get("error").is_none() => Ok(body),
        Some("error") => {
            let code = body["code"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(0);
            Err(HttpFailure {
                kind: provider_error(TD, code),
                retry_after: if matches!(code, 418 | 429 | 503) {
                    hint
                } else {
                    None
                },
            })
        }
        _ => Err(malformed("missing or inconsistent provider status").into()),
    }
}

impl StocksFeed {
    pub fn new() -> Self {
        Self::with_reference_cache(
            dirs::cache_dir().map(|p| p.join("Candel").join("market-directory-v1")),
        )
    }

    /// Set a cache directory for public listing metadata only. None is memory-only.
    /// No filesystem or network work occurs until an explicit discovery request.
    pub fn with_reference_cache(reference_cache_dir: Option<std::path::PathBuf>) -> Self {
        let client = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent(concat!(
                "Candel/",
                env!("CARGO_PKG_VERSION"),
                " (+",
                env!("CARGO_PKG_REPOSITORY"),
                ")"
            ))
            .build()
            .expect("market data HTTPS client");
        let shared = SharedPause::default();
        Self {
            client,
            cache: Arc::new(Mutex::new(Cache {
                reference: ReferenceCache::with_pause(shared.clone()),
                ..Cache::default()
            })),
            prices: Arc::new(PriceGate {
                shared: shared.clone(),
                ..PriceGate::default()
            }),
            twse_reference: PublicAccess::with_td_quota("Twelve Data reference", shared),
            reference_cache_dir,
            #[cfg(test)]
            test_origin: None,
        }
    }

    pub(crate) async fn load_sec_directory(
        &self,
        path: &std::path::Path,
    ) -> Result<usize, FeedError> {
        self.load_listing_directories(&[path.to_owned()]).await
    }
    pub(crate) async fn load_listing_directories(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<usize, FeedError> {
        if !(1..=2).contains(&paths.len()) {
            return Err(malformed(
                "choose one local SEC file or one/two complementary NasdaqTrader files",
            ));
        }
        let generation = {
            let mut cache = self.cache.lock().await;
            cache.import_generation = cache.import_generation.wrapping_add(1);
            cache.import_generation
        };
        let paths = paths.to_owned();
        let directory = tokio::task::spawn_blocking(move || {
            use std::{fs::File, io::Read};
            const CAP: u64 = 8 * 1024 * 1024;
            let read = |path: &std::path::Path| -> Result<LocalDirectory, FeedError> {
                let stat = std::fs::metadata(path)
                    .map_err(|_| malformed("cannot inspect local directory file"))?;
                if !stat.is_file() || stat.len() > CAP {
                    return Err(malformed(
                        "expected regular SEC JSON or NasdaqTrader TXT up to 8 MiB per file",
                    ));
                }
                let file =
                    File::open(path).map_err(|_| malformed("cannot open local directory file"))?;
                let meta = file
                    .metadata()
                    .map_err(|_| malformed("cannot inspect local directory file"))?;
                if !meta.is_file() || meta.len() > CAP {
                    return Err(malformed("local directory file changed or exceeds 8 MiB"));
                }
                let mut raw = Vec::new();
                file.take(CAP + 1)
                    .read_to_end(&mut raw)
                    .map_err(|_| malformed("cannot read local directory file"))?;
                if raw.len() as u64 > CAP {
                    return Err(malformed("local directory file exceeds 8 MiB"));
                }
                LocalDirectory::parse(&raw)
            };
            let first = read(&paths[0])?;
            if paths.len() == 2 {
                LocalDirectory::pair(first, read(&paths[1])?)
            } else {
                Ok(first)
            }
        })
        .await
        .map_err(|_| malformed("local directory import failed"))??;
        let size = directory.len();
        let mut cache = self.cache.lock().await;
        // A slower, older chooser or a cancelled import cannot overwrite a newer selection.
        if cache.import_generation != generation {
            return Err(malformed(
                "this directory import was superseded by a newer selection",
            ));
        }
        cache.imported = Some(Arc::new(directory));
        Ok(size)
    }
    pub(crate) async fn clear_local_directory(&self) -> bool {
        let mut cache = self.cache.lock().await;
        cache.import_generation = cache.import_generation.wrapping_add(1);
        cache.imported.take().is_some()
    }

    pub(crate) async fn discover(&self, query: Query) -> Result<SearchResults, FeedError> {
        let mut cache = self.cache.lock().await;
        if let Some(directory) = cache.imported.clone() {
            drop(cache);
            return tokio::task::spawn_blocking(move || directory.search(&query))
                .await
                .map_err(|_| FeedError::Unavailable("Local listing directory"));
        }
        let refresh = cache
            .reference
            .start(&self.client, self.reference_cache_dir.as_deref());
        drop(cache);
        refresh.search(query).await
    }

    fn price_endpoint(&self, url: &'static str) -> String {
        #[cfg(test)]
        if let Some(addr) = self.test_origin {
            return format!("http://{addr}/{}", url.rsplit('/').next().unwrap());
        }
        url.to_owned()
    }
    #[cfg(test)]
    fn loopback_fixture(address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let feed = Self {
            client,
            test_origin: Some(address),
            ..Self::new()
        };
        feed.set_session_key(Some("synthetic-local-fixture"))
            .unwrap();
        feed
    }

    pub(crate) fn set_session_key(&self, value: Option<&str>) -> Result<(), FeedError> {
        let mode = match value {
            Some(key) => KeyMode::Session(auth_header(key)?),
            None => KeyMode::Disabled,
        };
        self.prices.configure(mode);
        Ok(())
    }
    pub(crate) fn use_environment_key(&self) {
        self.prices.configure(KeyMode::Environment);
    }
    pub(crate) fn key_source(&self) -> Result<StockKeySource, FeedError> {
        Ok(match self.prices.credentials().mode {
            KeyMode::Session(_) => StockKeySource::Session,
            KeyMode::Disabled => StockKeySource::NotConfigured,
            KeyMode::Environment => {
                if key()?.is_some() {
                    StockKeySource::Environment
                } else {
                    StockKeySource::NotConfigured
                }
            }
        })
    }

    // A quote and history can proceed together; a storm of stale UI input cannot
    // enqueue hundreds of paid requests. A server limit applies to both routes
    // and all cloned routers. There are no automatic authenticated retries.
    async fn price_payload(
        &self,
        req: RequestBuilder,
        max: usize,
        quote: bool,
        revision: u64,
    ) -> Result<serde_json::Value, FeedError> {
        self.prices.current(revision)?;
        self.prices.check(quote)?;
        let _permit = self
            .prices
            .permits
            .try_acquire()
            .map_err(|_| FeedError::Busy(TD))?;
        let result = match request_with_hint(req, TD, max).await {
            Ok((raw, hint)) => decode_payload(&raw, quote, hint),
            Err(failure) => Err(failure),
        };
        if let Err(failure) = &result {
            self.prices.record_failure(quote, failure);
        }
        self.prices.current(revision)?;
        result.map_err(|error| error.kind)
    }

    /// Fetch only when the user explicitly requests a quote. Do not incur an
    /// extra request/credit for each chart reload, and never query another venue.
    pub async fn quote(&self, hit: &SearchHit) -> Result<crate::StockQuote, FeedError> {
        let symbol = &hit.symbol;
        crate::guard_taiwan_venue(&symbol.exchange, &symbol.ticker)?;
        require_selected_price_listing(symbol, hit)?;
        let (auth, revision) = self.prices.header()?;
        let mut req = self
            .client
            .get(self.price_endpoint(TD_QUOTE))
            .header(AUTHORIZATION, auth)
            .query(&[
                ("symbol", symbol.ticker.as_str()),
                (venue_parameter(symbol, Some(hit)), symbol.exchange.as_str()),
                ("interval", "1day"),
                ("prepost", "false"),
                ("dp", "8"),
            ]);
        if equity_kind(&hit.kind) {
            req = req.query(&[("type", hit.kind.as_str())]);
        }
        let raw = self.price_payload(req, 128 * 1024, true, revision).await?;
        crate::quote::parse_quote(raw, hit, crate::quote::unix_now()?)
    }

    pub(crate) async fn browse_directory(
        &self,
        query: Option<Query>,
        kind: crate::BrowseKind,
        page: usize,
        size: usize,
    ) -> Result<crate::DirectoryPage, FeedError> {
        self.browse_with_supplement(query, kind, page, size, None)
            .await
    }
    pub(crate) async fn browse_with_supplement(
        &self,
        query: Option<Query>,
        kind: crate::BrowseKind,
        page: usize,
        size: usize,
        extra: Option<crate::twse_issuers::Supplement>,
    ) -> Result<crate::DirectoryPage, FeedError> {
        let mut cache = self.cache.lock().await;
        if let Some(directory) = cache.imported.clone() {
            drop(cache);
            return tokio::task::spawn_blocking(move || {
                directory.browse(query.as_ref(), kind, page, size)
            })
            .await
            .map_err(|_| FeedError::Unavailable("Local listing directory"));
        }
        let refresh = cache
            .reference
            .start(&self.client, self.reference_cache_dir.as_deref());
        drop(cache);
        refresh.browse(query, kind, page, size, extra).await
    }

    pub async fn history(
        &self,
        symbol: &Symbol,
        hit: Option<&SearchHit>,
        tf: Timeframe,
        limit: usize,
    ) -> Result<LoadedSeries, FeedError> {
        self.verified_history(symbol, hit, tf, limit)
            .await
            .map(|(series, _)| series)
    }

    /// The bar series and full provider identity are validated in the same
    /// response. No subsequent lookup, ticker-guessing, or USD default.
    pub async fn verified_history(
        &self,
        symbol: &Symbol,
        hit: Option<&SearchHit>,
        tf: Timeframe,
        limit: usize,
    ) -> Result<(LoadedSeries, StockHistoryIdentity), FeedError> {
        let observed = self.observed_history(symbol, hit, tf, limit).await?;
        let identity = observed.identity.clone();
        Ok((observed.into_ohlcv()?, identity))
    }

    /// One provider request. Preserve legitimately unreported volumes without
    /// replacing them by zero, creating candles or spending another credit.
    pub async fn observed_history(
        &self,
        symbol: &Symbol,
        hit: Option<&SearchHit>,
        tf: Timeframe,
        limit: usize,
    ) -> Result<ObservedStockHistory, FeedError> {
        crate::guard_taiwan_venue(&symbol.exchange, &symbol.ticker)?;
        if !valid_ticker(&symbol.ticker)
            || !valid_exchange(&symbol.exchange)
            || !(1..=5000).contains(&limit)
        {
            return Err(FeedError::InvalidQuery(
                "select a valid listing and 1 to 5000 intervals",
            ));
        }
        let interval = interval(tf)?;
        if let Some(hit) = hit {
            require_selected_price_listing(symbol, hit)?;
        }
        let (auth, revision) = self.prices.header()?;
        let venue = venue_parameter(symbol, hit);
        let size = limit.to_string();
        let mut req = self
            .client
            .get(self.price_endpoint(TD_SERIES))
            .header(AUTHORIZATION, auth)
            .query(&[
                ("symbol", symbol.ticker.as_str()),
                (venue, symbol.exchange.as_str()),
                ("interval", interval),
                ("outputsize", size.as_str()),
                ("timezone", "UTC"),
                ("adjust", "none"),
                ("dp", "8"),
            ]);
        if let Some(hit) = hit.filter(|h| equity_kind(&h.kind)) {
            req = req.query(&[("type", hit.kind.as_str())]);
        }
        let body = self
            .price_payload(req, 4 * 1024 * 1024, false, revision)
            .await?;
        crate::observed::parse(body, symbol, hit, tf, limit, crate::quote::unix_now()?)
    }
}

// Search results from the provider carry an actual segment MIC; SEC rows
// carry an exchange *name*, even when the name happens to have four letters.
fn venue_parameter(symbol: &Symbol, hit: Option<&SearchHit>) -> &'static str {
    if let Some(hit) = hit {
        if hit.kind == "SEC directory" {
            return "exchange";
        }
        if valid_mic(&symbol.exchange) {
            return "mic_code";
        }
    }
    if valid_mic(&symbol.exchange)
        && !matches!(symbol.exchange.as_str(), "NYSE" | "AMEX" | "CBOE" | "BATS")
    {
        "mic_code"
    } else {
        "exchange"
    }
}

/// A regulator, exchange bulletin or a partly identified manual row is useful
/// for discovery. It does not authorize assuming a vendor venue, unit or class.
/// Apply this before loading credentials, issuing any request, or using credits.
fn require_selected_price_listing(symbol: &Symbol, hit: &SearchHit) -> Result<(), FeedError> {
    if hit.reference_provider != Some(crate::ReferenceProvider::TwelveData)
        || hit.symbol != *symbol
        || !valid_ticker(&symbol.ticker)
        || !valid_mic(&symbol.exchange)
        || !valid_exchange(&hit.exchange_name)
        || !equity_kind(&hit.kind)
        || !hit.currency.as_deref().is_some_and(currency_code)
    {
        return Err(FeedError::InvalidQuery("choose an exact Twelve Data stock or ETF listing with verified venue and trading unit; a reference-only result is not price coverage"));
    }
    Ok(())
}

/// Fail closed on partial/mismatched identities. A provider MIC and currency
/// come from the returned listing, not a default USD/US exchange or ticker suffix.
pub(crate) fn same_listing(
    symbol: &Symbol,
    hit: Option<&SearchHit>,
    ticker: &str,
    exchange: &str,
    mic: &str,
    currency: &str,
    kind: Option<&str>,
) -> bool {
    // Typeahead may fold text for discovery; the chosen provider code is
    // authoritative, including mixed-case suffixes on e.g. Cboe Europe.
    ticker == symbol.ticker
        && valid_exchange(exchange)
        && valid_mic(mic)
        && currency_code(currency)
        && (if venue_parameter(symbol, hit) == "mic_code" {
            mic.eq_ignore_ascii_case(&symbol.exchange)
        } else {
            exchange.eq_ignore_ascii_case(&symbol.exchange)
        })
        && kind.is_none_or(equity_kind)
        && hit.is_none_or(|h| {
            h.symbol == *symbol
                && h.exchange_name.eq_ignore_ascii_case(exchange)
                && h.currency.as_ref().is_none_or(|c| c == currency)
                && (h.kind == "SEC directory"
                    || (kind.is_none_or(|k| h.kind == k)
                        && h.symbol.exchange.eq_ignore_ascii_case(mic)))
        })
}

pub(crate) fn interval(tf: Timeframe) -> Result<&'static str, FeedError> {
    match tf {
        Timeframe::Minutes(1) => Ok("1min"),
        Timeframe::Minutes(5) => Ok("5min"),
        Timeframe::Minutes(15) => Ok("15min"),
        Timeframe::Minutes(30) => Ok("30min"),
        Timeframe::Minutes(45) => Ok("45min"),
        Timeframe::Hours(1) => Ok("1h"),
        Timeframe::Hours(2) => Ok("2h"),
        Timeframe::Hours(4) => Ok("4h"),
        Timeframe::Hours(8) => Ok("8h"),
        Timeframe::Days(1) => Ok("1day"),
        Timeframe::Weeks(1) => Ok("1week"),
        Timeframe::Months(1) => Ok("1month"),
        _ => Err(FeedError::UnsupportedTimeframe(tf.label())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct StockHistoryIdentity {
    pub symbol: String,
    pub exchange: String,
    pub mic_code: String,
    pub currency: String,
    pub interval: String,
    #[serde(rename = "type", alias = "instrument_type")]
    pub instrument_type: String,
    pub exchange_timezone: Option<String>,
}

#[cfg(test)]
fn parse_history(
    body: serde_json::Value,
    symbol: &Symbol,
    hit: Option<&SearchHit>,
    tf: Timeframe,
    limit: usize,
) -> Result<LoadedSeries, FeedError> {
    crate::observed::parse(body, symbol, hit, tf, limit, crate::quote::unix_now()?)?.into_ohlcv()
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::Price;
    use serde_json::json;

    fn sample() -> serde_json::Value {
        json!({"status":"ok","meta":{
            "symbol":"EXM","exchange":"NASDAQ","mic_code":"XNAS","interval":"1day","currency":"USD","type":"Common Stock"
        },"values":[
            {"datetime":"2024-01-03","open":"10","high":"12","low":"9","close":"11","volume":"200"},
            {"datetime":"2024-01-02","open":"9","high":"11","low":"8","close":"10","volume":"100"}
        ]})
    }
    fn hit() -> SearchHit {
        SearchHit {
            reference_provider: Some(crate::ReferenceProvider::TwelveData),
            symbol: Symbol::new("XNAS", "EXM"),
            exchange_name: "NASDAQ".into(),
            name: "Example".into(),
            kind: "Common Stock".into(),
            currency: Some("USD".into()),
            source: "Twelve Data".into(),
        }
    }
    fn parse(body: serde_json::Value) -> Result<LoadedSeries, FeedError> {
        let hit = hit();
        parse_history(body, &hit.symbol, Some(&hit), Timeframe::Days(1), 5)
    }
    #[test]
    fn provider_identity_roundtrips_current_and_original_local_cache_forms() {
        let wire = sample()["meta"].clone();
        let identity: StockHistoryIdentity = serde_json::from_value(wire.clone()).unwrap();
        let saved = serde_json::to_value(&identity).unwrap();
        assert_eq!(saved["type"], "Common Stock");
        assert!(saved.get("instrument_type").is_none());
        assert_eq!(
            serde_json::from_value::<StockHistoryIdentity>(saved).unwrap(),
            identity
        );
        let mut original = wire;
        let old = original.as_object_mut().unwrap().remove("type").unwrap();
        original["instrument_type"] = old;
        assert_eq!(
            serde_json::from_value::<StockHistoryIdentity>(original).unwrap(),
            identity
        );
    }

    #[test]
    fn quote_identity_and_snapshot_time_preserved_without_live_claim() {
        let series = parse(sample()).unwrap();
        assert_eq!(series.symbol, hit().symbol);
        assert_eq!(series.candles[0].close, Price::from_f64(10.0));
        assert_eq!(series.candles[1].close, Price::from_f64(11.0));
        assert!(!series.is_live_source);
        for term in [
            "Twelve Data",
            "NASDAQ",
            "XNAS",
            "USD",
            "session 2024-01-03",
            "may be delayed",
        ] {
            assert!(series.source_label.contains(term))
        }
        let mut body = sample();
        body["meta"]["interval"] = json!("15min");
        body["values"][0]["datetime"] = json!("2024-01-03 14:30:00");
        body["values"][1]["datetime"] = json!("2024-01-03 14:15:00");
        let h = hit();
        let s = parse_history(body, &h.symbol, Some(&h), Timeframe::Minutes(15), 1).unwrap();
        assert_eq!(s.candles.len(), 1);
        assert!(s.source_label.contains("bar 2024-01-03 14:30 UTC"));
    }
    #[test]
    fn rejects_wrong_returned_symbol_venue_currency_type_or_interval() {
        for (field, value) in [
            ("symbol", "XYZ"),
            ("exchange", "NYSE"),
            ("mic_code", "XNYS"),
            ("currency", "CAD"),
            ("type", "ETF"),
            ("interval", "1week"),
        ] {
            let mut s = sample();
            s["meta"][field] = json!(value);
            assert!(
                matches!(parse(s), Err(FeedError::IdentityMismatch(_))),
                "{field}"
            );
        }
        let mut s = sample();
        s["meta"]["exchange"] = json!("NYSE");
        assert!(matches!(
            parse_history(
                s,
                &Symbol::new("NASDAQ", "EXM"),
                None,
                Timeframe::Days(1),
                1
            ),
            Err(FeedError::IdentityMismatch(_))
        ));
    }
    #[test]
    fn raw_requested_venue_must_match_the_actual_wire_selector_not_the_other_label() {
        let mut v = sample();
        v["meta"]["exchange"] = json!("XNAS");
        v["meta"]["mic_code"] = json!("XTSE");
        assert!(matches!(
            parse_history(v, &Symbol::new("XNAS", "EXM"), None, Timeframe::Days(1), 5),
            Err(FeedError::IdentityMismatch(_))
        ));
        let mut v = sample();
        v["meta"]["exchange"] = json!("NASDAQ");
        v["meta"]["mic_code"] = json!("NYSE");
        assert!(matches!(
            parse_history(v, &Symbol::new("NYSE", "EXM"), None, Timeframe::Days(1), 5),
            Err(FeedError::IdentityMismatch(_))
        ));
        let v = sample();
        assert!(parse_history(
            v.clone(),
            &Symbol::new("NASDAQ", "EXM"),
            None,
            Timeframe::Days(1),
            5
        )
        .is_ok());
        assert!(parse_history(v, &Symbol::new("XNAS", "EXM"), None, Timeframe::Days(1), 5).is_ok());
    }
    #[test]
    fn exact_published_ticker_case_is_not_rewritten_by_history_or_quote_wire() {
        let mut h = hit();
        h.symbol = Symbol::new("BCXE", "1AAPLm");
        h.exchange_name = "Cboe Europe".into();
        h.currency = Some("EUR".into());
        let meta = |ticker: &str| json!({"symbol":ticker,"exchange":"Cboe Europe","mic_code":"BCXE","interval":"1day","currency":"EUR","type":"Common Stock"});
        let mut data = sample();
        data["meta"] = meta("1AAPLm");
        assert!(parse_history(data.clone(), &h.symbol, Some(&h), Timeframe::Days(1), 5).is_ok());
        data["meta"] = meta("1AAPLM");
        assert!(matches!(
            parse_history(data, &h.symbol, Some(&h), Timeframe::Days(1), 5),
            Err(FeedError::IdentityMismatch(_))
        ));
        let mut quote = meta("1AAPLm");
        quote["datetime"] = json!("2024-01-03");
        quote["close"] = json!("3.53");
        assert!(crate::quote::parse_quote(quote.clone(), &h, 1_704_304_800).is_ok());
        quote["symbol"] = json!("1AAPLM");
        assert!(matches!(
            crate::quote::parse_quote(quote, &h, 1_704_304_800),
            Err(FeedError::IdentityMismatch(_))
        ));
    }
    #[test]
    fn never_repairs_invalid_prices_times_or_missing_volume() {
        for (field, value) in [
            ("datetime", "2024-01-02"),
            ("datetime", "2100-01-03"),
            ("datetime", "2024-02-31"),
            ("high", "9"),
            ("low", "11"),
            ("volume", "-2"),
            ("open", "NaN"),
            ("close", "0"),
            ("high", "1e999"),
        ] {
            let mut s = sample();
            s["values"][0][field] = json!(value);
            assert!(parse(s).is_err(), "{field}: {value}");
        }
        let mut s = sample();
        s["values"][1]["volume"] = json!(null);
        assert!(parse(s).is_err());
        let mut empty = sample();
        empty["values"] = json!([]);
        assert!(matches!(parse(empty), Err(FeedError::NoData(_))));
    }
    #[test]
    fn exact_segment_and_subunit_currency_are_not_mapped_to_parent_or_full_currency() {
        let mut h = hit();
        h.symbol = Symbol::new("XLON", "EXM");
        h.exchange_name = "LSE".into();
        h.currency = Some("GBp".into());
        let mut data = sample();
        data["meta"]["mic_code"] = json!("XLON");
        data["meta"]["exchange"] = json!("LSE");
        data["meta"]["currency"] = json!("GBp");
        assert!(parse_history(data.clone(), &h.symbol, Some(&h), Timeframe::Days(1), 5).is_ok());
        data["meta"]["currency"] = json!("GBP");
        assert!(matches!(
            parse_history(data, &h.symbol, Some(&h), Timeframe::Days(1), 5),
            Err(FeedError::IdentityMismatch(_))
        ));
        assert_eq!(venue_parameter(&h.symbol, Some(&h)), "mic_code");
        let sec = SearchHit {
            reference_provider: Some(crate::ReferenceProvider::Sec),
            symbol: Symbol::new("NYSE", "EXM"),
            kind: "SEC directory".into(),
            ..h
        };
        assert_eq!(venue_parameter(&sec.symbol, Some(&sec)), "exchange");
    }

    #[tokio::test]
    async fn session_credentials_are_private_shared_reversible_and_never_used_for_local_data() {
        let feed = StocksFeed::new();
        let clone = feed.clone();
        let marker = "session-test-not-a-provider-key";
        feed.set_session_key(Some(marker)).unwrap();
        assert_eq!(clone.key_source().unwrap(), StockKeySource::Session);
        let (header, version) = clone.prices.header().unwrap();
        assert!(header.is_sensitive());
        assert!(!format!("{feed:?} {header:?}").contains(marker));
        assert!(feed.set_session_key(Some("secret with space")).is_err());
        assert_eq!(clone.key_source().unwrap(), StockKeySource::Session);
        feed.set_session_key(None).unwrap();
        assert_eq!(clone.key_source().unwrap(), StockKeySource::NotConfigured);
        assert!(matches!(
            clone.prices.current(version),
            Err(FeedError::CredentialsChanged)
        ));
        assert!(matches!(
            clone.quote(&hit()).await,
            Err(FeedError::MissingKey)
        ));
        assert!(matches!(
            clone
                .history(&hit().symbol, Some(&hit()), Timeframe::Days(1), 2)
                .await,
            Err(FeedError::MissingKey)
        ));
        // No real process environment or network is consulted by this assertion.
        clone.use_environment_key();
        assert!(matches!(
            feed.prices.credentials().mode,
            KeyMode::Environment
        ));
    }

    async fn local_response(message: impl Into<String>) -> (String, tokio::task::JoinHandle<()>) {
        let message = message.into();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/quote", listener.local_addr().unwrap());
        let job = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut incoming = [0u8; 32];
            let _ = socket.read(&mut incoming).await.unwrap();
            socket.write_all(message.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        });
        (url, job)
    }
    #[tokio::test]
    async fn provider_limit_stops_other_price_requests_across_router_clones() {
        // Loopback only; inject no authorization header. One network response,
        // next call must return even though that server has permanently stopped.
        let (url,job)=local_response("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        let client = Client::builder().no_proxy().build().unwrap();
        let feed = StocksFeed::new();
        feed.set_session_key(Some("fixture")).unwrap();
        let (_, v) = feed.prices.header().unwrap();
        assert!(matches!(
            feed.price_payload(client.get(&url), 100, false, v).await,
            Err(FeedError::RateLimited(_))
        ));
        job.await.unwrap();
        let clone = feed.clone();
        assert!(matches!(
            clone.price_payload(client.get(&url), 100, true, v).await,
            Err(FeedError::Cooldown {
                seconds: 119..=120,
                ..
            })
        ));
        clone.set_session_key(Some("fixture-2")).unwrap();
        let (_, v) = clone.prices.header().unwrap();
        assert!(matches!(
            clone.price_payload(client.get(&url), 100, true, v).await,
            Err(FeedError::Cooldown { .. })
        ));
    }
    #[tokio::test]
    async fn successful_http_error_envelopes_honor_retry_after_on_the_correct_paid_operations() {
        let client = Client::builder().no_proxy().build().unwrap();
        for code in [418, 429, 503, 500, 403] {
            let body =
                format!(r#"{{"status":"error","code":{code},"message":"provider-side fixture"}}"#);
            let http=format!("HTTP/1.1 200 OK\r\nRetry-After: 86400\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            let (url, job) = local_response(http).await;
            let feed = StocksFeed::new();
            feed.set_session_key(Some("fixture")).unwrap();
            let (_, rev) = feed.prices.header().unwrap();
            let r = feed.price_payload(client.get(url), 512, true, rev).await;
            job.await.unwrap();
            assert!(r.is_err());
            match code {
                418 | 429 => {
                    assert!(matches!(r, Err(FeedError::RateLimited(_))));
                    assert!(matches!(
                        feed.prices.check(true),
                        Err(FeedError::Cooldown {
                            seconds: 86399..=86400,
                            ..
                        })
                    ));
                    assert!(matches!(
                        feed.clone().prices.check(false),
                        Err(FeedError::Cooldown {
                            seconds: 86399..=86400,
                            ..
                        })
                    ));
                }
                503 => {
                    assert!(matches!(
                        feed.prices.check(true),
                        Err(FeedError::Cooldown {
                            seconds: 86399..=86400,
                            ..
                        })
                    ));
                    assert!(feed.prices.check(false).is_ok());
                    // Prove the unblocked route really issues an HTTP request.
                    let (other,ok)=local_response("HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"ok\"}").await;
                    assert!(feed
                        .price_payload(client.get(other), 512, false, rev)
                        .await
                        .is_ok());
                    ok.await.unwrap();
                }
                _ => {
                    assert!(feed.prices.check(true).is_ok());
                    assert!(feed.prices.check(false).is_ok());
                }
            }
        }
        let (url, job)=local_response("HTTP/1.1 503 Service Unavailable\r\nRetry-After: 172800\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        let feed = StocksFeed::new();
        feed.set_session_key(Some("fixture")).unwrap();
        let (_, v) = feed.prices.header().unwrap();
        assert!(matches!(
            feed.price_payload(client.get(url), 512, false, v).await,
            Err(FeedError::Unavailable(_))
        ));
        job.await.unwrap();
        assert!(matches!(
            feed.prices.check(false),
            Err(FeedError::Cooldown {
                seconds: 172799..=172800,
                ..
            })
        ));
        assert!(feed.prices.check(true).is_ok());
    }
    #[test]
    fn retry_after_handles_http_dates_and_never_shortens_an_existing_wait() {
        let epoch = std::time::UNIX_EPOCH;
        assert_eq!(
            retry_after(
                &HeaderValue::from_static("Thu, 01 Jan 1970 00:01:00 GMT"),
                epoch
            ),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            retry_after(&HeaderValue::from_static("17"), epoch),
            Some(Duration::from_secs(17))
        );
        assert_eq!(retry_after(&HeaderValue::from_static("nope"), epoch), None);
        let gate = PriceGate::default();
        gate.pause(None, Duration::from_secs(60));
        gate.pause(None, Duration::from_secs(1));
        assert!(matches!(
            gate.check(true),
            Err(FeedError::Cooldown {
                seconds: 59..=60,
                ..
            })
        ));
        gate.until()[0] = Some((
            Instant::now() - Duration::from_secs(10),
            Duration::from_secs(5),
        ));
        assert!(gate.check(true).is_ok());
    }
    #[tokio::test]
    async fn overload_and_provider_error_envelopes_do_not_send_or_expose_fake_quotes() {
        let feed = StocksFeed::new();
        feed.set_session_key(Some("fixture")).unwrap();
        let (_, v) = feed.prices.header().unwrap();
        let _hold = feed.prices.permits.acquire_many(2).await.unwrap();
        assert!(matches!(
            feed.price_payload(feed.client.get(TD_QUOTE), 200, true, v)
                .await,
            Err(FeedError::Busy(_))
        ));
        for body in [
            br#"{"status":null,"symbol":"EXM"}"#.as_slice(),
            br#"{"code":429}"#,
            br#"{"error":"unavailable"}"#,
            br#"{"message":"private reason"}"#,
        ] {
            assert!(decode_payload(body, true, None).is_err());
        }
        let blob = br#"{"symbol":"EXM","exchange":"NASDAQ","currency":"USD"}"#;
        assert!(decode_payload(blob, true, None).is_ok());
        assert!(decode_payload(blob, false, None).is_err());
    }
    #[test]
    fn no_credentials_leak_and_errors_are_distinct() {
        let token = auth_header("test-key").unwrap();
        assert!(token.is_sensitive());
        assert!(!format!("{token:?}").contains("test-key"));
        assert!(auth_header("bad\nkey").is_err());
        let err = |code| {
            let raw = json!({"status":"error","code":code,"message":"key must never be shown"})
                .to_string();
            let e = response(raw.as_bytes()).unwrap_err();
            assert!(!e.to_string().contains("must never"));
            e
        };
        assert!(matches!(err(401), FeedError::Authentication(_)));
        assert!(matches!(err(403), FeedError::Forbidden(_)));
        assert!(matches!(err(404), FeedError::NoData(_)));
        assert!(matches!(err(429), FeedError::RateLimited(_)));
        assert!(matches!(err(503), FeedError::Unavailable(_)));
        assert!(response(b"bad gateway").is_err());
        assert!(response(br#"{"status":"ok","code":503}"#).is_err());
        assert!(matches!(
            interval(Timeframe::Seconds(15)),
            Err(FeedError::UnsupportedTimeframe(_))
        ));
    }
}

#[cfg(test)]
#[path = "stock_soak_tests.rs"]
mod soak;

#[cfg(test)]
#[path = "cross_quota_tests.rs"]
mod cross_quota_tests;
