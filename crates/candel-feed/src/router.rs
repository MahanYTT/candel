// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::{
    binance::BinanceFeed,
    coinbase::CoinbaseFeed,
    event::FeedError,
    search::{valid_exchange, valid_ticker, Query, SearchResults},
    stocks::StocksFeed,
    validated::as_of,
    SearchHit,
};
use candel_core::{Candle, Symbol, Timeframe};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    Stock,
    Etf,
    Crypto,
    Local,
}

impl AssetClass {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Stock => "STOCK",
            Self::Etf => "ETF",
            Self::Crypto => "CRYPTO",
            Self::Local => "LOCAL",
        }
    }
    pub fn is_equity(self) -> bool {
        matches!(self, Self::Stock | Self::Etf)
    }
}

#[derive(Debug, Clone)]
pub struct InstrumentInfo {
    pub symbol: Symbol,
    pub name: &'static str,
    pub asset_class: AssetClass,
}

#[derive(Debug, Clone)]
pub struct LoadedSeries {
    pub symbol: Symbol,
    pub asset_class: AssetClass,
    pub source_label: String,
    pub candles: Vec<Candle>,
    pub is_live_source: bool,
}

/// Navigation shortcuts only. Never used as a listing database or price source.
pub fn builtin_watchlist() -> Vec<InstrumentInfo> {
    use AssetClass::{Crypto, Etf, Stock};
    [
        ("NASDAQ", "NVDA", "NVIDIA Corp.", Stock),
        ("NASDAQ", "AAPL", "Apple Inc.", Stock),
        ("NASDAQ", "MSFT", "Microsoft Corp.", Stock),
        ("NASDAQ", "TSLA", "Tesla Inc.", Stock),
        ("NASDAQ", "AMZN", "Amazon.com Inc.", Stock),
        ("NASDAQ", "META", "Meta Platforms", Stock),
        ("NASDAQ", "GOOGL", "Alphabet Inc.", Stock),
        ("NASDAQ", "AMD", "AMD Inc.", Stock),
        ("NASDAQ", "PLTR", "Palantir Tech.", Stock),
        ("NASDAQ", "NFLX", "Netflix Inc.", Stock),
        ("NASDAQ", "COIN", "Coinbase Global", Stock),
        ("ARCX", "SPY", "SPDR S&P 500 ETF", Etf),
        ("NASDAQ", "QQQ", "Invesco QQQ ETF", Etf),
        ("BINANCE", "BTCUSDT", "Bitcoin / USDT", Crypto),
        ("BINANCE", "ETHUSDT", "Ethereum / USDT", Crypto),
        ("BINANCE", "SOLUSDT", "Solana / USDT", Crypto),
        ("BINANCE", "BNBUSDT", "BNB / USDT", Crypto),
        ("BINANCE", "XRPUSDT", "XRP / USDT", Crypto),
        ("BINANCE", "AVAXUSDT", "Avalanche / USDT", Crypto),
        ("BINANCE", "DOGEUSDT", "Dogecoin / USDT", Crypto),
        ("COINBASE", "BTC-USD", "Bitcoin / USD", Crypto),
        ("COINBASE", "ETH-USD", "Ethereum / USD", Crypto),
    ]
    .into_iter()
    .map(|(exchange, ticker, name, asset_class)| InstrumentInfo {
        symbol: Symbol::new(exchange, ticker),
        name,
        asset_class,
    })
    .collect()
}

/// A routing hint, not proof of listing. Never choose a crypto provider from
/// the suffix of a ticker already qualified to a stock exchange.
pub fn classify_symbol(symbol: &Symbol) -> AssetClass {
    match symbol.exchange.to_ascii_uppercase().as_str() {
        "LOCAL" => AssetClass::Local,
        "BINANCE" | "COINBASE" => AssetClass::Crypto,
        _ => builtin_watchlist()
            .into_iter()
            .find(|i| i.symbol == *symbol)
            .map(|i| i.asset_class)
            .unwrap_or(AssetClass::Stock),
    }
}

/// Pure capability check used by the desktop interval picker. It shares the
/// exact provider mapping used by the subsequent request, not a marketing list.
pub fn supports_timeframe(symbol: &Symbol, tf: Timeframe) -> bool {
    match classify_symbol(symbol) {
        AssetClass::Local => tf == Timeframe::Days(1),
        AssetClass::Stock | AssetClass::Etf => crate::stocks::interval(tf).is_ok(),
        AssetClass::Crypto if symbol.exchange.eq_ignore_ascii_case("COINBASE") => {
            CoinbaseFeed::granularity_secs(tf).is_ok()
        }
        AssetClass::Crypto => BinanceFeed::interval_str(tf).is_ok(),
    }
}

