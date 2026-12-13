// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod geometry;
pub mod indicators;
pub mod profile;
pub mod transforms;

pub use geometry::{
    compute_fib_levels, compute_risk_reward, point_to_segment_distance_sq, FibLevel, RiskReward,
};
pub use indicators::{
    Adx, AdxPoint, Atr, BollingerBands, BollingerPoint, Ema, Macd, MacdPoint, Obv, Rma, Rsi, Sma,
    Stochastic, StochasticPoint, Supertrend, SupertrendPoint, Vwap, VwapPoint, Wma,
};
pub use profile::{compute_volume_profile, VolumeProfileBin, VolumeProfileResult};
pub use transforms::{to_heikin_ashi, to_kagi, to_line_break, to_renko, KagiSegment};
