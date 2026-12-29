// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_backtest::{BacktestConfig, BacktestEngine, PerformanceMetrics};
use candel_core::Candle;
use candel_script::SandboxLimits;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyLabConfig {
    /// Fraction of candles used for in-sample evaluation (default 0.70).
    pub train_split: f64,
    /// Minimum out-of-sample trades required to pass walk-forward validation.
    pub min_oos_trades: usize,
    pub backtest: BacktestConfig,
}

impl StrategyLabConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !(0.5..=0.85).contains(&self.train_split) || !(1..=50_000).contains(&self.min_oos_trades)
        {
            return Err("Supply a training fraction from 0.50 to 0.85 and a positive minimum of up to 50,000 held-out trades.".into());
        }
        self.backtest.validate().map_err(|e| e.to_string())
    }
}
impl Default for StrategyLabConfig {
    fn default() -> Self {
        Self {
            train_split: 0.70,
            min_oos_trades: 1,
            backtest: BacktestConfig {
                monte_carlo_runs: 200,
                ..Default::default()
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateEvaluation {
    pub name: String,
    pub source: String,
    pub in_sample: PerformanceMetrics,
    pub out_of_sample: PerformanceMetrics,
    /// Test return divided by absolute training return when defined. Not a probability.
    pub walk_forward_ratio: Option<f64>,
    pub passed_walk_forward: bool,
    pub composite_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyLabReport {
    pub winner: Option<CandidateEvaluation>,
    pub candidates: Vec<CandidateEvaluation>,
    pub train_bars: usize,
    pub test_bars: usize,
    pub selection_basis: String,
}

/// Historical comparison of four fixed scripts on separated training and test periods.
/// Reports the supplied observations, not a forecast or a probability of generalization.
pub struct StrategyLab;

impl StrategyLab {
    fn candidate_library() -> Vec<(&'static str, &'static str)> {
        vec![
            (
                "EMA 9/21 Momentum Cross",
                r##"let fast = ema(close, 9)
let slow = ema(close, 21)
let r = rsi(close, 14)
plot(fast, "EMA 9", "#4f46e5")
plot(slow, "EMA 21", "#f59e0b")
signal_long(crossover(fast, slow) and r > 45, "EMA 9/21 bull cross")
signal_short(crossunder(fast, slow) and r < 55, "EMA 9/21 bear cross")"##,
            ),
            (
                "Fast EMA 5/13 Impulse",
                r##"let f = ema(close, 5)
let s = ema(close, 13)
plot(f, "EMA 5", "#06b6d4")
plot(s, "EMA 13", "#a855f7")
signal_long(crossover(f, s), "Fast impulse long")
signal_short(crossunder(f, s), "Fast impulse short")"##,
            ),
            (
                "RSI 14 Mean Reversion",
                r##"let r = rsi(close, 14)
let trend = ema(close, 50)
plot(trend, "EMA 50", "#f59e0b")
signal_long(r < 32 and close > trend * 0.96, "RSI oversold bounce")
signal_short(r > 68 and close < trend * 1.04, "RSI overbought fade")"##,
            ),
            (
                "Donchian 20 Breakout",
                r##"let hi = highest(high, 20)
let lo = lowest(low, 20)
plot(hi, "High 20", "#22c55e")
plot(lo, "Low 20", "#ef4444")
signal_long(close > hi[1], "20-bar high breakout")
signal_short(close < lo[1], "20-bar low breakdown")"##,
            ),
        ]
    }

    pub fn evolve(candles: &[Candle], config: &StrategyLabConfig) -> StrategyLabReport {
        let unavailable = |reason: String| StrategyLabReport {
            winner: None,
            candidates: vec![],
            train_bars: 0,
            test_bars: 0,
            selection_basis: reason,
        };
        if let Err(e) = config.validate() {
            return unavailable(e);
        }
        if let Err(e) = BacktestEngine::validate_observations(candles) {
            return unavailable(e.to_string());
        }
        let split = (candles.len() as f64 * config.train_split).round() as usize;
        if split < 25 || candles.len() - split < 15 {
            return unavailable("The requested split needs at least 25 training and 15 held-out observations; no split or strategy was substituted.".into());
        }
        // Only performance metrics are returned; no bootstrap is used to choose or evaluate a candidate.
        let config_for_bars = BacktestConfig {
            monte_carlo_runs: 0,
            ..config.backtest.clone()
        };
        let train = &candles[..split];
        let test = &candles[split..];

        let mut evaluated = Vec::new();
        for (name, source) in Self::candidate_library() {
            let Ok(is_rep) = BacktestEngine::run_script(
                train,
                source,
                SandboxLimits::default(),
                &config_for_bars,
            ) else {
                continue;
            };
            let Ok(oos_rep) = BacktestEngine::run_script(
                test,
                source,
                SandboxLimits::default(),
                &config_for_bars,
            ) else {
                continue;
            };

            let is_ret = is_rep.metrics.total_return_pct;
            let oos_ret = oos_rep.metrics.total_return_pct;
            let wf_ratio = if is_ret.abs() > 1e-12 {
                Some(oos_ret / is_ret.abs())
            } else {
                None
            };
            let passed = oos_rep.metrics.total_trades >= config.min_oos_trades
                && oos_rep.metrics.max_drawdown_pct < 35.0;

            // Select on the training data alone; test outcomes cannot change who was selected.
            let composite_score = is_ret - is_rep.metrics.max_drawdown_pct;
            evaluated.push(CandidateEvaluation {
                name: name.into(),
                source: source.into(),
                in_sample: is_rep.metrics,
                out_of_sample: oos_rep.metrics,
                walk_forward_ratio: wf_ratio,
                passed_walk_forward: passed,
                composite_score,
            });
        }

        evaluated.sort_by(|a, b| b.composite_score.total_cmp(&a.composite_score));
        let winner = evaluated
            .iter()
            .find(|c| c.in_sample.total_trades > 0)
            .cloned();

        StrategyLabReport {
            winner,
            candidates: evaluated,
            train_bars: train.len(),
            test_bars: test.len(),
            selection_basis:"Ranked on the training return percentage minus training peak drawdown percentage; at least one training trade required for a selection. The separate test period was not used for ranking.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::generate_synthetic_candles;

    #[test]
    fn rejects_invalid_or_impossible_split_instead_of_changing_it() {
        let c = generate_synthetic_candles(60, 100., 23);
        for f in [0.2, 0.99, f64::NAN] {
            let r = StrategyLab::evolve(
                &c,
                &StrategyLabConfig {
                    train_split: f,
                    ..Default::default()
                },
            );
            assert!(r.winner.is_none() && r.candidates.is_empty());
            assert_eq!(r.train_bars, 0);
        }
        let r = StrategyLab::evolve(&c[..40], &StrategyLabConfig::default());
        assert!(r.selection_basis.contains("no split"));
        assert_eq!(r.test_bars, 0);
    }
    #[test]
    fn held_out_prices_cannot_choose_the_training_winner() {
        let original = generate_synthetic_candles(240, 100., 60);
        let cfg = StrategyLabConfig::default();
        let a = StrategyLab::evolve(&original, &cfg);
        let mut changed = original.clone();
        for (i, c) in changed[a.train_bars..].iter_mut().enumerate() {
            let v = candel_core::Price::from_f64(if i % 2 == 0 { 101. } else { 65. });
            c.high = v;
            c.low = v;
            c.open = v;
            c.close = v;
        }
        let b = StrategyLab::evolve(&changed, &cfg);
        assert_eq!(
            a.winner.as_ref().unwrap().name,
            b.winner.as_ref().unwrap().name
        );
        assert_eq!(
            a.candidates
                .iter()
                .map(|c| (&c.name, c.composite_score))
                .collect::<Vec<_>>(),
            b.candidates
                .iter()
                .map(|c| (&c.name, c.composite_score))
                .collect::<Vec<_>>()
        );
        assert!(a
            .candidates
            .iter()
            .zip(&b.candidates)
            .any(|(x, y)| x.out_of_sample.total_return_pct != y.out_of_sample.total_return_pct));
    }
    #[test]
    fn strategy_lab_evaluates_and_ranks_candidates_walk_forward() {
        let candles = generate_synthetic_candles(240, 100.0, 60);
        let report = StrategyLab::evolve(&candles, &StrategyLabConfig::default());
        assert_eq!(report.candidates.len(), 4);
        assert!(report.winner.is_some());
        assert!(report.train_bars > 0 && report.test_bars > 0);
    }
}
