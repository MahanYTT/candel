// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! A complete, local index of the provider's public stock and ETF catalogs.
//! The fuzzy HTTP search API returns at most 120 ranked rows; filtering that
//! window by exchange can make perfectly valid overseas listings disappear.

use crate::search::{page_range, BrowseKind, DirectoryPage};
use crate::{
    search::{
        clean_optional, currency_code, equity_kind, fold, ticker_key, valid_exchange, valid_mic,
        valid_ticker, Query, SearchHit, SearchResults, MAX_MATCHES,
    },
    validated::malformed,
    FeedError,
};
use candel_core::Symbol;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Book {
    Stocks,
    Etfs,
}
impl Book {
    pub fn id(self) -> &'static str {
        match self {
            Self::Stocks => "stocks",
            Self::Etfs => "etf",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Stocks => "Twelve Data stock directory",
            Self::Etfs => "Twelve Data ETF directory",
        }
    }
    pub fn url(self) -> &'static str {
        match self {
            Self::Stocks => "https://api.twelvedata.com/stocks?format=CSV",
            Self::Etfs => "https://api.twelvedata.com/etf?format=CSV",
        }
    }
    pub fn cache_name(self) -> &'static str {
        match self {
            Self::Stocks => "stocks-v1.cache",
            Self::Etfs => "etfs-v1.cache",
        }
    }
    pub fn max_bytes(self) -> usize {
        match self {
            Self::Stocks => 48 * 1024 * 1024,
            Self::Etfs => 24 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Span {
    start: u32,
    len: u32,
}
impl Span {
    fn append(text: &mut String, v: &str) -> Self {
        // Input limits (<48MiB) and <=4 copies per field keep each arena below u32::MAX.
        let span = Self {
            start: text.len() as u32,
            len: v.len() as u32,
        };
        text.push_str(v);
        span
    }
    fn get(self, text: &str) -> &str {
        &text[self.start as usize..(self.start + self.len) as usize]
    }
}
#[derive(Debug)]
struct Row {
    ticker: Span,
    key: Span,
    name: Span,
    folded: Span,
    market: u16,
}
#[derive(Debug, PartialEq, Eq)]
struct Market {
    venue: String,
    mic: String,
    currency: String,
    country: String,
    kind: String,
}
#[derive(Debug)]
struct Unidentified {
    etf: bool,
    symbol: String,
    name: String,
    venue: String,
    mic: String,
}

#[derive(Debug)]
pub(crate) struct Catalog {
    pub book: Book,
    pub fetched: SystemTime,
    pub received: usize,
    text: String,
    rows: Vec<Row>,
    markets: Vec<Market>,
    unidentified: Vec<Unidentified>,
}

fn stamp(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(time)
        .format("%Y-%m-%d %H:%M UTC")
        .to_string()
}

impl Catalog {
    pub fn parse(book: Book, raw: &[u8], fetched: SystemTime) -> Result<Self, FeedError> {
        if raw.len() > book.max_bytes() {
            return Err(malformed("directory exceeds size limit"));
        }
        let mut reader = csv::ReaderBuilder::new().delimiter(b';').from_reader(raw);
        let headers = reader
            .headers()
            .map_err(|_| malformed("invalid listing directory header"))?;
        let col = |name: &str| {
            headers
                .iter()
                .position(|v| v == name)
                .ok_or_else(|| malformed("unknown listing directory schema"))
        };
        let (symbol, name, currency, venue, mic, country) = (
            col("symbol")?,
            col("name")?,
            col("currency")?,
            col("exchange")?,
            col("mic_code")?,
            col("country")?,
        );
        let kind = if book == Book::Stocks {
            Some(col("type")?)
        } else {
            None
        };
        // One contiguous string arena; each row references five fixed-size
        // fields instead of retaining many allocated Strings per listing.
        let mut result = Self {
            book,
            fetched,
            received: 0,
            text: String::with_capacity(raw.len()),
            rows: Vec::with_capacity(raw.len() / 96),
            markets: Vec::new(),
            unidentified: Vec::new(),
        };
        // StringRecord buffers are reused; the small market table owns its keys.
        let mut market_ids: HashMap<String, u16> = HashMap::new();
        let mut market_key = String::new();
        let mut record = csv::StringRecord::new();
        while reader
            .read_record(&mut record)
            .map_err(|_| malformed("invalid listing directory row"))?
        {
            result.received += 1;
            if result.received > 650_000 || record.as_slice().len() > 8192 {
                return Err(malformed("listing directory row limit exceeded"));
            }
            let (ticker, name, currency, venue, mic, country) = (
                &record[symbol],
                &record[name],
                &record[currency],
                &record[venue],
                &record[mic],
                &record[country],
            );
            let kind = kind.map_or("ETF", |col| &record[col]);
            // Warrants, notes, rights, derivatives and tokens are not shares
            // in the issuer. Do not rank or load them as stocks.
            if !equity_kind(kind) {
                continue;
            }
            if !valid_ticker(ticker)
                || !clean_optional(name)
                || !valid_exchange(venue)
                || !valid_mic(mic)
                || !currency_code(currency)
            {
                // Report potential matches with unsafe identity; do not make a
                // fictional venue/currency/name to fill gaps in the source.
                if result.unidentified.len() >= 32_768 {
                    return Err(malformed("too many unidentifiable directory entries"));
                }
                if clean_optional(ticker)
                    && clean_optional(name)
                    && clean_optional(venue)
                    && clean_optional(mic)
                {
                    result.unidentified.push(Unidentified {
                        etf: kind == "ETF",
                        symbol: ticker.to_owned(),
                        name: fold(name),
                        venue: venue.to_owned(),
                        mic: mic.to_owned(),
                    });
                }
                continue;
            }
            // Country is descriptive, not part of instrument identity.
            let country = if clean_optional(country) { country } else { "" };
            market_key.clear();
            for cell in [venue, mic, currency, country, kind] {
                market_key.push_str(cell);
                market_key.push('\u{1f}');
            }
            let market = if let Some(&v) = market_ids.get(&market_key) {
                v
            } else {
                let v = u16::try_from(result.markets.len())
                    .map_err(|_| malformed("too many distinct market identities"))?;
                result.markets.push(Market {
                    venue: venue.to_owned(),
                    mic: mic.to_owned(),
                    currency: currency.to_owned(),
                    country: country.to_owned(),
                    kind: kind.to_owned(),
                });
                market_ids.insert(market_key.clone(), v);
                v
            };
            let ticker_span = Span::append(&mut result.text, ticker);
            let name_span = Span::append(&mut result.text, name);
            let key = Span::append(&mut result.text, &ticker_key(ticker));
            let folded = Span::append(&mut result.text, &fold(name));
            result.rows.push(Row {
                ticker: ticker_span,
                name: name_span,
                key,
                folded,
                market,
            });
        }
        if result.rows.is_empty() {
            return Err(malformed(
                "directory contains no identifiable stock or ETF records",
            ));
        }
        // A venue-qualified ticker need only inspect its equal-key range.
        // Alias punctuation changes the search key, never the listing ID.
        let arena = &result.text;
        result
            .rows
            .sort_by(|a, b| a.key.get(arena).cmp(b.key.get(arena)));
        result.text.shrink_to_fit();
        result.rows.shrink_to_fit();
        Ok(result)
    }
    pub fn hit_count(&self) -> usize {
        self.rows.len()
    }
    fn add_matches<'a>(&'a self, query: &Query, hits: &mut Vec<Match<'a>>) -> usize {
        let candidates = if let Some(key) = query.exact_key() {
            let from = self.rows.partition_point(|r| r.key.get(&self.text) < key);
            let count = self.rows[from..].partition_point(|r| r.key.get(&self.text) == key);
            &self.rows[from..from + count]
        } else {
            self.rows.as_slice()
        };
        for row in candidates {
            let market = &self.markets[row.market as usize];
            if !query.matches_exchange(&market.venue, &market.mic) {
                continue;
            }
            let ticker = row.ticker.get(&self.text);
            if let Some(rank) =
                query.score(ticker, row.key.get(&self.text), row.folded.get(&self.text))
            {
                hits.push(Match {
                    rank,
                    ticker,
                    name: row.name.get(&self.text),
                    market,
                    catalog: self,
                });
            }
        }
        self.unidentified_matches(query)
    }
    fn missing_venue_spelling(&self, q: &Query) -> bool {
        q.exchange.is_some()
            && self.unidentified.iter().any(|r| {
                r.symbol.eq_ignore_ascii_case(&q.text)
                    && !valid_mic(&r.mic)
                    && (r.venue.is_empty() || q.matches_exchange(&r.venue, ""))
            })
    }
    fn unidentified_matches(&self, query: &Query) -> usize {
        self.unidentified
            .iter()
            .filter(|row| {
                // An unqualified match might be this row, but a missing MIC or
                // currency never turns it into a selectable listing.
                query.matches_exchange(&row.venue, &row.mic)
                    && query
                        .score(&row.symbol, &ticker_key(&row.symbol), &row.name)
                        .is_some()
            })
            .count()
    }
}

#[derive(Clone, Copy)]
struct Match<'a> {
    rank: u8,
    ticker: &'a str,
    name: &'a str,
    market: &'a Market,
    catalog: &'a Catalog,
}

