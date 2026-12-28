// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::atomic_file;
use candel_core::{Candle, Price, Quantity, Symbol, Timeframe};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Packed 48-byte fixed-width binary record per candle (little-endian).
/// 1,000,000 candles = 48 MB on disk with zero schema overhead and minimal RPi 5 wear.
const RECORD_BYTES: usize = 48;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid candle data or corrupt candle file")]
    CorruptedFile,
}

/// Ultra-lean, pure-Rust local time-series store for desktop & Raspberry Pi 5.
#[derive(Debug, Clone)]
pub struct LocalCandleStore {
    root: PathBuf,
}

impl LocalCandleStore {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn series_path(&self, symbol: &Symbol, timeframe: Timeframe) -> PathBuf {
        // Length-limited per component by callers; encode EVERY byte, so this
        // is injective even on case-insensitive filesystems. In particular,
        // BRK.B != BRK-B, and minute 1m != month 1M.
        self.root
            .join("candles-v2")
            .join(encode_segment(&symbol.exchange))
            .join(encode_segment(&symbol.ticker))
            .join(format!("{}.cndl", encode_segment(&timeframe.label())))
    }

    /// Merge by timestamp without materializing the old history. A per-series
    /// OS lock prevents simultaneous writers from replacing each other's work.
    pub fn upsert(
        &self,
        symbol: &Symbol,
        timeframe: Timeframe,
        incoming: &[Candle],
    ) -> Result<usize, StoreError> {
        validate_symbol(symbol)?;
        let path = self.series_path(symbol, timeframe);
        let _lock = atomic_file::lock(&path)?;
        let old = match File::open(&path) {
            Ok(f) => Some(f),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let merged = incoming
            .iter()
            .map(|bar| {
                if valid_bar(bar) {
                    Ok((bar.timestamp_ns, *bar))
                } else {
                    Err(StoreError::CorruptedFile)
                }
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        let mut incoming = merged.into_values().peekable();
        let mut count = 0;
        atomic_file::replace_with(&path, |out| {
            let mut out = BufWriter::new(out);
            if let Some(old) = old {
                let len = old.metadata()?.len();
                if len % RECORD_BYTES as u64 != 0 {
                    return Err(invalid_record());
                }
                let mut reader = BufReader::new(old);
                let mut previous = None;
                for _ in 0..(len / RECORD_BYTES as u64) {
                    let old = next_bar(&mut reader, &mut previous)?;
                    while incoming
                        .peek()
                        .is_some_and(|x| x.timestamp_ns < old.timestamp_ns)
                    {
                        out.write_all(&encode_candle(
                            &incoming.next().expect("peeked incoming bar"),
                        ))?;
                        count += 1;
                    }
                    let chosen = if incoming
                        .peek()
                        .is_some_and(|x| x.timestamp_ns == old.timestamp_ns)
                    {
                        incoming.next().expect("peeked replacement")
                    } else {
                        old
                    };
                    out.write_all(&encode_candle(&chosen))?;
                    count += 1;
                }
            }
            for bar in incoming {
                out.write_all(&encode_candle(&bar))?;
                count += 1;
            }
            out.flush()
        })
        .map_err(classify_io)?;
        Ok(count)
    }

    /// Seek directly to the tail. Reading 200 bars from a long history reads
    /// 200 records, not the entire file. A zero limit returns no records.
    pub fn load_recent(
        &self,
        symbol: &Symbol,
        timeframe: Timeframe,
        limit: usize,
    ) -> Result<Vec<Candle>, StoreError> {
        validate_symbol(symbol)?;
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut file = match File::open(self.series_path(symbol, timeframe)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let len = file.metadata()?.len();
        if len % RECORD_BYTES as u64 != 0 {
            return Err(StoreError::CorruptedFile);
        }
        let total = len / RECORD_BYTES as u64;
        let count = total.min(limit as u64);
        file.seek(SeekFrom::Start((total - count) * RECORD_BYTES as u64))?;
        let mut out = Vec::new();
        out.try_reserve_exact(count as usize).map_err(|_| {
            std::io::Error::other("insufficient memory for requested candle window")
        })?;
        let mut reader = BufReader::new(file);
        let mut previous = None;
        for _ in 0..count {
            out.push(next_bar(&mut reader, &mut previous).map_err(classify_io)?);
        }
        Ok(out)
    }
}

fn encode_segment(raw: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.bytes() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn validate_symbol(s: &Symbol) -> Result<(), StoreError> {
    if [&s.exchange, &s.ticker]
        .iter()
        .any(|v| v.is_empty() || v.len() > 96 || v.chars().any(char::is_control))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid series identity",
        )
        .into());
    }
    Ok(())
}
fn valid_bar(c: &Candle) -> bool {
    c.low <= c.open && c.low <= c.close && c.high >= c.open && c.high >= c.close && c.volume.0 >= 0
}
fn invalid_record() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "corrupt or unordered candle history",
    )
}
fn classify_io(e: std::io::Error) -> StoreError {
    if e.kind() == std::io::ErrorKind::InvalidData {
        StoreError::CorruptedFile
    } else {
        StoreError::Io(e)
    }
}
fn next_bar<R: Read>(r: &mut R, prev: &mut Option<i64>) -> std::io::Result<Candle> {
    let mut buf = [0; RECORD_BYTES];
    r.read_exact(&mut buf)?;
    let c = decode_candle(&buf);
    if !valid_bar(&c) || prev.is_some_and(|t| t >= c.timestamp_ns) {
        return Err(invalid_record());
    }
    *prev = Some(c.timestamp_ns);
    Ok(c)
}
fn encode_candle(c: &Candle) -> [u8; RECORD_BYTES] {
    let mut buf = [0u8; RECORD_BYTES];
    buf[0..8].copy_from_slice(&c.timestamp_ns.to_le_bytes());
    buf[8..16].copy_from_slice(&c.open.raw().to_le_bytes());
    buf[16..24].copy_from_slice(&c.high.raw().to_le_bytes());
    buf[24..32].copy_from_slice(&c.low.raw().to_le_bytes());
    buf[32..40].copy_from_slice(&c.close.raw().to_le_bytes());
    buf[40..48].copy_from_slice(&c.volume.0.to_le_bytes());
    buf
}

