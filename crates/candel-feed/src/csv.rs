// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::{
    validated::{as_of, chronological, parse_row},
    AssetClass, FeedError, LoadedSeries,
};
use candel_core::Symbol;
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ROWS: usize = 50_000;

/// User-selected daily bars; never merge them into the provider cache or
/// interpret a file name as an exchange ticker.
pub fn read_daily_csv(path: &Path) -> Result<LoadedSeries, FeedError> {
    let error = |_| FeedError::InvalidCsv("cannot read file".into());
    let file = File::open(path).map_err(error)?;
    let meta = file.metadata().map_err(error)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(FeedError::InvalidCsv(
            "choose a regular CSV file up to 8 MiB".into(),
        ));
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| FeedError::InvalidCsv("expected a readable UTF-8 file".into()))?;
    if text.len() as u64 > MAX_BYTES {
        return Err(FeedError::InvalidCsv("file exceeds 8 MiB".into()));
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or_else(|| FeedError::InvalidCsv("invalid file name".into()))?;
    parse_daily_csv(name, &text)
}

/// A deliberately narrow OHLCV schema. Only dates and numbers are legal, so
/// quoted commas, multiline strings, formulas and malformed quotes are rejected.
fn fields(line: &str) -> impl Iterator<Item = &str> {
    line.split(',')
        .map(|cell| {
            let s = cell.trim();
            s.strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(s)
        })
        .take(8)
}

fn parse_daily_csv(name: &str, text: &str) -> Result<LoadedSeries, FeedError> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let header = fields(lines.next().unwrap_or_default())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    let adj = header
        == [
            "date",
            "open",
            "high",
            "low",
            "close",
            "adj close",
            "volume",
        ];
    if !adj && header != ["date", "open", "high", "low", "close", "volume"] {
        return Err(FeedError::InvalidCsv(
            "expected Date,Open,High,Low,Close,[Adj Close,]Volume".into(),
        ));
    }
    let mut bars = Vec::new();
    for (idx, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if bars.len() >= MAX_ROWS {
            return Err(FeedError::InvalidCsv("maximum 50,000 rows".into()));
        }
        let row = fields(line).collect::<Vec<_>>();
        let invalid = || FeedError::InvalidCsv(format!("invalid daily OHLCV at line {}", idx + 2));
        if row.len() != header.len()
            || (adj
                && !row[5]
                    .parse::<f64>()
                    .is_ok_and(|v| v.is_finite() && v > 0.0))
        {
            return Err(invalid());
        }
        bars.push(
            parse_row(
                row[0],
                true,
                [row[1], row[2], row[3], row[4], row[header.len() - 1]],
            )
            .map_err(|_| invalid())?,
        );
    }
    chronological(&mut bars, "Local CSV")?;
    Ok(LoadedSeries {
        symbol: Symbol::new("LOCAL", name),
        asset_class: AssetClass::Local,
        source_label: format!(
            "Local CSV · {} · currency unverified · raw close",
            as_of(&bars, true)?
        ),
        candles: bars,
        is_live_source: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_bom_crlf_and_quoted_yahoo_style_without_adjusting_raw_close() {
        let series=parse_daily_csv("example","\u{feff}Date,Open,High,Low,Close,Adj Close,Volume\r\n2024-01-03,3,4,2,4,2,100\r\n\"2024-01-02\",3,4,2,3,1,100").unwrap();
        assert_eq!(series.symbol, Symbol::new("LOCAL", "example"));
        assert_eq!(series.candles[0].close.to_f64(), 3.0);
        assert!(series.source_label.contains("2024-01-03"));
        assert!(!series.is_live_source);
    }
    #[test]
    fn invalid_rows_are_not_backfilled_or_silently_discarded() {
        let header = "Date,Open,High,Low,Close,Volume\n";
        for body in [
            "",
            "2025-02-29,3,4,2,3,1",
            "2024-01-01,3,4,2,3,",
            "2024-01-01,3,4,2,3,-1",
            "2024-01-01,3,4,2,NaN,1",
            "2024-01-01,3,2,1,2,3",
            "2024-01-01,3,4,2,3,1e100",
            "2024-01-01,3,4,2,3,1\n2024-01-01,3,4,2,3,1",
        ] {
            assert!(parse_daily_csv("x", &format!("{header}{body}")).is_err());
        }
        assert!(
            parse_daily_csv("x", "Date,High,Open,Low,Close,Volume\n2024-01-01,3,3,3,3,1").is_err()
        );
        let oversized = format!(
            "{}{}",
            header,
            "2024-01-01,3,4,2,3,1\n".repeat(MAX_ROWS + 1)
        );
        assert!(
            matches!(parse_daily_csv("x",&oversized),Err(FeedError::InvalidCsv(msg)) if msg.contains("50,000"))
        );
    }
}
