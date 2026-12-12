// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Sandboxed, fuel-metered Pine-inspired scripting engine for custom indicators,
//! alerts, and deterministic trading strategies.

pub mod engine;
pub mod lexer;
pub mod parser;

pub use engine::{
    SandboxLimits, ScriptAlert, ScriptEngine, ScriptError, ScriptOutput, ScriptPlot, SignalSide,
    TradeSignal, DEFAULT_EMA_CROSS_SCRIPT,
};