/// Parse an explicit venue and ticker or a known shortcut. This is not a
/// provider lookup. Use MarketRouter::search for all free-form input.
pub fn parse_user_symbol(raw: &str) -> Option<Symbol> {
    let query = Query::parse(raw).ok()?;
    let ticker = query.text.to_ascii_uppercase();
    if !valid_ticker(&ticker) {
        return None;
    }
    if let Some(ex) = query.exchange {
        // Crypto product identifiers are normalized by their venue contract.
        // On stock venues the trailing case can be part of the issued code
        // (e.g. Cboe Europe's 1AAPLm). Search may fold case; requests may not.
        let published = if matches!(ex.as_str(), "COINBASE" | "BINANCE") {
            ticker
        } else {
            query.text
        };
        return Some(Symbol::new(ex, published));
    }
    builtin_watchlist()
        .into_iter()
        .find(|i| i.symbol.ticker == ticker)
        .map(|i| i.symbol)
}

#[derive(Debug, Clone, Default)]
pub struct MarketRouter {
    pub binance: BinanceFeed,
    pub coinbase: CoinbaseFeed,
    pub stocks: StocksFeed,
    pub twse: crate::TwseFeed,
    pub twse_issuers: crate::TwseIssuerFeed,
}

impl MarketRouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Use a local SEC JSON or NasdaqTrader pipe-separated TXT file. No web request, credential or market-data entitlement.
    pub async fn load_listing_directory(&self, path: &std::path::Path) -> Result<usize, FeedError> {
        self.stocks.load_sec_directory(path).await
    }
    /// Atomically load one local SEC file, one official-format US file, or both
    /// complementary US files. No directory is replaced on parse failure.
    pub async fn load_listing_directories(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<usize, FeedError> {
        self.stocks.load_listing_directories(paths).await
    }
    /// Compatibility with existing users of the original SEC-only picker.
    pub async fn load_sec_directory(&self, path: &std::path::Path) -> Result<usize, FeedError> {
        self.load_listing_directory(path).await
    }

    /// Return to the live global directories after choosing a local index.
    pub async fn clear_local_directory(&self) -> bool {
        self.stocks.clear_local_directory().await
    }

    /// Browse a stable, ticker/MIC-sorted view of actual directory records.
    /// A page is local to the currently loaded snapshot; default navigation
    /// shortcuts are never mixed in as a substitute for missing listings.
    pub async fn browse_directory(
        &self,
        kind: crate::BrowseKind,
        page: usize,
        page_size: usize,
    ) -> Result<crate::DirectoryPage, FeedError> {
        if !(1..=100).contains(&page_size) {
            return Err(FeedError::InvalidQuery("choose 1 to 100 listings per page"));
        }
        self.query_directory("", kind, page, page_size).await
    }

    /// Page all matching stock/ETF listing identities without the 1,000-row
    /// typeahead window. No quote, credentials, or request per page. Blank
    /// input opens the unfiltered directory. Crypto is not part of this scope.
    pub async fn query_directory(
        &self,
        raw: &str,
        kind: crate::BrowseKind,
        page: usize,
        page_size: usize,
    ) -> Result<crate::DirectoryPage, FeedError> {
        if !(1..=100).contains(&page_size) {
            return Err(FeedError::InvalidQuery("choose 1 to 100 listings per page"));
        }
        let query = if raw.trim().is_empty() && raw.len() <= 256 {
            None
        } else {
            Some(Query::parse(raw)?)
        };
        self.combined_directory(query, kind, page, page_size).await
    }

    /// The official TWSE listed-company registry, including codes missing
    /// from commercial data. Not a complete exchange security master.
    pub async fn twse_issuer_directory(
        &self,
        raw: &str,
        kind: crate::BrowseKind,
        page: usize,
        size: usize,
    ) -> Result<crate::DirectoryPage, FeedError> {
        if !(1..=100).contains(&size) {
            return Err(FeedError::InvalidQuery("choose 1 to 100 listings per page"));
        }
        let q = if raw.trim().is_empty() && raw.len() <= 256 {
            None
        } else {
            Some(Query::parse(raw)?)
        };
        self.twse_issuers.page(q.as_ref(), kind, page, size).await
    }
    fn consult_twse(&self, q: Option<&Query>) -> bool {
        match q {
            Some(q) if q.exchange.is_some() => {
                matches!(q.exchange.as_deref(), Some("TWSE" | "XTAI"))
            }
            Some(q) => {
                (q.text.len() >= 4
                    && q.text.len() <= 6
                    && q.text.bytes().all(|c| c.is_ascii_digit()))
                    || q.text.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}'))
                    || (q.text.chars().count() >= 2 && self.twse_issuers.participated())
            }
            None => self.twse_issuers.participated(),
        }
    }

    async fn combined_directory(
        &self,
        q: Option<Query>,
        kind: crate::BrowseKind,
        page: usize,
        size: usize,
    ) -> Result<crate::DirectoryPage, FeedError> {
        use crate::{DirectorySource, DirectorySourceState};
        let primary = self
            .stocks
            .browse_directory(q.clone(), kind, page, size)
            .await;
        if !self.consult_twse(q.as_ref())
            || primary.as_ref().is_ok_and(|v| {
                v.sources
                    .iter()
                    .any(|s| s.state == DirectorySourceState::Imported)
            })
        {
            return primary;
        }
        // An existing exact, venue-qualified primary listing needs no second
        // source. The independently published official record remains available
        // in the explicitly selected issuer directory.
        if q.as_ref().is_some_and(|q| q.exchange.is_some())
            && primary.as_ref().is_ok_and(|p| p.total > 0)
        {
            return primary;
        }
        // Four-digit codes also exist on HKEX, JPX and other venues. Preserve
        // their results; the supplemental Taiwan lookup matches only the exact
        // reported original code (never numeric conversion or padding).
        let tq = if let Some(v) = q
            .as_ref()
            .filter(|v| v.exchange.is_none() && v.text.bytes().all(|b| b.is_ascii_digit()))
        {
            Some(Query::parse(&format!("XTAI:{}", v.text))?)
        } else {
            q.clone()
        };
        let extra = self.twse_issuers.supplement(tq.as_ref()).await;
        let unavailable = |id, label, err: String| DirectorySource {
            id,
            label,
            state: DirectorySourceState::Unavailable,
            retrieved_unix_ms: None,
            as_of_date: None,
            retry_at_unix_ms: None,
            raw_rows: None,
            identifiable_rows: None,
            warning: Some(err),
        };
        let note = |old: Option<String>, add: &str| {
            Some(old.map_or_else(|| add.to_owned(), |v| format!("{v} {add}")))
        };
        match (primary, extra) {
            (Ok(p), Ok(extra)) => {
                if extra.rows.is_empty() {
                    let mut p = p;
                    p.scope = "Twelve Data reference and Taiwan Stock Exchange issuer registry";
                    p.sources.extend(extra.sources);
                    p.stale |= p
                        .sources
                        .iter()
                        .any(|s| s.state == DirectorySourceState::Stale);
                    if let Some(w) = extra.warning {
                        p.warning = note(p.warning, &w);
                    }
                    return Ok(p);
                }
                self.stocks
                    .browse_with_supplement(q, kind, page, size, Some(extra))
                    .await
            }
            (Ok(mut p), Err(err)) => {
                let source = self.twse_issuers.unavailable_source(&err);
                if let Some(message) = &source.warning {
                    p.warning = note(p.warning, message);
                }
                p.sources.push(source);
                p.partial = true;
                Ok(p)
            }
            (Err(err), Ok(_)) => {
                let mut p = self
                    .twse_issuers
                    .page(tq.as_ref(), kind, page, size)
                    .await?;
                let message=format!("Only the official Taiwan issuer registry was available. Commercial reference data did not load: {err}");
                for (id, label) in [
                    ("stocks", "Twelve Data stock directory"),
                    ("etf", "Twelve Data ETF directory"),
                ] {
                    p.sources.push(unavailable(
                        id,
                        label,
                        "No usable combined commercial reference response.".into(),
                    ));
                }
                p.partial = true;
                p.warning = note(p.warning, &message);
                Ok(p)
            }
            (Err(err), Err(_)) => Err(err),
        }
    }

    /// Compatibility wrapper; prefer discover for a snapshot with scope, truncation,
    /// partial-service and stale-data notices, including on an empty result.
    pub async fn search(&self, raw: &str, limit: usize) -> Result<Vec<SearchHit>, FeedError> {
        if limit == 0 {
            return Err(FeedError::InvalidQuery("choose a positive result limit"));
        }
        let mut result = self.discover(raw).await?;
        result.hits.truncate(limit);
        Ok(result.hits)
    }

    /// Match across complete provider stock and ETF directories. Exchange and
    /// ticker identify a listing; an issuer name is never a universal ticker.
    pub async fn discover(&self, raw: &str) -> Result<SearchResults, FeedError> {
        let query = Query::parse(raw)?;
        if let Some(symbol) =
            parse_user_symbol(raw).filter(|s| classify_symbol(s) == AssetClass::Crypto)
        {
            let (attempt, scope) = if symbol.exchange == "COINBASE" {
                (
                    self.coinbase.lookup_product(&symbol.ticker).await,
                    "Coinbase products",
                )
            } else {
                (
                    self.binance.lookup_pair(&symbol.ticker).await,
                    "Binance spot pairs",
                )
            };
            let hits = match attempt {
                Ok(hit) => vec![hit],
                Err(FeedError::NoData(_)) => Vec::new(),
                Err(err) => return Err(err),
            };
            return Ok(SearchResults {
                indexed: hits.len(),
                source_rows: hits.len(),
                hits,
                scope,
                truncated: false,
                warning: None,
            });
        }
        if query
            .exchange
            .as_deref()
            .is_some_and(|ex| matches!(ex, "BINANCE" | "COINBASE" | "LOCAL"))
        {
            return Err(FeedError::InvalidQuery(
                "enter an exact trading pair on its venue",
            ));
        }
        if self.consult_twse(Some(&query)) {
            let p = self
                .combined_directory(Some(query.clone()), crate::BrowseKind::All, 0, 100)
                .await?;
            let fingerprint = |p: &crate::DirectoryPage| {
                p.sources
                    .iter()
                    .map(|s| (s.id, s.state, s.retrieved_unix_ms, s.as_of_date.clone()))
                    .collect::<Vec<_>>()
            };
            let source_key = fingerprint(&p);
            let take = p.total.min(crate::search::MAX_MATCHES);
            let mut truncated = p.total > take;
            let mut warning = p.warning;
            let mut hits = p.hits;
            for page in 1..take.div_ceil(100) {
                let next = self
                    .combined_directory(Some(query.clone()), crate::BrowseKind::All, page, 100)
                    .await?;
                if fingerprint(&next) != source_key || next.total != p.total {
                    truncated = true;
                    warning=Some("The reference snapshot changed while searching. Repeat the query for a consistent result.".into());
                    break;
                }
                hits.extend(next.hits);
            }
            hits.truncate(take);
            return Ok(SearchResults {
                indexed: p.sources.iter().filter_map(|s| s.identifiable_rows).sum(),
                source_rows: p.sources.iter().filter_map(|s| s.raw_rows).sum(),
                hits,
                scope: p.scope,
                truncated,
                warning,
            });
        }
        self.stocks.discover(query).await
    }

    /// Override the stock data key in memory only. None forgets/turns off stock
    /// credentials for this process (also disables an environment key).
    pub fn set_stock_key(&self, value: Option<&str>) -> Result<(), FeedError> {
        self.stocks.set_session_key(value)
    }

    pub fn use_environment_stock_key(&self) {
        self.stocks.use_environment_key();
    }
    pub fn stock_key_source(&self) -> Result<crate::StockKeySource, FeedError> {
        self.stocks.key_source()
    }

    /// One explicitly requested, venue-qualified daily quote. Never use a candle
    /// close, another listing or an unrelated venue to fill a missing result.
    pub async fn fetch_stock_quote(&self, hit: &SearchHit) -> Result<crate::StockQuote, FeedError> {
        if !classify_symbol(&hit.symbol).is_equity() {
            return Err(FeedError::InvalidQuery(
                "choose an equity or ETF listing for a session quote",
            ));
        }
        self.stocks.quote(hit).await
    }

    /// Optional source: all unambiguous named, dated entries on the official
    /// publication. No commercial ticker coverage, exchange status or units inferred.
    pub async fn twse_published_directory(
        &self,
    ) -> Result<crate::TwsePublishedDirectory, FeedError> {
        self.twse.published_directory().await
    }

    /// Optional dedicated verification. No call to this service from ordinary
    /// search, stock history, quotes or authenticated account workflows.
    pub async fn fetch_twse_close_via_openfigi(
        &self,
        symbol: &Symbol,
    ) -> Result<crate::OpenFigiTwseClose, FeedError> {
        self.twse.fetch_close_via_openfigi(symbol).await
    }

    /// Optional source selected by the user. An official, latest-published TWSE
    /// close is not an entitlement to Twelve Data history or a live quote.
    pub async fn fetch_twse_close(
        &self,
        hit: &SearchHit,
    ) -> Result<crate::PublishedClose, FeedError> {
        self.twse
            .fetch_close_with_ref(hit, Some(&self.stocks.twse_reference))
            .await
    }

    /// One request for selected equity history. If a volume was not published,
    /// return the specific price-only data instead of a zero-filled Candle.
    pub async fn fetch_listing_history(
        &self,
        hit: &SearchHit,
        tf: Timeframe,
        limit: usize,
    ) -> Result<crate::ListingHistory, FeedError> {
        if classify_symbol(&hit.symbol).is_equity() {
            self.stocks
                .observed_history(&hit.symbol, Some(hit), tf, limit)
                .await?
                .into_listing()
        } else {
            self.fetch_listing(hit, tf, limit)
                .await
                .map(crate::ListingHistory::Ohlcv)
        }
    }

    pub async fn fetch_listing(
        &self,
        hit: &SearchHit,
        tf: Timeframe,
        limit: usize,
    ) -> Result<LoadedSeries, FeedError> {
        match classify_symbol(&hit.symbol) {
            AssetClass::Stock | AssetClass::Etf => {
                self.stocks.history(&hit.symbol, Some(hit), tf, limit).await
            }
            AssetClass::Crypto => self.crypto_history(&hit.symbol, Some(hit), tf, limit).await,
            AssetClass::Local => Err(FeedError::InvalidQuery(
                "reopen the selected CSV for local history",
            )),
        }
    }

    async fn crypto_history(
        &self,
        symbol: &Symbol,
        hit: Option<&SearchHit>,
        tf: Timeframe,
        limit: usize,
    ) -> Result<LoadedSeries, FeedError> {
        if !(1..=5000).contains(&limit) {
            return Err(FeedError::InvalidQuery("choose 1 to 5000 intervals"));
        }
        if !supports_timeframe(symbol, tf) {
            return Err(FeedError::UnsupportedTimeframe(tf.label()));
        }
        let coinbase = symbol.exchange.eq_ignore_ascii_case("COINBASE");
        let (source, verified) = if coinbase {
            (
                "Coinbase",
                self.coinbase.lookup_product(&symbol.ticker).await?,
            )
        } else if symbol.exchange.eq_ignore_ascii_case("BINANCE") {
            ("Binance", self.binance.lookup_pair(&symbol.ticker).await?)
        } else {
            return Err(FeedError::InvalidQuery("choose a supported spot venue"));
        };
        let unit = verified_crypto_unit(symbol, hit, &verified, source)?;
        let bars = if coinbase {
            self.coinbase
                .fetch_windowed_candles(&symbol.ticker, tf, limit)
                .await?
        } else {
            self.binance
                .fetch_historical_klines(&symbol.ticker, tf, limit)
                .await?
        };
        Ok(LoadedSeries{symbol:verified.symbol.clone(),asset_class:AssetClass::Crypto,
           source_label:format!("{source} | {} | quote unit {} | {} | {} observed bars (up to {} requested), snapshot",
               verified.symbol.ticker,unit,as_of(&bars,false)?,bars.len(),limit),candles:bars,is_live_source:false})
    }

    pub async fn fetch_candles(
        &self,
        symbol: &Symbol,
        tf: Timeframe,
        limit: usize,
    ) -> Result<LoadedSeries, FeedError> {
        if limit == 0 || !valid_ticker(&symbol.ticker) || !valid_exchange(&symbol.exchange) {
            return Err(FeedError::InvalidQuery(
                "select a valid listing and positive history length",
            ));
        }
        let class = classify_symbol(symbol);
        match class {
            AssetClass::Stock | AssetClass::Etf => {
                self.stocks.history(symbol, None, tf, limit).await
            }
            AssetClass::Local => Err(FeedError::InvalidQuery(
                "reopen the selected CSV for local history",
            )),
            AssetClass::Crypto => self.crypto_history(symbol, None, tf, limit).await,
        }
    }
}
/// Quotes use the denomination verified by the venue, not the selected row's
/// cached/local display string. Every caller, including ticker-only APIs, must
/// see the same verified exchange product and units.
fn verified_crypto_unit<'a>(
    symbol: &Symbol,
    selection: Option<&SearchHit>,
    verified: &'a SearchHit,
    source: &'static str,
) -> Result<&'a str, FeedError> {
    let unit = verified
        .currency
        .as_deref()
        .filter(|c| !c.is_empty())
        .ok_or(FeedError::IdentityMismatch(source))?;
    if verified.symbol != *symbol
        || verified.kind != "Spot"
        || !verified
            .exchange_name
            .eq_ignore_ascii_case(&symbol.exchange)
        || selection.is_some_and(|s| {
            s.symbol != *symbol
                || s.kind != "Spot"
                || !s
                    .exchange_name
                    .eq_ignore_ascii_case(&verified.exchange_name)
                || s.currency.as_deref() != Some(unit)
        })
    {
        return Err(FeedError::IdentityMismatch(source));
    }
    Ok(unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_history_never_borrows_a_currency_kind_or_venue_from_a_stored_pin() {
        let q = SearchHit {
            reference_provider: Some(crate::ReferenceProvider::Coinbase),
            symbol: Symbol::new("COINBASE", "BTC-USD"),
            name: "Bitcoin / USD".to_owned(),
            exchange_name: "COINBASE".to_owned(),
            currency: Some("USD".to_owned()),
            kind: "Spot".to_owned(),
            source: "Coinbase".to_owned(),
        };
        assert_eq!(
            verified_crypto_unit(&q.symbol, Some(&q), &q, "Coinbase").unwrap(),
            "USD"
        );
        for (u, v, k) in [
            (Some("JPY"), "COINBASE", "Spot"),
            (None, "COINBASE", "Spot"),
            (Some("USD"), "BINANCE", "Spot"),
            (Some("USD"), "COINBASE", "Future"),
        ] {
            let mut selected = q.clone();
            selected.currency = u.map(str::to_owned);
            selected.exchange_name = v.to_owned();
            selected.kind = k.to_owned();
            assert!(matches!(
                verified_crypto_unit(&q.symbol, Some(&selected), &q, "Coinbase"),
                Err(FeedError::IdentityMismatch("Coinbase"))
            ));
        }
    }
    #[test]
    fn native_timeframe_picker_matches_provider_contracts() {
        let td = Symbol::new("XTSE", "EXM");
        let cb = Symbol::new("COINBASE", "BTC-USD");
        let bn = Symbol::new("BINANCE", "BTCUSDT");
        let file = Symbol::new("LOCAL", "daily");
        assert!(supports_timeframe(&td, Timeframe::Minutes(45)));
        assert!(!supports_timeframe(&td, Timeframe::Seconds(1)));
        assert!(supports_timeframe(&cb, Timeframe::Hours(6)));
        assert!(!supports_timeframe(&cb, Timeframe::Hours(4)));
        assert!(supports_timeframe(&bn, Timeframe::Hours(8)));
        assert!(supports_timeframe(&bn, Timeframe::Days(3)));
        assert!(supports_timeframe(&file, Timeframe::Days(1)));
        assert!(!supports_timeframe(&file, Timeframe::Months(1)));
    }
    #[test]
    fn unknown_text_is_not_a_nasdaq_listing_or_crypto_shortcut() {
        for value in [
            "spacex",
            "Imaginary shop",
            "NY:",
            "bad:venue:ticker",
            "http://x",
            "AAPL?x=1",
            "FAKEUSDT",
        ] {
            assert!(parse_user_symbol(value).is_none());
        }
        assert_eq!(
            parse_user_symbol("nvda").unwrap(),
            Symbol::new("NASDAQ", "NVDA")
        );
        assert_eq!(
            parse_user_symbol("NYSE:BRK-B").unwrap(),
            Symbol::new("NYSE", "BRK-B")
        );
        assert_eq!(
            parse_user_symbol("bcxe:1AAPLm"),
            Some(Symbol::new("BCXE", "1AAPLm"))
        );
        assert_eq!(
            parse_user_symbol("coinbase:btc-usd"),
            Some(Symbol::new("COINBASE", "BTC-USD"))
        );
        assert_eq!(
            classify_symbol(&Symbol::new("NASDAQ", "USDC")),
            AssetClass::Stock
        );
        assert_eq!(
            classify_symbol(&parse_user_symbol("spy").unwrap()),
            AssetClass::Etf
        );
        assert_eq!(
            classify_symbol(&parse_user_symbol("btcusdt").unwrap()),
            AssetClass::Crypto
        );
    }
}
