// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::FeedError;
use candel_core::{Candle, Price, Quantity};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use std::time::SystemTime;

pub(crate) fn malformed(reason: &str) -> FeedError {
    FeedError::MalformedPayload(reason.into())
}

/// UTC for intraday bars. Daily/weekly/monthly timestamps are sortable date keys:
/// 00:00 on the provider's session date, not the exchange open or last trade.
pub(crate) fn timestamp(value: &str, session_date: bool) -> Result<i64, FeedError> {
    let bad = || malformed("invalid bar date or time");
    let date_time = if session_date && value.len() == 10 {
        NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map_err(|_| bad())?
            .and_hms_opt(0, 0, 0)
            .ok_or_else(bad)?
    } else if !session_date && value.len() == 19 {
        NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").map_err(|_| bad())?
    } else {
        return Err(bad());
    };
    let instant = date_time.and_utc();
    let now = DateTime::<Utc>::from(SystemTime::now());
    // Exchange-local dates can already be tomorrow in UTC+14.
    if instant > now + chrono::TimeDelta::seconds(if session_date { 14 * 3600 } else { 60 }) {
        return Err(malformed("future bar timestamp"));
    }
    instant.timestamp_nanos_opt().ok_or_else(bad)
}

/// Reject invalid prices and overflows instead of silently clamping, repairing
/// the high/low, substituting zero volume or forwarding corrupt data to a chart.
pub(crate) fn candle(timestamp_ns: i64, data: [f64; 5]) -> Result<Candle, FeedError> {
    let [o, h, l, c, v] = data;
    if !data
        .iter()
        .all(|n| n.is_finite() && *n * Price::SCALE_F64 < i64::MAX as f64)
        || v < 0.0
        || (v > 0.0 && Quantity::from_f64(v).0 == 0)
        || l <= 0.0
        || l > o.min(c)
        || h < o.max(c)
        || Price::from_f64(l).0 == 0
    {
        return Err(malformed("invalid price range, volume or precision"));
    }
    Ok(Candle {
        timestamp_ns,
        open: Price::from_f64(o),
        high: Price::from_f64(h),
        low: Price::from_f64(l),
        close: Price::from_f64(c),
        volume: Quantity::from_f64(v),
    })
}

pub(crate) fn parse_row(
    date: &str,
    session_date: bool,
    fields: [&str; 5],
) -> Result<Candle, FeedError> {
    let mut values = [0.0_f64; 5];
    for (field, slot) in fields.into_iter().zip(&mut values) {
        *slot = field
            .parse()
            .map_err(|_| malformed("non-numeric OHLCV field"))?;
    }
    candle(timestamp(date, session_date)?, values)
}

pub(crate) fn chronological(bars: &mut [Candle], source: &'static str) -> Result<(), FeedError> {
    if bars.is_empty() {
        return Err(FeedError::NoData(source));
    }
    bars.sort_unstable_by_key(|c| c.timestamp_ns);
    if bars
        .windows(2)
        .any(|p| p[0].timestamp_ns == p[1].timestamp_ns)
    {
        return Err(malformed("duplicate bar timestamps"));
    }
    Ok(())
}

pub(crate) fn as_of(bars: &[Candle], session_date: bool) -> Result<String, FeedError> {
    let last = bars.last().ok_or_else(|| malformed("empty history"))?;
    let time = DateTime::<Utc>::from_timestamp_nanos(last.timestamp_ns);
    Ok(time
        .format(if session_date {
            "session %Y-%m-%d"
        } else {
            "bar %Y-%m-%d %H:%M UTC"
        })
        .to_string())
}
