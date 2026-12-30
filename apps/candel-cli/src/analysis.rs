// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
use crate::dataset::{Dataset, MAX_SCRIPT};
use candel_backtest::{BacktestConfig, BacktestEngine};
use candel_script::{transpile_pine_v5, SandboxLimits, DEFAULT_EMA_CROSS_SCRIPT};
use serde_json::{json, Value};

pub(crate) struct Assumptions {
    pub capital: f64,
    pub runs: usize,
    pub periods_per_year: Option<f64>,
}
pub(crate) fn backtest(
    data: &Dataset,
    origin: &'static str,
    symbol: Option<&str>,
    script: Option<&str>,
    pine: Option<&str>,
    assumptions: Assumptions,
) -> Result<Value, String> {
    let Assumptions {
        capital,
        runs,
        periods_per_year,
    } = assumptions;
    if data.bars.len() < 2 {
        return Err("A backtest needs at least two distinct bars.".into());
    }
    if !capital.is_finite() || !(0.0 < capital && capital <= 1e15) {
        return Err("Starting capital must be finite, positive, and at most 1e15.".into());
    }
    if runs > 1000 {
        return Err("Monte Carlo runs must be between 0 and 1000.".into());
    }
    if script.is_some() && pine.is_some() {
        return Err("Supply Candel Script or Pine v5, not both.".into());
    }
    if script
        .or(pine)
        .is_some_and(|s| s.trim().is_empty() || s.len() > MAX_SCRIPT)
    {
        return Err("Strategy source must be nonempty and no larger than 64 KiB.".into());
    }
    let translated;
    let (source, strategy) = if let Some(p) = pine {
        translated = transpile_pine_v5(p);
        if !translated.warnings.is_empty() {
            return Err(format!(
                "Pine v5 could not be translated without changes: {}",
                translated.warnings.join("; ")
            ));
        }
        (translated.candel_source.as_str(), "supplied_pine_v5_subset")
    } else if let Some(s) = script {
        (s, "supplied_candel_script")
    } else {
        (DEFAULT_EMA_CROSS_SCRIPT, "built_in_ema_crossover")
    };
    let config = BacktestConfig {
        initial_capital: capital,
        periods_per_year,
        monte_carlo_runs: runs,
        ..Default::default()
    };
    let result = BacktestEngine::run_script(&data.bars, source, SandboxLimits::default(), &config)
        .map_err(|e| e.to_string())?;
    let m = &result.metrics;
    if ![
        m.initial_capital,
        m.final_equity,
        m.net_profit,
        m.total_return_pct,
        m.max_drawdown_pct,
        m.total_fees,
    ]
    .into_iter()
    .all(f64::is_finite)
    {
        return Err("The supplied series and settings do not yield finite metrics.".into());
    }
    let bootstrap = if result.monte_carlo.runs > 0 && !result.trades.is_empty() {
        Some(result.monte_carlo)
    } else {
        None
    };
    Ok(json!({
        "mode": "historical_strategy_simulation",
        "data": data.summary(origin, symbol),
        "strategy": strategy,
        "assumptions": {
            "initial_capital": capital, "periods_per_year": periods_per_year, "position_size_fraction":config.position_size_pct,
            "commission_bps_per_side":config.commission_bps,
            "slippage_bps_per_side":config.slippage_bps,"spread_bps_per_side":config.spread_bps,
            "shorting_enabled":config.allow_short,
            "currency":null, "orders_sent":false, "historical_data_verified":false
        },
        "metrics":{
            "initial_equity":m.initial_capital,"final_equity":m.final_equity,"net_profit":m.net_profit,
            "total_return_pct":m.total_return_pct,"max_drawdown_pct":m.max_drawdown_pct,
            "closed_trades":m.total_trades,"fees":m.total_fees,"profit_factor":m.profit_factor,"win_rate_pct":m.win_rate_pct,
            "breakeven_trades":m.breakeven_trades,"sharpe_per_observation":m.sharpe_per_observation,"sortino_per_observation":m.sortino_per_observation,
            "annualized_sharpe":m.sharpe_ratio,"annualized_sortino":m.sortino_ratio,"calmar_ratio":m.calmar_ratio,
            "return_over_max_drawdown":m.return_over_max_drawdown
        },
        "trade_bootstrap":bootstrap,
        "note":"Results simulate a strategy on supplied bars. No provider, exchange, broker or hardware was contacted."
    }))
}
