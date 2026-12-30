// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_core::Candle;

/// Represents a missing interval between two stored candles for automatic backfill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeGap {
    pub start_ns: i64,
    pub end_ns: i64,
    pub missing_bars: usize,
}

/// Detect only proven missing buckets on a continuous fixed-duration grid.
/// Do not use this as a holiday/session-aware equity gap detector. A pair
/// that is backward or not aligned to the same grid is not evidence for a
/// specific missing interval. Arithmetic remains defined at timestamp limits.
pub fn detect_gaps(candles: &[Candle], step_ns: i64) -> Vec<TimeGap> {
    if step_ns <= 0 {
        return Vec::new();
    }
    let step = i128::from(step_ns);
    candles
        .windows(2)
        .filter_map(|pair| {
            let prev = i128::from(pair[0].timestamp_ns);
            let next = i128::from(pair[1].timestamp_ns);
            let delta = next - prev;
            if delta <= step || delta % step != 0 {
                return None;
            }
            Some(TimeGap {
                start_ns: i64::try_from(prev + step).ok()?,
                end_ns: i64::try_from(next - step).ok()?,
                missing_bars: usize::try_from(delta / step - 1).ok()?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Price, Quantity};

    fn bar_at(ts: i64) -> Candle {
        Candle {
            timestamp_ns: ts,
            open: Price::from_f64(100.0),
            high: Price::from_f64(101.0),
            low: Price::from_f64(99.0),
            close: Price::from_f64(100.5),
            volume: Quantity::from_f64(10.0),
        }
    }

    #[test]
    fn does_not_guess_from_irregular_reverse_or_extreme_timestamps() {
        assert!(detect_gaps(&[bar_at(0), bar_at(25)], 10).is_empty());
        assert!(detect_gaps(&[bar_at(50), bar_at(0)], 10).is_empty());
        let g = detect_gaps(&[bar_at(i64::MIN + 1), bar_at(i64::MAX)], i64::MAX);
        assert_eq!(
            g,
            vec![TimeGap {
                start_ns: 0,
                end_ns: 0,
                missing_bars: 1
            }]
        );
    }
    #[test]
    fn detects_missing_bar_ranges() {
        let step = 60_000_000_000_i64;
        let bars = vec![bar_at(0), bar_at(step), bar_at(step * 5)];
        let gaps = detect_gaps(&bars, step);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].missing_bars, 3);
        assert_eq!(gaps[0].start_ns, step * 2);
        assert_eq!(gaps[0].end_ns, step * 4);
    }
}
