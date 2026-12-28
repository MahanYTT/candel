// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Local observations shared by the GUI, CLI and stdio. A file name is not
//! verified listing metadata. Units, reported volume and timestamps must never be guessed.
use crate::{
    validated::{fixed, timestamp_shape},
    AssetClass, FeedError, LoadedSeries, ObservedStockBar,
};
use candel_core::{Price, Quantity, Symbol};
use chrono::{DateTime, SecondsFormat, Utc};
use std::{fs::File, io::Read, path::Path, time::SystemTime};

pub const MAX_OHLCV_CSV_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_OHLCV_CSV_ROWS: usize = 50_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OhlcvTimeBasis {
    /// Exchange date as supplied; no claim about exchange-open time or cadence.
    SessionDate,
    /// An exact UTC instant; a constant sampling interval is not implied.
    UtcInstant,
}
impl OhlcvTimeBasis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SessionDate => "exchange_session_date",
            Self::UtcInstant => "unix_instant",
        }
    }
}
#[derive(Clone, Debug)]
pub struct ImportedOhlcv {
    pub series: LoadedSeries,
    pub time_basis: OhlcvTimeBasis,
    /// Only populated for >=3 UTC observations with identical adjacent deltas.
    /// This describes THIS file, not a provider interval, and does not fill any gaps.
    pub observed_spacing_ns: Option<i64>,
}
/// Facts observed in a single user-selected local file, not a credentialed/listed instrument.
#[derive(Clone, Debug)]
pub struct ImportedObservedOhlcv {
    pub symbol: Symbol,
    pub bars: Vec<ObservedStockBar>,
    pub time_basis: OhlcvTimeBasis,
    pub observed_spacing_ns: Option<i64>,
    pub source_label: String,
}
impl ImportedObservedOhlcv {
    pub fn missing_volumes(&self) -> usize {
        self.bars.iter().filter(|b| b.volume.is_none()).count()
    }
    pub fn into_complete(self) -> Result<ImportedOhlcv, FeedError> {
        if self.bars.iter().any(|b| b.volume.is_none()) {
            return Err(invalid(
                "volume is missing; observed volume is required and zero will not be assumed",
            ));
        }
        let candles = self
            .bars
            .into_iter()
            .map(ObservedStockBar::into_ohlcv)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ImportedOhlcv {
            series: LoadedSeries {
                symbol: self.symbol,
                source_label: self.source_label,
                candles,
                asset_class: AssetClass::Local,
                is_live_source: false,
            },
            time_basis: self.time_basis,
            observed_spacing_ns: self.observed_spacing_ns,
        })
    }
}
fn invalid(reason: impl Into<String>) -> FeedError {
    FeedError::InvalidCsv(reason.into())
}
fn cell(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(s)
}
fn uniform_spacing(bars: &[ObservedStockBar]) -> Option<i64> {
    if bars.len() < 3 {
        return None;
    }
    let step = bars[1].timestamp_ns.checked_sub(bars[0].timestamp_ns)?;
    (step > 0
        && bars
            .windows(2)
            .all(|p| p[1].timestamp_ns.checked_sub(p[0].timestamp_ns) == Some(step)))
    .then_some(step)
}
pub fn read_ohlcv_csv(path: &Path) -> Result<ImportedOhlcv, FeedError> {
    read_observed_ohlcv_csv(path)?.into_complete()
}
pub fn read_observed_ohlcv_csv(path: &Path) -> Result<ImportedObservedOhlcv, FeedError> {
    let stat = std::fs::metadata(path).map_err(|_| invalid("cannot inspect file"))?;
    if !stat.is_file() || stat.len() > MAX_OHLCV_CSV_BYTES as u64 {
        return Err(invalid("choose a regular CSV file up to 8 MiB"));
    }
    let file = File::open(path).map_err(|_| invalid("cannot read file"))?;
    let meta = file
        .metadata()
        .map_err(|_| invalid("cannot read file metadata"))?;
    if !meta.is_file() || meta.len() > MAX_OHLCV_CSV_BYTES as u64 {
        return Err(invalid("choose a regular CSV file up to 8 MiB"));
    }
    let mut text = String::new();
    file.take(MAX_OHLCV_CSV_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| invalid("expected a readable UTF-8 file"))?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("invalid file name"))?;
    parse_observed_ohlcv_csv(name, &text)
}
pub fn parse_ohlcv_csv(name: &str, text: &str) -> Result<ImportedOhlcv, FeedError> {
    parse_observed_ohlcv_csv(name, text)?.into_complete()
}
pub fn parse_observed_ohlcv_csv(
    name: &str,
    text: &str,
) -> Result<ImportedObservedOhlcv, FeedError> {
    if text.len() > MAX_OHLCV_CSV_BYTES {
        return Err(invalid("CSV exceeds 8 MiB"));
    }
    if name.trim().is_empty() || name.len() > 255 || name.chars().any(char::is_control) {
        return Err(invalid("invalid dataset label"));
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
    let Some(heading) = header.first() else {
        return Err(invalid("missing header"));
    };
    let date_header = heading == "date";
    let tail = &header[1..];
    let (volume_idx, adj) = if tail == ["open", "high", "low", "close", "volume"] {
        (Some(5), None)
    } else if tail == ["open", "high", "low", "close"] {
        (None, None)
    } else if date_header && tail == ["open", "high", "low", "close", "adj close", "volume"] {
        (Some(6), Some(5))
    } else {
        return Err(invalid("Expected Date,Open,High,Low,Close,[Adj Close,]Volume or declared timestamp,open,high,low,close[,volume]"));
    };
    let first = lines
        .clone()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| line.split(',').next())
        .map(cell)
        .unwrap_or("");
    let old_daily = matches!(heading.as_str(), "timestamp" | "datetime")
        && first.len() == 10
        && first.as_bytes().get(4) == Some(&b'-')
        && first.as_bytes().get(7) == Some(&b'-');
    let date_basis = date_header || old_daily;
    let factor=match heading.as_str(){
        "timestamp_s"=>Some(1_000_000_000_i64),"timestamp_ms"=>Some(1_000_000_i64),"timestamp_us"=>Some(1_000_i64),"timestamp_ns"=>Some(1_i64),
        "date"|"timestamp"|"datetime"=>None,
        _=>return Err(invalid("Use Date, timestamp_s, timestamp_ms, timestamp_us, timestamp_ns or explicit-offset RFC3339 timestamps")),
    };
    let max_time = (DateTime::<Utc>::from(SystemTime::now())
        + chrono::TimeDelta::seconds(if date_basis { 14 * 3600 } else { 60 }))
    .timestamp_nanos_opt()
    .ok_or_else(|| invalid("cannot validate against the current clock"))?;
    let mut bars = Vec::new();
    for (i, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if bars.len() >= MAX_OHLCV_CSV_ROWS {
            return Err(invalid("maximum 50,000 rows"));
        }
        let err = |why: &str| invalid(format!("line {}: {why}", i + 2));
        let fields: Vec<_> = line.split(',').map(cell).take(9).collect();
        if fields.len() != header.len() {
            return Err(err("row shape does not match the CSV header"));
        }
        let stamp = fields[0];
        let open = fixed(fields[1]).map_err(|_| err("invalid open price"))?;
        let high = fixed(fields[2]).map_err(|_| err("invalid high price"))?;
        let low = fixed(fields[3]).map_err(|_| err("invalid low price"))?;
        let close = fixed(fields[4]).map_err(|_| err("invalid close price"))?;
        if low <= 0 || low > open.min(close) || high < open.max(close) {
            return Err(err("invalid OHLC price range"));
        }
        // Deliberately use raw close; still reject malformed data in a declared adjusted-close field.
        if let Some(i) = adj {
            if !fields[i]
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v > 0.0)
            {
                return Err(err("invalid adjusted close"));
            }
        }
        let volume = match volume_idx.map(|i| fields[i]).filter(|v| !v.is_empty()) {
            Some(val) => {
                let n = fixed(val).map_err(|_| err("invalid volume"))?;
                if n < 0 {
                    return Err(err("negative volume"));
                }
                Some(Quantity(n))
            }
            None => None,
        };
        let ns = if date_basis {
            timestamp_shape(stamp, true).map_err(|_| err("invalid exchange session date"))?
        } else if let Some(unit) = factor {
            // A *numeric* header is authoritative; reject decimals, mixed ISO, overflow and silent truncation.
            stamp
                .parse::<i64>()
                .ok()
                .and_then(|v| v.checked_mul(unit))
                .ok_or_else(|| err("invalid or unrepresentable timestamp in the header's unit"))?
        } else {
            // RFC3339 parser permits leap-second values and normalizes fractional precision above 9. Neither can
            // be represented faithfully in the native Candle. Reject instead of shifting or rounding an observation.
            if stamp.as_bytes().get(10) != Some(&b'T')
                || stamp.get(17..19) == Some("60")
                || stamp
                    .get(19..)
                    .and_then(|x| x.strip_prefix('.'))
                    .is_some_and(|x| x.bytes().take_while(u8::is_ascii_digit).count() > 9)
            {
                return Err(err("use explicit UTC offset RFC3339 with <=9 fractional digits, or declare timestamp_s/ms/us/ns for numeric input"));
            }
            DateTime::parse_from_rfc3339(stamp)
                .ok()
                .and_then(|dt| dt.timestamp_nanos_opt())
                .ok_or_else(|| {
                    err("invalid RFC3339 timestamp, absent UTC offset, or outside native range")
                })?
        };
        if ns > max_time {
            return Err(err("future market timestamp"));
        }
        bars.push(ObservedStockBar {
            timestamp_ns: ns,
            open: Price(open),
            high: Price(high),
            low: Price(low),
            close: Price(close),
            volume,
        });
    }
    if bars.is_empty() {
        return Err(invalid("No bars in CSV"));
    }
    bars.sort_unstable_by_key(|c| c.timestamp_ns);
    if bars
        .windows(2)
        .any(|p| p[0].timestamp_ns == p[1].timestamp_ns)
    {
        return Err(invalid("duplicate bar timestamp"));
    }
    let last = DateTime::<Utc>::from_timestamp_nanos(bars.last().unwrap().timestamp_ns);
    let at = if date_basis {
        format!("supplied session date {}", last.date_naive())
    } else {
        format!(
            "UTC observations through {}",
            last.to_rfc3339_opts(SecondsFormat::AutoSi, true)
        )
    };
    let observed_spacing_ns = if date_basis {
        None
    } else {
        uniform_spacing(&bars)
    };
    Ok(ImportedObservedOhlcv {
        symbol: Symbol::new("LOCAL", name),
        bars,
        time_basis: if date_basis {
            OhlcvTimeBasis::SessionDate
        } else {
            OhlcvTimeBasis::UtcInstant
        },
        observed_spacing_ns,
        source_label: format!("Local CSV | {at} | currency unverified | raw close"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn csv(header: &str, ts: &[&str]) -> String {
        format!(
            "{header},open,high,low,close,volume\n{}\n",
            ts.iter()
                .map(|t| format!("{t},1,2,0.00000001,1.12345678,0"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    }
    #[test]
    fn source_observations_keep_unknown_and_zero_separate_even_without_volume_header() {
        let d="Date,Open,High,Low,Close,Volume\n1964-01-03,1,2,.5,1.12345678,\n1964-01-02,1,2,.5,1,0\n";
        let a = parse_observed_ohlcv_csv("private-label", d).unwrap();
        assert_eq!(a.time_basis, OhlcvTimeBasis::SessionDate);
        assert_eq!(a.symbol, Symbol::new("LOCAL", "private-label"));
        assert_eq!(a.observed_spacing_ns, None);
        assert_eq!(a.bars[0].volume, Some(Quantity(0)));
        assert_eq!(a.bars[1].volume, None);
        assert_eq!(a.missing_volumes(), 1);
        assert!(a.into_complete().is_err());
        assert!(parse_ohlcv_csv("q", d).is_err());
        let five = "timestamp_ns,open,high,low,close\n-1,.5,1,.25,.123";
        assert!(
            parse_observed_ohlcv_csv("q", five).is_err(),
            "no masking impossible OHLC on a missing-volume row"
        );
        let s = five.replace(",.123", ",.52345678");
        let a = parse_observed_ohlcv_csv("q", &s).unwrap();
        assert_eq!(a.bars[0].timestamp_ns, -1);
        assert_eq!(a.bars[0].close.raw(), 52_345_678);
        assert_eq!(a.bars[0].volume, None);
        assert_eq!(a.time_basis, OhlcvTimeBasis::UtcInstant);
        assert!(
            parse_observed_ohlcv_csv("q", &d.replace("1.12345678,", "1.12345678,unknown")).is_err()
        );
    }
    #[test]
    fn types_do_not_infer_declared_cadence_or_currency() {
        let d = parse_ohlcv_csv("Mine", &csv("timestamp", &["1964-01-03", "1964-01-02"])).unwrap();
        assert_eq!(d.time_basis, OhlcvTimeBasis::SessionDate);
        assert_eq!(d.observed_spacing_ns, None);
        let d = parse_ohlcv_csv("Mine", &csv("timestamp_ms", &["-1", "1", "0"])).unwrap();
        assert_eq!(d.time_basis, OhlcvTimeBasis::UtcInstant);
        assert_eq!(d.observed_spacing_ns, Some(1_000_000));
        assert_eq!(d.series.candles[0].timestamp_ns, -1_000_000);
        assert!(!d.series.is_live_source && d.series.source_label.contains("currency unverified"));
        for times in [&["-1", "1"][..], &["0", "1", "4"][..]] {
            assert_eq!(
                parse_ohlcv_csv("x", &csv("timestamp_ms", times))
                    .unwrap()
                    .observed_spacing_ns,
                None
            );
        }
    }
    #[test]
    fn offset_twin_dst_instants_and_exact_nanos_survive() {
        let d = parse_ohlcv_csv(
            "x",
            &csv(
                "timestamp",
                &[
                    "2024-11-03T01:30:00.123456789-05:00",
                    "2024-11-03T01:30:00.123456789-04:00",
                ],
            ),
        )
        .unwrap();
        assert_eq!(
            d.series.candles[1].timestamp_ns - d.series.candles[0].timestamp_ns,
            3_600_000_000_000
        );
        assert!(d.series.source_label.contains("06:30:00.123456789Z"));
        for s in [
            "1700000000000",
            "2024-11-03T01:30:00",
            "2024-11-03T01:30:00.1234567891Z",
            "2016-12-31T23:59:60Z",
            "2200-01-02T00:00:00Z",
        ] {
            assert!(
                parse_ohlcv_csv("x", &csv("timestamp", &[s])).is_err(),
                "{s}"
            );
        }
        assert!(parse_ohlcv_csv(
            "x",
            &csv("timestamp", &["2024-01-01", "2024-01-01T10:00:00Z"])
        )
        .is_err());
    }
    #[test]
    fn fixed_point_and_missing_values_are_guarded_for_genuine_inputs() {
        let original = csv("timestamp_ns", &["-1", "1"]);
        let d = parse_ohlcv_csv("x", &original).unwrap();
        assert_eq!(d.series.candles[0].close.raw(), 112_345_678);
        assert_eq!(d.series.candles[0].volume.0, 0);
        for bad in [
            original.replace(",0\n", ",\n"),
            original.replace("1.12345678", "1.123456789"),
            csv("timestamp_ns", &["0", "0"]),
            csv("timestamp_ms", &["999999999999999999"]),
            original.replace(",0\n", ",0,stowaway\n"),
        ] {
            assert!(parse_ohlcv_csv("x", &bad).is_err());
        }
        assert!(parse_ohlcv_csv("bad\nname", &original).is_err());
    }
}
