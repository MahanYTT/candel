// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Published TWSE security rows, not equity/ETF data entitlements or a trading
//! master. In particular this type has no trading currency or known class.
use super::{clock, day, invalid, local_day, safe, ARCHIVE_CSV};
use crate::{FeedError, TWSE_DATASET_URL, TWSE_LICENSE_URL};
use chrono::NaiveDate;
use serde::Deserialize;
use std::collections::HashSet;
#[derive(Debug)]
pub struct TwseBoard {
    pub session_date: NaiveDate,
    pub retrieved_at: String,
    pub attribution: String,
    pub source_sha256: String,
    pub(crate) compared_twse_sha256: Option<String>,
    pub(crate) source_row_count: Option<usize>,
    pub(crate) source_bytes: usize,
    pub reported_closes: usize,
    pub rows: Vec<BoardRow>,
}
#[derive(Debug)]
pub struct BoardRow {
    pub code: String,
    pub name: String,
    pub open: Option<String>,
    pub high: Option<String>,
    pub low: Option<String>,
    pub close: Option<String>,
    /// Original report's quantity column; instrument type is not established.
    pub quantity: Option<String>,
    pub transactions: Option<String>,
}
#[derive(Deserialize)]
struct WireRow(
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BoardWire {
    schema_version: u32,
    session_date: String,
    retrieved_at: String,
    dataset_url: String,
    resource_url: String,
    license_url: String,
    attribution: String,
    source_sha256: String,
    source_bytes: usize,
    twse_source_sha256: Option<String>,
    source_row_count: Option<usize>,
    fields: [String; 8],
    row_count: usize,
    reported_closes: usize,
    rows: Vec<WireRow>,
}
fn uint(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}
/// The publication can describe values outside native Candle's fixed-price
/// domain. Compare at source precision without converting to f64/Candle.
fn px(s: &str) -> Result<u128, FeedError> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.len() > 16
        || !uint(whole)
        || frac.len() > 8
        || (!frac.is_empty() && !frac.bytes().all(|b| b.is_ascii_digit()))
        || s.ends_with('.')
    {
        return Err(invalid());
    }
    let v = whole.parse::<u128>().map_err(|_| invalid())? * 100_000_000
        + if frac.is_empty() {
            0
        } else {
            frac.parse::<u128>().map_err(|_| invalid())? * 10u128.pow(8 - frac.len() as u32)
        };
    if v == 0 {
        return Err(invalid());
    }
    Ok(v)
}
fn qty(s: &str) -> Result<u64, FeedError> {
    if s.len() > 20 || !uint(s) {
        return Err(invalid());
    }
    s.parse::<u64>().map_err(|_| invalid())
}
pub fn parse_twse_board(bytes: &[u8], now_s: i64) -> Result<TwseBoard, FeedError> {
    parse_publication(bytes, now_s, false)
}
pub(crate) fn parse_tpex_board(bytes: &[u8], now_s: i64) -> Result<TwseBoard, FeedError> {
    parse_publication(bytes, now_s, true)
}
fn parse_publication(bytes: &[u8], now_s: i64, tpex: bool) -> Result<TwseBoard, FeedError> {
    if bytes.len() > 4_000_000 {
        return Err(invalid());
    }
    let b: BoardWire = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let date = day(&b.session_date)?;
    let retrieved = clock(&b.retrieved_at)?;
    let (dataset, resource, provider) = if tpex {
        (
            crate::TPEX_DATASET_URL,
            crate::tpex_venue::TPEX_RESOURCE_URL,
            "Taipei Exchange",
        )
    } else {
        (TWSE_DATASET_URL, ARCHIVE_CSV, "Taiwan Stock Exchange")
    };
    let fingerprint = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    };
    let linked = if tpex {
        b.twse_source_sha256.as_deref().is_some_and(fingerprint)
            && b.source_row_count
                .is_some_and(|n| (b.rows.len()..=100_000).contains(&n))
    } else {
        b.twse_source_sha256.is_none() && b.source_row_count.is_none()
    };
    if b.schema_version != 1
        || !linked
        || b.dataset_url != dataset
        || b.resource_url != resource
        || b.license_url != TWSE_LICENSE_URL
        || !safe(&b.attribution, 800)
        || !b.attribution.contains(provider)
        || !b
            .attribution
            .contains("Open Government Data License, version 1.0")
        || b.fields
            != [
                "code",
                "name",
                "open",
                "high",
                "low",
                "close",
                "shares",
                "transactions",
            ]
        || retrieved.timestamp() > now_s.saturating_add(300)
        || date > local_day(retrieved)
        || b.source_sha256.len() != 64
        || !b
            .source_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        || !(1..=4_000_000).contains(&b.source_bytes)
        || !(1..=20_000).contains(&b.rows.len())
        || b.row_count != b.rows.len()
    {
        return Err(invalid());
    }
    let mut seen = HashSet::with_capacity(b.rows.len());
    let mut reported = 0;
    let mut rows = Vec::with_capacity(b.rows.len());
    for WireRow(code, name, open, high, low, close, quantity, transactions) in b.rows {
        let id = code.as_bytes();
        if tpex && !crate::tpex_venue::eligible_code(&code)
            || id.is_empty()
            || id.len() > 32
            || !id[0].is_ascii_alphanumeric()
            || !id
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(b))
            || !seen.insert(code.clone())
            || !safe(&name, 600)
        {
            return Err(invalid());
        }
        let o = open.as_deref().map(px).transpose()?;
        let h = high.as_deref().map(px).transpose()?;
        let l = low.as_deref().map(px).transpose()?;
        let c = close.as_deref().map(px).transpose()?;
        let q = quantity.as_deref().map(qty).transpose()?;
        let t = transactions.as_deref().map(qty).transpose()?;
        if l.zip(h).is_some_and(|(lo, hi)| lo > hi)
            || [o, c]
                .into_iter()
                .flatten()
                .any(|v| l.is_some_and(|lo| v < lo) || h.is_some_and(|hi| v > hi))
            || q.zip(t).is_some_and(|(v, n)| n > v)
        {
            return Err(invalid());
        }
        reported += usize::from(close.is_some());
        rows.push(BoardRow {
            code,
            name,
            open,
            high,
            low,
            close,
            quantity,
            transactions,
        });
    }
    if reported != b.reported_closes {
        return Err(invalid());
    }
    Ok(TwseBoard {
        session_date: date,
        retrieved_at: b.retrieved_at,
        attribution: b.attribution,
        source_sha256: b.source_sha256,
        compared_twse_sha256: b.twse_source_sha256,
        source_row_count: b.source_row_count,
        source_bytes: b.source_bytes,
        reported_closes: reported,
        rows,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    const REAL: &[u8] =
        include_bytes!("../../../apps/candel-site/open-data/twse-daily-report.json");
    #[test]
    fn retains_every_original_value_and_null_at_its_original_identity() {
        let source: serde_json::Value = serde_json::from_slice(REAL).unwrap();
        let time = clock(source["retrieved_at"].as_str().unwrap())
            .unwrap()
            .timestamp();
        let board = parse_twse_board(REAL, time).unwrap();
        let input = source["rows"].as_array().unwrap();
        assert_eq!(board.rows.len(), input.len());
        for (x, r) in board.rows.iter().zip(input) {
            let vals = [
                Some(x.code.as_str()),
                Some(x.name.as_str()),
                x.open.as_deref(),
                x.high.as_deref(),
                x.low.as_deref(),
                x.close.as_deref(),
                x.quantity.as_deref(),
                x.transactions.as_deref(),
            ];
            for (i, s) in vals.iter().enumerate() {
                assert_eq!(*s, r[i].as_str());
                if s.is_none() {
                    assert!(r[i].is_null());
                }
            }
        }
        assert!(board.rows.iter().any(|r| r.close.is_none()));
        assert!(board.rows.iter().any(|r| r.code == "0050"));
        let mut d = source.clone();
        d["rows"][0][5] = serde_json::json!("9912345678912");
        assert!(parse_twse_board(&serde_json::to_vec(&d).unwrap(), time).is_err());
        let mut d = source.clone();
        d["rows"][1][0] = d["rows"][0][0].clone();
        assert!(parse_twse_board(&serde_json::to_vec(&d).unwrap(), time).is_err());
        let mut d = source;
        d["reported_closes"] = serde_json::json!(0);
        assert!(parse_twse_board(&serde_json::to_vec(&d).unwrap(), time).is_err());
    }
}
