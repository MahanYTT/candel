// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! A daily, regular-session *provider snapshot*. A bar open time is not a last
//! trade, a checked-at clock is not the price clock, and an unavailable quote
//! is not a zero price. No desktop/system timezone or exchange calendar guesses.

use crate::stocks::same_listing;
use crate::validated::{fixed, malformed};
use crate::{FeedError, SearchHit};
use candel_core::{Price, Symbol};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct StockQuote {
    pub symbol: Symbol,
    pub exchange_name: String,
    pub mic_code: String,
    pub currency: String,
    pub session_date: String,
    pub close: Price,
    pub previous_close: Option<Price>,
    /// Unix seconds at the provider's latest minute candle, *not* a trade time.
    pub last_quote_at_s: Option<i64>,
    /// State reported by the provider for this snapshot, not a local clock rule.
    pub market_open: Option<bool>,
    pub received_at_s: i64,
}

impl StockQuote {
    /// Change against the previous *session close* when the provider supplies it.
    pub fn daily_change(&self) -> Option<(Price, f64)> {
        let prev = self.previous_close?.raw();
        if prev <= 0 {
            return None;
        }
        let delta = self.close.raw().checked_sub(prev)?;
        Some((Price(delta), 100.0 * (delta as f64 / prev as f64)))
    }

    /// The exchange state may change after a request. Never leave an old "open"
    /// badge on screen just because the user hasn't refreshed.
    pub fn market_state_at(&self, now_s: i64) -> Option<bool> {
        (0..60)
            .contains(&now_s.checked_sub(self.received_at_s)?)
            .then_some(self.market_open)
            .flatten()
    }

    pub fn source_label(&self) -> String {
        let fmt = |s| {
            DateTime::<Utc>::from_timestamp(s, 0)
                .map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string())
        };
        let mark = self
            .last_quote_at_s
            .and_then(fmt)
            .map(|s| format!("last minute bar {s}"))
            .unwrap_or_else(|| "minute-bar time unavailable".to_string());
        let checked = fmt(self.received_at_s).unwrap_or_else(|| "unknown time".to_string());
        format!(
            "Twelve Data | {} {} | {} | session {} | {} | checked {} | may be delayed",
            self.exchange_name, self.mic_code, self.currency, self.session_date, mark, checked
        )
    }
}

pub(crate) fn unix_now() -> Result<i64, FeedError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|s| i64::try_from(s.as_secs()).ok())
        .ok_or_else(|| malformed("system clock cannot timestamp quote"))
}

