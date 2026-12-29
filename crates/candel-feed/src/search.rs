// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Listing identity and search. A directory match is not a quote, a guarantee
//! of current tradability, or evidence that a different company is private.

use crate::validated::malformed;
use crate::FeedError;
use candel_core::Symbol;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Who actually supplied this reference identity. This is not a price
/// entitlement and is never inferred by parsing display labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceProvider {
    #[serde(rename = "twelve")]
    TwelveData,
    Twse,
    Sec,
    NasdaqTrader,
    Binance,
    Coinbase,
    #[serde(other)]
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// Absent on legacy bookmarks and on user-entered/unverified requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_provider: Option<ReferenceProvider>,
    pub symbol: Symbol,
    pub exchange_name: String,
    /// Empty when the source provides no name. The ticker remains searchable.
    pub name: String,
    pub kind: String,
    /// Preserve case: GBp (pence) and GBP (pounds) are different units.
    pub currency: Option<String>,
    pub source: String,
}

impl SearchHit {
    /// Keep the raw provider value for exact transport identity, but never show
    /// an unchecked NZX provider label as if the exchange classified it.
    pub fn class_caption(&self) -> String {
        if self.reference_provider == Some(ReferenceProvider::TwelveData)
            && self.symbol.exchange == "XNZE"
        {
            format!("Provider label: {} (not NZX-verified)", self.kind)
        } else if self.reference_provider == Some(ReferenceProvider::TwelveData)
            && crate::tpex_venue_conflict(&self.symbol.exchange, &self.symbol.ticker)
        {
            format!(
                "{} · venue conflict: provider XTAI, Taipei Exchange report ROCO; reference only",
                self.kind
            )
        } else if self.reference_provider == Some(ReferenceProvider::TwelveData)
            && crate::guard_taiwan_venue(&self.symbol.exchange, &self.symbol.ticker).is_err()
        {
            format!(
                "{} · Taiwan venue not independently verified; reference only",
                self.kind
            )
        } else {
            self.kind.clone()
        }
    }
    /// A price source that *may* support the exact listing, not evidence of
    /// entitlement, current tradability, or available prices. "reference"
    /// means discovery only. A requester must still revalidate all fields.
    pub fn market_provider_id(&self) -> Option<&'static str> {
        match self.reference_provider? {
            ReferenceProvider::TwelveData
                if crate::guard_taiwan_venue(&self.symbol.exchange, &self.symbol.ticker)
                    .is_err() =>
            {
                Some("reference")
            }
            ReferenceProvider::TwelveData
                if valid_ticker(&self.symbol.ticker)
                    && valid_mic(&self.symbol.exchange)
                    && valid_exchange(&self.exchange_name)
                    && self.currency.as_deref().is_some_and(currency_code)
                    && equity_kind(&self.kind) =>
            {
                Some("twelve")
            }
            ReferenceProvider::Twse if crate::twse_eligibility(self) => Some("twse"),
            ReferenceProvider::TwelveData
            | ReferenceProvider::Twse
            | ReferenceProvider::Sec
            | ReferenceProvider::NasdaqTrader => Some("reference"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchResults {
    /// Identifiable source records searched, not companies. Independent reference sources may overlap.
    pub indexed: usize,
    /// Includes other security types (rights/warrants etc.) ignored as non-stocks.
    pub source_rows: usize,
    pub hits: Vec<SearchHit>,
    /// Always present, including when there are no matches.
    pub scope: &'static str,
    /// Only the first window of a very broad query is shown. Exact venue
    /// searches still examine the entire index, not just this window.
    pub truncated: bool,
    /// E.g. one provider directory could not be refreshed. Never interpret
    /// the healthy subset as proof a missing instrument does not exist.
    pub warning: Option<String>,
}

/// Filters verified by the provider. "Stocks" includes supported non-ETF
/// equities (e.g. preferreds, depositary receipts and REITs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseKind {
    All,
    Stocks,
    Etfs,
}

/// State of an individual directory, never of price entitlement or tradability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DirectorySourceState {
    Fresh,
    Stale,
    Unavailable,
    Imported,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectorySource {
    /// Stable source ID: "stocks", "etf", or "sec".
    pub id: &'static str,
    pub label: &'static str,
    pub state: DirectorySourceState,
    /// When these bytes were retrieved, not the last trade or the publisher's modification time.
    /// No retrieval timestamp is asserted for an imported file.
    pub retrieved_unix_ms: Option<u64>,
    /// Publication/report day supplied by the actual source, when present
    /// and uniform across the retained records. Not a trading or query date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of_date: Option<String>,
    /// Earliest retry requested by the upstream, if a live HTTP response
    /// provided a representable Retry-After deadline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_at_unix_ms: Option<u64>,
    pub raw_rows: Option<usize>,
    /// Identifiable candidates in this source before global deduplication.
    pub identifiable_rows: Option<usize>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectoryPage {
    pub hits: Vec<SearchHit>,
    /// Number of selectable, distinct entries for this filter and source(s).
    pub total: usize,
    /// Zero-based; out-of-range requests clamp to the last existing page.
    pub page: usize,
    pub page_size: usize,
    pub scope: &'static str,
    pub warning: Option<String>,
    /// Partial refers only to the selected scope, not to worldwide coverage.
    pub partial: bool,
    pub stale: bool,
    pub sources: Vec<DirectorySource>,
}

impl DirectoryPage {
    pub(crate) fn set_sources(&mut self, sources: Vec<DirectorySource>) {
        self.partial = sources
            .iter()
            .any(|s| s.state == DirectorySourceState::Unavailable);
        self.stale = sources
            .iter()
            .any(|s| s.state == DirectorySourceState::Stale);
        self.sources = sources;
    }
}

pub(crate) fn page_range(
    total: usize,
    page: usize,
    size: usize,
) -> (usize, std::ops::Range<usize>) {
    debug_assert!((1..=100).contains(&size));
    let page = page.min(total.saturating_sub(1) / size);
    let from = page * size;
    (page, from..from.saturating_add(size).min(total))
}

pub(crate) const MAX_MATCHES: usize = 1000;

pub(crate) fn valid_ticker(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s == s.trim()
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.contains("//")
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_^ &@!+/'".contains(&b))
}
pub(crate) fn valid_exchange(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 50
        && s == s.trim()
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .-_".contains(&b))
}
pub(crate) fn valid_mic(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
pub(crate) fn currency_code(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic())
}
pub(crate) fn clean_optional(s: &str) -> bool {
    s.len() <= 512
        && !s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}
pub(crate) fn fold(s: &str) -> String {
    // The full catalogs contain mixed scripts; normalize only the search
    // key. Names, including accents and punctuation, remain untouched.
    if s.is_ascii() {
        return s
            .bytes()
            .filter(u8::is_ascii_alphanumeric)
            .map(|b| b.to_ascii_lowercase() as char)
            .collect();
    }
    s.nfkd()
        .filter(|c| !is_combining_mark(*c) && c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
pub(crate) fn ticker_key(s: &str) -> String {
    // Only the two familiar share-class delimiters are aliases. Never conflate
    // an ampersand, leading zero, internal space, literal dot or other venue.
    s.bytes()
        .map(|b| {
            if b == b'-' {
                '.'
            } else {
                b.to_ascii_lowercase() as char
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query {
    pub exchange: Option<String>,
    // Suffix notation needs the actual venue MIC, not a coincidentally similar label.
    suffix_venue: bool,
    literal_ticker: bool,
    /// Original compact spelling if a global suffix was recognized. A selected
    /// US file can explicitly publish that very ACT spelling (e.g. when-issued).
    pub(crate) local_literal: Option<String>,
    pub text: String,
    folded: String,
    ticker_key: String,
    terms: Vec<String>,
    substring: bool,
    /// Some providers label two distinct local markets under their operating
    /// venue. A suffix is not independent confirmation of the finer segment.
    pub segment: Option<(&'static str, &'static str, bool)>,
}

fn suffix_mic(s: &str) -> Option<&'static str> {
    // Yahoo's published exchange suffixes are input notation only. Always
    // verify the venue and return the provider's original symbol and currency.
    // https://help.yahoo.com/kb/finance/SLN2310.html
    Some(match s.to_ascii_uppercase().as_str() {
        "AS" => "XAMS",
        "PA" => "XPAR",
        "BR" => "XBRU",
        "LS" => "XLIS",
        "L" => "LSE", // includes both the Main Market (XLON) and AIM (AIMX)
        "DE" => "XETR",
        "F" => "XFRA",
        "MI" => "XMIL",
        "ST" => "XSTO",
        "CO" => "XCSE",
        "HE" => "XHEL",
        "OL" => "XOSL",
        "SW" => "XSWX",
        "VI" => "XWBO",
        "TO" => "XTSE",
        "V" => "XTSX",
        "AX" => "XASX",
        "HK" => "XHKG",
        "T" => "XJPX",
        "TW" => "XTAI",
        "TWO" => "ROCO",
        "KS" => "XKRX",
        "KQ" => "XKOS",
        "BO" => "XBOM",
        "NS" => "XNSE",
        "SI" => "XSES",
        "SS" => "XSHG",
        "SZ" => "XSHE",
        "SA" => "BVMF",
        // Verified cash-venue notation, not a source of quotes or entitlements.
        "BE" => "XBER",
        "DU" => "XDUS",
        "HM" => "XHAM",
        "HA" => "XHAN",
        "MU" => "XMUN",
        "SG" => "XSTU",
        "BD" => "XBUD",
        "IC" => "XICE",
        "JK" => "XIDX",
        "IR" => "XDUB",
        "TA" => "XTAE",
        "KW" => "XKUW",
        "RG" => "XRIS",
        "VS" => "XLIT",
        "KL" => "XKLS",
        "MX" => "XMEX",
        "NZ" => "XNZE",
        "WA" => "XWAR",
        "QA" => "DSMD",
        "JO" => "XJSE",
        "MC" => "XMAD",
        "BK" => "XBKK",
        "IS" => "XIST",
        "AE" => "XDFM",
        "CN" => "XCNQ",
        "SN" => "XSGO",
        _ => return None,
    })
}

impl Query {
    pub fn parse(raw: &str) -> Result<Self, FeedError> {
        if raw.len() > 256 || !clean_optional(raw) {
            return Err(FeedError::InvalidQuery(
                "use a short company name or ticker",
            ));
        }
        let raw = raw.trim();
        let (exchange, text, suffix_venue) = match raw.split_once(':') {
            Some((venue, ticker))
                if valid_exchange(venue.trim())
                    && (valid_ticker(ticker.trim())
                        // Official ACT/CQS/Nasdaq spellings can contain "$", "=" or "#".
                        // Search permits those spellings; provider/price validation is unchanged.
                        || (ticker.contains(['$', '=', '#']) && !ticker.trim().starts_with('/')
                            && !ticker.trim().ends_with('/') && !ticker.contains("//")
                            && crate::us_reference::valid_spelling(ticker.trim()))) =>
            {
                (
                    Some(venue.trim().to_ascii_uppercase()),
                    ticker.trim(),
                    false,
                )
            }
            Some(_) => return Err(FeedError::InvalidQuery("expected EXCHANGE:TICKER")),
            None => {
                if let Some((ticker, mic)) = raw.rsplit_once('.').and_then(|(ticker, suffix)| {
                    valid_ticker(ticker)
                        .then(|| suffix_mic(suffix))
                        .flatten()
                        .map(|mic| (ticker, mic))
                }) {
                    // In 1401@F.T the official ticker is 1401@F; only the final
                    // suffix is the user's venue notation.
                    (Some(mic.to_owned()), ticker, true)
                } else {
                    match raw.rsplit_once('@') {
                        Some((ticker, venue))
                            if ticker.trim().is_empty() || venue.trim().is_empty() =>
                        {
                            return Err(FeedError::InvalidQuery("expected TICKER@EXCHANGE"))
                        }
                        // Single-character @F / @S is part of real JPX source tickers.
                        Some((ticker, venue))
                            if venue.trim().len() >= 2
                                && valid_exchange(venue.trim())
                                && valid_ticker(ticker.trim()) =>
                        {
                            (
                                Some(venue.trim().to_ascii_uppercase()),
                                ticker.trim(),
                                false,
                            )
                        }
                        _ => (None, raw, false),
                    }
                }
            }
        };
        let folded = fold(text);
        if folded.is_empty() {
            return Err(FeedError::InvalidQuery("enter a name or ticker"));
        }
        let segment = if !suffix_venue {
            None
        } else {
            raw.rsplit_once('.').and_then(|(_, suffix)| {
                match suffix.to_ascii_uppercase().as_str() {
                    "KQ" => Some(("KOSDAQ", "XKRX", true)),
                    "TWO" => Some(("Taipei Exchange", "XTAI", true)),
                    "KS" => Some(("KOSPI", "XKRX", false)),
                    "TW" => Some(("Taiwan Stock Exchange", "XTAI", false)),
                    _ => None,
                }
            })
        };
        let literal_ticker = exchange.is_none()
            && !text.contains(' ')
            && valid_ticker(text)
            && text.rsplit_once('.').is_some_and(|(stem, end)| {
                !stem.is_empty()
                    && (1..=8).contains(&end.len())
                    && end.bytes().all(|c| c.is_ascii_alphabetic())
            });
        Ok(Self {
            segment,
            suffix_venue,
            literal_ticker,
            local_literal: suffix_venue.then(|| raw.to_owned()),
            exchange,
            text: text.to_owned(),
            ticker_key: ticker_key(text),
            terms: text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|v| v.chars().count() >= 2)
                .map(fold)
                .collect(),
            substring: folded.chars().count() >= 3,
            folded,
        })
    }

    /// Only HKEX stock codes have this explicit alternate display convention.
    /// Callers must try the literal first and confirm an unambiguous original
    /// spelling. These strings are search candidates, never returned as IDs.
    pub fn hk_candidates(&self) -> Vec<String> {
        if !matches!(self.exchange.as_deref(), Some("XHKG" | "HKEX"))
            || self.text.len() > 5
            || !self.text.bytes().all(|b| b.is_ascii_digit())
        {
            return Vec::new();
        }
        let significant = self.text.trim_start_matches('0');
        if significant.is_empty() {
            return Vec::new();
        }
        (significant.len()..=5)
            .map(|n| format!("{significant:0>n$}"))
            .filter(|s| s != &self.text)
            .collect()
    }

    pub(crate) fn exact_input(&self) -> bool {
        self.exchange.is_some() || self.literal_ticker
    }
    pub(crate) fn unmatched_literal(&self) -> bool {
        self.literal_ticker
    }
    pub fn exact_key(&self) -> Option<&str> {
        self.exact_input().then_some(self.ticker_key.as_str())
    }

    pub fn matches_exchange(&self, venue: &str, mic: &str) -> bool {
        self.exchange.as_deref().is_none_or(|ex| {
            if self.suffix_venue {
                // .L denotes both the Main Market and AIM in the provider's source.
                return if ex == "LSE" {
                    venue.eq_ignore_ascii_case("LSE")
                        && ["XLON", "AIMX"].iter().any(|k| mic.eq_ignore_ascii_case(k))
                } else {
                    ex.eq_ignore_ascii_case(mic)
                };
            }
            if ex == "XNAS" {
                // SEC local imports have a label only. In providers supplying a
                // MIC, an arbitrary market calling itself NASDAQ is not a segment.
                return mic.eq_ignore_ascii_case("XNAS")
                    || (venue.eq_ignore_ascii_case("NASDAQ")
                        && (mic.is_empty()
                            || ["XNGS", "XNMS", "XNCM"]
                                .iter()
                                .any(|k| mic.eq_ignore_ascii_case(k))));
            }
            ex.eq_ignore_ascii_case(venue)
                || ex.eq_ignore_ascii_case(mic)
                || (ex == "XNYS" && mic.is_empty() && venue.eq_ignore_ascii_case("NYSE"))
        })
    }

    pub fn score(&self, ticker: &str, key: &str, name: &str) -> Option<u8> {
        if ticker.eq_ignore_ascii_case(&self.text) {
            return Some(0);
        }
        if self.literal_ticker {
            return None;
        }
        if key == self.ticker_key {
            return Some(1);
        }
        if self.exact_input() {
            // MAJOR:ABC must not select MAJOR:ABCD just because it is the
            // nearest string. Avoid substitution even when only one row exists.
            return None;
        }
        let q = self.folded.as_str();
        if name == q {
            Some(2)
        } else if key.starts_with(&self.ticker_key) {
            Some(3)
        } else if name.starts_with(q) {
            Some(4)
        } else if self.substring && name.contains(q) {
            Some(5)
        } else if self.terms.len() >= 2
            && self.terms.iter().all(|term| name.contains(term.as_str()))
        {
            Some(6)
        } else {
            None
        }
    }
}

pub(crate) fn equity_kind(kind: &str) -> bool {
    matches!(
        kind,
        "Stock"
            | "Common Stock"
            | "ETF"
            | "Preferred Stock"
            | "REIT"
            | "American Depositary Receipt"
            | "Global Depositary Receipt"
            | "Depositary Receipt"
            | "Closed-end Fund"
            | "Trust"
            | "Limited Partnership"
    )
}

#[derive(Debug)]
struct SecRow {
    cik: u64,
    hit: SearchHit,
    folded: String,
    ticker_key: String,
}

#[derive(Debug)]
pub(crate) struct Directory {
    rows: Vec<SecRow>,
    source_rows: usize,
    unidentifiable: usize,
    conflicting_ids: usize,
}
impl Directory {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn parse(raw: &[u8]) -> Result<Self, FeedError> {
        #[derive(Deserialize)]
        struct Bulk {
            fields: Vec<String>,
            data: Vec<serde_json::Value>,
        }
        let doc: Bulk =
            serde_json::from_slice(raw).map_err(|_| malformed("invalid SEC directory"))?;
        if doc.fields != ["cik", "name", "ticker", "exchange"] {
            return Err(malformed("unknown SEC directory schema"));
        }
        let source_rows = doc.data.len();
        let mut unidentifiable = 0;
        let mut conflicting_ids = 0;
        // A conflict poisons only THAT issuer/ticker association. It remains
        // quarantined even when a later row repeats either original record.
        let mut grouped: HashMap<(String, String), Option<SecRow>> = HashMap::new();
        for row in doc.data {
            let association = row.as_array().filter(|v| v.len() == 4).and_then(|v| {
                Some((
                    v[0].as_u64()?,
                    v[1].as_str()?,
                    v[2].as_str()?,
                    v[3].as_str()?,
                ))
            });
            let Some((cik, name, ticker, exchange)) = association else {
                unidentifiable += 1;
                continue;
            };
            let venue = exchange.trim().to_ascii_uppercase();
            if cik == 0
                || cik > 9_999_999_999
                || !clean_optional(name)
                || !valid_ticker(ticker)
                || !valid_exchange(&venue)
            {
                unidentifiable += 1;
                continue;
            }
            let id = (venue.clone(), ticker.to_ascii_uppercase());
            match grouped.entry(id) {
                std::collections::hash_map::Entry::Occupied(mut found) => {
                    if let Some(old) = found.get() {
                        if old.cik != cik || old.hit.name != name || old.hit.symbol.ticker != ticker
                        {
                            found.insert(None);
                            conflicting_ids += 1;
                        }
                    }
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(Some(SecRow {
                        cik,
                        folded: fold(name),
                        ticker_key: ticker_key(ticker),
                        hit: SearchHit {
                            reference_provider: Some(crate::ReferenceProvider::Sec),
                            symbol: Symbol::new(venue.clone(), ticker),
                            exchange_name: venue,
                            name: name.to_owned(),
                            kind: "SEC directory".into(),
                            currency: None,
                            source: format!(
                                "Local SEC file · CIK {cik:010} · contents and date unverified"
                            ),
                        },
                    }));
                }
            }
        }
        let mut rows: Vec<_> = grouped.into_values().flatten().collect();
        if rows.is_empty() {
            return Err(malformed(
                "SEC directory contains no usable ticker associations",
            ));
        }
        rows.sort_by(|a, b| {
            a.hit
                .symbol
                .ticker
                .cmp(&b.hit.symbol.ticker)
                .then_with(|| a.hit.symbol.exchange.cmp(&b.hit.symbol.exchange))
        });
        Ok(Self {
            rows,
            source_rows,
            unidentifiable,
            conflicting_ids,
        })
    }

    fn notices(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.unidentifiable > 0 {
            v.push(format!(
                "{} imported row(s) had no usable issuer, ticker and venue association.",
                self.unidentifiable
            ));
        }
        if self.conflicting_ids > 0 {
            v.push(format!(
                "{} conflicting imported venue/ticker association(s) were withheld.",
                self.conflicting_ids
            ));
        }
        v
    }

    fn source(&self) -> DirectorySource {
        DirectorySource {id:"sec",label:"Imported SEC directory",state:DirectorySourceState::Imported,
            retrieved_unix_ms:None,as_of_date:None,retry_at_unix_ms:None,raw_rows:Some(self.source_rows),identifiable_rows:Some(self.rows.len()),
            warning:Some("Local file contents and retrieval date are unverified; instrument types and currencies are not reported.".to_owned())}
    }

    fn matches<'a>(&'a self, query: &Query) -> Vec<(u8, &'a SearchHit)> {
        let mut hits: Vec<_> = self
            .rows
            .iter()
            .filter(|r| query.matches_exchange(&r.hit.symbol.exchange, ""))
            .filter_map(|r| {
                query
                    .score(&r.hit.symbol.ticker, &r.ticker_key, &r.folded)
                    .map(|score| (score, &r.hit))
            })
            .collect();
        if query.exchange.is_some() && hits.iter().any(|(rank, _)| *rank == 0) {
            hits.retain(|(rank, _)| *rank == 0);
        }
        hits.sort_by(|(a, x), (b, y)| {
            a.cmp(b)
                .then_with(|| x.symbol.ticker.cmp(&y.symbol.ticker))
                .then_with(|| x.symbol.exchange.cmp(&y.symbol.exchange))
        });
        hits
    }

    pub fn browse(
        &self,
        query: Option<&Query>,
        kind: BrowseKind,
        page: usize,
        size: usize,
    ) -> DirectoryPage {
        let mut notes = self.notices();
        let (total, page, hits) = if kind != BrowseKind::All {
            notes.push("The SEC file does not report instrument types. Choose All to browse its issuer/ticker associations.".to_owned());
            (0, 0, Vec::new())
        } else if let Some(q) = query {
            let matches = self.matches(q);
            let total = matches.len();
            let (page, r) = page_range(total, page, size);
            (
                total,
                page,
                matches[r].iter().map(|(_, h)| (*h).clone()).collect(),
            )
        } else {
            let total = self.rows.len();
            let (page, r) = page_range(total, page, size);
            (
                total,
                page,
                self.rows[r].iter().map(|r| r.hit.clone()).collect(),
            )
        };
        DirectoryPage {
            hits,
            total,
            page,
            page_size: size,
            scope: "your imported SEC directory",
            warning: (!notes.is_empty()).then(|| notes.join(" ")),
            partial: false,
            stale: false,
            sources: vec![self.source()],
        }
    }

    pub fn search(&self, query: &Query) -> SearchResults {
        let hits = self.matches(query);
        let truncated = hits.len() > MAX_MATCHES;
        let notes = self.notices();
        SearchResults {
            indexed: self.rows.len(),
            source_rows: self.source_rows,
            hits: hits
                .into_iter()
                .take(MAX_MATCHES)
                .map(|(_, h)| h.clone())
                .collect(),
            scope: "your imported SEC directory",
            truncated,
            warning: (!notes.is_empty()).then(|| notes.join(" ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_provenance_roundtrips_and_market_eligibility_never_comes_from_label_text() {
        let mut h = SearchHit {
            reference_provider: None,
            symbol: Symbol::new("XTAI", "1623"),
            exchange_name: "TWSE".into(),
            name: "Example".into(),
            kind: "Listed issuer".into(),
            currency: None,
            source: "Twelve Data stock directory".into(),
        };
        let wire = serde_json::to_value(&h).unwrap();
        assert!(wire.get("reference_provider").is_none());
        let old: SearchHit = serde_json::from_value(wire).unwrap();
        assert_eq!(old.market_provider_id(), None);
        h.reference_provider = Some(ReferenceProvider::Twse);
        assert_eq!(h.market_provider_id(), Some("reference"));
        let saved = serde_json::to_value(&h).unwrap();
        assert_eq!(saved["reference_provider"], "twse");
        let saved: SearchHit = serde_json::from_value(saved).unwrap();
        assert_eq!(saved, h);
        h.kind = "Common Stock".into();
        h.currency = Some("TWD".into());
        assert_eq!(h.market_provider_id(), Some("twse"));
        h.reference_provider = Some(ReferenceProvider::NasdaqTrader);
        assert_eq!(h.market_provider_id(), Some("reference"));
        h.reference_provider = Some(ReferenceProvider::TwelveData);
        assert_eq!(h.market_provider_id(), Some("twelve"));
    }

    #[test]
    fn exact_routing_preserves_suffix_and_class_identity() {
        let eu = Query::parse(" ASML.as ").unwrap();
        assert_eq!(eu.text, "ASML");
        assert!(eu.matches_exchange("Euronext", "XAMS"));
        assert!(!eu.matches_exchange("NASDAQ", "XNGS"));
        assert!(Query::parse("BRK.B").unwrap().exchange.is_none());
        assert_eq!(Query::parse("XNYS:BRK.B").unwrap().text, "BRK.B");
        for bad in [
            "H::A",
            "NYSE:",
            " :IBM",
            "A\nB",
            "NYSE:/files",
            "http://x",
            "?",
        ] {
            assert!(Query::parse(bad).is_err(), "{bad}");
        }
        assert!(Query::parse("XNAS:AAPL")
            .unwrap()
            .matches_exchange("NASDAQ", "XNGS"));
    }
    #[test]
    fn published_suffixes_require_the_actual_mic_and_keep_literal_symbol_parts() {
        for line in include_str!("../tests/fixtures/qualified-exchange-notation.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let (suffix, mic) = line.split_once('\t').unwrap();
            let q = Query::parse(&format!("PROBE.{}", suffix.to_ascii_lowercase())).unwrap();
            assert!(q.matches_exchange("source label", mic));
            assert!(!q.matches_exchange(mic, "ZZZZ"));
            assert!(q.score("PROBEX", "probex", "probe").is_none());
        }
        let q = Query::parse("1401@F.T").unwrap();
        assert_eq!(q.text, "1401@F");
        assert!(q.matches_exchange("JPX", "XJPX"));
        let q = Query::parse("1401@F@XJPX").unwrap();
        assert_eq!(q.text, "1401@F");
        assert!(q.matches_exchange("JPX", "XJPX"));
        assert!(Query::parse("1401@F").unwrap().exchange.is_none());
        assert!(!Query::parse("A@XNAS")
            .unwrap()
            .matches_exchange("NASDAQ", "XNYS"));
        assert!(Query::parse("A@XNAS")
            .unwrap()
            .matches_exchange("NASDAQ", "XNGS"));
        assert!(!Query::parse("A.L").unwrap().matches_exchange("LSE", "XNYS"));
        assert!(Query::parse("A.L").unwrap().matches_exchange("LSE", "AIMX"));
    }
    #[test]
    fn weak_similarity_never_becomes_a_qualified_ticker() {
        let q = Query::parse("XNSE:M&M").unwrap();
        assert!(q.score("MM", "mm", "mahindra").is_none());
        assert!(q.score("M&MX", "m&mx", "mahindra").is_none());
        let q = Query::parse("0700.HK").unwrap();
        assert!(q.score("700", "700", "tencent").is_none());
        let q = Query::parse("NYSE:BRK-B").unwrap();
        assert_eq!(q.score("BRK.B", "brk.b", "berkshire"), Some(1));
        assert!(q.score("BRKB", "brkb", "berkshire").is_none());
        assert_eq!(fold("Société Générale"), "societegenerale");
    }
}
