// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! These are the user's saved listing identities. A saved pin is not a
//! current listing confirmation, price, or endorsement of a data source.
use candel_feed::SearchHit;
use candel_store::atomic_file;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env, io,
    path::{Path, PathBuf},
};

const MAX_PINS: usize = 512;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const NAME: &str = "native-watchlist-v1.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u16,
    listings: Vec<SearchHit>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(super) fn path() -> io::Result<PathBuf> {
    fn absolute(key: &str) -> Option<PathBuf> {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    }
    if let Some(raw) = env::var_os("CANDEL_DATA_DIR") {
        let p = PathBuf::from(raw);
        if p.as_os_str().is_empty() {
            return Err(invalid("CANDEL_DATA_DIR is empty"));
        }
        // An explicitly configured project-relative directory is allowed;
        // anchor it to this process rather than switching user stores later.
        return Ok(std::path::absolute(p)?.join(NAME));
    }
    #[cfg(target_os = "windows")]
    let dir = absolute("LOCALAPPDATA").map(|p| p.join("Candel"));
    #[cfg(target_os = "macos")]
    let dir = absolute("HOME").map(|p| p.join("Library/Application Support/Candel"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dir = absolute("XDG_DATA_HOME")
        .map(|p| p.join("candel"))
        .or_else(|| absolute("HOME").map(|p| p.join(".local/share/candel")));
    dir.map(|p| p.join(NAME))
        .ok_or_else(|| invalid("no user data directory; set CANDEL_DATA_DIR"))
}

pub(super) fn same_listing(a: &SearchHit, b: &SearchHit) -> bool {
    a.symbol == b.symbol && a.currency == b.currency
}

fn validate_hit(hit: &SearchHit) -> io::Result<()> {
    fn clean(s: &str, max: usize) -> bool {
        !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
    }
    if !clean(&hit.symbol.exchange, 128)
        || !clean(&hit.symbol.ticker, 128)
        || hit.name.len() > 768
        || hit.name.chars().any(char::is_control)
        || !clean(&hit.exchange_name, 256)
        || !clean(&hit.kind, 128)
        || !clean(&hit.source, 512)
        || hit.currency.as_deref().is_some_and(|s| !clean(s, 32))
    {
        return Err(invalid("invalid saved listing identity"));
    }
    Ok(())
}

pub(super) fn load(path: &Path) -> io::Result<Vec<SearchHit>> {
    let Some(raw) = atomic_file::read_bounded(path, MAX_BYTES)? else {
        return Ok(Vec::new());
    };
    let d: Document = serde_json::from_slice(&raw)
        .map_err(|_| invalid("unrecognized watchlist file; the original was not changed"))?;
    if d.version != 1 {
        return Err(invalid("unsupported watchlist version"));
    }
    if d.listings.len() > MAX_PINS {
        return Err(invalid("saved watchlist exceeds the listing limit"));
    }
    let mut keys = HashSet::new();
    for hit in &d.listings {
        validate_hit(hit)?;
        if !keys.insert((&hit.symbol.exchange, &hit.symbol.ticker, &hit.currency)) {
            return Err(invalid("duplicate listing in saved watchlist"));
        }
    }
    Ok(d.listings)
}

/// Apply the intent from the UI, not a stale copy of the entire watchlist.
/// Multiple windows can pin different symbols without losing each other's work.
pub(super) fn set(path: &Path, hit: &SearchHit, pin: bool) -> io::Result<Vec<SearchHit>> {
    validate_hit(hit)?;
    let _guard = atomic_file::try_lock(path)?;
    let mut listings = load(path)?;
    match (pin, listings.iter().position(|h| same_listing(h, hit))) {
        (true, Some(i)) => listings[i] = hit.clone(), // refresh real directory metadata
        (true, None) if listings.len() >= MAX_PINS => return Err(invalid("watchlist is full")),
        (true, None) => listings.push(hit.clone()),
        (false, Some(i)) => {
            listings.remove(i);
        }
        (false, None) => return Ok(listings),
    }
    let doc = Document {
        version: 1,
        listings,
    };
    let bytes = serde_json::to_vec(&doc).map_err(io::Error::other)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid("watchlist exceeds the size limit"));
    }
    atomic_file::replace(path, &bytes)?;
    Ok(doc.listings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::Symbol;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            Self(env::temp_dir().join(format!(
                "candel-watch-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            )))
        }
        fn path(&self) -> PathBuf {
            self.0.join(NAME)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn hit(venue: &str) -> SearchHit {
        SearchHit {
            reference_provider: None,
            symbol: Symbol::new(venue, "TEST.B"),
            exchange_name: venue.into(),
            name: "Unit test listing".into(),
            kind: "Equity".into(),
            currency: Some("USD".into()),
            source: "Test fixture".into(),
        }
    }
    #[test]
    fn new_store_and_two_windows_merge_venue_qualified_pins_across_restart() {
        let d = Temp::new();
        let p = d.path();
        let a = hit("XNAS");
        let b = hit("XNYS");
        assert!(load(&p).unwrap().is_empty());
        assert_eq!(set(&p, &a, true).unwrap(), vec![a.clone()]);
        assert_eq!(set(&p, &b, true).unwrap(), vec![a.clone(), b.clone()]);
        assert_eq!(set(&p, &a, true).unwrap().len(), 2);
        assert_eq!(load(&p).unwrap(), vec![a.clone(), b.clone()]);
        assert_eq!(set(&p, &a, false).unwrap(), vec![b.clone()]);
        assert_eq!(load(&p).unwrap(), vec![b]);
    }
    #[test]
    fn exact_quote_unit_is_part_of_a_pin_identity() {
        let d = Temp::new();
        let p = d.path();
        let mut pounds = hit("XLON");
        pounds.currency = Some("GBP".into());
        let mut pence = pounds.clone();
        pence.currency = Some("GBp".into());
        assert!(!same_listing(&pounds, &pence));
        set(&p, &pounds, true).unwrap();
        set(&p, &pence, true).unwrap();
        assert_eq!(load(&p).unwrap(), vec![pounds.clone(), pence.clone()]);
        assert_eq!(set(&p, &pounds, false).unwrap(), vec![pence]);
    }
    #[test]
    fn venue_verified_ticker_can_be_pinned_without_a_company_name() {
        let d = Temp::new();
        let mut item = hit("XTST");
        item.name.clear();
        assert_eq!(set(&d.path(), &item, true).unwrap(), vec![item]);
    }
    #[test]
    fn bad_or_future_state_is_neither_erased_nor_replaced() {
        let d = Temp::new();
        let p = d.path();
        for malformed in [
            b"bad".as_slice(),
            br#"{"version":2,"listings":[]}"#,
            br#"{"version":1,"listings":[],"futureData":12}"#,
        ] {
            atomic_file::replace(&p, malformed).unwrap();
            assert!(set(&p, &hit("TEST"), true).is_err());
            assert_eq!(fs::read(&p).unwrap(), malformed);
        }
        atomic_file::replace(&p, &vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(load(&p).is_err());
        assert!(set(&p, &hit("TEST"), true).is_err());
        assert_eq!(fs::metadata(&p).unwrap().len(), (MAX_BYTES + 1) as u64);
    }
    #[test]
    fn busy_writer_does_not_erase_or_report_a_successful_pin() {
        let d = Temp::new();
        let p = d.path();
        let _lock = atomic_file::try_lock(&p).unwrap();
        assert_eq!(
            set(&p, &hit("TEST"), true).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(!p.exists());
    }
}
