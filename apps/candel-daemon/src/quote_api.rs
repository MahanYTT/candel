// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! One explicitly requested, venue-qualified daily provider quote. Directory
//! snapshots, received-at time, source-minute time, and chart closes are
//! different observations. Never substitute one for another.
use super::{
    market_api::{decimal, timestamp_ms},
    persistence::ApiError,
    provider_error, AppState,
};
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use candel_core::Symbol;
use candel_feed::{
    BrowseKind, DirectoryPage, DirectorySourceState, ReferenceProvider, SearchHit, StockKeySource,
    StockQuote,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuoteQuery {
    exchange: String,
    ticker: String,
    currency: String,
    #[serde(rename = "type")]
    kind: String,
}
fn invalid(message: &str) -> ApiError {
    (StatusCode::BAD_REQUEST, message.to_owned())
}
fn identity_error() -> ApiError {
    (StatusCode::UNPROCESSABLE_ENTITY,"no single current Twelve Data directory listing matches the exact MIC, case-sensitive provider ticker, unit and type; no quote/history request was sent".into())
}
pub(crate) fn validate_input(
    symbol: &Symbol,
    unit: Option<&str>,
    kind: Option<&str>,
) -> Result<(), ApiError> {
    if symbol.exchange.len() != 4
        || !symbol
            .exchange
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        || symbol.ticker.is_empty()
        || symbol.ticker.len() > 64
        || symbol.ticker.trim() != symbol.ticker
        || symbol.ticker.contains(':')
        || symbol.ticker.chars().any(char::is_control)
        || unit.is_some_and(|s| s.len() != 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()))
        || kind.is_some_and(|s| {
            s.is_empty() || s.len() > 96 || s.trim() != s || s.chars().any(char::is_control)
        })
    {
        return Err(invalid("choose an exact MIC, provider ticker, three-letter unit and instrument type from the directory"));
    }
    super::qualify_taiwan_venue(symbol)
}
fn select(
    page: DirectoryPage,
    symbol: &Symbol,
    unit: Option<&str>,
    kind: Option<&str>,
) -> Result<(SearchHit, u64), ApiError> {
    // Some venues reuse an issuer/ticker across units. Never take the first approximate hit.
    if page.total > page.hits.len() {
        return Err(identity_error());
    }
    let mut candidates = page.hits.into_iter().filter(|h| {
        h.reference_provider == Some(ReferenceProvider::TwelveData)
            && h.market_provider_id() == Some("twelve")
            && h.symbol == *symbol
            && unit.is_none_or(|u| h.currency.as_deref() == Some(u))
            && kind.is_none_or(|k| h.kind == k)
    });
    let Some(hit) = candidates.next() else {
        return Err(if page.partial || page.stale {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "required listing reference is missing, partial or stale; no paid request was sent"
                    .into(),
            )
        } else {
            identity_error()
        });
    };
    if candidates.next().is_some() {
        return Err(identity_error());
    }
    let source = if hit.kind == "ETF" { "etf" } else { "stocks" };
    let receipt=page.sources.iter().find(|r|r.id==source&&r.state==DirectorySourceState::Fresh).and_then(|r|r.retrieved_unix_ms).filter(|t|*t>0)
       .ok_or((StatusCode::SERVICE_UNAVAILABLE,"latest reference metadata for this instrument class is unavailable; no paid request was sent".to_owned()))?;
    Ok((hit, receipt))
}
pub(crate) async fn reference(
    state: &AppState,
    symbol: &Symbol,
    unit: Option<&str>,
    kind: Option<&str>,
) -> Result<(SearchHit, u64), ApiError> {
    validate_input(symbol, unit, kind)?;
    if state.router.stock_key_source().map_err(provider_error)? == StockKeySource::NotConfigured {
        return Err(provider_error(candel_feed::FeedError::MissingKey));
    }
    let _slot = state.directory_slots.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "directory busy; retry after the current request".to_owned(),
        )
    })?;
    let page = state
        .router
        .query_directory(
            &format!("{}:{}", symbol.exchange, symbol.ticker),
            BrowseKind::All,
            0,
            100,
        )
        .await
        .map_err(provider_error)?;
    select(page, symbol, unit, kind)
}
fn wire(q: StockQuote, hit: &SearchHit, receipt: u64) -> Result<Value, ApiError> {
    if q.symbol != hit.symbol
        || q.exchange_name != hit.exchange_name
        || q.mic_code != hit.symbol.exchange
        || Some(q.currency.as_str()) != hit.currency.as_deref()
    {
        return Err((
            StatusCode::BAD_GATEWAY,
            "provider quote and selected reference listing do not match".to_owned(),
        ));
    }
    let received = timestamp_ms(q.received_at_s)?;
    let expires = received
        .checked_add(60_000)
        .ok_or((StatusCode::BAD_GATEWAY, "invalid quote time".to_owned()))?;
    Ok(
        json!({"schema_version":1,"provider":"Twelve Data","source":"regular_session_quote",
        "listing":{"symbol":q.symbol.ticker,"exchange":q.exchange_name,"mic_code":q.mic_code,"currency":q.currency,"instrument_type":hit.kind},
        "instrument_type_source":"reference_directory","session_date":q.session_date,"close":decimal(q.close.raw()),
        "previous_close":q.previous_close.map(|p|decimal(p.raw())),"last_minute_at_ms":q.last_quote_at_s.map(timestamp_ms).transpose()?,
        "market_open_at_receipt":q.market_open,"state_expires_at_ms":expires,"received_at_ms":received,
        "reference_retrieved_at_ms":receipt,"delayed_possible":true}),
    )
}
pub(crate) async fn quote(
    State(state): State<AppState>,
    Query(q): Query<QuoteQuery>,
) -> Result<Response, ApiError> {
    let symbol = super::listed_symbol(&q.exchange, &q.ticker);
    let (hit, receipt) = reference(&state, &symbol, Some(&q.currency), Some(&q.kind)).await?;
    let price = state
        .router
        .fetch_stock_quote(&hit)
        .await
        .map_err(provider_error)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(wire(price, &hit, receipt)?),
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::Price;
    use candel_feed::DirectorySource;
    fn hit() -> SearchHit {
        SearchHit {
            reference_provider: Some(ReferenceProvider::TwelveData),
            symbol: Symbol::new("BCXE", "1AAPLm"),
            exchange_name: "CXE".into(),
            kind: "Common Stock".into(),
            currency: Some("GBp".into()),
            name: "Example ".into(),
            source: "test fixture".into(),
        }
    }
    fn directory(hits: Vec<SearchHit>, state: DirectorySourceState) -> DirectoryPage {
        DirectoryPage {
            total: hits.len(),
            hits,
            page: 0,
            page_size: 100,
            scope: "fixture",
            warning: None,
            partial: false,
            stale: state == DirectorySourceState::Stale,
            sources: vec![DirectorySource {
                id: "stocks",
                label: "test",
                state,
                retrieved_unix_ms: Some(10),
                as_of_date: None,
                retry_at_unix_ms: None,
                raw_rows: Some(1),
                identifiable_rows: Some(1),
                warning: None,
            }],
        }
    }
    #[test]
    fn exact_source_unit_ticker_case_and_current_directory_precede_paid_requests() {
        let h = hit();
        let query = |xs, st, unit, sym: &Symbol| {
            select(directory(xs, st), sym, Some(unit), Some("Common Stock"))
        };
        assert!(query(
            vec![h.clone()],
            DirectorySourceState::Fresh,
            "GBp",
            &h.symbol
        )
        .is_ok());
        assert!(query(
            vec![h.clone()],
            DirectorySourceState::Fresh,
            "GBP",
            &h.symbol
        )
        .is_err());
        assert!(query(
            vec![h.clone()],
            DirectorySourceState::Fresh,
            "GBp",
            &Symbol::new("BCXE", "1AAPLM")
        )
        .is_err());
        assert!(query(
            vec![h.clone(), h.clone()],
            DirectorySourceState::Fresh,
            "GBp",
            &h.symbol
        )
        .is_err());
        assert_eq!(
            query(
                vec![h.clone()],
                DirectorySourceState::Stale,
                "GBp",
                &h.symbol
            )
            .unwrap_err()
            .0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        let mut r = h.clone();
        r.reference_provider = Some(ReferenceProvider::Sec);
        assert!(query(vec![r], DirectorySourceState::Fresh, "GBp", &h.symbol).is_err());
    }
    #[test]
    fn missing_prior_close_time_and_market_state_stay_unknown() {
        let h = hit();
        let quote = StockQuote {
            symbol: h.symbol.clone(),
            exchange_name: h.exchange_name.clone(),
            mic_code: h.symbol.exchange.clone(),
            currency: "GBp".to_owned(),
            session_date: "2026-12-24".into(),
            close: Price(100_000_000),
            previous_close: None,
            last_quote_at_s: None,
            market_open: None,
            received_at_s: 1000,
        };
        let data = wire(quote, &h, 123).unwrap();
        for key in [
            "previous_close",
            "last_minute_at_ms",
            "market_open_at_receipt",
        ] {
            assert!(data[key].is_null());
        }
        assert_eq!(data["close"], "1.00000000");
        assert_eq!(data["received_at_ms"], 1_000_000);
        assert_eq!(data["state_expires_at_ms"], 1_060_000);
    }
}
