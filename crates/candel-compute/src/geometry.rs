// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_core::Price;

/// Default TradingView Fibonacci retracement ratios.
pub const DEFAULT_FIB_RATIOS: &[f32] = &[0.0, 0.236, 0.382, 0.5, 0.618, 0.786, 1.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FibLevel {
    pub ratio: f32,
    pub price: Price,
}

/// Computes exact fixed-point Fibonacci price levels between two anchor prices.
pub fn compute_fib_levels(start: Price, end: Price, ratios: &[f32]) -> Vec<FibLevel> {
    let s = start.to_f64();
    let e = end.to_f64();
    let span = s - e;
    ratios
        .iter()
        .map(|&ratio| FibLevel {
            ratio,
            price: Price::from_f64(e + span * f64::from(ratio)),
        })
        .collect()
}

/// Risk/Reward metrics for LongPosition and ShortPosition chart tools.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RiskReward {
    pub risk_abs: f64,
    pub reward_abs: f64,
    pub risk_pct: f64,
    pub reward_pct: f64,
    pub rr_ratio: f64,
}

pub fn compute_risk_reward(
    entry: Price,
    stop_loss: Price,
    take_profit: Price,
    is_long: bool,
) -> RiskReward {
    let e = entry.to_f64();
    let sl = stop_loss.to_f64();
    let tp = take_profit.to_f64();

    let (risk_abs, reward_abs) = if is_long {
        ((e - sl).max(0.0), (tp - e).max(0.0))
    } else {
        ((sl - e).max(0.0), (e - tp).max(0.0))
    };

    let risk_pct = if e.abs() > 1e-12 {
        (risk_abs / e) * 100.0
    } else {
        0.0
    };
    let reward_pct = if e.abs() > 1e-12 {
        (reward_abs / e) * 100.0
    } else {
        0.0
    };
    let rr_ratio = if risk_abs > 1e-12 {
        reward_abs / risk_abs
    } else {
        0.0
    };

    RiskReward {
        risk_abs,
        reward_abs,
        risk_pct,
        reward_pct,
        rr_ratio,
    }
}

/// Squared Euclidean distance from point `(px, py)` to line segment `(x1, y1)-(x2, y2)`.
/// Used for instant hover/selection hit-testing of trendlines, channels, and rays.
pub fn point_to_segment_distance_sq(px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-9_f32 {
        let ex = px - x1;
        let ey = py - y1;
        return ex * ex + ey * ey;
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0_f32, 1.0_f32);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    let ex = px - proj_x;
    let ey = py - proj_y;
    ex * ex + ey * ey
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fib_and_rr_and_hit_test_math() {
        let levels = compute_fib_levels(
            Price::from_f64(100.0),
            Price::from_f64(200.0),
            &[0.0, 0.5, 1.0],
        );
        assert_eq!(levels[0].price, Price::from_f64(200.0));
        assert_eq!(levels[1].price, Price::from_f64(150.0));
        assert_eq!(levels[2].price, Price::from_f64(100.0));

        let rr = compute_risk_reward(
            Price::from_f64(100.0),
            Price::from_f64(95.0),
            Price::from_f64(115.0),
            true,
        );
        assert!((rr.rr_ratio - 3.0).abs() < 1e-9);

        let d2 =
            point_to_segment_distance_sq(5.0_f32, 3.0_f32, 0.0_f32, 0.0_f32, 10.0_f32, 0.0_f32);
        assert!((d2 - 9.0_f32).abs() < 1e-6_f32);
    }
}
