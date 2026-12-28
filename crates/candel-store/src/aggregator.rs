// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
use candel_core::{Candle, Quantity, Tick, Timeframe};
use chrono::{DateTime, Datelike, NaiveDate, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarUpdate {
    pub candle: Candle,
    pub is_closed: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AggregationError {
    #[error("bar interval must be positive")]
    ZeroInterval,
    #[error("range/renko candles are not implemented by the tick aggregator")]
    Unsupported,
    #[error("bar timestamp or duration is not representable")]
    TimeOutOfRange,
    #[error("a trade must report a positive quantity")]
    InvalidQuantity,
    #[error("aggregated volume exceeds fixed-point capacity")]
    VolumeOverflow,
    #[error("trade arrived after its bar closed or out of sequence for count bars")]
    Late,
}
/// Aggregate actual trade observations into continuous UTC time buckets or
/// tick-count bars. This is not an exchange-calendar or market-session model.
/// Missing intervals remain missing. No synthetic price, volume or fallback
/// timeframe is ever emitted.
#[derive(Debug, Clone)]
pub struct BarAggregator {
    timeframe: Timeframe,
    current: Option<Candle>,
    tick_count: u32,
    first_ns: Option<i64>,
    last_ns: Option<i64>,
}
impl BarAggregator {
    /// Compatibility constructor. Prefer try_new to surface unsupported
    /// settings immediately. An invalid setting cannot produce any bars.
    pub fn new(timeframe: Timeframe) -> Self {
        Self {
            timeframe,
            current: None,
            tick_count: 0,
            first_ns: None,
            last_ns: None,
        }
    }
    pub fn try_new(timeframe: Timeframe) -> Result<Self, AggregationError> {
        validate(timeframe)?;
        Ok(Self::new(timeframe))
    }
    pub fn timeframe(&self) -> Timeframe {
        self.timeframe
    }
    pub fn current_bar(&self) -> Option<Candle> {
        self.current
    }
    /// None for calendar months, ticks, or unsupported/unrepresentable spans.
    pub fn duration_ns(&self) -> Option<i64> {
        duration(self.timeframe).ok().flatten()
    }
    /// Legacy convenience: invalid/late inputs do not emit phantom updates.
    pub fn push_tick(&mut self, tick: Tick) -> Vec<BarUpdate> {
        self.try_push_tick(tick).unwrap_or_default()
    }
    pub fn try_push_tick(&mut self, t: Tick) -> Result<Vec<BarUpdate>, AggregationError> {
        validate(self.timeframe)?;
        if t.quantity.0 <= 0 {
            return Err(AggregationError::InvalidQuantity);
        }
        if let Timeframe::Ticks(n) = self.timeframe {
            if self.last_ns.is_some_and(|last| last > t.timestamp_ns) {
                return Err(AggregationError::Late);
            }
            let bar = match self.current {
                None => new_bar(t, t.timestamp_ns),
                Some(b) => merged(b, t, true, false)?,
            };
            self.tick_count += 1;
            self.last_ns = Some(t.timestamp_ns);
            let closed = self.tick_count == n;
            self.current = if closed { None } else { Some(bar) };
            if closed {
                self.tick_count = 0;
            }
            return Ok(vec![BarUpdate {
                candle: bar,
                is_closed: closed,
            }]);
        }
        let timestamp = bucket(self.timeframe, t.timestamp_ns)?;
        let mut out = Vec::with_capacity(2);
        if let Some(old) = self.current {
            if timestamp < old.timestamp_ns {
                return Err(AggregationError::Late);
            }
            if timestamp == old.timestamp_ns {
                let first = self.first_ns.is_some_and(|ns| t.timestamp_ns < ns);
                let last = self.last_ns.is_none_or(|ns| t.timestamp_ns >= ns);
                let bar = merged(old, t, last, first)?;
                self.current = Some(bar);
                if first {
                    self.first_ns = Some(t.timestamp_ns);
                }
                if last {
                    self.last_ns = Some(t.timestamp_ns);
                }
                out.push(BarUpdate {
                    candle: bar,
                    is_closed: false,
                });
                return Ok(out);
            }
            out.push(BarUpdate {
                candle: old,
                is_closed: true,
            });
        }
        let bar = new_bar(t, timestamp);
        self.current = Some(bar);
        self.first_ns = Some(t.timestamp_ns);
        self.last_ns = Some(t.timestamp_ns);
        out.push(BarUpdate {
            candle: bar,
            is_closed: false,
        });
        Ok(out)
    }
}
fn validate(tf: Timeframe) -> Result<(), AggregationError> {
    duration(tf).map(|_| ())
}
fn duration(tf: Timeframe) -> Result<Option<i64>, AggregationError> {
    let (n, seconds) = match tf {
        Timeframe::Range(_) | Timeframe::Renko(_) => return Err(AggregationError::Unsupported),
        Timeframe::Months(0) | Timeframe::Ticks(0) => return Err(AggregationError::ZeroInterval),
        Timeframe::Months(_) | Timeframe::Ticks(_) => return Ok(None),
        Timeframe::Seconds(n) => (n, 1),
        Timeframe::Minutes(n) => (n, 60),
        Timeframe::Hours(n) => (n, 3600),
        Timeframe::Days(n) => (n, 86400),
        Timeframe::Weeks(n) => (n, 604800),
    };
    if n == 0 {
        return Err(AggregationError::ZeroInterval);
    }
    i64::from(n)
        .checked_mul(seconds)
        .and_then(|v| v.checked_mul(1_000_000_000))
        .map(Some)
        .ok_or(AggregationError::TimeOutOfRange)
}
fn bucket(tf: Timeframe, ts: i64) -> Result<i64, AggregationError> {
    if let Timeframe::Months(n) = tf {
        let d = DateTime::<Utc>::from_timestamp_nanos(ts);
        let rel = (i64::from(d.year()) - 1970) * 12 + i64::from(d.month0());
        let index = rel.div_euclid(i64::from(n)) * i64::from(n);
        let y = i32::try_from(index.div_euclid(12) + 1970)
            .map_err(|_| AggregationError::TimeOutOfRange)?;
        let m = (index.rem_euclid(12) + 1) as u32;
        return NaiveDate::from_ymd_opt(y, m, 1)
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .and_then(|d| d.and_utc().timestamp_nanos_opt())
            .ok_or(AggregationError::TimeOutOfRange);
    }
    let step = i128::from(duration(tf)?.ok_or(AggregationError::Unsupported)?);
    let anchor = if matches!(tf, Timeframe::Weeks(_)) {
        -3i128 * 86_400_000_000_000
    } else {
        0
    };
    i64::try_from((i128::from(ts) - anchor).div_euclid(step) * step + anchor)
        .map_err(|_| AggregationError::TimeOutOfRange)
}
fn new_bar(t: Tick, ts: i64) -> Candle {
    Candle {
        timestamp_ns: ts,
        open: t.price,
        high: t.price,
        low: t.price,
        close: t.price,
        volume: t.quantity,
    }
}
fn merged(mut bar: Candle, t: Tick, close: bool, open: bool) -> Result<Candle, AggregationError> {
    let volume = bar
        .volume
        .0
        .checked_add(t.quantity.0)
        .ok_or(AggregationError::VolumeOverflow)?;
    bar.high = bar.high.max(t.price);
    bar.low = bar.low.min(t.price);
    if close {
        bar.close = t.price;
    }
    if open {
        bar.open = t.price;
    }
    bar.volume = Quantity(volume);
    Ok(bar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::Price;

    fn tick(ns: i64, price: i64, quantity: i64) -> Tick {
        Tick {
            timestamp_ns: ns,
            price: Price(price),
            quantity: Quantity(quantity),
            is_buyer_maker: false,
        }
    }
    fn stamp(y: i32, m: u32, d: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_nanos_opt()
            .unwrap()
    }
    fn midnight(y: i32, m: u32, d: u32) -> i64 {
        stamp(y, m, d) - 43_200 * 1_000_000_000
    }
    #[test]
    fn trade_buckets_follow_calendar_months_and_iso_weeks_not_fixed_months() {
        let mut a = BarAggregator::try_new(Timeframe::Months(1)).unwrap();
        assert_eq!(a.duration_ns(), None);
        assert_eq!(
            a.try_push_tick(tick(stamp(2024, 2, 29), 10, 1)).unwrap()[0]
                .candle
                .timestamp_ns,
            midnight(2024, 2, 1)
        );
        let next = a.try_push_tick(tick(stamp(2024, 3, 1), 12, 2)).unwrap();
        assert!(next[0].is_closed);
        assert_eq!(next[1].candle.timestamp_ns, midnight(2024, 3, 1));
        let mut w = BarAggregator::try_new(Timeframe::Weeks(1)).unwrap();
        assert_eq!(
            w.try_push_tick(tick(stamp(2024, 3, 3), 9, 2)).unwrap()[0]
                .candle
                .timestamp_ns,
            midnight(2024, 2, 26)
        );
        assert_eq!(
            w.try_push_tick(tick(stamp(2024, 3, 4), 9, 2)).unwrap()[1]
                .candle
                .timestamp_ns,
            midnight(2024, 3, 4)
        );
    }
    #[test]
    fn bad_timeframes_and_quantities_do_not_turn_into_fake_minute_bars() {
        for tf in [
            Timeframe::Seconds(0),
            Timeframe::Ticks(0),
            Timeframe::Months(0),
            Timeframe::Renko(5),
            Timeframe::Range(2),
            Timeframe::Days(u32::MAX),
        ] {
            assert!(BarAggregator::try_new(tf).is_err());
            assert!(BarAggregator::new(tf).push_tick(tick(1, 1, 1)).is_empty());
        }
        let mut a = BarAggregator::try_new(Timeframe::Seconds(1)).unwrap();
        assert!(a.try_push_tick(tick(10, 4, 0)).is_err());
        a.try_push_tick(tick(53, 5, i64::MAX)).unwrap();
        let before = a.current_bar();
        assert!(a.try_push_tick(tick(54, 9, 1)).is_err());
        assert_eq!(a.current_bar(), before);
    }
    #[test]
    fn active_time_bar_orders_open_and_close_by_event_time_but_never_reopens_a_closed_bar() {
        let mut a = BarAggregator::try_new(Timeframe::Seconds(1)).unwrap();
        a.try_push_tick(tick(60, 200, 2)).unwrap();
        a.try_push_tick(tick(80, 400, 2)).unwrap();
        let update = a.try_push_tick(tick(10, 100, 3)).unwrap()[0].candle;
        assert_eq!(
            (update.open.0, update.close.0, update.volume.0),
            (100, 400, 7)
        );
        a.try_push_tick(tick(1_000_000_000, 8, 1)).unwrap();
        let state = a.current_bar();
        assert_eq!(
            a.try_push_tick(tick(100, 300, 4)),
            Err(AggregationError::Late)
        );
        assert_eq!(a.current_bar(), state);
    }
    #[test]
    fn count_bars_do_not_reorder_or_silently_count_invalid_trades() {
        let mut a = BarAggregator::try_new(Timeframe::Ticks(2)).unwrap();
        assert!(!a.try_push_tick(tick(20, -4, 1)).unwrap()[0].is_closed);
        assert_eq!(
            a.try_push_tick(tick(10, 10, 1)),
            Err(AggregationError::Late)
        );
        let done = a.try_push_tick(tick(21, 3, 5)).unwrap()[0];
        assert!(done.is_closed);
        assert_eq!(done.candle.volume, Quantity(6));
        assert_eq!(a.try_push_tick(tick(20, 0, 1)), Err(AggregationError::Late));
        assert!(!a.try_push_tick(tick(23, 5, 1)).unwrap()[0].is_closed);
    }
    #[test]
    fn aggregates_ticks_and_rolls_bar_cleanly() {
        let mut agg = BarAggregator::new(Timeframe::Minutes(1));
        let t0 = 1_700_000_040_000_000_000_i64; // inside minute bucket
        let u1 = agg.push_tick(Tick {
            timestamp_ns: t0,
            price: Price::from_f64(100.0),
            quantity: Quantity::from_f64(1.5),
            is_buyer_maker: false,
        });
        assert_eq!(u1.len(), 1);
        assert!(!u1[0].is_closed);

        let u2 = agg.push_tick(Tick {
            timestamp_ns: t0 + 10_000_000_000,
            price: Price::from_f64(105.0),
            quantity: Quantity::from_f64(2.0),
            is_buyer_maker: false,
        });
        assert_eq!(u2[0].candle.high, Price::from_f64(105.0));
        assert_eq!(u2[0].candle.volume, Quantity::from_f64(3.5));

        // Next minute bucket forces close + new bar open
        let u3 = agg.push_tick(Tick {
            timestamp_ns: t0 + 60_000_000_000,
            price: Price::from_f64(102.0),
            quantity: Quantity::from_f64(0.5),
            is_buyer_maker: true,
        });
        assert_eq!(u3.len(), 2);
        assert!(u3[0].is_closed);
        assert_eq!(u3[0].candle.close, Price::from_f64(105.0));
        assert!(!u3[1].is_closed);
        assert_eq!(u3[1].candle.open, Price::from_f64(102.0));
    }
}