// Indexed before any search so matching only one of two conflicting issuer
// names cannot silently restore a quarantined instrument.
type Conflicts = HashMap<String, HashSet<String>>;

const NZX_CLASS_NOTE: &str = "NZX: the instrument type is the provider's label, not a verified equity classification. Check the original code on the NZX Main Board https://www.nzx.com/markets/NZSX and Debt Market https://www.nzx.com/markets/NZDX before treating it as a stock. No exchange membership or price access is implied.";
fn nzx_note(notes: &mut Vec<String>) {
    if !notes
        .iter()
        .any(|n| n.contains("https://www.nzx.com/markets/NZSX"))
    {
        notes.push(NZX_CLASS_NOTE.to_owned());
    }
}

// An outside provider can assign a Taipei Exchange stock to the separately
// operated Taiwan Stock Exchange. Preserve the observed vendor row; never use
// it as an official identity or silently replace one exchange's market data.
use crate::TPEX_DATASET_URL as TPEX_DATASET;
fn tpex_note(notes: &mut Vec<String>, q: Option<&Query>, conflicts_on_page: bool) {
    if notes.iter().any(|s| s.contains(TPEX_DATASET)) {
        return;
    }
    let code = q.and_then(|query| {
        let venue = query.exchange.as_deref()?;
        (matches!(venue, "ROCO" | "TPEX" | "XTAI" | "TWSE")
            && (1..=24).contains(&query.text.len())
            && query.text.bytes().all(|c| c.is_ascii_alphanumeric()))
        .then_some((venue, query.text.as_str()))
    });
    if let Some((venue, literal)) = code {
        let spelling = literal.to_ascii_uppercase();
        let ticker = spelling.as_str();
        if matches!(venue, "ROCO" | "TPEX") {
            if let (Some(row), Some(date)) =
                (crate::tpex_published_row(ticker), crate::tpex_report_date())
            {
                notes.push(format!("Taipei Exchange ({date}) published ROCO:{ticker}, {}. Open /reports/tpex/?q={ticker} for that dated row. A commercial-provider XTAI:{ticker} is not that listing. No live price or security class is inferred. Official dataset: {TPEX_DATASET}", row.name));
            } else if crate::tpex_complete_code(ticker) {
                notes.push(format!("The complete dated Taipei Exchange source includes ROCO:{ticker}. Open /reports/tpex/?scope=all&q={ticker} for its original published row. An XTAI vendor result is not this listing. No live price, quote currency or security class is inferred. Official dataset: {TPEX_DATASET}"));
            } else {
                notes.push(format!("No ROCO:{ticker} code is confirmed by the bundled Taipei Exchange edition. Check the original code against {TPEX_DATASET}; absence is not evidence that the listing does not exist."));
            }
            return;
        }
        if crate::tpex_venue_conflict(venue, ticker) {
            let scope = if crate::tpex_published_row(ticker).is_some() {
                ""
            } else {
                "scope=all&"
            };
            let status = if conflicts_on_page {
                "The visible XTAI vendor row conflicts and is reference only."
            } else {
                "No XTAI vendor listing is established by this search."
            };
            notes.push(format!("Venue conflict: the separate dated Taipei Exchange report includes ROCO:{ticker}, not a same-session TWSE listing. {status} For the original observation open /reports/tpex/?{scope}q={ticker}. Official dataset: {TPEX_DATASET}"));
            return;
        }
    }
    if conflicts_on_page {
        notes.push(format!("Some provider XTAI identities conflict with the separate dated Taipei Exchange (ROCO) report. They are reference only, not verified Taiwan Stock Exchange listings. Official dataset: {TPEX_DATASET}"));
    }
}