fn decode_candle(buf: &[u8; RECORD_BYTES]) -> Candle {
    let ts = i64::from_le_bytes(buf[0..8].try_into().expect("8 bytes"));
    let open = i64::from_le_bytes(buf[8..16].try_into().expect("8 bytes"));
    let high = i64::from_le_bytes(buf[16..24].try_into().expect("8 bytes"));
    let low = i64::from_le_bytes(buf[24..32].try_into().expect("8 bytes"));
    let close = i64::from_le_bytes(buf[32..40].try_into().expect("8 bytes"));
    let volume = i64::from_le_bytes(buf[40..48].try_into().expect("8 bytes"));
    Candle {
        timestamp_ns: ts,
        open: Price(open),
        high: Price(high),
        low: Price(low),
        close: Price(close),
        volume: Quantity(volume),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::generate_synthetic_candles;

    #[test]
    fn symbols_and_timeframes_never_alias_existing_or_legacy_keys() {
        let dir = std::env::temp_dir().join(format!("candel-store-ident-{}", std::process::id()));
        let store = LocalCandleStore::new(&dir).unwrap();
        let a = Symbol::new("XNYS", "BRK.B");
        let b = Symbol::new("XNYS", "BRK-B");
        let mins = Timeframe::Minutes(1);
        let months = Timeframe::Months(1);
        assert_ne!(store.series_path(&a, mins), store.series_path(&b, mins));
        assert_ne!(store.series_path(&a, mins), store.series_path(&a, months));
        fs::write(dir.join("XNYS_BRK_B_1m.cndl"), vec![0; RECORD_BYTES]).unwrap();
        assert!(store.load_recent(&a, mins, 1).unwrap().is_empty());
        let bars = generate_synthetic_candles(4, 100.0, 60);
        store.upsert(&a, mins, &bars).unwrap();
        assert_eq!(store.load_recent(&a, mins, 1).unwrap(), bars[3..]);
        assert!(store.load_recent(&b, mins, 1).unwrap().is_empty());
        assert!(store.load_recent(&a, months, 2).unwrap().is_empty());
        assert!(store.load_recent(&a, mins, 0).unwrap().is_empty());
        let mut replacement = bars[1];
        replacement.volume = Quantity(7);
        assert_eq!(store.upsert(&a, mins, &[replacement]).unwrap(), 4);
        assert_eq!(store.load_recent(&a, mins, 4).unwrap()[1], replacement);
        let bad = store.series_path(&a, mins);
        fs::write(&bad, b"damaged").unwrap();
        assert!(store.upsert(&a, mins, &bars).is_err());
        assert_eq!(fs::read(bad).unwrap(), b"damaged");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn independent_writers_do_not_drop_bars() {
        let dir = std::env::temp_dir().join(format!("candel-store-merge-{}", std::process::id()));
        let store = LocalCandleStore::new(&dir).unwrap();
        let sym = Symbol::new("XY", "S");
        let bars = generate_synthetic_candles(40, 100., 60);
        std::thread::scope(|s| {
            for group in bars.chunks(4) {
                let (store, sym) = (store.clone(), sym.clone());
                s.spawn(move || store.upsert(&sym, Timeframe::Minutes(1), group).unwrap());
            }
        });
        assert_eq!(
            store.load_recent(&sym, Timeframe::Minutes(1), 100).unwrap(),
            bars
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn round_trips_and_deduplicates_binary_candles() {
        let dir = std::env::temp_dir().join(format!("candel_store_test_{}", std::process::id()));
        let store = LocalCandleStore::new(&dir).unwrap();
        let sym = Symbol::new("BINANCE", "BTCUSDT");
        let tf = Timeframe::Minutes(1);

        let bars = generate_synthetic_candles(250, 95_000.0, 60);
        let total = store.upsert(&sym, tf, &bars).unwrap();
        assert_eq!(total, 250);

        // Re-upserting overlapping slice keeps exact count
        let total_again = store.upsert(&sym, tf, &bars[100..250]).unwrap();
        assert_eq!(total_again, 250);

        let recent = store.load_recent(&sym, tf, 50).unwrap();
        assert_eq!(recent.len(), 50);
        assert_eq!(recent[49], bars[249]);

        let _ = fs::remove_dir_all(&dir);
    }
}
