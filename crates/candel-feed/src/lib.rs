// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod binance;
mod catalog;
mod catalog_cache;
pub mod coinbase;
pub mod csv;
pub mod event;
mod observed;
pub mod ohlcv_csv;
mod openfigi;
mod public_access;
mod quote;
pub mod router;
mod search;
pub mod stocks;
mod tpex_venue;
mod twse;
pub use tpex_venue::{
    guard_taiwan_venue, tpex_complete_code, tpex_publication, tpex_published_row, tpex_report_date,
    tpex_venue_conflict, TPEX_DATASET_URL, TPEX_RESOURCE_URL,
};
pub mod twse_archive;
mod twse_issuers;
mod us_reference;
mod validated;

pub use binance::BinanceFeed;
pub use coinbase::CoinbaseFeed;
pub use csv::{parse_daily_csv, read_daily_csv};
pub use event::{FeedError, FeedEvent};
pub use observed::{ListingHistory, ObservedStockBar, ObservedStockHistory};
pub use ohlcv_csv::{
    parse_observed_ohlcv_csv, parse_ohlcv_csv, read_observed_ohlcv_csv, read_ohlcv_csv,
    ImportedObservedOhlcv, ImportedOhlcv, OhlcvTimeBasis,
};
pub use openfigi::{OPENFIGI_ATTRIBUTION, OPENFIGI_REFERENCE_URL, OPENFIGI_USE_URL};
pub use quote::StockQuote;
pub use router::{
    builtin_watchlist, classify_symbol, parse_user_symbol, supports_timeframe, AssetClass,
    InstrumentInfo, LoadedSeries, MarketRouter,
};
pub use search::{
    BrowseKind, DirectoryPage, DirectorySource, DirectorySourceState, ReferenceProvider, SearchHit,
    SearchResults,
};
pub use stocks::{StockHistoryIdentity, StockKeySource, StocksFeed};
pub use twse::{
    twse_eligibility, twse_openfigi_eligible, OpenFigiTwseClose, PublishedClose, PublishedSession,
    TwseFeed, TwsePublishedDirectory, TwsePublishedListing, TWSE_ATTRIBUTION, TWSE_DATASET_URL,
    TWSE_LICENSE_URL,
};
pub use twse_issuers::{
    TwseIssuerFeed, TWSE_ISSUER_ATTRIBUTION, TWSE_ISSUER_CSV_URL, TWSE_ISSUER_DATA_URL,
    TWSE_ISSUER_JSON_URL, TWSE_ISSUER_KIND,
};
pub use validated::parse_ohlcv_fields;