fn search_catalogs(
    books: &[&Catalog],
    query: &Query,
    notices: Vec<String>,
    conflicts: &Conflicts,
    limit: Option<usize>,
) -> SearchResults {
    let scope = if books.len() == 2 {
        "Twelve Data stock and ETF directories"
    } else {
        books[0].book.label()
    };
    let mut warnings = notices;
    let collect = |q: &Query| {
        let mut found = Vec::new();
        let mut hidden = books
            .iter()
            .map(|b| b.add_matches(q, &mut found))
            .sum::<usize>();
        // An explicitly requested literal always wins over a punctuation
        // alias, even when that literal itself is unsafe to select.
        if q.exact_input() && found.iter().any(|m| m.rank == 0) {
            found.retain(|m| m.rank == 0);
        }
        if !conflicts.is_empty() {
            let before = found.len();
            found.retain(|m| {
                !conflicts
                    .get(&m.market.mic)
                    .is_some_and(|s| s.contains(m.ticker))
            });
            hidden += before - found.len();
        }
        (found, hidden)
    };
    let (mut hits, mut unknown) = collect(query);
    if query.exact_input() && !hits.is_empty() && hits.iter().all(|m| m.rank == 1) {
        let spelling = hits[0].ticker;
        if unknown != 0 || hits.iter().any(|m| m.ticker != spelling) {
            hits.clear();
            warnings.push("The requested ticker punctuation is ambiguous. Search the exact spelling from the source.".into());
        } else {
            warnings.push(format!(
                "The source writes {} as {spelling}. The listing keeps its source spelling.",
                query.text
            ));
        }
    }
    if hits.is_empty() && unknown == 0 {
        let mut groups = Vec::new();
        let mut unresolved = 0;
        for spelling in query.hk_candidates() {
            if let Ok(q) = Query::parse(&format!("XHKG:{spelling}")) {
                let (alternates, hidden) = collect(&q);
                unresolved += hidden;
                if !alternates.is_empty() {
                    groups.push((spelling, alternates));
                }
            }
        }
        if groups.len() == 1 && unresolved == 0 && books.len() == 2 {
            let (spelling, matches) = groups.pop().unwrap();
            warnings.push(format!("HKEX code {} is written {spelling} in this directory. The listing keeps its source spelling.", query.text));
            hits = matches;
        } else if groups.len() > 1 || unresolved > 0 {
            warnings.push("This HKEX code has ambiguous zero-padded spellings. Search the exact code as written by the source.".into());
            unknown += unresolved;
        } else if let Some((spelling, _)) = groups.first() {
            warnings.push(format!("Only part of the directory is available. To inspect the separately confirmed spelling, search XHKG:{spelling}."));
        }
    }
    if let Some((segment, reported, narrower)) = query.segment {
        if narrower && hits.is_empty() {
            if let Ok(q) = Query::parse(&format!("{reported}:{}", query.text)) {
                if !collect(&q).0.is_empty() {
                    warnings.push(format!("The source reports {reported}:{}, but does not confirm {segment}. Search that exact reported listing separately.", query.text));
                }
            }
        } else if !narrower && !hits.is_empty() {
            warnings.push(format!("These records use the source's {reported} venue. Its data does not independently confirm the {segment} segment."));
        }
    }
    if books.iter().any(|b| b.missing_venue_spelling(query)) {
        warnings.push("A provider record has this ticker but no verified venue. It cannot confirm this exchange or a price. Check a primary exchange directory separately.".into());
    }
    if hits.is_empty() && query.unmatched_literal() {
        warnings.push("No exact source ticker matches this dotted spelling. For an unrecognized exchange suffix, use MIC:TICKER or search by company name.".into());
    }
    if query
        .exchange
        .as_deref()
        .is_some_and(|x| matches!(x, "XNZE" | "NZX"))
        || hits.iter().any(|r| r.market.mic == "XNZE")
    {
        if hits.is_empty() {
            warnings.push(format!(
                "This provider did not confirm XNZE:{}; that is not proof the listing is absent.",
                query.text
            ));
        }
        nzx_note(&mut warnings);
    }
    tpex_note(
        &mut warnings,
        Some(query),
        hits.iter()
            .any(|r| crate::tpex_venue_conflict(&r.market.mic, r.ticker)),
    );
    // Keep distinct cross-listings. If a provider ever supplies incompatible
    // currency/name/type for one exact MIC+ticker, don't pick the first one.
    hits.sort_unstable_by(|a, b| {
        ci_cmp(&a.market.mic, &b.market.mic).then_with(|| ci_cmp(a.ticker, b.ticker))
    });
    let mut unique = Vec::with_capacity(hits.len());
    for group in hits.chunk_by(|a, b| {
        a.market.mic.eq_ignore_ascii_case(&b.market.mic) && a.ticker.eq_ignore_ascii_case(b.ticker)
    }) {
        let first = group[0];
        if group.iter().any(|other| {
            other.market != first.market || other.name != first.name || other.ticker != first.ticker
        }) {
            unknown += 1;
            continue;
        }
        unique.push(first);
    }
    let by_rank = |a: &Match<'_>, b: &Match<'_>| -> Ordering {
        a.rank
            .cmp(&b.rank)
            .then_with(|| a.ticker.cmp(b.ticker))
            .then_with(|| a.market.mic.cmp(&b.market.mic))
    };
    let truncated = limit.is_some_and(|max| unique.len() > max);
    if let Some(max) = limit.filter(|_| truncated) {
        unique.select_nth_unstable_by(max, by_rank);
        unique.truncate(max);
    }
    unique.sort_unstable_by(by_rank);
    if unknown != 0 {
        warnings.push(format!("{unknown} matching record(s) had incomplete or conflicting identity and cannot be selected."));
    }
    let dates = books
        .iter()
        .map(|b| (b.book, stamp(b.fetched)))
        .collect::<Vec<_>>();
    let hits = unique
        .into_iter()
        .map(|m| {
            let date = dates
                .iter()
                .find(|(k, _)| *k == m.catalog.book)
                .map(|(_, s)| s.as_str())
                .unwrap_or_default();
            m.to_hit(date)
        })
        .collect();
    SearchResults {
        indexed: books.iter().map(|b| b.hit_count()).sum(),
        source_rows: books.iter().map(|b| b.received).sum(),
        hits,
        scope,
        truncated,
        warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
    }
}

