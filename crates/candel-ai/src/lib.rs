// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod agent;
pub mod context;
pub mod keystore;
pub mod provider;

pub use agent::{
    deterministic_structure_plan, ChartCopilot, CopilotPlan, CopilotRequest, CopilotResponse,
    MarketBias,
};
pub use context::{
    build_market_context, CompactCandle, ExistingDrawingSummary, IndicatorSnapshot, MarketContext,
    MarketRegime, SwingPoint,
};
pub use keystore::{EnvKeyStore, KeyStore, LocalFileKeyStore};
pub use provider::{AiError, AiGateway, AiProvider, ProviderConfig};
