// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_backtest::{
    run_portfolio_backtest, PortfolioAssetSeries, PortfolioBacktestConfig, PortfolioBacktestReport,
    PortfolioWeightingMode,
};
use candel_core::{Candle, Price, Quantity};
use serde_json::json;

const LONG: &str = r#"signal_long(close > 0, "One fixture position")"#;

fn flat_series() -> Vec<PortfolioAssetSeries> {
    let price = Price::from_f64(100.0);
    vec![PortfolioAssetSeries {
        symbol: "FIXTURE:FLAT".into(),
        candles: (0..90)
            .map(|i| Candle {
                timestamp_ns: 1_767_225_600_000_000_000 + i * 60_000_000_000,
                open: price,
                high: price,
                low: price,
                close: price,
                volume: Quantity(0),
            })
            .collect(),
    }]
}

fn config() -> PortfolioBacktestConfig {
    PortfolioBacktestConfig {
        initial_capital: 10_000.0,
        weighting: PortfolioWeightingMode::EqualWeight,
        commission_bps: 0.0,
        slippage_bps: 0.0,
        allow_short: false,
        ..Default::default()
    }
}

#[test]
fn portfolio_spread_is_per_side_with_explicit_zero_and_legacy_default() {
    let assets = flat_series();
    let mut wire = serde_json::to_value(config()).unwrap();
    wire.as_object_mut().unwrap().remove("spread_bps");
    let historical: PortfolioBacktestConfig = serde_json::from_value(wire).unwrap();
    assert_eq!(historical.spread_bps, 1.0);
    for bps in [0.0, 1.0, 25.0] {
        let cfg = PortfolioBacktestConfig {
            spread_bps: bps,
            ..historical.clone()
        };
        let report = run_portfolio_backtest(&assets, LONG, &cfg).unwrap();
        assert_eq!(report.total_trades, 1);
        let adverse = bps / 10_000.0;
        let expected = 10_000.0 * (1.0 - adverse) / (1.0 + adverse);
        assert!(
            (report.final_equity - expected).abs() < 1e-8,
            "{} != {expected}",
            report.final_equity
        );
        let wire = serde_json::to_value(&report).unwrap();
        assert_eq!(
            wire["execution_assumptions"],
            json!({ "slippage_bps":0.0,
            "commission_bps":0.0, "spread_bps":bps, "cost_basis":"per_side_basis_points" })
        );
        let mut legacy = wire;
        legacy
            .as_object_mut()
            .unwrap()
            .remove("execution_assumptions");
        let old: PortfolioBacktestReport = serde_json::from_value(legacy).unwrap();
        assert!(old.execution_assumptions.is_none());
        assert!(serde_json::to_value(old)
            .unwrap()
            .get("execution_assumptions")
            .is_none());
    }
}

#[test]
fn invalid_spread_and_zero_or_negative_fill_price_are_rejected() {
    let assets = flat_series();
    for (spread_bps, slippage_bps) in [
        (-0.1, 0.0),
        (f64::NAN, 0.0),
        (f64::INFINITY, 0.0),
        (10_000.0, 0.0),
        (5000.0, 5000.0),
        (9999.0, 2.0),
    ] {
        let cfg = PortfolioBacktestConfig {
            spread_bps,
            slippage_bps,
            ..config()
        };
        assert!(run_portfolio_backtest(&assets, LONG, &cfg).is_err());
    }
}
