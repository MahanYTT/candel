// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Deterministic zero-lookahead backtesting engine, Monte Carlo tear sheets,
//! and interactive Bar Replay session manager.

pub mod backtest;
pub mod replay;

pub use backtest::{
    BacktestConfig, BacktestEngine, BacktestError, BacktestReport, ClosedTrade, EquityPoint,
    MonteCarloSummary, PerformanceMetrics, PositionSide,
};
pub use replay::{BarReplaySession, ReplayPosition, ReplaySnapshot};
