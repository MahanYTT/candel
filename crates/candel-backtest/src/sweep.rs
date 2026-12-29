// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! In-sample parameter sweep on supplied, observed bars. Ranks measurable per-observation
//! returns only; this procedure does not estimate PBO, DSR confidence or perform CPCV.

use crate::backtest::{BacktestConfig, BacktestEngine, BacktestError};
use candel_core::Candle;
use candel_script::SandboxLimits;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SweepStrategyTemplate {
    /// Sweeps `Fast EMA (X)` × `Slow EMA (Y)` momentum crossover
    #[default]
    EmaCross,
    /// Sweeps `RSI Length (X)` × `Trend Baseline EMA (Y)` mean-reversion
    RsiMeanReversion,
    /// Sweeps `Breakout High Lookback (X)` × `Exit Low Lookback (Y)` Donchian channel
    DonchianBreakout,
    /// Substitutes `{FAST}` and `{SLOW}` placeholders inside custom Candel Script
    CustomPlaceholders,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterSweepRequest {
    pub template: SweepStrategyTemplate,
    #[serde(default)]
    pub custom_source: Option<String>,
    pub fast_min: usize,
    pub fast_max: usize,
    pub fast_step: usize,
    pub slow_min: usize,
    pub slow_max: usize,
    pub slow_step: usize,
    /// Ignored legacy input; this in-sample calculation does not run CPCV.
    #[serde(default = "default_cpcv_folds")]
    pub cpcv_folds: usize,
    #[serde(default)]
    pub config: BacktestConfig,
}

fn default_cpcv_folds() -> usize {
    6
}

impl Default for ParameterSweepRequest {
    fn default() -> Self {
        Self {
            template: SweepStrategyTemplate::EmaCross,
            custom_source: None,
            fast_min: 5,
            fast_max: 25,
            fast_step: 2,
            slow_min: 16,
            slow_max: 56,
            slow_step: 4,
            cpcv_folds: 6,
            config: BacktestConfig {
                monte_carlo_runs: 0,
                ..BacktestConfig::default()
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SweepCellDto {
    pub row_idx: usize,
    pub col_idx: usize,
    pub fast_param: usize,
    pub slow_param: usize,
    pub valid: bool,
    pub total_return_pct: Option<f64>,
    pub sharpe_ratio: Option<f64>,
    pub sharpe_per_observation: Option<f64>,
    pub max_drawdown_pct: Option<f64>,
    pub profit_factor: Option<f64>,
    pub win_rate_pct: Option<f64>,
    pub trades: Option<usize>,
    /// Weighted mean of nearby measured in-sample, per-observation Sharpe scores, with a cliff penalty.
    pub plateau_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterSweepReport {
    pub template: SweepStrategyTemplate,
    pub fast_label: String,
    pub slow_label: String,
    pub fast_values: Vec<usize>,
    pub slow_values: Vec<usize>,
    pub cells: Vec<SweepCellDto>,
    pub total_combinations: usize,
    pub valid_combinations: usize,
    pub worker_threads: usize,
    pub execution_backend: String,
    pub elapsed_ms: Option<f64>,
    pub combinations_per_sec: Option<f64>,
    pub best_raw_cell: Option<SweepCellDto>,
    pub best_plateau_cell: Option<SweepCellDto>,
    pub winning_script_source: Option<String>,
    pub validation_method: String,
    /// Retained nullable compatibility fields: no such statistical procedure is performed by this grid.
    pub deflated_sharpe_ratio_pct: Option<f64>,
    pub cpcv_median_oos_sharpe: Option<f64>,
    pub probability_of_backtest_overfitting_pct: Option<f64>,
}

pub fn render_sweep_script(
    template: SweepStrategyTemplate,
    custom_source: Option<&str>,
    fast: usize,
    slow: usize,
) -> String {
    match template {
        SweepStrategyTemplate::EmaCross => format!(
            "// Candel Quant Cluster — Plateau-Optimal EMA {fast}/{slow} Strategy\n\
             let fast = ema(close, {fast})\n\
             let slow = ema(close, {slow})\n\
             let r = rsi(close, 14)\n\
             plot(fast, \"EMA {fast}\", \"#22d3ee\")\n\
             plot(slow, \"EMA {slow}\", \"#f59e0b\")\n\
             signal_long(crossover(fast, slow) and r > 44, \"EMA {fast}/{slow} Bull Cross\")\n\
             signal_short(crossunder(fast, slow) and r < 56, \"EMA {fast}/{slow} Bear Cross\")"
        ),
        SweepStrategyTemplate::RsiMeanReversion => format!(
            "// Candel Quant Cluster — RSI({fast}) + EMA({slow}) Institutional Reversion\n\
             let r = rsi(close, {fast})\n\
             let base = ema(close, {slow})\n\
             plot(base, \"Baseline EMA {slow}\", \"#b4c5ff\")\n\
             signal_long(r < 34 and close > base * 0.95, \"RSI({fast}) Oversold Reclaim\")\n\
             signal_short(r > 66 and close < base * 1.05, \"RSI({fast}) Overbought Fade\")"
        ),
        SweepStrategyTemplate::DonchianBreakout => format!(
            "// Candel Quant Cluster — Donchian {fast}/{slow} Asymmetric Volatility Breakout\n\
             let hi = highest(high, {fast})\n\
             let lo = lowest(low, {slow})\n\
             plot(hi, \"Donchian High {fast}\", \"#14b897\")\n\
             plot(lo, \"Donchian Low {slow}\", \"#f23645\")\n\
             signal_long(close > hi[1], \"Donchian {fast} Breakout\")\n\
             signal_short(close < lo[1], \"Donchian {slow} Breakdown\")"
        ),
        SweepStrategyTemplate::CustomPlaceholders => {
            let raw = custom_source.unwrap_or(
                "let f = ema(close, {FAST})\nlet s = ema(close, {SLOW})\nsignal_long(crossover(f, s), \"long\")\nsignal_short(crossunder(f, s), \"short\")",
            );
            raw.replace("{FAST}", &fast.to_string())
                .replace("{SLOW}", &slow.to_string())
        }
    }
}

pub fn run_parameter_sweep(
    candles: &[Candle],
    req: &ParameterSweepRequest,
    elapsed_override_ms: Option<f64>,
) -> Result<ParameterSweepReport, BacktestError> {
    if candles.len() < 30 {
        return Err(BacktestError::InsufficientData);
    }

    let invalid = |msg: &str| BacktestError::InvalidConfig(msg.to_owned());
    fn grid(min: usize, max: usize, step: usize, lower: usize) -> Option<Vec<usize>> {
        if min < lower || max < min || step == 0 || max > 50_000 || (max - min) / step >= 24 {
            return None;
        }
        Some((min..=max).step_by(step).collect())
    }
    let fast_values = grid(req.fast_min, req.fast_max, req.fast_step, 2).ok_or_else(|| {
        invalid("Invalid fast grid: at most 24 values between 2 and 50,000; no implicit changes")
    })?;
    let slow_values = grid(req.slow_min, req.slow_max, req.slow_step, 3).ok_or_else(|| {
        invalid("Invalid slow grid: at most 24 values between 3 and 50,000; no implicit changes")
    })?;
    if candles.len() > 50_000
        || candles
            .windows(2)
            .any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
        || candles.iter().any(|c| {
            c.volume.0 < 0
                || c.low.0 <= 0
                || c.low > c.open.min(c.close)
                || c.high < c.open.max(c.close)
        })
    {
        return Err(invalid(
            "Expected at most 50,000 chronological, distinct observed OHLCV rows",
        ));
    }
    if matches!(req.template, SweepStrategyTemplate::CustomPlaceholders)
        && !req
            .custom_source
            .as_deref()
            .is_some_and(|s| s.len() <= 65_536 && s.contains("{FAST}") && s.contains("{SLOW}"))
    {
        return Err(invalid(
            "A custom grid needs a supplied script containing {FAST} and {SLOW}, up to 64 KiB",
        ));
    }
    let rows = fast_values.len();
    let cols = slow_values.len();
    let total_combinations = rows * cols;
    if total_combinations == 0 {
        return Err(BacktestError::InvalidConfig(
            "parameter grid cannot be empty".to_string(),
        ));
    }

    let mut jobs = Vec::with_capacity(total_combinations);
    for (r, &fv) in fast_values.iter().enumerate() {
        for (c, &sv) in slow_values.iter().enumerate() {
            jobs.push((r, c, fv, sv));
        }
    }

    let mut cell_cfg = req.config.clone();
    cell_cfg.monte_carlo_runs = 0;

    #[cfg(not(target_arch = "wasm32"))]
    let t0 = std::time::Instant::now();

    let eval_job = |&(r, c, fv, sv): &(usize, usize, usize, usize)| -> SweepCellDto {
        let requires_ordering = matches!(req.template, SweepStrategyTemplate::EmaCross);
        if requires_ordering && fv >= sv {
            return SweepCellDto {
                row_idx: r,
                col_idx: c,
                fast_param: fv,
                slow_param: sv,
                valid: false,
                total_return_pct: None,
                sharpe_ratio: None,
                sharpe_per_observation: None,
                max_drawdown_pct: None,
                profit_factor: None,
                win_rate_pct: None,
                trades: None,
                plateau_score: None,
            };
        }

        let src = render_sweep_script(req.template, req.custom_source.as_deref(), fv, sv);
        match BacktestEngine::run_script(candles, &src, SandboxLimits::default(), &cell_cfg) {
            Ok(rep) => SweepCellDto {
                row_idx: r,
                col_idx: c,
                fast_param: fv,
                slow_param: sv,
                valid: true,
                total_return_pct: Some(rep.metrics.total_return_pct),
                sharpe_ratio: rep.metrics.sharpe_ratio,
                sharpe_per_observation: rep.metrics.sharpe_per_observation,
                max_drawdown_pct: Some(rep.metrics.max_drawdown_pct),
                profit_factor: rep.metrics.profit_factor,
                win_rate_pct: rep.metrics.win_rate_pct,
                trades: Some(rep.metrics.total_trades),
                plateau_score: None,
            },
            Err(_) => SweepCellDto {
                row_idx: r,
                col_idx: c,
                fast_param: fv,
                slow_param: sv,
                valid: false,
                total_return_pct: None,
                sharpe_ratio: None,
                sharpe_per_observation: None,
                max_drawdown_pct: None,
                profit_factor: None,
                win_rate_pct: None,
                trades: None,
                plateau_score: None,
            },
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    let (mut cells, worker_threads, execution_backend) = {
        use rayon::prelude::*;
        let out: Vec<SweepCellDto> = jobs.par_iter().map(eval_job).collect();
        (
            out,
            rayon::current_num_threads(),
            "rayon-multicore".to_string(),
        )
    };

    #[cfg(target_arch = "wasm32")]
    let (mut cells, worker_threads, execution_backend) = {
        let out: Vec<SweepCellDto> = jobs.iter().map(eval_job).collect();
        (out, 1usize, "wasm32-browser".to_string())
    };

    #[cfg(not(target_arch = "wasm32"))]
    let elapsed_ms = elapsed_override_ms
        .or_else(|| Some(t0.elapsed().as_secs_f64() * 1000.0))
        .filter(|n| n.is_finite() && *n > 0.0);
    #[cfg(target_arch = "wasm32")]
    let elapsed_ms = elapsed_override_ms.filter(|n| n.is_finite() && *n > 0.0);

    // Compute 8-neighbor smoothed Plateau Stability Score for every valid cell
    let sharpe_grid: Vec<Option<f64>> = cells
        .iter()
        .map(|cell| {
            if cell.valid && cell.trades.is_some_and(|x| x >= 2) {
                cell.sharpe_per_observation
            } else {
                None
            }
        })
        .collect();

    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            if !cells[idx].valid {
                continue;
            }
            let Some(center_s) = sharpe_grid[idx] else {
                continue;
            };
            let mut neighbor_sum = 0.0;
            let mut neighbor_w = 0.0;
            for dr in -1_isize..=1 {
                for dc in -1_isize..=1 {
                    let nr = (r as isize) + dr;
                    let nc = (c as isize) + dc;
                    if nr >= 0 && nr < (rows as isize) && nc >= 0 && nc < (cols as isize) {
                        let nidx = (nr as usize) * cols + (nc as usize);
                        if let Some(ns) = sharpe_grid[nidx] {
                            let w = if dr == 0 && dc == 0 { 2.5 } else { 1.0 };
                            neighbor_sum += ns * w;
                            neighbor_w += w;
                        }
                    }
                }
            }
            let smoothed = if neighbor_w > 0.0 {
                neighbor_sum / neighbor_w
            } else {
                center_s
            };
            // Penalize sharp cliff drop-offs relative to neighbors
            let cliff_penalty = (center_s - smoothed).abs() * 0.25;
            cells[idx].plateau_score = Some(smoothed - cliff_penalty);
        }
    }

    let valid_cells: Vec<&SweepCellDto> = cells.iter().filter(|c| c.valid).collect();
    let valid_combinations = valid_cells.len();

    let best_raw_cell = valid_cells
        .iter()
        .copied()
        .filter(|c| c.sharpe_per_observation.is_some() && c.trades.is_some_and(|n| n >= 2))
        .max_by(|a, b| {
            a.sharpe_per_observation
                .partial_cmp(&b.sharpe_per_observation)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned();

    let best_plateau_cell = valid_cells
        .iter()
        .copied()
        .filter(|c| c.plateau_score.is_some() && c.trades.is_some_and(|n| n >= 2))
        .max_by(|a, b| {
            a.plateau_score
                .partial_cmp(&b.plateau_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned()
        .or_else(|| best_raw_cell.clone());

    let chosen = best_plateau_cell
        .as_ref()
        .or(best_raw_cell.as_ref())
        .cloned();

    let winning_script_source = chosen.as_ref().map(|w| {
        render_sweep_script(
            req.template,
            req.custom_source.as_deref(),
            w.fast_param,
            w.slow_param,
        )
    });
    let (fast_label, slow_label) = match req.template {
        SweepStrategyTemplate::EmaCross => ("Fast EMA".to_string(), "Slow EMA".to_string()),
        SweepStrategyTemplate::RsiMeanReversion => {
            ("RSI Period".to_string(), "Baseline EMA".to_string())
        }
        SweepStrategyTemplate::DonchianBreakout => {
            ("Entry High N".to_string(), "Exit Low N".to_string())
        }
        SweepStrategyTemplate::CustomPlaceholders => {
            ("{FAST} Param".to_string(), "{SLOW} Param".to_string())
        }
    };

    let combinations_per_sec =
        elapsed_ms.and_then(|ms| crate::portfolio::ratio(total_combinations as f64 * 1000.0, ms));

    Ok(ParameterSweepReport {
        template: req.template,
        fast_label,
        slow_label,
        fast_values,
        slow_values,
        cells,
        total_combinations,
        valid_combinations,
        worker_threads,
        execution_backend,
        elapsed_ms,
        combinations_per_sec,
        best_raw_cell,
        best_plateau_cell,
        winning_script_source,
        validation_method:"In-sample parameter grid. Ranking and neighborhood scores use measurable per-observation Sharpe on the supplied data; not a held-out result or a probability. DSR, CPCV and PBO are not computed.".into(),
        deflated_sharpe_ratio_pct:None,cpcv_median_oos_sharpe:None,probability_of_backtest_overfitting_pct:None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::generate_synthetic_candles;

    #[test]
    fn empty_evidence_does_not_manufacture_a_winner_or_accept_larger_grid() {
        let mut candles = generate_synthetic_candles(80, 100., 23);
        for c in &mut candles {
            let p = candel_core::Price::from_f64(100.);
            c.open = p;
            c.high = p;
            c.low = p;
            c.close = p;
        }
        let req = ParameterSweepRequest {
            fast_min: 3,
            fast_max: 4,
            fast_step: 1,
            slow_min: 8,
            slow_max: 9,
            slow_step: 1,
            ..Default::default()
        };
        let rep = run_parameter_sweep(&candles, &req, None).unwrap();
        assert_eq!(rep.valid_combinations, 4);
        assert!(rep.cells.iter().all(|c| c.trades == Some(0)
            && c.plateau_score.is_none()
            && c.sharpe_per_observation.is_none()));
        assert!(
            rep.best_raw_cell.is_none()
                && rep.best_plateau_cell.is_none()
                && rep.winning_script_source.is_none()
        );
        assert!(run_parameter_sweep(
            &candles,
            &ParameterSweepRequest {
                fast_max: usize::MAX,
                ..req.clone()
            },
            None
        )
        .is_err());
        assert!(run_parameter_sweep(
            &candles,
            &ParameterSweepRequest {
                fast_max: 27,
                ..req
            },
            None
        )
        .is_err());
    }
    #[test]
    fn in_sample_parameter_grid_does_not_claim_held_out_statistics() {
        let candles = generate_synthetic_candles(240, 135.0, 2026_2000);
        let req = ParameterSweepRequest {
            template: SweepStrategyTemplate::EmaCross,
            custom_source: None,
            fast_min: 5,
            fast_max: 15,
            fast_step: 5,
            slow_min: 18,
            slow_max: 34,
            slow_step: 8,
            cpcv_folds: 5,
            config: BacktestConfig {
                monte_carlo_runs: 0,
                ..BacktestConfig::default()
            },
        };

        let rep = run_parameter_sweep(&candles, &req, None).expect("parameter sweep should pass");
        assert_eq!(rep.fast_values, vec![5, 10, 15]);
        assert_eq!(rep.slow_values, vec![18, 26, 34]);
        assert_eq!(rep.total_combinations, 9);
        assert_eq!(rep.valid_combinations, 9);
        assert!(rep.best_plateau_cell.is_some());
        assert!(
            rep.deflated_sharpe_ratio_pct.is_none()
                && rep.cpcv_median_oos_sharpe.is_none()
                && rep.probability_of_backtest_overfitting_pct.is_none()
        );
        assert!(rep
            .winning_script_source
            .as_deref()
            .unwrap()
            .contains("ema(close,"));
    }
}