pub(crate) fn parse_quote(
    body: serde_json::Value,
    hit: &SearchHit,
    received_at_s: i64,
) -> Result<StockQuote, FeedError> {
    #[derive(Deserialize)]
    struct Wire {
        symbol: String,
        exchange: String,
        mic_code: String,
        currency: String,
        datetime: String,
        close: String,
        previous_close: Option<String>,
        last_quote_at: Option<i64>,
        is_market_open: Option<bool>,
        #[serde(rename = "type")]
        kind: Option<String>,
    }
    let q: Wire = serde_json::from_value(body)
        .map_err(|_| malformed("missing or invalid stock quote metadata or price"))?;
    if !same_listing(
        &hit.symbol,
        Some(hit),
        &q.symbol,
        &q.exchange,
        &q.mic_code,
        &q.currency,
        q.kind.as_deref(),
    ) {
        return Err(FeedError::IdentityMismatch("Twelve Data"));
    }
    // A daily quote's datetime field is the local session date. The timestamp
    // field is the opening of the bar and is deliberately never used as a last
    // trade/minute substitute. UTC+14 markets can already be on tomorrow's date.
    let bad_date = || malformed("invalid or future quote session date");
    let date = NaiveDate::parse_from_str(&q.datetime, "%Y-%m-%d").map_err(|_| bad_date())?;
    if q.datetime.len() != 10
        || date.to_string() != q.datetime
        || date
            .and_hms_opt(0, 0, 0)
            .ok_or_else(bad_date)?
            .and_utc()
            .timestamp()
            > received_at_s.saturating_add(14 * 3600)
    {
        return Err(bad_date());
    }
    if q.last_quote_at.is_some_and(|s| {
        s <= 0
            || s > received_at_s.saturating_add(60)
            || DateTime::<Utc>::from_timestamp(s, 0).is_none()
    }) {
        return Err(malformed("invalid or future source minute timestamp"));
    }
    let price = |s: &str| {
        fixed(s).and_then(|p| {
            if p > 0 {
                Ok(Price(p))
            } else {
                Err(malformed("quote price must be positive"))
            }
        })
    };
    Ok(StockQuote {
        symbol: hit.symbol.clone(),
        exchange_name: q.exchange,
        mic_code: q.mic_code,
        currency: q.currency,
        session_date: q.datetime,
        close: price(&q.close)?,
        previous_close: q.previous_close.as_deref().map(price).transpose()?,
        last_quote_at_s: q.last_quote_at,
        market_open: q.is_market_open,
        received_at_s,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const NOW: i64 = 1_704_304_800;
    fn hit() -> SearchHit {
        SearchHit {
            reference_provider: Some(crate::ReferenceProvider::TwelveData),
            symbol: Symbol::new("XTSE", "EXM"),
            exchange_name: "TSX".into(),
            name: "Example".into(),
            kind: "Common Stock".into(),
            currency: Some("CAD".into()),
            source: "Twelve Data".into(),
        }
    }
    fn sample() -> serde_json::Value {
        json!({"symbol":"EXM","exchange":"TSX","mic_code":"XTSE","currency":"CAD",
        "datetime":"2024-01-03","timestamp":1704200000,"last_quote_at":1704304500,
        "close":"12.00000000","previous_close":"10","is_market_open":true})
    }
    #[test]
    fn quote_is_a_snapshot_with_separate_clocks_and_prior_session() {
        let q = parse_quote(sample(), &hit(), NOW).unwrap();
        assert_eq!(q.daily_change(), Some((Price(200_000_000), 20.0)));
        assert_eq!(q.last_quote_at_s, Some(1704304500));
        assert_eq!(q.received_at_s, NOW);
        assert!(q.source_label().contains("TSX XTSE | CAD"));
        assert!(q.source_label().contains("may be delayed"));
        assert_eq!(q.market_state_at(NOW + 59), Some(true));
        assert_eq!(q.market_state_at(NOW + 60), None);
        assert_eq!(q.market_state_at(NOW - 1), None);
        let mut v = sample();
        for key in ["previous_close", "last_quote_at", "is_market_open"] {
            v.as_object_mut().unwrap().remove(key);
        }
        let q = parse_quote(v, &hit(), NOW).unwrap();
        assert_eq!(q.daily_change(), None);
        assert_eq!(q.last_quote_at_s, None);
        assert_eq!(q.market_state_at(NOW), None);
        assert!(q.source_label().contains("minute-bar time unavailable"));
    }
    #[test]
    fn wrong_instruments_denied_and_bad_quote_values_never_repaired() {
        for (field, wrong) in [
            ("symbol", json!("XYZ")),
            ("exchange", json!("NYSE")),
            ("mic_code", json!("XNYS")),
            ("currency", json!("USD")),
            ("currency", json!("cad")),
            ("type", json!("ETF")),
            ("last_quote_at", json!(NOW + 61)),
            ("datetime", json!("2026-01-01")),
            ("datetime", json!("2024-02-31")),
            ("close", json!("NaN")),
            ("close", json!("0")),
            ("previous_close", json!("0")),
            ("previous_close", json!("92233720368.54775808")),
        ] {
            let mut s = sample();
            s[field] = wrong;
            assert!(parse_quote(s, &hit(), NOW).is_err(), "{field}");
        }
        let mut depositary = hit();
        depositary.symbol = Symbol::new("NASDAQ", "EXM");
        depositary.exchange_name = "NASDAQ".into();
        assert!(matches!(
            parse_quote(sample(), &depositary, NOW),
            Err(FeedError::IdentityMismatch(_))
        ));
    }
}
