// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Listing discovery is separate from fetching prices. An empty result means
//! only "no matching listing in this directory", never that an issuer is private.

use crate::validated::malformed;
use crate::FeedError;
use candel_core::Symbol;
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub symbol: Symbol,
    pub exchange_name: String,
    pub name: String,
    pub kind: String,
    pub currency: Option<String>,
    pub source: String,
}

pub(crate) fn valid_ticker(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_^".contains(&b))
}
pub(crate) fn valid_exchange(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 50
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
fn clean(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 300 && !s.chars().any(char::is_control)
}
fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

// Alias by issuer, not by ticker. The filing identifies the legal entity:
// https://www.sec.gov/Archives/edgar/data/1181412/000162828026077534/spcx-20261207.htm
// Only a row actually returned by a provider can supply a ticker and venue.
const SPACEX_CIK: u64 = 1_181_412;
const SPACEX_LEGAL: &str = "Space Exploration Technologies";

#[derive(Debug)]
pub(crate) struct Query {
    pub exchange: Option<String>,
    pub text: String,
    folded: String,
}
impl Query {
    pub fn parse(raw: &str) -> Result<Self, FeedError> {
        if raw.len() > 256 || raw.chars().any(char::is_control) {
            return Err(FeedError::InvalidQuery("use a short name or ticker"));
        }
        let (exchange, text) = match raw.trim().split_once(':') {
            Some((venue, ticker)) if valid_exchange(venue.trim()) && !ticker.contains(':') => {
                (Some(venue.trim().to_ascii_uppercase()), ticker.trim())
            }
            Some(_) => return Err(FeedError::InvalidQuery("expected EXCHANGE:TICKER")),
            None => (None, raw.trim()),
        };
        let folded = fold(text);
        if folded.is_empty() {
            return Err(FeedError::InvalidQuery("enter a name or ticker"));
        }
        Ok(Self {
            exchange,
            text: text.to_owned(),
            folded,
        })
    }
    pub fn provider_term(&self) -> &str {
        if self.folded == "spacex" {
            SPACEX_LEGAL
        } else {
            &self.text
        }
    }
    pub fn matches_exchange(&self, venue: &str, mic: &str) -> bool {
        self.exchange
            .as_deref()
            .is_none_or(|ex| ex.eq_ignore_ascii_case(venue) || ex.eq_ignore_ascii_case(mic))
    }
    fn score(&self, symbol: &str, name: &str, cik: Option<u64>) -> Option<u8> {
        let q = &self.folded;
        if q == "spacex" {
            return (matches!(
                name,
                "spaceexplorationtechnologies"
                    | "spaceexplorationtechnologiescorp"
                    | "spaceexplorationtechnologiescorporation"
                    | "spaceexplorationtechnologiescorpclassa"
                    | "spacex"
            ) && cik.is_none_or(|n| n == SPACEX_CIK))
            .then_some(0);
        }
        let ticker = fold(symbol);
        if symbol.eq_ignore_ascii_case(&self.text) {
            Some(0)
        } else if ticker == *q {
            Some(1)
        } else if name == q {
            Some(2)
        } else if ticker.starts_with(q) {
            Some(3)
        } else if name.starts_with(q) {
            Some(4)
        } else if q.chars().count() >= 3 && name.contains(q) {
            Some(5)
        } else {
            None
        }
    }
}

fn ranked(mut hits: Vec<(u8, &SearchHit)>, limit: usize) -> Result<Vec<SearchHit>, FeedError> {
    // Stable sort preserves provider relevance for equally good matches.
    hits.sort_by_key(|(score, _)| *score);
    let mut result = Vec::<SearchHit>::new();
    for (_, hit) in hits {
        if let Some(first) = result.iter().find(|old| old.symbol == hit.symbol) {
            if first != hit {
                return Err(malformed(
                    "conflicting metadata for the same venue and ticker",
                ));
            }
        } else if result.len() < limit {
            result.push(hit.clone());
        }
    }
    Ok(result)
}

#[derive(Debug)]
struct SecRow {
    hit: SearchHit,
    folded: String,
    cik: u64,
}

#[derive(Debug)]
pub(crate) struct Directory {
    rows: Vec<SecRow>,
    fetched: Instant,
    fetched_utc: String,
}
impl Directory {
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn age(&self) -> Duration {
        self.fetched.elapsed()
    }
    pub fn parse(raw: &[u8]) -> Result<Self, FeedError> {
        #[derive(Deserialize)]
        struct SecBulk {
            fields: Vec<String>,
            data: Vec<(u64, String, Option<String>, Option<String>)>,
        }
        let body: SecBulk =
            serde_json::from_slice(raw).map_err(|_| malformed("invalid SEC directory"))?;
        if body.fields != ["cik", "name", "ticker", "exchange"] {
            return Err(malformed("unknown SEC directory schema"));
        }
        let mut rows = Vec::new();
        for (cik, name, ticker, exchange) in body.data {
            let (Some(ticker), Some(exchange)) = (ticker, exchange) else {
                continue;
            };
            let venue = exchange.trim().to_ascii_uppercase();
            // The SEC also returns OTC associations. They aren't exchange listings.
            if !matches!(
                venue.as_str(),
                "NASDAQ" | "NYSE" | "NYSE ARCA" | "NYSE AMERICAN" | "AMEX" | "CBOE" | "BATS"
            ) || cik == 0
                || !clean(&name)
                || !valid_ticker(&ticker)
            {
                continue;
            }
            let folded = fold(&name);
            let hit = SearchHit {
                symbol: Symbol::new(venue.clone(), ticker),
                exchange_name: venue,
                name,
                kind: "SEC directory".into(),
                currency: None,
                source: format!("SEC · CIK {cik:010}"),
            };
            rows.push(SecRow { hit, folded, cik });
        }
        if rows.is_empty() {
            return Err(malformed("SEC directory contains no usable listings"));
        }
        Ok(Self {
            rows,
            fetched: Instant::now(),
            fetched_utc: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .format("%Y-%m-%d %H:%M UTC")
                .to_string(),
        })
    }
    pub fn search(&self, query: &Query, limit: usize) -> Result<Vec<SearchHit>, FeedError> {
        let hits = self
            .rows
            .iter()
            .filter(|row| query.matches_exchange(&row.hit.symbol.exchange, ""))
            .filter_map(|row| {
                query
                    .score(&row.hit.symbol.ticker, &row.folded, Some(row.cik))
                    .map(|score| (score, &row.hit))
            })
            .collect();
        let mut result = ranked(hits, limit)?;
        for hit in &mut result {
            hit.source
                .push_str(&format!(" · fetched {}", self.fetched_utc));
        }
        Ok(result)
    }
}

pub(crate) fn equity_kind(kind: &str) -> bool {
    matches!(
        kind,
        "Common Stock"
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

pub(crate) fn provider_search(
    body: serde_json::Value,
    query: &Query,
    limit: usize,
) -> Result<Vec<SearchHit>, FeedError> {
    #[derive(Deserialize)]
    struct Response {
        data: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Row {
        symbol: String,
        instrument_name: String,
        exchange: String,
        mic_code: Option<String>,
        country: Option<String>,
        currency: Option<String>,
        instrument_type: String,
    }
    let body: Response =
        serde_json::from_value(body).map_err(|_| malformed("invalid symbol search response"))?;
    // Discovery can include unsupported asset classes and incomplete rows.
    // Validate each candidate independently; never discard valid venues because
    // of an incomplete unrelated result or treat a corrupt answer as no match.
    let mut listings = Vec::new();
    let mut incomplete = false;
    for raw in body.data {
        let Ok(row) = serde_json::from_value::<Row>(raw) else {
            incomplete = true;
            continue;
        };
        if !equity_kind(&row.instrument_type)
            || (query.folded == "spacex" && row.instrument_type != "Common Stock")
        {
            continue;
        }
        let Some(score) = query.score(&row.symbol, &fold(&row.instrument_name), None) else {
            continue;
        };
        if !query.matches_exchange(&row.exchange, row.mic_code.as_deref().unwrap_or_default()) {
            continue;
        }
        let (Some(mic), Some(currency)) = (row.mic_code, row.currency) else {
            incomplete = true;
            continue;
        };
        if !valid_mic(&mic)
            || !currency_code(&currency)
            || !valid_exchange(&row.exchange)
            || !valid_ticker(&row.symbol)
            || !clean(&row.instrument_name)
        {
            incomplete = true;
            continue;
        }
        let country = row
            .country
            .filter(|s| clean(s))
            .map(|s| format!(" · {s}"))
            .unwrap_or_default();
        listings.push((
            score,
            SearchHit {
                symbol: Symbol::new(mic, row.symbol),
                exchange_name: row.exchange.clone(),
                name: row.instrument_name,
                kind: row.instrument_type,
                currency: Some(currency),
                source: format!("Twelve Data · {}{country}", row.exchange),
            },
        ));
    }
    if listings.is_empty() && incomplete {
        return Err(malformed("incomplete stock listing metadata"));
    }
    ranked(
        listings.iter().map(|(score, hit)| (*score, hit)).collect(),
        limit,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ISSUERS: &[u8] = br#"{"fields":["cik","name","ticker","exchange"],"data":[
        [1181412,"Space Exploration Technologies Corp.","SPCX","Nasdaq"],
        [1181412,"Space Exploration Technologies Corp.","SPCX","Nasdaq"],
        [2222,"SpaceX Exposure ETF","SPACE","Nasdaq"],
        [3333,"Space Exploration Technologies Corp.","OTHER","NYSE"],
        [123,"Example Company","DUAL","Nasdaq"],[123,"Example Company","DUAL","NYSE"],
        [999,"Private Inc",null,null],[777,"No exchange","VOID","OTC"]
    ]}"#;

    #[test]
    fn alias_uses_actual_directory_row_and_legal_identity_not_magic_ticker() {
        let dir = Directory::parse(ISSUERS).unwrap();
        let hits = dir.search(&Query::parse(" Space X ").unwrap(), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].symbol, Symbol::new("NASDAQ", "SPCX"));
        assert_eq!(hits[0].currency, None);
        assert!(hits[0].source.contains("0001181412"));
        let renamed = String::from_utf8(ISSUERS.to_vec())
            .unwrap()
            .replace("SPCX", "RENAME");
        assert_eq!(
            Directory::parse(renamed.as_bytes())
                .unwrap()
                .search(&Query::parse("spacex").unwrap(), 10)
                .unwrap()[0]
                .symbol
                .ticker,
            "RENAME"
        );
        let removed = renamed.replace("1181412", "888");
        assert!(Directory::parse(removed.as_bytes())
            .unwrap()
            .search(&Query::parse("spacex").unwrap(), 10)
            .unwrap()
            .is_empty());
    }
    #[test]
    fn exchange_collisions_are_distinct_and_no_hit_is_not_a_bad_response() {
        let dir = Directory::parse(ISSUERS).unwrap();
        assert_eq!(
            dir.search(&Query::parse("dual").unwrap(), 10)
                .unwrap()
                .len(),
            2
        );
        let hit = dir.search(&Query::parse("nyse:dual").unwrap(), 10).unwrap();
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].symbol.exchange, "NYSE");
        for bad in ["missing", "void", "nyse:spacex", "private inc"] {
            assert!(dir
                .search(&Query::parse(bad).unwrap(), 10)
                .unwrap()
                .is_empty());
        }
        assert!(Directory::parse(br#"{"fields":[],"data":[]}"#).is_err());
        assert!(
            Directory::parse(br#"{"fields":["cik","name","ticker","exchange"],"data":[]}"#)
                .is_err()
        );
    }
    fn listing(
        symbol: &str,
        name: &str,
        kind: &str,
        exchange: &str,
        mic: &str,
    ) -> serde_json::Value {
        json!({"symbol":symbol,"instrument_name":name,"instrument_type":kind,"currency":"USD","exchange":exchange,"mic_code":mic,"country":"United States"})
    }
    #[test]
    fn alias_does_not_promote_a_token_warrant_or_leveraged_fund() {
        let q = Query::parse("spacex").unwrap();
        assert_eq!(q.provider_term(), SPACEX_LEGAL);
        let mut rows = vec![
            listing("SPACE", "SpaceX", "Digital Currency", "TEST", "TEST"),
            listing("LEV", "SpaceX", "ETF", "TEST", "TEST"),
            listing(
                "WRNT",
                "Space Exploration Technologies Corp.",
                "Warrant",
                "TEST",
                "TEST",
            ),
            listing("JUNK", "Unrelated Inc.", "Common Stock", "NYSE", "XNYS"),
        ];
        assert!(provider_search(json!({"data":rows}), &q, 10)
            .unwrap()
            .is_empty());
        rows.push(listing(
            "SPCX",
            "Space Exploration Technologies Corp.",
            "Common Stock",
            "NASDAQ",
            "XNAS",
        ));
        let hit = provider_search(json!({"data":rows}), &q, 10).unwrap();
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].symbol, Symbol::new("XNAS", "SPCX"));
    }
    #[test]
    fn class_and_country_matters_and_disagreeing_identifiers_are_rejected() {
        let mut rows = vec![
            listing("ABC", "ABC Limited", "Common Stock", "NASDAQ", "XNAS"),
            listing("ABC", "ABC Limited", "Common Stock", "TSX", "XTSE"),
        ];
        rows[1]["currency"] = json!("CAD");
        rows[1]["country"] = json!("Canada");
        let q = Query::parse("abc").unwrap();
        let both = provider_search(json!({"data":rows}), &q, 10).unwrap();
        assert_eq!(both.len(), 2);
        let ca =
            provider_search(json!({"data":rows}), &Query::parse("TSX:ABC").unwrap(), 10).unwrap();
        assert_eq!(ca[0].currency.as_deref(), Some("CAD"));
        rows[1]["mic_code"] = json!("XNAS");
        assert!(provider_search(json!({"data":rows}), &q, 10).is_err());
        assert!(provider_search(json!({"data":null}), &q, 10).is_err());
        assert!(provider_search(json!({"data":[]}), &q, 10)
            .unwrap()
            .is_empty());
    }
    #[test]
    fn unrelated_bad_row_cannot_hide_a_good_listing_or_create_a_fake_match() {
        let q = Query::parse("ABC").unwrap();
        let mut bad = listing("ABC", "ABC Limited", "Common Stock", "NASDAQ", "XNAS");
        bad["mic_code"] = json!(null);
        let good = listing("ABC", "ABC Limited", "Common Stock", "TSX", "XTSE");
        let matches = provider_search(json!({"data":[bad,good]}), &q, 10).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].symbol.exchange, "XTSE");
        assert!(provider_search(json!({"data":[bad]}), &q, 10).is_err());
    }
}
