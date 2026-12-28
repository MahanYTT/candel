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
pub(crate) async fn listings(
    State(state): State<AppState>,
    Query(q): Query<DirectoryQuery>,
) -> Result<Json<Value>, ApiError> {
    let kind = q.validate()?;
    let query = q.q.trim();
    let data = state
        .router
        .query_directory(query, kind, q.page, q.page_size)
        .await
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
    let listings:Vec<_>=data.hits.into_iter().map(|h|{
        let has_provider_identity=h.kind!="SEC directory";
        json!({"symbol":h.symbol.ticker,"exchange":h.exchange_name,"mic_code":if has_provider_identity{Some(h.symbol.exchange)}else{None},
          "name":h.name,"currency":h.currency,"instrument_type":if has_provider_identity{Some(h.kind)}else{None},
          "reference_source":h.source})
    }).collect();
    Ok(Json(
        json!({"schema_version":1,"source":"node_reference_catalog","kind":q.kind,"query":query,"scope":data.scope,
        "page":data.page,"page_size":data.page_size,"total":data.total,"previous_page":previous,"next_page":next,
        "universe_complete":false,"partial":data.partial,"stale":data.stale,"warning":data.warning,
        "sources":data.sources,"source_rows":raw_counts,"snapshot_id":snapshot,"listings":listings}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_bounds_are_checked_before_directory_access() {
        let mut q = DirectoryQuery {
            kind: all(),
            q: String::new(),
            page: 0,
            page_size: size(),
            snapshot_id: None,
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
