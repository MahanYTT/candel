// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Paged results from this node's public market directory, not synthetic
//! popular tickers or price entitlements. One shared snapshot serves all
//! clients. A changed snapshot invalidates later pages rather than mixing them.
use super::{persistence::ApiError, provider_error, AppState};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use candel_feed::BrowseKind;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectoryQuery {
    #[serde(default = "all")]
    kind: String,
    #[serde(default)]
    q: String,
    #[serde(default)]
    page: usize,
    #[serde(default = "size")]
    page_size: usize,
    snapshot_id: Option<String>,
    reference: Option<String>,
}
fn all() -> String {
    "all".to_owned()
}
fn size() -> usize {
    30
}
fn bad(reason: &str) -> ApiError {
    (StatusCode::BAD_REQUEST, reason.to_owned())
}
impl DirectoryQuery {
    fn validate(&self) -> Result<BrowseKind, ApiError> {
        if self.reference.as_deref().is_some_and(|s| s != "twse") {
            return Err(bad(
                "reference must be twse or omitted for the combined node directory",
            ));
        }
        if !(1..=100).contains(&self.page_size) {
            return Err(bad("page_size must be 1 through 100"));
        }
        if self.q.len() > 160 || self.q.chars().any(char::is_control) {
            return Err(bad("invalid directory query"));
        }
        if self.snapshot_id.as_deref().is_some_and(|s| {
            s.len() != 64
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        }) {
            return Err(bad("invalid directory snapshot identifier"));
        }
        match self.kind.as_str() {
            "all" => Ok(BrowseKind::All),
            "stocks" => Ok(BrowseKind::Stocks),
            "etfs" => Ok(BrowseKind::Etfs),
            _ => Err(bad("kind must be all, stocks or etfs")),
        }
    }
}
fn listing(h: candel_feed::SearchHit) -> Value {
    use candel_feed::ReferenceProvider;
    let price_candidate = h.market_provider_id();
    // A provider label is not evidence for a MIC, currency, instrument type,
    // a price source, or its entitlement. SEC venue names can be four letters.
    let mic = match h.reference_provider {
        Some(ReferenceProvider::TwelveData | ReferenceProvider::Twse)
            if h.symbol.exchange.len() == 4
                && h.symbol
                    .exchange
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) =>
        {
            Some(h.symbol.exchange.as_str())
        }
        _ => None,
    };
    let kind = match h.reference_provider {
        Some(ReferenceProvider::TwelveData) if !h.kind.trim().is_empty() => Some(h.kind.as_str()),
        Some(ReferenceProvider::Twse) if matches!(h.kind.as_str(), "Common Stock" | "ETF") => {
            Some(h.kind.as_str())
        }
        _ => None,
    };
    json!({"symbol":h.symbol.ticker,"exchange":h.exchange_name,"mic_code":mic,"name":h.name,
        "currency":h.currency,"instrument_type":kind,"reference_source":h.source,
        "reference_provider":h.reference_provider,"market_provider":price_candidate,
        "classification":if h.reference_provider==Some(ReferenceProvider::Twse) && h.kind=="Listed issuer" {Some("listed_issuer")}else{None}})
}
pub(crate) async fn listings(
    State(state): State<AppState>,
    Query(q): Query<DirectoryQuery>,
) -> Result<Json<Value>, ApiError> {
    let kind = q.validate()?;
    let _slot = state.directory_slots.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "directory is busy; wait for an existing request to complete".to_owned(),
        )
    })?;
    let query = q.q.trim();
    let reference = q.reference.as_deref().unwrap_or("combined");
    let data = if reference == "twse" {
        state
            .router
            .twse_issuer_directory(query, kind, q.page, q.page_size)
            .await
    } else {
        state
            .router
            .query_directory(query, kind, q.page, q.page_size)
            .await
    }
    .map_err(provider_error)?;
    let raw_counts: Option<usize> = data
        .sources
        .iter()
        .try_fold(0usize, |sum, s| sum.checked_add(s.raw_rows?));
    // Imported data without an observation timestamp cannot be identified as a
    // stable remote snapshot. Don't invent an identifier for it.
    let snapshot = if data.sources.iter().any(|s| s.retrieved_unix_ms.is_some())
        && !data.sources.iter().any(|s| s.id == "sec")
    {
        let descriptor = serde_json::to_vec(&(
            1u8,
            data.scope,
            reference,
            &q.kind,
            query,
            data.total,
            data.partial,
            data.stale,
            &data.sources,
        ))
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "directory reference metadata cannot be represented".to_owned(),
            )
        })?;
        Some(format!("{:x}", Sha256::digest(descriptor)))
    } else {
        None
    };
    if q.snapshot_id
        .as_ref()
        .is_some_and(|requested| Some(requested) != snapshot.as_ref())
    {
        return Err((
            StatusCode::CONFLICT,
            "directory snapshot changed; request the first page again".to_owned(),
        ));
    }
    let previous = data.page.checked_sub(1);
    let next = data
        .page
        .checked_add(1)
        .filter(|p| p.saturating_mul(data.page_size) < data.total);
    let listings: Vec<_> = data.hits.into_iter().map(listing).collect();
    Ok(Json(
        json!({"schema_version":1,"source":"node_reference_catalog","reference":reference,"kind":q.kind,"query":query,"scope":data.scope,
        "page":data.page,"page_size":data.page_size,"total":data.total,"previous_page":previous,"next_page":next,
        "universe_complete":false,"partial":data.partial,"stale":data.stale,"warning":data.warning,
        "sources":data.sources,"source_rows":raw_counts,"snapshot_id":snapshot,"listings":listings}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_reference_only_rows_do_not_claim_prices_or_invent_mics_or_classes() {
        use candel_core::Symbol;
        use candel_feed::{ReferenceProvider, SearchHit};
        let base = SearchHit {
            reference_provider: Some(ReferenceProvider::TwelveData),
            symbol: Symbol::new("XNAS", "TEST"),
            exchange_name: "NASDAQ".into(),
            kind: "Common Stock".into(),
            currency: Some("USD".into()),
            name: String::new(),
            source: "display label".into(),
        };
        let tradable = listing(base.clone());
        assert_eq!(tradable["market_provider"], "twelve");
        assert_eq!(tradable["name"], "");
        let mut no_unit = base.clone();
        no_unit.currency = None;
        assert_eq!(listing(no_unit)["market_provider"], "reference");
        let mut sec = base.clone();
        sec.reference_provider = Some(ReferenceProvider::Sec);
        sec.symbol.exchange = "NYSE".into();
        let r = listing(sec);
        assert_eq!(r["market_provider"], "reference");
        assert!(r["mic_code"].is_null() && r["instrument_type"].is_null());
        let mut unknown = base;
        unknown.reference_provider = None;
        assert!(listing(unknown)["market_provider"].is_null());
    }
    #[test]
    fn request_bounds_are_checked_before_directory_access() {
        let mut q = DirectoryQuery {
            kind: all(),
            q: String::new(),
            page: 0,
            page_size: size(),
            snapshot_id: None,
            reference: None,
        };
        assert!(q.validate().is_ok());
        q.page_size = 101;
        assert!(q.validate().is_err());
        q.page_size = 1;
        q.snapshot_id = Some("unknown".into());
        assert!(q.validate().is_err());
        q.snapshot_id = None;
        q.kind = "all-countries-guaranteed".into();
        assert!(q.validate().is_err());
        q.kind = "etfs".into();
        q.q = "AAPL\n".into();
        assert!(q.validate().is_err());
    }
}
