// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
use candel_core::{Candle, Price};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

pub(crate) use candel_feed::ohlcv_csv::MAX_OHLCV_CSV_BYTES as MAX_CSV;
pub(crate) const MAX_SCRIPT: usize = 64 * 1024;
pub(crate) struct Dataset {
    pub bars: Vec<Candle>,
    pub time_basis: &'static str,
}

pub(crate) fn read_text(path: &Path, max: usize) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err(format!(
            "Expected a regular file no larger than {max} bytes."
        ));
    }
    let mut buffer = String::new();
    file.take(max as u64 + 1)
        .read_to_string(&mut buffer)
        .map_err(|_| "Expected a readable UTF-8 file.".to_owned())?;
    if buffer.len() > max {
        return Err(format!("File exceeds {max} bytes."));
    }
    Ok(buffer)
}

pub(crate) fn parse(text: &str) -> Result<Dataset, String> {
    let imported = candel_feed::parse_ohlcv_csv("supplied", text).map_err(|e| e.to_string())?;
    Ok(Dataset {
        bars: imported.series.candles,
        time_basis: imported.time_basis.as_str(),
    })
}

pub(crate) fn label(input: Option<&str>) -> Result<Option<&str>, String> {
    let Some(s) = input else {
        return Ok(None);
    };
    let s = s.trim();
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return Err(
            "A supplied symbol label must be 1–128 bytes without control characters.".into(),
        );
    }
    Ok(Some(s))
}

// Strings preserve fixed-point precision and nanosecond timestamps through JSON/JS clients.
fn exact(raw: i64) -> String {
    let scale = Price::SCALE;
    let whole = raw / scale;
    let mut frac = format!("{:08}", raw % scale);
    while frac.ends_with('0') {
        frac.pop();
    }
    if frac.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{frac}")
    }
}

#[derive(Serialize)]
pub(crate) struct Summary<'a> {
    pub source: &'static str,
    pub symbol: Option<&'a str>,
    pub symbol_verified: bool,
    pub currency: Option<&'static str>,
    pub live: bool,
    pub time_basis: &'static str,
    pub bars: usize,
    pub first_timestamp_ns: String,
    pub last_timestamp_ns: String,
    pub last_close: String,
    pub lowest_low: String,
    pub highest_high: String,
}

impl Dataset {
    pub fn summary<'a>(&self, source: &'static str, symbol: Option<&'a str>) -> Summary<'a> {
        let first = &self.bars[0];
        let last = &self.bars[self.bars.len() - 1];
        Summary {
            source,
            symbol,
            symbol_verified: false,
            currency: None,
            live: false,
            time_basis: self.time_basis,
            bars: self.bars.len(),
            first_timestamp_ns: first.timestamp_ns.to_string(),
            last_timestamp_ns: last.timestamp_ns.to_string(),
            last_close: exact(last.close.0),
            lowest_low: exact(self.bars.iter().map(|b| b.low.0).min().unwrap()),
            highest_high: exact(self.bars.iter().map(|b| b.high.0).max().unwrap()),
        }
    }
}
