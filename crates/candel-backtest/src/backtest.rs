// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_core::Candle;
use candel_script::{
    SandboxLimits, ScriptEngine, ScriptError, ScriptOutput, SignalSide, TradeSignal,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BacktestError {
    #[error("need at least 2 candles to run a backtest")]
    InsufficientData,
    #[error("invalid backtest configuration: {0}")]
    InvalidConfig(String),
    #[error("script error: {0}")]
    Script(#[from] ScriptError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionSide {
    Long,
    Short,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestConfig {
    pub initial_capital: f64,
    /// Fraction of current equity allocated per position (0.0..=1.0).
    pub position_size_pct: f64,
    /// Commission per side in basis points (e.g. 4.0 = 0.04%).
    pub commission_bps: f64,
    /// Adverse execution slippage per side in basis points.
    pub slippage_bps: f64,
    /// Half-spread paid on entry and exit in basis points.
    pub spread_bps: f64,
    pub allow_short: bool,
    /// Optional hard stop-loss percentage from entry price (e.g. Some(0.02) = 2%).
    pub stop_loss_pct: Option<f64>,
    /// Optional hard take-profit percentage from entry price (e.g. Some(0.05) = 5%).
    pub take_profit_pct: Option<f64>,
    /// Number of seeded Monte Carlo bootstrap permutations (0 disables).
    pub monte_carlo_runs: usize,
    pub seed: u64,
    /// A caller-supplied annual frequency, never inferred from a candle count or ticker.
    #[serde(default)]
    pub periods_per_year: Option<f64>,
}

impl Default for BacktestConfig {
    fn default() -> Self {
        Self {
            initial_capital: 10_000.0,
            position_size_pct: 0.95,
            commission_bps: 4.0,
            slippage_bps: 2.0,
            spread_bps: 1.0,
            allow_short: true,
            stop_loss_pct: None,
            take_profit_pct: None,
            monte_carlo_runs: 500,
            seed: 20_260_501,
            periods_per_year: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosedTrade {
    pub entry_bar: usize,
    pub exit_bar: usize,
    pub entry_timestamp_ns: i64,
    pub exit_timestamp_ns: i64,
    pub side: PositionSide,
    pub entry_price: f64,
    pub exit_price: f64,
    pub quantity: f64,
    pub gross_pnl: f64,
    pub fees: f64,
    pub entry_fee: f64,
    pub exit_fee: f64,
    pub net_pnl: f64,
    pub return_pct: f64,
    pub exit_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquityPoint {
    pub bar_index: usize,
    pub timestamp_ns: i64,
    pub equity: f64,
    pub drawdown_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceMetrics {
    pub initial_capital: f64,
    pub final_equity: f64,
    pub net_profit: f64,
    pub total_return_pct: f64,
    pub max_drawdown_pct: f64,
    pub periods_per_year: Option<f64>,
    pub sharpe_per_observation: Option<f64>,
    pub sortino_per_observation: Option<f64>,
    pub return_over_max_drawdown: Option<f64>,
    pub sharpe_ratio: Option<f64>,
    pub sortino_ratio: Option<f64>,
    pub calmar_ratio: Option<f64>,
    pub profit_factor: Option<f64>,
    pub win_rate_pct: Option<f64>,
    pub total_trades: usize,
    pub winning_trades: usize,
    pub losing_trades: usize,
    pub breakeven_trades: usize,
    pub avg_win: Option<f64>,
    pub avg_loss: Option<f64>,
    pub expectancy: Option<f64>,
    pub max_consecutive_losses: usize,
    pub total_fees: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MonteCarloSummary {
    pub runs: usize,
    pub p5_final_equity: f64,
    pub p50_final_equity: f64,
    pub p95_final_equity: f64,
    pub p95_max_drawdown_pct: f64,
    pub probability_of_profit_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestReport {
    pub metrics: PerformanceMetrics,
    #[serde(default, skip_serializing_if = "bootstrap_unavailable")]
    pub monte_carlo: MonteCarloSummary,
    pub trades: Vec<ClosedTrade>,
    pub equity_curve: Vec<EquityPoint>,
    pub script_output: Option<ScriptOutput>,
}

#[derive(Debug, Clone)]
struct OpenPosition {
    side: PositionSide,
    entry_bar: usize,
    entry_timestamp_ns: i64,
    entry_price: f64,
    quantity: f64,
    entry_fee: f64,
}

fn bootstrap_unavailable(value: &MonteCarloSummary) -> bool {
    value.runs == 0
}

impl BacktestConfig {
    pub fn validate(&self) -> Result<(), BacktestError> {
        if !self.initial_capital.is_finite()
            || !(0.0..=1e15).contains(&self.initial_capital)
            || self.initial_capital == 0.0
            || !(0.0..=1.0).contains(&self.position_size_pct)
            || !(0.0..=10_000.0).contains(&self.commission_bps)
            || !self.slippage_bps.is_finite()
            || !self.spread_bps.is_finite()
            || self.slippage_bps < 0.
            || self.spread_bps < 0.
            || self.slippage_bps + self.spread_bps >= 10_000.
            || [self.stop_loss_pct, self.take_profit_pct]
                .into_iter()
                .flatten()
                .any(|x| !(0.0..1.0).contains(&x) || x == 0.0)
            || self
                .periods_per_year
                .is_some_and(|x| !(1.0..=31_557_600.).contains(&x))
            || self.monte_carlo_runs > 1000
        {
            return Err(BacktestError::InvalidConfig("Use valid capital, position fraction, costs, exits and optional annual frequency; bootstrap is limited to 1,000 runs.".into()));
        }
        Ok(())
    }
}

pub struct BacktestEngine;

impl BacktestEngine {
    pub fn validate_observations(candles: &[Candle]) -> Result<(), BacktestError> {
        if candles.len() < 2 {
            return Err(BacktestError::InsufficientData);
        }
        if candles.len() > 50_000
            || candles
                .windows(2)
                .any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
            || candles.iter().any(|c| {
                c.low.0 <= 0
                    || c.volume.0 < 0
                    || c.low > c.open.min(c.close)
                    || c.high < c.open.max(c.close)
            })
        {
            return Err(BacktestError::InvalidConfig("Expected no more than 50,000 chronological, distinct observed OHLCV rows with valid prices and quantities.".into()));
        }
        Ok(())
    }
    /// Compiles and executes a `candel-script` program, then runs a zero-lookahead backtest.
    pub fn run_script(
        candles: &[Candle],
        script_source: &str,
        limits: SandboxLimits,
        config: &BacktestConfig,
    ) -> Result<BacktestReport, BacktestError> {
        config.validate()?;
        Self::validate_observations(candles)?;
        let engine = ScriptEngine::new(limits);
        let script_out = engine.run(script_source, candles)?;
        let mut report = Self::run_valid_signals(candles, &script_out.signals, config)?;
        report.script_output = Some(script_out);
        Ok(report)
    }

    /// Executes a deterministic, zero-lookahead backtest from a list of bar-close signals.
    ///
    /// A signal emitted on bar `i` is queued and filled on bar `i + 1` open with adverse
    /// spread + slippage + commission so strategies can never peek into future bars.
    pub fn run_signals(
        candles: &[Candle],
        signals: &[TradeSignal],
        config: &BacktestConfig,
    ) -> Result<BacktestReport, BacktestError> {
        config.validate()?;
        Self::validate_observations(candles)?;
        Self::run_valid_signals(candles, signals, config)
    }
    fn run_valid_signals(
        candles: &[Candle],
        signals: &[TradeSignal],
        config: &BacktestConfig,
    ) -> Result<BacktestReport, BacktestError> {
        // Index signals by bar_index (keep last signal per bar if multiple fire on same bar)
        let mut signal_by_bar: Vec<Option<&TradeSignal>> = vec![None; candles.len()];
        for sig in signals {
            if candles
                .get(sig.bar_index)
                .is_none_or(|bar| bar.timestamp_ns != sig.timestamp_ns)
            {
                return Err(BacktestError::InvalidConfig(
                    "Signal index and timestamp must identify the same supplied candle.".into(),
                ));
            }
            signal_by_bar[sig.bar_index] = Some(sig);
        }

        let adverse_bps = (config.slippage_bps + config.spread_bps) / 10_000.0;
        let fee_rate = config.commission_bps / 10_000.0;

        let mut cash = config.initial_capital;
        let mut position: Option<OpenPosition> = None;
        let mut pending: Option<SignalSide> = None;
        let mut trades: Vec<ClosedTrade> = Vec::new();
        let mut equity_curve: Vec<EquityPoint> = Vec::with_capacity(candles.len());
        let mut peak_equity = config.initial_capital;
        let mut total_fees = 0.0;

        for (i, bar) in candles.iter().enumerate() {
            let open_px = bar.open.to_f64();
            let high_px = bar.high.to_f64();
            let low_px = bar.low.to_f64();
            let close_px = bar.close.to_f64();

            // 1. Execute any pending signal from previous bar's close at this bar's open
            if let Some(sig_side) = pending.take() {
                match sig_side {
                    SignalSide::Exit => {
                        if let Some(pos) = position.take() {
                            let fill = Self::apply_adverse_exit(pos.side, open_px, adverse_bps);
                            let trade = Self::close_trade(
                                pos,
                                i,
                                bar.timestamp_ns,
                                fill,
                                fee_rate,
                                "Signal Exit",
                            );
                            cash += trade.gross_pnl - trade.exit_fee;
                            total_fees += trade.fees;
                            trades.push(trade);
                        }
                    }
                    SignalSide::Long => {
                        if let Some(pos) = &position {
                            if pos.side == PositionSide::Short {
                                let pos = position.take().unwrap();
                                let fill = Self::apply_adverse_exit(pos.side, open_px, adverse_bps);
                                let trade = Self::close_trade(
                                    pos,
                                    i,
                                    bar.timestamp_ns,
                                    fill,
                                    fee_rate,
                                    "Reverse to Long",
                                );
                                cash += trade.gross_pnl - trade.exit_fee;
                                total_fees += trade.fees;
                                trades.push(trade);
                            }
                        }
                        if position.is_none() && cash > 0.0 {
                            let fill = open_px * (1.0 + adverse_bps);
                            let notional = cash * config.position_size_pct;
                            let traded_notional = notional / (1.0 + fee_rate);
                            let entry_fee = traded_notional * fee_rate;
                            let qty = traded_notional / fill;
                            if qty > 0.0 {
                                cash -= entry_fee;
                                position = Some(OpenPosition {
                                    side: PositionSide::Long,
                                    entry_bar: i,
                                    entry_timestamp_ns: bar.timestamp_ns,
                                    entry_price: fill,
                                    quantity: qty,
                                    entry_fee,
                                });
                            }
                        }
                    }
                    SignalSide::Short if config.allow_short => {
                        if let Some(pos) = &position {
                            if pos.side == PositionSide::Long {
                                let pos = position.take().unwrap();
                                let fill = Self::apply_adverse_exit(pos.side, open_px, adverse_bps);
                                let trade = Self::close_trade(
                                    pos,
                                    i,
                                    bar.timestamp_ns,
                                    fill,
                                    fee_rate,
                                    "Reverse to Short",
                                );
                                cash += trade.gross_pnl - trade.exit_fee;
                                total_fees += trade.fees;
                                trades.push(trade);
                            }
                        }
                        if position.is_none() && cash > 0.0 {
                            let fill = open_px * (1.0 - adverse_bps);
                            let notional = cash * config.position_size_pct;
                            let traded_notional = notional / (1.0 + fee_rate);
                            let entry_fee = traded_notional * fee_rate;
                            let qty = traded_notional / fill;
                            if qty > 0.0 {
                                cash -= entry_fee;
                                position = Some(OpenPosition {
                                    side: PositionSide::Short,
                                    entry_bar: i,
                                    entry_timestamp_ns: bar.timestamp_ns,
                                    entry_price: fill,
                                    quantity: qty,
                                    entry_fee,
                                });
                            }
                        }
                    }
                    SignalSide::Short => {}
                }
            }

            // 2. Check intra-bar stop-loss / take-profit (conservative: stop checked first)
            if let Some(pos) = &position {
                let mut triggered: Option<(f64, &'static str)> = None;
                if let Some(sl_pct) = config.stop_loss_pct {
                    match pos.side {
                        PositionSide::Long => {
                            let stop_px = pos.entry_price * (1.0 - sl_pct);
                            if low_px <= stop_px {
                                triggered =
                                    Some((stop_px.min(open_px) * (1.0 - adverse_bps), "Stop Loss"));
                            }
                        }
                        PositionSide::Short => {
                            let stop_px = pos.entry_price * (1.0 + sl_pct);
                            if high_px >= stop_px {
                                triggered =
                                    Some((stop_px.max(open_px) * (1.0 + adverse_bps), "Stop Loss"));
                            }
                        }
                    }
                }
                if triggered.is_none() {
                    if let Some(tp_pct) = config.take_profit_pct {
                        match pos.side {
                            PositionSide::Long => {
                                let tp_px = pos.entry_price * (1.0 + tp_pct);
                                if high_px >= tp_px {
                                    triggered = Some((tp_px * (1.0 - adverse_bps), "Take Profit"));
                                }
                            }
                            PositionSide::Short => {
                                let tp_px = pos.entry_price * (1.0 - tp_pct);
                                if low_px <= tp_px {
                                    triggered = Some((tp_px * (1.0 + adverse_bps), "Take Profit"));
                                }
                            }
                        }
                    }
                }
                if let Some((fill, reason)) = triggered {
                    let pos = position.take().unwrap();
                    let trade = Self::close_trade(pos, i, bar.timestamp_ns, fill, fee_rate, reason);
                    cash += trade.gross_pnl - trade.exit_fee;
                    total_fees += trade.fees;
                    trades.push(trade);
                }
            }

            // 3. Mark-to-market equity at bar close
            let unrealized = position
                .as_ref()
                .map(|p| match p.side {
                    PositionSide::Long => (close_px - p.entry_price) * p.quantity,
                    PositionSide::Short => (p.entry_price - close_px) * p.quantity,
                })
                .unwrap_or(0.0);
            let equity = cash + unrealized;
            if equity > peak_equity {
                peak_equity = equity;
            }
            let dd = if peak_equity > 0.0 {
                ((peak_equity - equity) / peak_equity) * 100.0
            } else {
                0.0
            };
            equity_curve.push(EquityPoint {
                bar_index: i,
                timestamp_ns: bar.timestamp_ns,
                equity,
                drawdown_pct: dd,
            });

            // 4. Queue signal from this bar close for next bar open
            if let Some(sig) = signal_by_bar[i] {
                pending = Some(sig.side);
            }
        }

        // Force-close any open position on the final bar close for clean reporting
        if let Some(pos) = position.take() {
            let last_idx = candles.len() - 1;
            let last = &candles[last_idx];
            let fill = Self::apply_adverse_exit(pos.side, last.close.to_f64(), adverse_bps);
            let trade = Self::close_trade(
                pos,
                last_idx,
                last.timestamp_ns,
                fill,
                fee_rate,
                "End of Test",
            );
            cash += trade.gross_pnl - trade.exit_fee;
            total_fees += trade.fees;
            trades.push(trade);
            if let Some(ep) = equity_curve.last_mut() {
                ep.equity = cash;
            }
        }

        // The last liquidation includes its actual exit fee. Drawdowns must describe
        // the equity points returned to the caller, including a possible short-side deficit.
        let mut peak = config.initial_capital;
        for point in &mut equity_curve {
            if !point.equity.is_finite() {
                return Err(BacktestError::InvalidConfig(
                    "Simulation produced a nonfinite equity value".into(),
                ));
            }
            peak = peak.max(point.equity);
            point.drawdown_pct = 100.0 * (peak - point.equity) / peak;
        }
        let metrics = Self::compute_metrics(
            config.initial_capital,
            &equity_curve,
            &trades,
            total_fees,
            config.periods_per_year,
        );
        let monte_carlo = Self::run_monte_carlo(
            config.initial_capital,
            &trades,
            config.monte_carlo_runs,
            config.seed,
        );

        Ok(BacktestReport {
            metrics,
            monte_carlo,
            trades,
            equity_curve,
            script_output: None,
        })
    }

    fn apply_adverse_exit(side: PositionSide, price: f64, adverse_bps: f64) -> f64 {
        match side {
            PositionSide::Long => price * (1.0 - adverse_bps),
            PositionSide::Short => price * (1.0 + adverse_bps),
        }
    }

    fn close_trade(
        pos: OpenPosition,
        exit_bar: usize,
        exit_timestamp_ns: i64,
        exit_price: f64,
        fee_rate: f64,
        reason: &str,
    ) -> ClosedTrade {
        let gross_pnl = match pos.side {
            PositionSide::Long => (exit_price - pos.entry_price) * pos.quantity,
            PositionSide::Short => (pos.entry_price - exit_price) * pos.quantity,
        };
        let exit_fee = (exit_price * pos.quantity) * fee_rate;
        let total_fee = pos.entry_fee + exit_fee;
        let net_pnl = gross_pnl - total_fee;
        let entry_notional = pos.entry_price * pos.quantity;
        let return_pct = if entry_notional > 0.0 {
            (net_pnl / entry_notional) * 100.0
        } else {
            0.0
        };
        ClosedTrade {
            entry_bar: pos.entry_bar,
            exit_bar,
            entry_timestamp_ns: pos.entry_timestamp_ns,
            exit_timestamp_ns,
            side: pos.side,
            entry_price: pos.entry_price,
            exit_price,
            quantity: pos.quantity,
            gross_pnl,
            fees: total_fee,
            entry_fee: pos.entry_fee,
            exit_fee,
            net_pnl,
            return_pct,
            exit_reason: reason.to_string(),
        }
    }

    fn compute_metrics(
        initial_capital: f64,
        equity_curve: &[EquityPoint],
        trades: &[ClosedTrade],
        total_fees: f64,
        periods_per_year: Option<f64>,
    ) -> PerformanceMetrics {
        let final_equity = equity_curve
            .last()
            .map(|e| e.equity)
            .unwrap_or(initial_capital);
        let net_profit = final_equity - initial_capital;
        let total_return_pct = (net_profit / initial_capital) * 100.0;
        let max_drawdown_pct = equity_curve
            .iter()
            .map(|e| e.drawdown_pct)
            .fold(0.0_f64, f64::max);

        let levels: Vec<f64> = equity_curve.iter().map(|p| p.equity).collect();
        let (sharpe_per_observation, sortino_per_observation) =
            crate::portfolio::risk_from_equity(&levels);
        let annual = periods_per_year.map(f64::sqrt);
        let sharpe_ratio = sharpe_per_observation.zip(annual).map(|(r, a)| r * a);
        let sortino_ratio = sortino_per_observation.zip(annual).map(|(r, a)| r * a);
        let return_over_max_drawdown = crate::portfolio::ratio(total_return_pct, max_drawdown_pct);
        let annual_return = periods_per_year
            .filter(|_| final_equity > 0.0 && levels.len() > 1 && levels.iter().all(|v| *v > 0.0))
            .map(|p| {
                ((final_equity / initial_capital).powf(p / (levels.len() - 1) as f64) - 1.0) * 100.0
            })
            .filter(|x| x.is_finite());
        let calmar_ratio = annual_return.and_then(|r| crate::portfolio::ratio(r, max_drawdown_pct));

        let total_trades = trades.len();
        let mut winning_trades = 0usize;
        let mut losing_trades = 0usize;
        let mut gross_wins = 0.0;
        let mut gross_losses = 0.0;
        let mut cur_loss_streak = 0usize;
        let mut max_consecutive_losses = 0usize;

        for t in trades {
            if t.net_pnl > 0.0 {
                winning_trades += 1;
                gross_wins += t.net_pnl;
                cur_loss_streak = 0;
            } else if t.net_pnl < 0.0 {
                losing_trades += 1;
                gross_losses += t.net_pnl.abs();
                cur_loss_streak += 1;
                max_consecutive_losses = max_consecutive_losses.max(cur_loss_streak);
            } else {
                cur_loss_streak = 0;
            }
        }

        let profit_factor = crate::portfolio::ratio(gross_wins, gross_losses);
        let win_rate_pct =
            crate::portfolio::ratio(winning_trades as f64 * 100.0, total_trades as f64);
        let avg_win = crate::portfolio::ratio(gross_wins, winning_trades as f64);
        let avg_loss = crate::portfolio::ratio(gross_losses, losing_trades as f64);
        let expectancy = crate::portfolio::ratio(
            trades.iter().map(|t| t.net_pnl).sum::<f64>(),
            total_trades as f64,
        );
        let breakeven_trades = total_trades - winning_trades - losing_trades;

        PerformanceMetrics {
            initial_capital,
            final_equity,
            net_profit,
            total_return_pct,
            max_drawdown_pct,
            periods_per_year,
            sharpe_per_observation,
            sortino_per_observation,
            return_over_max_drawdown,
            sharpe_ratio,
            sortino_ratio,
            calmar_ratio,
            profit_factor,
            win_rate_pct,
            total_trades,
            winning_trades,
            losing_trades,
            breakeven_trades,
            avg_win,
            avg_loss,
            expectancy,
            max_consecutive_losses,
            total_fees,
        }
    }

    fn run_monte_carlo(
        initial_capital: f64,
        trades: &[ClosedTrade],
        runs: usize,
        seed: u64,
    ) -> MonteCarloSummary {
        if runs == 0 || trades.is_empty() {
            return MonteCarloSummary {
                runs: 0,
                p5_final_equity: initial_capital,
                p50_final_equity: initial_capital,
                p95_final_equity: initial_capital,
                p95_max_drawdown_pct: 0.0,
                probability_of_profit_pct: 0.0,
            };
        }

        // A 10%-sized position cannot compound as though it used 100% of the account.
        // Resample measured, net closed-trade changes relative to the equity actually at risk.
        let mut balance = initial_capital;
        let mut returns = Vec::with_capacity(trades.len());
        for t in trades {
            let Some(r) = crate::portfolio::ratio(t.net_pnl, balance) else {
                return MonteCarloSummary::default();
            };
            balance += t.net_pnl;
            if !balance.is_finite() || balance <= 0.0 {
                return MonteCarloSummary::default();
            }
            returns.push(r);
        }
        let n = returns.len();
        let mut rng = SplitMix64::new(seed);
        let mut finals = Vec::with_capacity(runs);
        let mut max_dds = Vec::with_capacity(runs);
        let mut profitable = 0usize;

        for _ in 0..runs {
            let mut eq = initial_capital;
            let mut peak = eq;
            let mut max_dd = 0.0_f64;
            for _ in 0..n {
                let idx = (rng.next_u64() as usize) % n;
                eq *= 1.0 + returns[idx];
                if !eq.is_finite() {
                    return MonteCarloSummary::default();
                }
                if eq > peak {
                    peak = eq;
                }
                if peak > 0.0 {
                    let dd = ((peak - eq) / peak) * 100.0;
                    max_dd = max_dd.max(dd);
                }
            }
            if eq > initial_capital {
                profitable += 1;
            }
            finals.push(eq);
            max_dds.push(max_dd);
        }

        finals.sort_by(|a, b| a.total_cmp(b));
        max_dds.sort_by(|a, b| a.total_cmp(b));

        let pct = |sorted: &[f64], p: f64| -> f64 {
            let idx = (((sorted.len() - 1) as f64) * p).round() as usize;
            sorted[idx.min(sorted.len() - 1)]
        };

        MonteCarloSummary {
            runs,
            p5_final_equity: pct(&finals, 0.05),
            p50_final_equity: pct(&finals, 0.50),
            p95_final_equity: pct(&finals, 0.95),
            p95_max_drawdown_pct: pct(&max_dds, 0.95),
            probability_of_profit_pct: (profitable as f64 / runs as f64) * 100.0,
        }
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Price, Quantity};
    use candel_script::DEFAULT_EMA_CROSS_SCRIPT;

    fn wave_candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let p = 100.0 + ((i as f64) * 0.22).sin() * 14.0 + (i as f64) * 0.15;
                Candle {
                    timestamp_ns: (i as i64) * 900_000_000_000,
                    open: Price::from_f64(p - 0.3),
                    high: Price::from_f64(p + 1.5),
                    low: Price::from_f64(p - 1.5),
                    close: Price::from_f64(p + 0.3),
                    volume: Quantity::from_f64(800.0),
                }
            })
            .collect()
    }

    #[test]
    fn script_backtest_is_deterministic_with_monte_carlo() {
        let candles = wave_candles(180);
        let cfg = BacktestConfig::default();
        let r1 = BacktestEngine::run_script(
            &candles,
            DEFAULT_EMA_CROSS_SCRIPT,
            SandboxLimits::default(),
            &cfg,
        )
        .unwrap();
        let r2 = BacktestEngine::run_script(
            &candles,
            DEFAULT_EMA_CROSS_SCRIPT,
            SandboxLimits::default(),
            &cfg,
        )
        .unwrap();

        assert!(r1.metrics.total_trades > 0);
        assert_eq!(r1.equity_curve.len(), candles.len());
        assert!((r1.metrics.final_equity - r2.metrics.final_equity).abs() < 1e-9);
        assert!((r1.monte_carlo.p50_final_equity - r2.monte_carlo.p50_final_equity).abs() < 1e-9);
        assert!(r1.monte_carlo.p5_final_equity <= r1.monte_carlo.p50_final_equity);
        assert!(r1.monte_carlo.p50_final_equity <= r1.monte_carlo.p95_final_equity);
    }

    fn flat_prices(px: &[f64]) -> Vec<Candle> {
        px.iter()
            .enumerate()
            .map(|(i, &px)| {
                let p = Price::from_f64(px);
                Candle {
                    timestamp_ns: i as i64 * 1_000_000_000,
                    open: p,
                    high: p,
                    low: p,
                    close: p,
                    volume: Quantity::from_f64(100.),
                }
            })
            .collect()
    }
    fn signal(i: usize, side: SignalSide, bars: &[Candle]) -> TradeSignal {
        TradeSignal {
            bar_index: i,
            timestamp_ns: bars[i].timestamp_ns,
            side,
            reason: "isolated regression".into(),
        }
    }
    fn exact_config() -> BacktestConfig {
        BacktestConfig {
            initial_capital: 1000.,
            position_size_pct: 0.5,
            commission_bps: 100.,
            slippage_bps: 0.,
            spread_bps: 0.,
            monte_carlo_runs: 20,
            ..BacktestConfig::default()
        }
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} != {b}");
    }
    #[test]
    fn exact_fractions_fees_and_bootstrap_reconcile_to_account_equity() {
        let bars = flat_prices(&[100., 100., 110.]);
        let cfg = exact_config();
        let r = BacktestEngine::run_signals(&bars, &[signal(0, SignalSide::Long, &bars)], &cfg)
            .unwrap();
        let q = (500. / 1.01) / 100.;
        let ef = q * 100. * 0.01;
        let xf = q * 110. * 0.01;
        let net = q * 10. - ef - xf;
        let t = &r.trades[0];
        near(t.entry_fee, ef);
        near(t.exit_fee, xf);
        near(t.net_pnl, net);
        near(r.metrics.total_fees, ef + xf);
        near(r.metrics.final_equity, 1000. + net);
        near(r.monte_carlo.p50_final_equity, 1000. + net);
        near(r.monte_carlo.p5_final_equity, 1000. + net);
        assert!(r.metrics.profit_factor.is_none() && r.metrics.avg_loss.is_none());
        assert!(r.metrics.sharpe_per_observation.is_some() && r.metrics.sharpe_ratio.is_none());
        let annual = BacktestEngine::run_signals(
            &bars,
            &[signal(0, SignalSide::Long, &bars)],
            &BacktestConfig {
                periods_per_year: Some(4.),
                ..cfg
            },
        )
        .unwrap();
        near(
            annual.metrics.sharpe_ratio.unwrap(),
            r.metrics.sharpe_per_observation.unwrap() * 2.,
        );
    }
    #[test]
    fn flat_no_trades_and_breakeven_are_distinct_from_missing() {
        let b = flat_prices(&[100., 100., 100.]);
        let cf = BacktestConfig {
            commission_bps: 0.,
            ..exact_config()
        };
        let r = BacktestEngine::run_signals(&b, &[], &cf).unwrap();
        assert_eq!(r.metrics.total_trades, 0);
        assert!(
            r.metrics.win_rate_pct.is_none()
                && r.metrics.profit_factor.is_none()
                && r.metrics.sharpe_per_observation.is_none()
        );
        assert_eq!(r.monte_carlo.runs, 0);
        let r = BacktestEngine::run_signals(&b, &[signal(0, SignalSide::Long, &b)], &cf).unwrap();
        assert_eq!(
            (
                r.metrics.breakeven_trades,
                r.metrics.losing_trades,
                r.metrics.winning_trades
            ),
            (1, 0, 0)
        );
        assert_eq!(r.metrics.win_rate_pct, Some(0.));
        let r =
            BacktestEngine::run_signals(&b, &[signal(0, SignalSide::Long, &b)], &exact_config())
                .unwrap();
        near(
            r.equity_curve.last().unwrap().drawdown_pct,
            r.metrics.max_drawdown_pct,
        );
        near(
            r.metrics.max_drawdown_pct,
            (1000. - r.metrics.final_equity) / 10.,
        );
    }
    #[test]
    fn price_gaps_and_unbounded_short_losses_are_not_erased() {
        let b = flat_prices(&[100., 100., 60.]);
        let cf = BacktestConfig {
            commission_bps: 0.,
            stop_loss_pct: Some(0.1),
            ..exact_config()
        };
        let r = BacktestEngine::run_signals(&b, &[signal(0, SignalSide::Long, &b)], &cf).unwrap();
        near(r.trades[0].exit_price, 60.);
        assert_eq!(r.trades[0].exit_reason, "Stop Loss");
        near(r.metrics.final_equity, 800.);
        let b = flat_prices(&[100., 100., 300., 300.]);
        let cf = BacktestConfig {
            position_size_pct: 1.,
            commission_bps: 0.,
            ..exact_config()
        };
        let r = BacktestEngine::run_signals(&b, &[signal(0, SignalSide::Short, &b)], &cf).unwrap();
        near(r.metrics.final_equity, -1000.);
        near(r.metrics.max_drawdown_pct, 200.);
        assert!(r.metrics.sharpe_per_observation.is_none());
        assert_eq!(r.monte_carlo.runs, 0);
    }
    #[test]
    fn invalid_assumptions_observations_and_unmatched_signals_are_rejected() {
        let b = flat_prices(&[100., 100., 120.]);
        for cfg in [
            BacktestConfig {
                commission_bps: f64::NAN,
                ..exact_config()
            },
            BacktestConfig {
                periods_per_year: Some(0.),
                ..exact_config()
            },
            BacktestConfig {
                monte_carlo_runs: 1001,
                ..exact_config()
            },
        ] {
            assert!(BacktestEngine::run_signals(&b, &[], &cfg).is_err());
        }
        let mut dup = b.clone();
        dup[1].timestamp_ns = dup[0].timestamp_ns;
        assert!(BacktestEngine::run_signals(&dup, &[], &exact_config()).is_err());
        let mut sig = signal(0, SignalSide::Long, &b);
        sig.timestamp_ns += 1;
        assert!(BacktestEngine::run_signals(&b, &[sig], &exact_config()).is_err());
    }
    #[test]
    fn signals_execute_on_next_bar_open_without_lookahead() {
        let candles = wave_candles(20);
        let signals = vec![TradeSignal {
            bar_index: 5,
            timestamp_ns: candles[5].timestamp_ns,
            side: SignalSide::Long,
            reason: "entry".into(),
        }];
        let cfg = BacktestConfig {
            commission_bps: 0.0,
            slippage_bps: 0.0,
            spread_bps: 0.0,
            monte_carlo_runs: 0,
            ..Default::default()
        };
        let report = BacktestEngine::run_signals(&candles, &signals, &cfg).unwrap();
        assert_eq!(report.trades.len(), 1);
        assert_eq!(report.trades[0].entry_bar, 6);
        assert!((report.trades[0].entry_price - candles[6].open.to_f64()).abs() < 1e-6);
    }
}
