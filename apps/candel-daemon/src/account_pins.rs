// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Optional user-owned pin transfers. Stored rows are bookmarks, never
//! verified prices, entitlements, files, account credentials or order tickets.
//! GET is a preview; additive merge and named removals require the exact
//! revision and owner previously seen by this client. No blanket replacement.
use super::{account_api, persistence::ApiError, AppState};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use candel_store::atomic_file;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) const MAX_BYTES: usize = 128 * 1024;
const MAX_PINS: usize = 200;
const MAX_REVISION: u64 = 9_007_199_254_740_991;
pub(crate) type Reply = Result<Json<Snapshot>, ApiError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pin {
    market_provider: String,
    reference_provider: Option<String>,
    symbol: String,
    exchange: String,
    mic_code: Option<String>,
    currency: Option<String>,
    instrument_type: Option<String>,
    classification: Option<String>,
}
type PinKey<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
);
fn text(s: &str, n: usize) -> bool {
    !s.is_empty()
        && s.len() <= n
        && s.trim() == s
        && s.chars().all(|c| {
            !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}
fn unit(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic())
}
impl Pin {
    fn key(&self) -> PinKey<'_> {
        (
            &self.market_provider,
            &self.symbol,
            &self.exchange,
            self.mic_code.as_deref(),
            self.currency.as_deref(),
            self.instrument_type.as_deref(),
            (self.market_provider == "reference")
                .then_some(self.reference_provider.as_deref())
                .flatten(),
        )
    }
    fn valid(&self) -> bool {
        if !text(&self.symbol, 64)
            || self.symbol.starts_with('/')
            || self.symbol.ends_with('/')
            || self.symbol.contains("//")
            || !self.symbol.bytes().any(|b| b.is_ascii_alphanumeric())
            || !self.symbol.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || b".-_^ &@!+/'".contains(&b)
                    || (self.market_provider == "reference" && matches!(b, b'$' | b'='))
            })
            || !text(&self.exchange, 96)
            || self.exchange.contains(['/', ':', '\\'])
            || self.mic_code.as_deref().is_some_and(|s| {
                s.len() != 4
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            })
            || self
                .currency
                .as_deref()
                .is_some_and(|s| !text(s, 16) || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
            || self
                .instrument_type
                .as_deref()
                .is_some_and(|s| !text(s, 96))
            || self.reference_provider.as_deref().is_some_and(|s| {
                !matches!(
                    s,
                    "twelve" | "twse" | "coinbase" | "binance" | "sec" | "nasdaq_trader"
                )
            })
            || self.classification.as_deref().is_some_and(|s| {
                s != "listed_issuer" || self.reference_provider.as_deref() != Some("twse")
            })
        {
            return false;
        }
        match self.market_provider.as_str() {
            "twelve" => {
                self.mic_code.is_some()
                    && self.currency.as_deref().is_some_and(unit)
                    && self.instrument_type.is_some()
                    && matches!(self.reference_provider.as_deref(), None | Some("twelve"))
            }
            "twse" => {
                self.mic_code.as_deref() == Some("XTAI")
                    && self.currency.as_deref() == Some("TWD")
                    && matches!(
                        self.instrument_type.as_deref(),
                        Some("Common Stock" | "ETF")
                    )
                    && matches!(
                        self.reference_provider.as_deref(),
                        None | Some("twse" | "twelve")
                    )
            }
            "reference" => matches!(
                self.reference_provider.as_deref(),
                None | Some("twse" | "sec" | "nasdaq_trader" | "twelve")
            ),
            "coinbase" => {
                self.exchange == "Coinbase Exchange"
                    && self.mic_code.is_none()
                    && self.instrument_type.as_deref() == Some("Crypto spot")
                    && matches!(self.reference_provider.as_deref(), None | Some("coinbase"))
                    && self.symbol.split_once('-').is_some_and(|(base, quote)| {
                        [base, quote].into_iter().all(|s| {
                            !s.is_empty()
                                && s.len() <= 32
                                && s.bytes()
                                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                        }) && self.currency.as_deref() == Some(quote)
                    })
            }
            "binance" => {
                self.mic_code.is_none()
                    && self
                        .symbol
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                    && self.currency.is_some()
                    && matches!(self.reference_provider.as_deref(), None | Some("binance"))
            }
            _ => false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    schema_version: u8,
    owner_id: String,
    revision: u64,
    exists: bool,
    updated_at_ms: Option<i64>,
    pins: Vec<Pin>,
}
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Merge,
    Remove,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    owner_id: String,
    expected_revision: u64,
    mode: Mode,
    pins: Vec<Pin>,
}
fn bad(m: &str) -> ApiError {
    (StatusCode::UNPROCESSABLE_ENTITY, m.into())
}
fn invalid() -> ApiError {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "saved account pins are unreadable; original file was not changed".into(),
    )
}
fn conflict() -> ApiError {
    (
        StatusCode::CONFLICT,
        "account or pin revision changed; preview the current account list again".into(),
    )
}
fn validate(rows: &[Pin]) -> bool {
    let mut seen = HashSet::new();
    rows.len() <= MAX_PINS && rows.iter().all(|p| p.valid() && seen.insert(p.key()))
}
fn file(dir: &Path, owner: &str) -> PathBuf {
    dir.join("account-pins-v1").join(format!("{owner}.json"))
}
fn read(dir: &Path, owner: &str) -> Result<Snapshot, ApiError> {
    // owner is always the authenticated UUID, never a body or query path.
    let Some(raw) =
        atomic_file::read_bounded(&file(dir, owner), MAX_BYTES).map_err(|_| invalid())?
    else {
        return Ok(Snapshot {
            schema_version: 1,
            owner_id: owner.into(),
            revision: 0,
            exists: false,
            updated_at_ms: None,
            pins: vec![],
        });
    };
    let s: Snapshot = serde_json::from_slice(&raw).map_err(|_| invalid())?;
    if s.schema_version != 1
        || s.owner_id != owner
        || !s.exists
        || !(1..=MAX_REVISION).contains(&s.revision)
        || s.updated_at_ms.is_none_or(|t| t <= 0)
        || !validate(&s.pins)
    {
        return Err(invalid());
    }
    Ok(s)
}
fn update(dir: &Path, owner: &str, c: Change) -> Result<Snapshot, ApiError> {
    if c.owner_id != owner || c.expected_revision > MAX_REVISION {
        return Err(conflict());
    }
    if c.pins.is_empty() || !validate(&c.pins) {
        return Err(bad("supply 1 through 200 distinct public listing identities; files, names, credentials, prices, duplicates and custom fields are not supported"));
    }
    let path = file(dir, owner);
    let _guard = atomic_file::try_lock(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::WouldBlock {
            conflict()
        } else {
            invalid()
        }
    })?;
    let mut existing = read(dir, owner)?;
    if existing.revision != c.expected_revision {
        return Err(conflict());
    }
    let before = existing.pins.len();
    match c.mode {
        Mode::Merge => {
            let new: Vec<_> = {
                let known: HashSet<_> = existing.pins.iter().map(Pin::key).collect();
                c.pins
                    .into_iter()
                    .filter(|p| !known.contains(&p.key()))
                    .collect()
            };
            if existing.pins.len() + new.len() > MAX_PINS {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "account pins are limited to 200; no changes were saved".into(),
                ));
            }
            existing.pins.extend(new);
        }
        Mode::Remove => {
            let removed: HashSet<_> = c.pins.iter().map(Pin::key).collect();
            existing.pins.retain(|p| !removed.contains(&p.key()));
        }
    }
    if existing.pins.len() == before {
        return Ok(existing);
    }
    existing.revision = existing
        .revision
        .checked_add(1)
        .filter(|v| *v <= MAX_REVISION)
        .ok_or_else(conflict)?;
    existing.exists = true;
    existing.updated_at_ms = Some(
        i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| invalid())?
                .as_millis(),
        )
        .map_err(|_| invalid())?,
    );
    let bytes = serde_json::to_vec(&existing).map_err(|_| invalid())?;
    if bytes.len() > MAX_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "saved account pin byte limit exceeded".into(),
        ));
    }
    atomic_file::replace(&path, &bytes).map_err(|_| {
        (
            StatusCode::INSUFFICIENT_STORAGE,
            "account pin write was not acknowledged; original data was not replaced".into(),
        )
    })?;
    Ok(existing)
}
async fn owned(state: AppState, head: HeaderMap, change: Option<Change>) -> Reply {
    let (owner, _) = account_api::who(&state, &head).await?;
    let _slot = state.pin_slots.clone().try_acquire_owned().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "pin storage busy; try after the active transfer".to_owned(),
        )
    })?;
    let owner = owner.id.to_string();
    tokio::task::spawn_blocking(move || {
        let _slot = _slot;
        match change {
            Some(c) => update(&state.data_dir, &owner, c),
            None => read(&state.data_dir, &owner),
        }
    })
    .await
    .map_err(|_| invalid())?
    .map(Json)
}
pub(crate) async fn preview(State(state): State<AppState>, head: HeaderMap) -> Reply {
    owned(state, head, None).await
}
pub(crate) async fn change(
    State(state): State<AppState>,
    head: HeaderMap,
    Json(c): Json<Change>,
) -> Reply {
    owned(state, head, Some(c)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(ticker: &str) -> Pin {
        Pin {
            market_provider: "twelve".into(),
            reference_provider: Some("twelve".into()),
            symbol: ticker.into(),
            exchange: "Local fixture venue".into(),
            mic_code: Some("XTST".into()),
            currency: Some("GBp".into()),
            instrument_type: Some("Common Stock".into()),
            classification: None,
        }
    }
    fn change(owner: &str, n: u64, mode: Mode, pins: Vec<Pin>) -> Change {
        Change {
            owner_id: owner.into(),
            expected_revision: n,
            mode,
            pins,
        }
    }
    #[test]
    fn atomic_add_named_remove_revision_boundaries_and_retention_on_corrupt_input() {
        let d = std::env::temp_dir().join(format!("candel-pin-test-{}", std::process::id()));
        let owner = "2f32aa93-d134-47f3-9141-c02e1aa7207b";
        let p = sample("Xy");
        assert!(!read(&d, owner).unwrap().exists);
        assert!(update(&d, owner, change(owner, 0, Mode::Merge, vec![])).is_err());
        let before = update(&d, owner, change(owner, 0, Mode::Merge, vec![p.clone()])).unwrap();
        assert_eq!(before.revision, 1);
        assert_eq!(
            update(&d, owner, change(owner, 1, Mode::Merge, vec![p.clone()]))
                .unwrap()
                .revision,
            1
        );
        assert_eq!(
            update(&d, owner, change(owner, 0, Mode::Remove, vec![p.clone()]))
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        let mut capital = p.clone();
        capital.symbol = "XY".into();
        let mut pound = p.clone();
        pound.currency = Some("GBP".into());
        let s = update(
            &d,
            owner,
            change(owner, 1, Mode::Merge, vec![capital, pound]),
        )
        .unwrap();
        assert_eq!(s.pins.len(), 3);
        assert!(update(
            &d,
            owner,
            change(
                owner,
                2,
                Mode::Merge,
                (0..200).map(|k| sample(&format!("Z{k}"))).collect()
            )
        )
        .is_err());
        assert_eq!(
            update(&d, owner, change(owner, 2, Mode::Remove, vec![p.clone()]))
                .unwrap()
                .pins
                .len(),
            2
        );
        let future = b"{\"schema_version\":99}";
        atomic_file::replace(&file(&d, owner), future).unwrap();
        assert!(read(&d, owner).is_err());
        assert!(update(&d, owner, change(owner, 3, Mode::Merge, vec![p])).is_err());
        assert_eq!(std::fs::read(file(&d, owner)).unwrap(), future);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn literal_us_reference_ids_do_not_expand_quotable_ticker_grammar() {
        for ticker in ["ABR$D", "TEST=A"] {
            let mut p = sample(ticker);
            assert!(!p.valid());
            p.market_provider = "reference".into();
            p.reference_provider = Some("nasdaq_trader".into());
            p.currency = None;
            p.instrument_type = None;
            assert!(p.valid());
        }
        let mut p = sample("X");
        p.market_provider = "open_twse".into();
        assert!(!p.valid());
    }
}
