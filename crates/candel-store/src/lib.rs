// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

pub mod aggregator;
pub mod atomic_file;
pub mod gaps;
pub mod local_store;

pub use aggregator::{AggregationError, BarAggregator, BarUpdate};
pub use gaps::{detect_gaps, TimeGap};
pub use local_store::{LocalCandleStore, StoreError};