// Paging materializes a compact sorted row order once per pair of directory
// snapshots. A tab change, back or next page clones at most 100 listings, not
// all 270k+ records, and never requires a directory re-download.
#[derive(Clone, Copy, Debug)]
struct RowId(u32);
impl RowId {
    fn new(book: usize, row: usize) -> Self {
        debug_assert!(book <= 1 && row < 1 << 30);
        Self(((book as u32) << 31) | (row as u32))
    }
    fn loc(self) -> (usize, usize) {
        ((self.0 >> 31) as usize, (self.0 & 0x7fff_ffff) as usize)
    }
}
#[derive(Debug)]
pub(crate) struct BrowseIndex {
    books: Vec<std::sync::Arc<Catalog>>,
    all: Vec<RowId>,
    stocks: Vec<RowId>,
    etfs: Vec<RowId>,
    incomplete_stock: usize,
    incomplete_etf: usize,
    conflicts: Conflicts,
    conflict_rows: Vec<RowId>,
    last_query: std::sync::Mutex<Option<(Query, std::sync::Arc<QueryOrder>)>>,
}

#[derive(Debug, Default)]
struct QueryOrder {
    all: Vec<RowId>,
    stocks: Vec<RowId>,
    etfs: Vec<RowId>,
    notices: Vec<String>,
}
impl QueryOrder {
    fn push(&mut self, id: RowId, is_etf: bool) {
        self.all.push(id);
        if is_etf {
            self.etfs.push(id);
        } else {
            self.stocks.push(id);
        }
    }
    fn for_kind(&self, kind: BrowseKind) -> &[RowId] {
        match kind {
            BrowseKind::All => &self.all,
            BrowseKind::Stocks => &self.stocks,
            BrowseKind::Etfs => &self.etfs,
        }
    }
}
fn ci_cmp(a: &str, b: &str) -> Ordering {
    if a == b {
        Ordering::Equal
    } else {
        a.bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(b.bytes().map(|b| b.to_ascii_lowercase()))
    }
}
fn entry(books: &[std::sync::Arc<Catalog>], id: RowId) -> Match<'_> {
    let (b, i) = id.loc();
    let cat = &books[b];
    let row = &cat.rows[i];
    Match {
        rank: 0,
        ticker: row.ticker.get(&cat.text),
        name: row.name.get(&cat.text),
        market: &cat.markets[row.market as usize],
        catalog: cat,
    }
}
impl BrowseIndex {
    pub fn for_books(&self, books: &[std::sync::Arc<Catalog>]) -> bool {
        books.len() == self.books.len()
            && books
                .iter()
                .zip(&self.books)
                .all(|(a, b)| std::sync::Arc::ptr_eq(a, b))
    }
    pub fn build(books: Vec<std::sync::Arc<Catalog>>) -> Self {
        let mut order = Vec::with_capacity(books.iter().map(|b| b.hit_count()).sum());
        let mut incomplete_stock = 0;
        let mut incomplete_etf = 0;
        for (i, b) in books.iter().enumerate() {
            order.extend((0..b.rows.len()).map(|r| RowId::new(i, r)));
            incomplete_etf += b.unidentified.iter().filter(|u| u.etf).count();
            incomplete_stock += b.unidentified.iter().filter(|u| !u.etf).count();
        }
        let cmp = |left: RowId, right: RowId| {
            let a = entry(&books, left);
            let b = entry(&books, right);
            ci_cmp(a.ticker, b.ticker).then_with(|| ci_cmp(&a.market.mic, &b.market.mic))
        };
        order.sort_unstable_by(|a, b| cmp(*a, *b));
        let mut all = Vec::with_capacity(order.len());
        let mut stocks = Vec::new();
        let mut etfs = Vec::new();
        let mut conflicts = Conflicts::new();
        let mut conflict_rows = Vec::new();
        for group in order.chunk_by(|a, b| cmp(*a, *b) == Ordering::Equal) {
            let first = entry(&books, group[0]);
            let is_etf = first.market.kind == "ETF";
            if group.iter().any(|id| {
                let v = entry(&books, *id);
                v.name != first.name || v.market != first.market || v.ticker != first.ticker
            }) {
                for id in group {
                    conflict_rows.push(*id);
                    let row = entry(&books, *id);
                    conflicts
                        .entry(row.market.mic.clone())
                        .or_default()
                        .insert(row.ticker.to_owned());
                    if row.market.kind == "ETF" {
                        incomplete_etf += 1;
                    } else {
                        incomplete_stock += 1;
                    }
                }
                continue;
            }
            all.push(group[0]);
            if is_etf {
                etfs.push(group[0]);
            } else {
                stocks.push(group[0]);
            }
        }
        Self {
            books,
            all,
            stocks,
            etfs,
            incomplete_stock,
            incomplete_etf,
            conflicts,
            conflict_rows,
            last_query: Default::default(),
        }
    }
    fn sources_scope(&self) -> &'static str {
        if self.books.len() == 2 {
            "Twelve Data stock and ETF directories"
        } else {
            self.books[0].book.label()
        }
    }
    fn hits_for(&self, order: &[RowId]) -> Vec<SearchHit> {
        let dates = self
            .books
            .iter()
            .map(|c| stamp(c.fetched))
            .collect::<Vec<_>>();
        order
            .iter()
            .map(|&id| entry(&self.books, id).to_hit(&dates[id.loc().0]))
            .collect()
    }
    fn query_order(&self, query: &Query) -> std::sync::Arc<QueryOrder> {
        // One bounded, sorted row-ID snapshot, never an ever-growing cache of
        // user queries or duplicate copies of issuer/venue metadata.
        let mut slot = self
            .last_query
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, v)) = slot.as_ref().filter(|(q, _)| q == query) {
            return v.clone();
        }
        let mut output = QueryOrder::default();
        if query.exact_input() {
            // The interval lookup is logarithmic for a qualified symbol.
            let books = self
                .books
                .iter()
                .map(std::sync::Arc::as_ref)
                .collect::<Vec<_>>();
            let found = search_catalogs(&books, query, Vec::new(), &self.conflicts, None);
            if let Some(w) = found.warning {
                output.notices.push(w);
            }
            for hit in found.hits {
                let location = self.all.binary_search_by(|id| {
                    let v = entry(&self.books, *id);
                    ci_cmp(v.ticker, &hit.symbol.ticker)
                        .then_with(|| ci_cmp(&v.market.mic, &hit.symbol.exchange))
                });
                if let Ok(i) = location {
                    output.push(self.all[i], hit.kind == "ETF");
                }
            }
        } else {
            // Already sorted & de-duplicated by exact listing ID. Each rank
            // holds small row IDs, never a cloned directory or full match record.
            let mut ranks: [Vec<RowId>; 7] = std::array::from_fn(|_| Vec::new());
            let score = |id: RowId| {
                let (b, i) = id.loc();
                let book = &self.books[b];
                let row = &book.rows[i];
                query.score(
                    row.ticker.get(&book.text),
                    row.key.get(&book.text),
                    row.folded.get(&book.text),
                )
            };
            for &id in &self.all {
                if let Some(rank) = score(id) {
                    ranks[rank as usize].push(id);
                }
            }
            let hidden = self
                .books
                .iter()
                .map(|b| b.unidentified_matches(query))
                .sum::<usize>()
                + self
                    .conflict_rows
                    .iter()
                    .filter(|&&id| score(id).is_some())
                    .count();
            if hidden > 0 {
                output.notices.push(format!("{hidden} matching record(s) had incomplete or conflicting identity and cannot be selected."));
            }
            for tier in ranks {
                for id in tier {
                    output.push(id, entry(&self.books, id).market.kind == "ETF");
                }
            }
        }
        let output = std::sync::Arc::new(output);
        *slot = Some((query.clone(), output.clone()));
        output
    }
    pub fn search(&self, query: &Query, mut notices: Vec<String>) -> SearchResults {
        if query.exact_input() {
            let books = self
                .books
                .iter()
                .map(std::sync::Arc::as_ref)
                .collect::<Vec<_>>();
            let mut result =
                search_catalogs(&books, query, notices, &self.conflicts, Some(MAX_MATCHES));
            result.indexed = self.all.len();
            return result;
        }
        let order = self.query_order(query);
        notices.extend(order.notices.iter().cloned());
        let hits = self.hits_for(&order.all[..order.all.len().min(MAX_MATCHES)]);
        if hits.iter().any(|h| h.symbol.exchange == "XNZE") {
            nzx_note(&mut notices);
        }
        tpex_note(
            &mut notices,
            Some(query),
            hits.iter()
                .any(|h| crate::tpex_venue_conflict(&h.symbol.exchange, &h.symbol.ticker)),
        );
        SearchResults {
            indexed: self.all.len(),
            source_rows: self.books.iter().map(|b| b.received).sum(),
            hits,
            scope: self.sources_scope(),
            truncated: order.all.len() > MAX_MATCHES,
            warning: (!notices.is_empty()).then(|| notices.join(" ")),
        }
    }
    pub fn page(
        &self,
        query: Option<&Query>,
        kind: BrowseKind,
        page: usize,
        size: usize,
        mut notes: Vec<String>,
        supplement: Option<&crate::twse_issuers::Supplement>,
    ) -> DirectoryPage {
        let queried = query.map(|q| self.query_order(q));
        let (order, unknown): (&[RowId], usize) = if let Some(result) = &queried {
            notes.extend(result.notices.iter().cloned());
            (result.for_kind(kind), 0)
        } else {
            match kind {
                BrowseKind::All => (&self.all, self.incomplete_etf + self.incomplete_stock),
                BrowseKind::Stocks => (&self.stocks, self.incomplete_stock),
                BrowseKind::Etfs => (&self.etfs, self.incomplete_etf),
            }
        };
        let mut scope = self.sources_scope();
        let mut extra = Vec::new();
        if let Some(aux) = supplement {
            scope = "Twelve Data reference and Taiwan Stock Exchange issuer registry";
            if let Some(w) = &aux.warning {
                notes.push(w.clone());
            }
            for hit in aux.rows.iter() {
                let target = &hit.symbol;
                // Do not infer price identity from native vs English names.
                // Keep one result only if the existing *actual* listing would
                // already match this query, independently of the official row.
                let known = self
                    .all
                    .binary_search_by(|id| {
                        let v = entry(&self.books, *id);
                        ci_cmp(v.ticker, &target.ticker)
                            .then_with(|| ci_cmp(&v.market.mic, &target.exchange))
                    })
                    .ok()
                    .is_some_and(|i| {
                        let id = self.all[i];
                        let (b, r) = id.loc();
                        let cat = &self.books[b];
                        let row = &cat.rows[r];
                        let market = &cat.markets[row.market as usize];
                        query.is_none_or(|q| {
                            q.matches_exchange(&market.venue, &market.mic)
                                && q.score(
                                    row.ticker.get(&cat.text),
                                    row.key.get(&cat.text),
                                    row.folded.get(&cat.text),
                                )
                                .is_some()
                        })
                    });
                if !known {
                    extra.push(hit);
                }
            }
            if !extra.is_empty() && kind != BrowseKind::All {
                notes.push(format!("{} additional official Taiwan issuer match(es) have no confirmed security class. Choose All to inspect them.",extra.len()));
                extra.clear();
            }
        }
        let total = order.len() + extra.len();
        let (page, range) = page_range(total, page, size);
        if unknown > 0 {
            notes.push(format!(
                "{unknown} unidentifiable or conflicting record(s) cannot be selected."
            ));
        }
        let hits = if extra.is_empty() {
            self.hits_for(&order[range])
        } else {
            // Integrate sparse official results into the stable index without
            // cloning a quarter-million primary entries or paginating two feeds
            // independently. Explicit same-code listings at different venues
            // remain visible; no automatic price source selection is implied.
            let mut insertion = Vec::with_capacity(extra.len());
            if let Some(q) = query {
                let exact = order.partition_point(|id| {
                    let (b, i) = id.loc();
                    let cat = &self.books[b];
                    let row = &cat.rows[i];
                    q.score(
                        row.ticker.get(&cat.text),
                        row.key.get(&cat.text),
                        row.folded.get(&cat.text),
                    )
                    .is_some_and(|rank| rank <= 1)
                });
                for (i, hit) in extra.into_iter().enumerate() {
                    insertion.push((exact + i, hit));
                }
            } else {
                extra.sort_by(|a, b| {
                    ci_cmp(&a.symbol.ticker, &b.symbol.ticker)
                        .then_with(|| ci_cmp(&a.symbol.exchange, &b.symbol.exchange))
                });
                for (i, hit) in extra.into_iter().enumerate() {
                    let at = order.partition_point(|id| {
                        let v = entry(&self.books, *id);
                        ci_cmp(v.ticker, &hit.symbol.ticker)
                            .then_with(|| ci_cmp(&v.market.mic, &hit.symbol.exchange))
                            == Ordering::Less
                    });
                    insertion.push((at + i, hit));
                }
            }
            let dates = self
                .books
                .iter()
                .map(|cat| stamp(cat.fetched))
                .collect::<Vec<_>>();
            let mut k = insertion.partition_point(|(pos, _)| *pos < range.start);
            let mut out = Vec::with_capacity(range.len());
            for n in range {
                if insertion.get(k).is_some_and(|(pos, _)| *pos == n) {
                    out.push(insertion[k].1.clone());
                    k += 1;
                } else {
                    let id = order[n - k];
                    out.push(entry(&self.books, id).to_hit(&dates[id.loc().0]));
                }
            }
            out
        };
        if hits.iter().any(|h| h.symbol.exchange == "XNZE") {
            nzx_note(&mut notes);
        }
        tpex_note(
            &mut notes,
            query,
            hits.iter().any(|h| {
                h.reference_provider == Some(crate::ReferenceProvider::TwelveData)
                    && crate::tpex_venue_conflict(&h.symbol.exchange, &h.symbol.ticker)
            }),
        );
        DirectoryPage {
            hits,
            total,
            page,
            page_size: size,
            scope,
            warning: (!notes.is_empty()).then(|| notes.join(" ")),
            sources: Vec::new(),
            partial: false,
            stale: false,
        }
    }
}

