// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod command;
pub mod data;
pub mod drawing;
pub mod types;

pub use command::{ChartCommand, ChartState, CommandBus, CommandEnvelope, CommandError};
pub use data::{generate_synthetic_candles, load_ohlcv_csv};
pub use drawing::{
    Actor, AnchorPoint, DrawingObject, DrawingStyle, DrawingTool, TimeframeVisibility,
};
pub use types::{
    Candle, ChartType, IndicatorSpec, L2Level, Price, Quantity, Symbol, Tick, Timeframe,
};
