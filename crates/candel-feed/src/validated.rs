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
    let nanos = timestamp_shape(value, session_date)?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    let latest = (now + chrono::TimeDelta::seconds(if session_date { 14 * 3600 } else { 60 }))
        .timestamp_nanos_opt()
        .ok_or_else(|| malformed("clock outside supported range"))?;
    if nanos > latest {
        return Err(malformed("future bar timestamp"));
    }
    Ok(nanos)
}

/// Parse the provider's civil session label or UTC instant, without guessing a
/// timezone or reading the system clock once for every bar in a response.
pub(crate) fn timestamp_shape(value: &str, session_date: bool) -> Result<i64, FeedError> {
    let bad = || malformed("invalid bar date or time");
    let d = if session_date && value.len() == 10 {
        let d = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| bad())?;
        if d.to_string() != value {
            return Err(bad());
        }
        d.and_hms_opt(0, 0, 0).ok_or_else(bad)?
    } else if !session_date && value.len() == 19 {
        let sep = value.as_bytes()[10];
        let fmt = if sep == b'T' {
            "%Y-%m-%dT%H:%M:%S"
        } else {
            "%Y-%m-%d %H:%M:%S"
        };
        let d = NaiveDateTime::parse_from_str(value, fmt).map_err(|_| bad())?;
        if d.format(fmt).to_string() != value {
            return Err(bad());
        }
        d
    } else {
        return Err(bad());
    };
    d.and_utc().timestamp_nanos_opt().ok_or_else(bad)
}

/// Parse an exact nonnegative base-10 amount at Candel's fixed-point scale.
/// Going via f64 loses integer units above 2^53 or silently rounds genuinely
/// finer prices. Extra *zero* places and ordinary scientific notation are OK;
/// unsupported precision or overflow never becomes a different market price.
pub(crate) fn fixed(s: &str) -> Result<i64, FeedError> {
    let bad = || malformed("invalid fixed-point value, precision or range");
    if s.is_empty() || s.len() > 96 {
        return Err(bad());
    }
    let b = s.as_bytes();
    let mut i = usize::from(b[0] == b'+');
    let mut digits = [0u8; 96];
    let (mut n, mut fraction, mut dot) = (0usize, 0i32, false);
    while i < b.len() {
        match b[i] {
            d @ b'0'..=b'9' => {
                digits[n] = d - b'0';
                n += 1;
                if dot {
                    fraction += 1;
                }
            }
            b'.' if !dot => {
                dot = true;
            }
            b'e' | b'E' => break,
            _ => return Err(bad()),
        }
        i += 1;
    }
    if n == 0 {
        return Err(bad());
    }
    let exp = if i < b.len() {
        s[i + 1..]
            .parse::<i32>()
            .ok()
            .filter(|x| (-256..=256).contains(x))
            .ok_or_else(bad)?
    } else {
        0
    };
    let Some(first) = digits[..n].iter().position(|v| *v != 0) else {
        return Ok(0);
    };
    let last = digits[..n].iter().rposition(|v| *v != 0).ok_or_else(bad)?;
    let shift = exp - fraction + 8 + (n - 1 - last) as i32;
    if !(0..=18).contains(&shift) || last - first + 1 + shift as usize > 19 {
        return Err(bad());
    }
    let mut value = 0i64;
    for d in &digits[first..=last] {
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(*d)))
            .ok_or_else(bad)?;
    }
    value.checked_mul(10i64.pow(shift as u32)).ok_or_else(bad)
}

pub(crate) fn exact_candle(timestamp_ns: i64, data: [i64; 5]) -> Result<Candle, FeedError> {
    let [o, h, l, c, v] = data;
    if l <= 0 || l > o.min(c) || h < o.max(c) || v < 0 {
        return Err(malformed("invalid price range or negative volume"));
    }
    Ok(Candle {
        timestamp_ns,
        open: Price(o),
        high: Price(h),
        low: Price(l),
        close: Price(c),
        volume: Quantity(v),
    })
}

/// JSON numeric tokens must be read lexically so large decimal prices/volumes
/// retain their exact fixed-point units. Providers use both JSON numbers and
/// decimal strings; no rounding via serde_json::Value/f64.
pub(crate) fn wire_fixed(token: &serde_json::value::RawValue) -> Result<i64, FeedError> {
    let v = token.get();
    fixed(
        v.strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .unwrap_or(v),
    )
}

pub(crate) fn past_timestamp_ns(value: i64, units_in_ns: i64) -> Result<i64, FeedError> {
    let n = value
        .checked_mul(units_in_ns)
        .filter(|n| *n > 0)
        .ok_or_else(|| malformed("invalid market-data timestamp"))?;
    let latest = DateTime::<Utc>::from(SystemTime::now())
        .timestamp_nanos_opt()
        .ok_or_else(|| malformed("clock outside supported range"))?
        .saturating_add(60_000_000_000);
    if n > latest {
        return Err(malformed("future market-data timestamp"));
    }
    Ok(n)
}

pub(crate) fn parse_row(
    date: &str,
    session_date: bool,
    fields: [&str; 5],
) -> Result<Candle, FeedError> {
    parse_ohlcv_fields(timestamp(date, session_date)?, fields)
}

/// Parse open, high, low, close and volume in that order. Decimal fields must
/// fit the canonical eight-place fixed-point representation. The caller must
/// establish the timestamp units, timezone, precision and applicable interval.
pub fn parse_ohlcv_fields(timestamp_ns: i64, fields: [&str; 5]) -> Result<Candle, FeedError> {
    let mut values = [0i64; 5];
    for (field, slot) in fields.into_iter().zip(&mut values) {
        *slot = fixed(field)?;
    }
    exact_candle(timestamp_ns, values)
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

#[cfg(test)]
mod fixed_tests {
    use super::*;
    #[test]
    fn amounts_do_not_pass_through_binary_float() {
        for (text, correct) in [
            ("0", 0),
            ("0.10", 10_000_000),
            ("0.00000001", 1),
            ("1e-8", 1),
            ("2.0000000000", 200_000_000),
            ("000000000000002.5E+1", 2_500_000_000),
            ("0.00000001000", 1),
            ("90071992.54740993", 9_007_199_254_740_993),
            ("92233720368.54775807", i64::MAX),
        ] {
            assert_eq!(fixed(text).unwrap(), correct, "{text}");
        }
        for text in [
            "",
            "e2",
            "1e",
            "1ee2",
            "1e-9",
            ".000000001",
            "-0.1",
            "92233720368.54775808",
            "1e2147483647",
            "NaN",
            "inf",
            "1..0",
            "1 0",
        ] {
            assert!(fixed(text).is_err(), "{text}");
        }
    }
}