impl Match<'_> {
    fn to_hit(self, date: &str) -> SearchHit {
        let v = self.market;
        let country = if v.country.is_empty() {
            String::new()
        } else {
            format!(" · {}", v.country)
        };
        let class_note = if v.mic == "XNZE" {
            "; instrument type is the provider label, not verified by NZX"
        } else if crate::tpex_venue_conflict(&v.mic, self.ticker) {
            "; venue conflicts with the separate Taipei Exchange ROCO daily report; reference only"
        } else {
            ""
        };
        SearchHit {
            reference_provider: Some(crate::ReferenceProvider::TwelveData),
            symbol: Symbol::new(&v.mic, self.ticker),
            name: self.name.to_owned(),
            exchange_name: v.venue.clone(),
            kind: v.kind.clone(),
            currency: Some(v.currency.clone()),
            source: format!(
                "{} · {}{country} · retrieved {date}{class_note}",
                self.catalog.book.label(),
                v.venue
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const STOCK: &str = "symbol;name;currency;exchange;mic_code;country;type\n";
    const ETF: &str = "symbol;name;currency;exchange;mic_code;country\n";
    fn stock(body: &str) -> Catalog {
        Catalog::parse(
            Book::Stocks,
            format!("{STOCK}{body}").as_bytes(),
            SystemTime::now(),
        )
        .unwrap()
    }
    fn find(c: &[&Catalog], q: &str) -> SearchResults {
        search_catalogs(
            c,
            &Query::parse(q).unwrap(),
            Vec::new(),
            &Conflicts::new(),
            Some(MAX_MATCHES),
        )
    }
    #[test]
    fn exact_cross_listings_preserve_venue_share_class_currency_and_input_aliases() {
        let c=stock("ASML;ASML;USD;NASDAQ;XNGS;US;Depositary Receipt\nASML;ASML;EUR;Euronext;XAMS;NL;Common Stock\nBRK.B;Berkshire B;USD;NYSE;XNYS;US;Common Stock\nBRKB;Different listing;USD;NYSE;XNYS;US;Common Stock\nM&M;Mahindra;INR;NSE;XNSE;IN;Common Stock\nMM;Different;INR;NSE;XNSE;IN;Common Stock\n0700;Tencent;HKD;HKEX;XHKG;HK;Common Stock\n700;Another issuer;HKD;HKEX;XHKG;HK;Common Stock\nVOD;Vodafone;GBp;LSE;XLON;UK;Common Stock\n");
        assert_eq!(find(&[&c], "ASML").hits.len(), 2);
        for (q, mic, ticker, currency) in [
            ("ASML.AS", "XAMS", "ASML", "EUR"),
            ("XNAS:asml", "XNGS", "ASML", "USD"),
            ("NYSE:BRK-B", "XNYS", "BRK.B", "USD"),
            ("M&M.NS", "XNSE", "M&M", "INR"),
            ("0700.HK", "XHKG", "0700", "HKD"),
            ("VOD.L", "XLON", "VOD", "GBp"),
        ] {
            let r = find(&[&c], q);
            assert_eq!(r.hits.len(), 1, "{q}");
            assert_eq!(r.hits[0].symbol, Symbol::new(mic, ticker));
            assert_eq!(r.hits[0].currency.as_deref(), Some(currency));
            assert!(r.hits[0].source.contains("retrieved"));
            if q == "NYSE:BRK-B" {
                assert!(r.warning.unwrap().contains("as BRK.B"));
            } else {
                assert!(r.warning.is_none());
            }
        }
    }

    #[test]
    fn no_name_is_not_a_fake_issuer_and_no_venue_is_not_a_verified_listing() {
        let c=stock("NONAME;;ZAc;JSE;XJSE;;Common Stock\nBROKEN;Broken;EUR;NYSE;;US;Common Stock\nDERIV;Debt;EUR;TEST;TEST;;Warrant\n");
        let s = find(&[&c], "NONAME");
        assert!(s.hits[0].name.is_empty());
        assert_eq!(s.hits[0].currency.as_deref(), Some("ZAc"));
        assert_eq!((s.source_rows, s.indexed), (3, 1));
        let bad = find(&[&c], "BROKEN");
        assert!(bad.hits.is_empty());
        assert!(bad.warning.unwrap().contains("incomplete"));
        let missing = find(&[&c], "NOT A LISTING");
        assert!(missing.hits.is_empty());
        assert!(missing.warning.is_none());
        assert!(find(&[&c], "DERIV").hits.is_empty());
    }
    #[test]
    fn duplicate_or_conflicting_source_records_cannot_hide_other_good_matches() {
        let c=stock("A;Acme;EUR;Euronext;XAMS;NL;Common Stock\nA;Acme;EUR;Euronext;XAMS;NL;Common Stock\nA;Acme;USD;NASDAQ;XNGS;US;Common Stock\nA;Acme;CAD;NASDAQ;XNGS;US;Common Stock\n");
        let s = find(&[&c], "A");
        assert_eq!(s.hits.len(), 1);
        assert_eq!(s.hits[0].symbol.exchange, "XAMS");
        assert!(s.warning.unwrap().contains("conflicting"));
        let s = find(&[&c], "NASDAQ:A");
        assert!(s.hits.is_empty());
        assert!(s.warning.is_some());
    }
    #[test]
    fn official_tpex_observation_is_separate_from_a_conflicting_vendor_market() {
        let c = stock("6488;Example source name;TWD;TWSE;XTAI;Taiwan;Common Stock\n2330;Example TWSE name;TWD;TWSE;XTAI;Taiwan;Common Stock\n");
        let records = [&c];
        let conflict = find(&records, "XTAI:6488");
        let row = &conflict.hits[0];
        assert_eq!(row.symbol.exchange, "XTAI"); // retain the vendor's exact input
        assert_eq!(row.name, "Example source name");
        assert_eq!(row.market_provider_id(), Some("reference"));
        assert!(row.class_caption().contains("venue conflict"));
        assert!(conflict.warning.unwrap().contains("/reports/tpex/?q=6488"));
        for q in ["6488.TWO", "ROCO:6488", "6488@ROCO"] {
            let dated = find(&records, q);
            assert!(dated.hits.is_empty());
            let note = dated.warning.unwrap();
            assert!(note.contains("published ROCO:6488"));
            assert!(note.contains(crate::TPEX_DATASET_URL));
        }
        let clear = find(&records, "XTAI:2330");
        assert_eq!(clear.hits[0].market_provider_id(), Some("twelve"));
    }

    #[test]
    fn full_tpex_codes_preserve_raw_vendor_units_and_do_not_assert_a_nonexistent_vendor_row() {
        let c = stock("00679B;Fund as supplied;TWD;TWSE;XTAI;Taiwan;ETF\n");
        let records = [&c];
        for q in ["00679B.TWO", "ROCO:006201", "00687B@ROCO", "ROCO:8349a"] {
            let dated = find(&records, q);
            assert!(dated.hits.is_empty());
            assert!(dated
                .warning
                .unwrap()
                .contains("/reports/tpex/?scope=all&q="));
        }
        let visible = find(&records, "XTAI:00679B");
        assert_eq!(visible.hits[0].currency.as_deref(), Some("TWD"));
        assert_eq!(visible.hits[0].market_provider_id(), Some("reference"));
        let missing = find(&records, "XTAI:8349A");
        assert!(missing.hits.is_empty());
        assert!(missing
            .warning
            .unwrap()
            .contains("No XTAI vendor listing is established"));
    }

    #[test]
    fn regional_suffixes_never_promote_the_wrong_venue_or_counter() {
        let c=stock("88E;AIM stock;GBp;LSE;AIMX;United Kingdom;Common Stock\n0700;HK 700;HKD;HKEX;XHKG;Hong Kong;Common Stock\n80700;Separate counter;CNY;HKEX;XHKG;Hong Kong;Common Stock\n247540;Reported only under KRX;KRW;KRX;XKRX;South Korea;Common Stock\n6488;Reported only under TWSE;TWD;TWSE;XTAI;Taiwan;Common Stock\n");
        let e = Catalog::parse(
            Book::Etfs,
            format!("{ETF}100;Other fund;USD;NYSE;XNYS;US\n").as_bytes(),
            SystemTime::now(),
        )
        .unwrap();
        let sources = [&c, &e];
        assert_eq!(find(&sources, "88E.L").hits[0].symbol.exchange, "AIMX");
        assert!(find(&sources, "XLON:88E").hits.is_empty());
        for q in ["00700.HK", "HKEX:700"] {
            let r = find(&sources, q);
            assert_eq!(r.hits.len(), 1);
            assert_eq!(r.hits[0].symbol.ticker, "0700");
            assert!(r.warning.unwrap().contains("written 0700"));
        }
        assert!(find(&sources, "XJPX:00700").hits.is_empty());
        assert_eq!(find(&sources, "80700.HK").hits[0].symbol.ticker, "80700");
        assert!(find(&sources, "0700.HK").warning.is_none());
        let partial = find(&[&c], "00700.HK");
        assert!(partial.hits.is_empty());
        assert!(partial.warning.unwrap().contains("XHKG:0700"));
        for (q, id) in [("247540.KQ", "XKRX:247540"), ("6488.TWO", "XTAI:6488")] {
            let r = find(&sources, q);
            assert!(r.hits.is_empty());
            assert!(r.warning.unwrap().contains(id));
        }
        let r = find(&sources, "247540.KS");
        assert_eq!(r.hits[0].symbol.exchange, "XKRX");
        assert!(r
            .warning
            .unwrap()
            .contains("does not independently confirm"));
        let amb=stock("700;First spelling;HKD;HKEX;XHKG;HK;Common Stock\n0700;Second spelling;HKD;HKEX;XHKG;HK;Common Stock\n");
        let a = find(&[&amb, &e], "00700.HK");
        assert!(a.hits.is_empty());
        assert!(a.warning.unwrap().contains("ambiguous"));
        assert_eq!(find(&[&amb, &e], "700.HK").hits[0].name, "First spelling");
    }
    #[test]
    fn instrument_kind_commas_unicode_and_provider_punctuation_roundtrip() {
        let c=stock("GLE;\"Société Générale; \"\"France\"\"\";EUR;Euronext;XPAR;France;Common Stock\n1401@F;JPX;JPY;JPX;XJPX;Japan;Common Stock\n!otc/FOO;Provider symbol;USD;NYSE;XNYS;US;Common Stock\nSPACX;Space Exploration Technologies Corp.;USD;NASDAQ;XNGS;US;Common Stock\nSPACE;SpaceX exposure;USD;NYSE;XNYS;US;Warrant\n");
        let e = Catalog::parse(
            Book::Etfs,
            format!("{ETF}BASE B;Class B Fund;CAD;TSX;XTSE;CA\n").as_bytes(),
            SystemTime::now(),
        )
        .unwrap();
        let r = find(&[&c, &e], "societe generale");
        assert_eq!(r.hits[0].name, "Société Générale; \"France\"");
        for (q, id) in [
            ("1401@F.T", "XJPX:1401@F"),
            ("NYSE:!otc/FOO", "XNYS:!otc/FOO"),
            ("XTSE:BASE B", "XTSE:BASE B"),
        ] {
            assert_eq!(find(&[&c, &e], q).hits[0].symbol.to_string(), id);
        }
        let issuer = find(&[&c, &e], "Space Exploration Technologies");
        assert_eq!(issuer.hits.len(), 1);
        assert_eq!(issuer.hits[0].symbol.ticker, "SPACX");
        let no_issuer =
            stock("S;Space Exploration Technologies;USD;NYSE;XNYS;US;Depositary Receipt\n");
        assert!(find(&[&no_issuer], "SpaceX").hits.is_empty());
    }
    #[test]
    fn the_ui_window_is_capped_but_an_exact_match_after_the_old_120_row_cutoff_is_reachable() {
        let mut rows = String::new();
        for n in 0..(MAX_MATCHES + 91) {
            rows.push_str(&format!(
                "AB{n:04};Example company {n};USD;NYSE;XNYS;US;Common Stock\n"
            ));
        }
        let c = stock(&rows);
        let r = find(&[&c], "example");
        assert!(r.truncated);
        assert_eq!(r.hits.len(), MAX_MATCHES);
        let last = format!("AB{:04}", MAX_MATCHES + 90);
        let exact = find(&[&c], &format!("XNYS:{last}"));
        assert_eq!(exact.hits[0].symbol.ticker, last);
        assert!(!exact.truncated);
    }
    #[test]
    fn malformed_payload_does_not_become_a_successful_empty_catalog() {
        for raw in [b"oops".as_slice(),b"symbol;name;currency;exchange;mic_code;country;type\n",b"symbol;name;currency;exchange;mic_code;country;type\nA;partial\n",
            b"symbol;name;currency;exchange;mic_code;country;type\nA;Acme;USD;NYSE;????;US;Common Stock\n"]{
            assert!(Catalog::parse(Book::Stocks,raw,SystemTime::now()).is_err());
        }
    }
}
