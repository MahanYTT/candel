// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod binance;
pub mod coinbase;
mod csv;
pub mod event;
pub mod router;
mod search;
pub mod stocks;
mod validated;

pub use binance::BinanceFeed;
pub use coinbase::CoinbaseFeed;
pub use csv::read_daily_csv;
pub use event::{FeedError, FeedEvent};
pub use router::{
    builtin_watchlist, classify_symbol, parse_user_symbol, AssetClass, InstrumentInfo,
    LoadedSeries, MarketRouter,
};
pub use search::SearchHit;
pub use stocks::StocksFeed;
