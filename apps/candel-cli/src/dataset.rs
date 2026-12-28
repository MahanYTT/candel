// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
use candel_core::{Candle, Price};
use serde::Serialize;
use std::{fs::File, io::Read, path::Path};

pub(crate) const MAX_CSV: usize = 8 * 1024 * 1024;
pub(crate) const MAX_ROWS: usize = 50_000;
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

fn cell(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(s)
}

pub(crate) fn parse(text: &str) -> Result<Dataset, String> {
    if text.len() > MAX_CSV {
        return Err("CSV exceeds 8 MiB.".into());
    }
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let header: Vec<_> = lines
        .next()
        .unwrap_or_default()
        .split(',')
        .map(cell)
        .map(str::to_ascii_lowercase)
        .take(8)
        .collect();
    // Before canonical headers shipped, the browser exported daily rows under "timestamp".
    // Reuse the native daily parser so they keep session-date semantics and raw close.
    let first = lines
        .clone()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| line.split(',').next())
        .map(cell)
        .unwrap_or("");
    let old_web_daily = header.len() == 6
        && header[0] == "timestamp"
        && header[1..] == ["open", "high", "low", "close", "volume"]
        && first.len() == 10
        && first.as_bytes().get(4) == Some(&b'-')
        && first.as_bytes().get(7) == Some(&b'-');
    if old_web_daily {
        let (_, body) = text.split_once('\n').ok_or("Missing CSV rows.")?;
        let normalized = format!("Date,Open,High,Low,Close,Volume\n{body}");
        let d = candel_feed::parse_daily_csv("supplied", &normalized).map_err(|e| e.to_string())?;
        return Ok(Dataset {
            bars: d.candles,
            time_basis: "exchange_session_date",
        });
    }
    if header.first().is_some_and(|v| v == "date") {
        let series = candel_feed::parse_daily_csv("supplied", text).map_err(|e| e.to_string())?;
        return Ok(Dataset {
            bars: series.candles,
            time_basis: "exchange_session_date",
        });
    }
    if header.len() != 6 || header[1..] != ["open", "high", "low", "close", "volume"] {
        return Err("Expected Date,Open,High,Low,Close,[Adj Close,]Volume or timestamp_ms,open,high,low,close,volume.".into());
    }
    let multiplier: Option<i64> = match header[0].as_str() {
        "timestamp_s" => Some(1_000_000_000),
        "timestamp_ms" => Some(1_000_000),
        "timestamp_us" => Some(1_000),
        "timestamp_ns" => Some(1),
        "timestamp" => None,
        _ => return Err("Use Date, timestamp_s, timestamp_ms, timestamp_us or timestamp_ns in the first column.".into()),
    };
    let max_time = (chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        + chrono::TimeDelta::seconds(60))
    .timestamp_nanos_opt()
    .ok_or("Cannot validate timestamps against this clock.")?;
    let mut encoding = None;
    let mut bars = Vec::new();
    for (i, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if bars.len() == MAX_ROWS {
            return Err("Maximum 50,000 bars.".into());
        }
        let row: Vec<_> = line.split(',').map(cell).take(7).collect();
        let err = |why: &str| format!("CSV line {}: {why}", i + 2);
        let [stamp, o, h, l, c, v] = row.as_slice() else {
            return Err(err("expected six fields"));
        };
        if v.is_empty() {
            return Err(err("volume is missing; the fixed-point Candle format requires observed volume, not an invented zero"));
        }
        let timestamped_iso = multiplier.is_none() && stamp.contains('T');
        let ts = if timestamped_iso {
            if encoding.replace(-1).is_some_and(|v| v != -1) {
                return Err(err("inconsistent timestamp encodings"));
            }
            let point = chrono::DateTime::parse_from_rfc3339(stamp)
                .map_err(|_| err("invalid RFC3339 timestamp or missing UTC offset"))?;
            point
                .timestamp_nanos_opt()
                .ok_or_else(|| err("timestamp cannot fit in nanoseconds"))?
        } else {
            let unit = match multiplier {
                Some(m) => m,
                None => match stamp.trim_start_matches('-').len() {
                    10 => 1_000_000_000,
                    13 => 1_000_000,
                    16 => 1_000,
                    19 => 1,
                    _ => {
                        return Err(err(
                            "ambiguous timestamp; use an explicit timestamp unit in the header",
                        ))
                    }
                },
            };
            if encoding.replace(unit).is_some_and(|v| v != unit) {
                return Err(err("inconsistent timestamp encodings"));
            }
            stamp
                .parse::<i64>()
                .ok()
                .and_then(|n| n.checked_mul(unit))
                .ok_or_else(|| err("invalid or unrepresentable timestamp"))?
        };
        if ts > max_time {
            return Err(err("future market timestamp"));
        }
        let candle = candel_feed::parse_ohlcv_fields(ts, [o, h, l, c, v])
            .map_err(|e| err(&e.to_string()))?;
        bars.push(candle);
    }
    if bars.is_empty() {
        return Err("No bars in CSV.".into());
    }
    bars.sort_unstable_by_key(|c| c.timestamp_ns);
    if bars
        .windows(2)
        .any(|p| p[0].timestamp_ns == p[1].timestamp_ns)
    {
        return Err("Duplicate bar timestamp.".into());
    }
    Ok(Dataset {
        bars,
        time_basis: "unix_instant",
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
