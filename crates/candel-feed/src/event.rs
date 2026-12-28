// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_core::{Candle, Symbol, Tick, Timeframe};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FeedError {
    #[error("Invalid query: {0}")]
    InvalidQuery(&'static str),
    #[error("SEC directory access limited. Open a local SEC directory, import daily CSV or configure Twelve Data.")]
    SecRestricted,
    #[error(
        "Stock prices need TWELVE_DATA_API_KEY and access to this listing. Discovery does not include prices."
    )]
    MissingKey,
    #[error("The provider returned prices without reported volume. The OHLCV chart and volume-based tools require measured volume; use a price-only view.")]
    MissingVolume,
    #[error("Credentials changed while the request was in progress. No data loaded.")]
    CredentialsChanged,
    #[error("{0}: authentication failed. Check your API key.")]
    Authentication(&'static str),
    #[error("{0}: access denied for this resource. Check provider access or plan.")]
    Forbidden(&'static str),
    #[error("{0}: request limit reached. Try again later.")]
    RateLimited(&'static str),
    #[error("{provider}: requests paused for {seconds}s after the provider's limit or service response.")]
    Cooldown {
        provider: &'static str,
        seconds: u64,
    },
    #[error("{provider}: {cause}; directory refresh paused for {seconds}s.")]
    ReferenceRetry {
        provider: &'static str,
        rate_limited: bool,
        cause: &'static str,
        seconds: u64,
    },
    #[error("{0}: another market-data request is in progress. Try again after it finishes.")]
    Busy(&'static str),
    #[error("{0}: service unavailable. No data loaded.")]
    Unavailable(&'static str),
    #[error("{0}: no data for this instrument or interval.")]
    NoData(&'static str),
    #[error("{0}: returned instrument, venue or timeframe did not match. No chart loaded.")]
    IdentityMismatch(&'static str),
    #[error("Local CSV: {0}")]
    InvalidCsv(String),
    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported timeframe for exchange: {0}")]
    UnsupportedTimeframe(String),
    #[error("malformed exchange payload: {0}")]
    MalformedPayload(String),
}

/// Unified live market event streamed from any exchange adapter into Candel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeedEvent {
    Tick {
        symbol: Symbol,
        tick: Tick,
    },
    Candle {
        symbol: Symbol,
        timeframe: Timeframe,
        candle: Candle,
        is_closed: bool,
    },
    Status {
        exchange: String,
        connected: bool,
        message: String,
    },
}
