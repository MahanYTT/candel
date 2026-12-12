// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod binance;
pub mod coinbase;
pub mod event;

pub use binance::BinanceFeed;
pub use coinbase::CoinbaseFeed;
pub use event::{FeedError, FeedEvent};
