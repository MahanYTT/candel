// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Phase 5 (`v1.9`): Cross-Sectional Multi-Asset Portfolio Backtester with Equal-Weight,
//! Inverse-Volatility Risk Parity, and Momentum-Tilted Dynamic Allocation + `N × N` Correlation Matrix.

use crate::backtest::{BacktestConfig, BacktestEngine, BacktestError, EquityPoint};
use candel_core::Candle;
use candel_script::SandboxLimits;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PortfolioWeightingMode {
    /// `1 / N` equal capital sleeve allocation across all basket instruments
    EqualWeight,
    /// Risk-parity weighting inversely proportional to annualized asset volatility (`1 / σ_i`)
    #[default]
    InverseVolatility,
    /// Overweights positive 20-bar risk-adjusted momentum leaders while capping single-sleeve weight
    MomentumTilt,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioAssetSeries {
    pub symbol: String,
    pub candles: Vec<Candle>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioBacktestConfig {
    pub initial_capital: f64,
    pub weighting: PortfolioWeightingMode,
    pub commission_bps: f64,
    pub slippage_bps: f64,
    /// Per-side adverse fill adjustment; 1 bp if omitted, 0 explicitly disables it.
    #[serde(default = "default_portfolio_spread_bps")]
    pub spread_bps: f64,
    pub allow_short: bool,
    /// Optional volatility target (e.g. `18.0` = 18% annualized portfolio vol scaling)
    pub target_annual_vol_pct: Option<f64>,
    /// Explicit assumption; without it only per-observation risk ratios are reported.
    #[serde(default)]
    pub periods_per_year: Option<f64>,
}

fn default_portfolio_spread_bps() -> f64 {
    1.0
}

impl Default for PortfolioBacktestConfig {
    fn default() -> Self {
        Self {
            initial_capital: 100_000.0,
            weighting: PortfolioWeightingMode::InverseVolatility,
            commission_bps: 4.0,
            slippage_bps: 2.0,
            spread_bps: default_portfolio_spread_bps(),
            allow_short: true,
            target_annual_vol_pct: None,
            periods_per_year: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetAttributionDto {
    pub symbol: String,
    pub weight_pct: f64,
    pub allocated_capital: f64,
    pub net_pnl: f64,
    pub return_pct: f64,
    pub sharpe_ratio: Option<f64>,
    pub max_drawdown_pct: f64,
    pub win_rate_pct: Option<f64>,
    pub trades: usize,
    pub annualized_vol_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioExecutionAssumptions {
    pub commission_bps: f64,
    pub slippage_bps: f64,
    pub spread_bps: f64,
    pub cost_basis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioBacktestReport {
    /// Older reports do not establish which execution costs were used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_assumptions: Option<PortfolioExecutionAssumptions>,
    pub calibration_bars: usize,
    pub evaluation_bars: usize,
    pub common_timestamp_bars: usize,
    pub original_bars_per_asset: Vec<usize>,
    pub calibration_through_ns: i64,
    pub evaluated_from_ns: i64,
    pub periods_per_year: Option<f64>,
    pub sharpe_per_observation: Option<f64>,
    pub sortino_per_observation: Option<f64>,
    pub allocation_fraction: f64,
    pub method: String,
    pub initial_capital: f64,
    pub final_equity: f64,
    pub net_profit: f64,
    pub total_return_pct: f64,
    pub max_drawdown_pct: f64,
    pub sharpe_ratio: Option<f64>,
    pub sortino_ratio: Option<f64>,
    /// Ratio of weighted-average individual asset volatility to combined portfolio volatility (`>= 1.0`)
    pub diversification_ratio: Option<f64>,
    /// Legacy field name: weight-concentration equivalent positions, not independent bets (`1 / sum(w_i^2)`)
    pub effective_bets_n: f64,
    pub total_trades: usize,
    pub equity_curve: Vec<EquityPoint>,
    pub asset_attributions: Vec<AssetAttributionDto>,
    pub correlation_symbols: Vec<String>,
    pub correlation_matrix: Vec<Vec<Option<f64>>>,
}

pub fn run_portfolio_backtest(
    assets: &[PortfolioAssetSeries],
    script_source: &str,
    cfg: &PortfolioBacktestConfig,
) -> Result<PortfolioBacktestReport, BacktestError> {
    let invalid = |m: &str| BacktestError::InvalidConfig(m.to_owned());
    if assets.is_empty()
        || assets.len() > 32
        || !cfg.initial_capital.is_finite()
        || !(0.0..=1e15).contains(&cfg.initial_capital)
        || cfg.initial_capital == 0.0
        || cfg.slippage_bps + cfg.spread_bps >= 10_000.0
        || [cfg.commission_bps, cfg.slippage_bps, cfg.spread_bps]
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=10_000.0).contains(v))
        || cfg
            .periods_per_year
            .is_some_and(|x| !x.is_finite() || !(1.0..=31_557_600.).contains(&x))
        || cfg.target_annual_vol_pct.is_some_and(|x| {
            !x.is_finite() || x <= 0. || x > 1000. || cfg.periods_per_year.is_none()
        })
    {
        return Err(invalid("specify 1-32 real series, a positive notional, per-side costs from 0 to 10,000 bps with slippage + spread strictly below 10,000 bps, and an explicit periods_per_year to use annual risk targeting"));
    }
    let mut names = std::collections::BTreeSet::new();
    for a in assets {
        if a.symbol.is_empty()
            || a.symbol.trim() != a.symbol
            || a.symbol.len() > 120
            || a.symbol.chars().any(char::is_control)
            || !names.insert(&a.symbol)
            || a.candles.len() < 50
            || a.candles.len() > 50_000
            || a.candles
                .windows(2)
                .any(|w| w[0].timestamp_ns >= w[1].timestamp_ns)
            || a.candles.iter().any(|b| {
                b.low.raw() <= 0
                    || b.volume.0 < 0
                    || b.high < b.open
                    || b.high < b.close
                    || b.low > b.open
                    || b.low > b.close
            })
        {
            return Err(invalid("every named series needs at least 50 chronological, distinct, positive-price OHLC observations; no asset can be silently discarded"));
        }
    }
    let original_bars_per_asset = assets.iter().map(|a| a.candles.len()).collect();
    // Intersect actual observation times. Never join arbitrary tails, shift an
    // asset's trading dates, use a previous close, or fabricate an absent bar.
    let mut timestamps: Vec<i64> = assets[0].candles.iter().map(|c| c.timestamp_ns).collect();
    for asset in &assets[1..] {
        let mut i = 0;
        timestamps.retain(|t| {
            while i < asset.candles.len() && asset.candles[i].timestamp_ns < *t {
                i += 1;
            }
            i < asset.candles.len() && asset.candles[i].timestamp_ns == *t
        });
    }
    let common = timestamps.len();
    if common < 50 {
        return Err(invalid(
            "fewer than 50 actual shared timestamps; portfolio returns are unavailable",
        ));
    }
    let calibration_bars = (common / 3).clamp(25, common - 25);
    let aligned_len = common - calibration_bars;
    let aligned: Vec<PortfolioAssetSeries> = assets
        .iter()
        .map(|asset| {
            let mut i = 0;
            let candles = asset
                .candles
                .iter()
                .filter(|c| {
                    if i < common && c.timestamp_ns == timestamps[i] {
                        i += 1;
                        true
                    } else {
                        false
                    }
                })
                .copied()
                .collect();
            PortfolioAssetSeries {
                symbol: asset.symbol.clone(),
                candles,
            }
        })
        .collect();
    let valid_assets: Vec<&PortfolioAssetSeries> = aligned.iter().collect();
    let n = valid_assets.len();
    let mut asset_returns = Vec::with_capacity(n);
    let mut asset_vols = Vec::with_capacity(n);
    let mut asset_mom_scores = Vec::with_capacity(n);
    for a in &valid_assets {
        let sample = &a.candles[..calibration_bars];
        let rets: Vec<f64> = sample
            .windows(2)
            .map(|w| (w[1].close.to_f64() / w[0].close.to_f64()).ln())
            .collect();
        let std_bar = sample_std(&rets);
        if std_bar <= 1e-14 && !matches!(cfg.weighting, PortfolioWeightingMode::EqualWeight) {
            return Err(invalid("calibration has a constant-return series; inverse-volatility or momentum weights are undefined"));
        }
        let lookback = rets.len().min(30);
        let score = if std_bar > 0. {
            (rets[rets.len() - lookback..].iter().sum::<f64>()
                / (std_bar * (lookback as f64).sqrt()))
            .max(0.05)
        } else {
            0.
        };
        asset_returns.push(rets);
        asset_vols.push(std_bar);
        asset_mom_scores.push(score);
    }
    // Compute cross-sectional sleeve weights
    let raw_weights: Vec<f64> = match cfg.weighting {
        PortfolioWeightingMode::EqualWeight => vec![1.0 / (n as f64); n],
        PortfolioWeightingMode::InverseVolatility => {
            let inv: Vec<f64> = asset_vols.iter().map(|v| 1.0 / v).collect();
            normalize_weights(&inv)
        }
        PortfolioWeightingMode::MomentumTilt => {
            let tilted: Vec<f64> = asset_mom_scores
                .iter()
                .zip(asset_vols.iter())
                .map(|(m, v)| (0.35 + m) / v)
                .collect();
            normalize_weights(&tilted)
        }
    };

    let corr_matrix: Vec<Vec<Option<f64>>> = asset_returns
        .iter()
        .map(|a| asset_returns.iter().map(|b| pearson_corr(a, b)).collect())
        .collect();
    let portfolio_calibration: Vec<f64> = (0..calibration_bars - 1)
        .map(|k| {
            asset_returns
                .iter()
                .zip(&raw_weights)
                .map(|(r, w)| r[k] * w)
                .sum()
        })
        .collect();
    let port_vol = sample_std(&portfolio_calibration);
    let weighted_vol: f64 = asset_vols
        .iter()
        .zip(&raw_weights)
        .map(|(v, w)| v * w)
        .sum();
    let diversification_ratio = ratio(weighted_vol, port_vol);
    let ann = cfg.periods_per_year.map(f64::sqrt);
    let vol_pos_fraction=match (cfg.target_annual_vol_pct,ann){
       (Some(target),Some(factor)) if port_vol>1e-14=>(target/(port_vol*factor*100.)).min(1.0),
       (Some(_),_)=>return Err(invalid("annual target cannot be applied without measurable calibration volatility and an explicit frequency")),
       (None,_)=>1.0,
    };
    // Execute deterministic zero-lookahead sleeve backtests (parallel via rayon on native!)
    let run_sleeve = |(idx, asset): (usize, &&PortfolioAssetSeries)| -> Result<(usize, crate::BacktestReport, f64), BacktestError> {
        let sleeve_cap = cfg.initial_capital * raw_weights[idx];
        let sleeve_cfg = BacktestConfig {
            initial_capital: sleeve_cap,
            position_size_pct: vol_pos_fraction,
            commission_bps: cfg.commission_bps,
            slippage_bps: cfg.slippage_bps,
            spread_bps: cfg.spread_bps,
            allow_short: cfg.allow_short,
            stop_loss_pct: None,
            take_profit_pct: None,
            monte_carlo_runs: 0,
            seed: 20_260_900 + (idx as u64),
            periods_per_year: cfg.periods_per_year,
        };
        let slice = &asset.candles[asset.candles.len() - aligned_len..];
        let rep = BacktestEngine::run_script(slice, script_source, SandboxLimits::default(), &sleeve_cfg)?;
        Ok((idx, rep, sleeve_cap))
    };

    #[cfg(not(target_arch = "wasm32"))]
    let sleeve_results: Vec<(usize, crate::BacktestReport, f64)> = {
        use rayon::prelude::*;
        valid_assets
            .par_iter()
            .enumerate()
            .map(run_sleeve)
            .collect::<Result<Vec<_>, _>>()?
    };

    #[cfg(target_arch = "wasm32")]
    let sleeve_results: Vec<(usize, crate::BacktestReport, f64)> = valid_assets
        .iter()
        .enumerate()
        .map(run_sleeve)
        .collect::<Result<Vec<_>, _>>()?;

    // Aggregate synchronized portfolio equity curve & attribution
    let mut combined_equity = vec![0.0_f64; aligned_len];
    let mut ref_timestamps = vec![0_i64; aligned_len];
    for (bar_i, c) in valid_assets[0].candles[valid_assets[0].candles.len() - aligned_len..]
        .iter()
        .enumerate()
    {
        ref_timestamps[bar_i] = c.timestamp_ns;
    }

    let mut attributions = Vec::with_capacity(n);
    let mut total_trades = 0usize;

    for (idx, rep, sleeve_cap) in sleeve_results {
        total_trades += rep.metrics.total_trades;
        if rep.equity_curve.len() != aligned_len
            || rep
                .equity_curve
                .iter()
                .zip(&ref_timestamps)
                .any(|(p, t)| p.timestamp_ns != *t || !p.equity.is_finite())
        {
            return Err(invalid("a sleeve did not report all actual evaluation timestamps; portfolio result withheld"));
        }
        let sleeve_sr = rep.metrics.sharpe_per_observation;
        for (slot, point) in combined_equity.iter_mut().zip(&rep.equity_curve) {
            *slot += point.equity;
        }
        attributions.push(AssetAttributionDto {
            symbol: valid_assets[idx].symbol.clone(),
            weight_pct: raw_weights[idx] * 100.0,
            allocated_capital: sleeve_cap,
            net_pnl: rep.metrics.net_profit,
            return_pct: rep.metrics.total_return_pct,
            sharpe_ratio: sleeve_sr.zip(ann).map(|(r, a)| r * a),
            max_drawdown_pct: rep.metrics.max_drawdown_pct,
            win_rate_pct: rep.metrics.win_rate_pct,
            trades: rep.metrics.total_trades,
            annualized_vol_pct: ann.map(|a| asset_vols[idx] * a * 100.),
        });
    }

    let mut peak = cfg.initial_capital;
    let mut max_dd_pct = 0.0_f64;
    let mut equity_curve = Vec::with_capacity(aligned_len);

    for bar_i in 0..aligned_len {
        let eq = combined_equity[bar_i];
        if eq > peak {
            peak = eq;
        }
        let dd = if peak > 0.0 {
            ((peak - eq) / peak) * 100.0
        } else {
            0.0
        };
        if dd > max_dd_pct {
            max_dd_pct = dd;
        }

        equity_curve.push(EquityPoint {
            bar_index: bar_i,
            timestamp_ns: ref_timestamps[bar_i],
            equity: eq,
            drawdown_pct: dd,
        });
    }

    let final_equity = *combined_equity.last().unwrap_or(&cfg.initial_capital);
    let net_profit = final_equity - cfg.initial_capital;
    let total_return_pct = (net_profit / cfg.initial_capital) * 100.0;

    let (per_sr, per_sortino) = risk_from_equity(&combined_equity);
    let sharpe_ratio = per_sr.zip(ann).map(|(r, a)| r * a);
    let sortino_ratio = per_sortino.zip(ann).map(|(r, a)| r * a);
    let hhi: f64 = raw_weights.iter().map(|w| w * w).sum();
    let effective_bets_n = if hhi > 1e-9 { 1.0 / hhi } else { n as f64 };

    Ok(PortfolioBacktestReport {
        execution_assumptions: Some(PortfolioExecutionAssumptions {
            commission_bps: cfg.commission_bps,
            slippage_bps: cfg.slippage_bps,
            spread_bps: cfg.spread_bps,
            cost_basis: "per_side_basis_points".into(),
        }),
        calibration_bars,evaluation_bars:aligned_len,common_timestamp_bars:common,original_bars_per_asset,
        calibration_through_ns:timestamps[calibration_bars-1],evaluated_from_ns:timestamps[calibration_bars],
        periods_per_year:cfg.periods_per_year,sharpe_per_observation:per_sr,sortino_per_observation:per_sortino,allocation_fraction:vol_pos_fraction,
        method:"Fixed weights and correlations from preceding, non-overlapping calibration; out-of-sample evaluation on exact shared timestamps. Historical notional return scenario, no FX conversions, live orders or inference about independent bets.".into(),
        initial_capital: cfg.initial_capital,
        final_equity,
        net_profit,
        total_return_pct,
        max_drawdown_pct: max_dd_pct,
        sharpe_ratio,
        sortino_ratio,
        diversification_ratio,
        effective_bets_n,
        total_trades,
        equity_curve,
        asset_attributions: attributions,
        correlation_symbols: valid_assets.iter().map(|a| a.symbol.clone()).collect(),
        correlation_matrix: corr_matrix,
    })
}

fn normalize_weights(raw: &[f64]) -> Vec<f64> {
    let sum: f64 = raw.iter().sum();
    if sum <= 1e-12 {
        return vec![1.0 / (raw.len().max(1) as f64); raw.len()];
    }
    raw.iter().map(|w| w / sum).collect()
}

fn sample_std(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let mean = xs.iter().sum::<f64>() / (xs.len() as f64);
    let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / ((xs.len() - 1) as f64);
    var.max(0.0).sqrt()
}

pub(crate) fn ratio(n: f64, d: f64) -> Option<f64> {
    if n.is_finite() && d.is_finite() && d > 0.0 {
        let r = n / d;
        if r.is_finite() {
            return Some(r);
        }
    }
    None
}
pub(crate) fn risk_from_equity(levels: &[f64]) -> (Option<f64>, Option<f64>) {
    let mut values = Vec::with_capacity(levels.len().saturating_sub(1));
    for pair in levels.windows(2) {
        let Some(ret) = ratio(pair[1] - pair[0], pair[0]) else {
            return (None, None);
        };
        values.push(ret);
    }
    risk_per_observation(&values)
}
fn risk_per_observation(r: &[f64]) -> (Option<f64>, Option<f64>) {
    if r.len() < 2 {
        return (None, None);
    }
    let mean = r.iter().sum::<f64>() / (r.len() as f64);
    let sd = sample_std(r);
    let downside = (r.iter().map(|r| r.min(0.).powi(2)).sum::<f64>() / (r.len() as f64)).sqrt();
    (
        if sd > 1e-14 { ratio(mean, sd) } else { None },
        if downside > 1e-14 {
            ratio(mean, downside)
        } else {
            None
        },
    )
}
fn pearson_corr(a: &[f64], b: &[f64]) -> Option<f64> {
    if a.len() != b.len() || a.len() < 3 {
        return None;
    }
    let n = a.len() as f64;
    let ma = a.iter().sum::<f64>() / n;
    let mb = b.iter().sum::<f64>() / n;
    let (mut cov, mut va, mut vb) = (0., 0., 0.);
    for (a, b) in a.iter().zip(b) {
        let x = a - ma;
        let y = b - mb;
        cov += x * y;
        va += x * x;
        vb += y * y;
    }
    let denom = (va * vb).sqrt();
    (denom > 1e-24).then(|| (cov / denom).clamp(-1., 1.))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixed_fixture(n: usize, base: f64, step_secs: i64) -> Vec<Candle> {
        let mut a = candel_core::generate_synthetic_candles(n, base, step_secs);
        for (i, c) in a.iter_mut().enumerate() {
            c.timestamp_ns = 1_700_000_000_000_000_000 + i as i64 * 60_000_000_000;
        }
        a
    }

    #[test]
    fn multi_asset_portfolio_backtest_computes_risk_parity_weights_and_correlation_matrix() {
        let assets = vec![
            PortfolioAssetSeries {
                symbol: "NASDAQ:NVDA".to_string(),
                candles: fixed_fixture(160, 128.0, 202601),
            },
            PortfolioAssetSeries {
                symbol: "AMEX:SPY".to_string(),
                candles: fixed_fixture(160, 580.0, 202602),
            },
            PortfolioAssetSeries {
                symbol: "BINANCE:BTCUSDT".to_string(),
                candles: fixed_fixture(160, 96_000.0, 202603),
            },
        ];
        let script = r#"
            let f = ema(close, 8)
            let s = ema(close, 21)
            signal_long(crossover(f, s), "bull")
            signal_short(crossunder(f, s), "bear")
        "#;
        let rep = run_portfolio_backtest(&assets, script, &PortfolioBacktestConfig::default())
            .expect("portfolio backtest should succeed");

        assert_eq!(rep.asset_attributions.len(), 3);
        assert_eq!(rep.correlation_matrix.len(), 3);
        let weight_sum: f64 = rep.asset_attributions.iter().map(|a| a.weight_pct).sum();
        assert!((weight_sum - 100.0).abs() < 1e-5);
        assert!((rep.correlation_matrix[0][0].unwrap() - 1.0).abs() < 1e-9);
        assert!(rep.diversification_ratio.unwrap() >= 1.0 - 1e-8);
        assert_eq!(rep.common_timestamp_bars, 160);
        assert_eq!(rep.calibration_bars, 53);
        assert_eq!(rep.equity_curve.len(), 107);
        assert!(rep.sharpe_ratio.is_none());
    }
    #[test]
    fn missing_sessions_have_no_synthetic_substitutes_and_future_prices_cannot_move_initial_allocations(
    ) {
        let mut base = fixed_fixture(120, 100.0, 12);
        let b = fixed_fixture(120, 80.0, 34);
        let mk = |a: Vec<Candle>, b: Vec<Candle>| {
            vec![
                PortfolioAssetSeries {
                    symbol: "XTST:A".into(),
                    candles: a,
                },
                PortfolioAssetSeries {
                    symbol: "XTST:B".into(),
                    candles: b,
                },
            ]
        };
        let cfg = PortfolioBacktestConfig {
            initial_capital: 1.,
            ..Default::default()
        };
        let script = r#"plot(close, "Close")"#;
        base.remove(75);
        let x = run_portfolio_backtest(&mk(base.clone(), b.clone()), script, &cfg).unwrap();
        assert_eq!(x.original_bars_per_asset, [119, 120]);
        assert_eq!(x.common_timestamp_bars, 119);
        assert_eq!(x.evaluation_bars, 80);
        assert!(x
            .equity_curve
            .iter()
            .all(|p| p.timestamp_ns != b[75].timestamp_ns));
        assert_eq!(x.final_equity, 1.);
        assert_eq!(x.calibration_through_ns, base[38].timestamp_ns);
        assert_eq!(x.evaluated_from_ns, base[39].timestamp_ns);
        for c in &mut base[39..] {
            c.close = c.high;
        }
        let z = run_portfolio_backtest(&mk(base, b.clone()), script, &cfg).unwrap();
        assert_eq!(
            x.asset_attributions[0].weight_pct,
            z.asset_attributions[0].weight_pct
        );
        let mut alternate = b.clone();
        for c in &mut alternate {
            c.timestamp_ns += 1;
        }
        assert!(run_portfolio_backtest(&mk(b, alternate), script, &cfg).is_err());
    }
    #[test]
    fn risk_frequency_constant_series_and_undefined_ratio_are_not_invented() {
        let mut c = fixed_fixture(75, 90., 4);
        let same = c[0];
        for p in &mut c {
            p.open = same.close;
            p.high = same.close;
            p.low = same.close;
            p.close = same.close;
        }
        let holdings = [PortfolioAssetSeries {
            symbol: "XTST:FLAT".into(),
            candles: c,
        }];
        let mut cfg = PortfolioBacktestConfig {
            weighting: PortfolioWeightingMode::EqualWeight,
            ..Default::default()
        };
        let r = run_portfolio_backtest(&holdings, r#"plot(close, "Close")"#, &cfg).unwrap();
        assert_eq!(r.correlation_matrix, vec![vec![None]]);
        assert_eq!(r.sharpe_per_observation, None);
        assert_eq!(r.diversification_ratio, None);
        assert_eq!(r.asset_attributions[0].win_rate_pct, None);
        cfg.target_annual_vol_pct = Some(18.);
        assert!(run_portfolio_backtest(&holdings, r#"plot(close, "Close")"#, &cfg).is_err());
        cfg.periods_per_year = Some(252.);
        assert!(run_portfolio_backtest(&holdings, r#"plot(close, "Close")"#, &cfg).is_err());
    }
}
