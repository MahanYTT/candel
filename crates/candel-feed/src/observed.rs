// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native OHLC observations. Published price bars are useful without volume;
//! volume indicators, fills and canonical Candle analytics must never receive
//! a substituted zero to make their input appear complete.
use crate::{
    stocks::{interval, same_listing, StockHistoryIdentity},
    validated::{fixed, malformed, timestamp_shape},
    AssetClass, FeedError, LoadedSeries, SearchHit,
};
use candel_core::{Candle, Price, Quantity, Symbol, Timeframe};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedStockBar {
    pub timestamp_ns: i64,
    pub open: Price,
    pub high: Price,
    pub low: Price,
    pub close: Price,
    /// None means not reported. Some(Quantity(0)) is an actual zero.
    pub volume: Option<Quantity>,
}
impl ObservedStockBar {
    pub fn into_ohlcv(self) -> Result<Candle, FeedError> {
        Ok(Candle {
            timestamp_ns: self.timestamp_ns,
            open: self.open,
            high: self.high,
            low: self.low,
            close: self.close,
            volume: self.volume.ok_or(FeedError::MissingVolume)?,
        })
    }
}
#[derive(Debug, Clone)]
pub struct ObservedStockHistory {
    pub symbol: Symbol,
    pub identity: StockHistoryIdentity,
    pub bars: Vec<ObservedStockBar>,
}
#[derive(Debug, Clone)]
pub enum ListingHistory {
    Ohlcv(LoadedSeries),
    /// Contains at least one bar whose volume was not supplied by the source.
    PriceOnly(ObservedStockHistory),
}
impl ObservedStockHistory {
    pub fn missing_volumes(&self) -> usize {
        self.bars.iter().filter(|b| b.volume.is_none()).count()
    }
    pub fn source_label(&self) -> String {
        let day = matches!(self.identity.interval.as_str(), "1day" | "1week" | "1month");
        let format = |b: &ObservedStockBar| {
            DateTime::<Utc>::from_timestamp_nanos(b.timestamp_ns)
                .format(if day {
                    "session %Y-%m-%d"
                } else {
                    "bar %Y-%m-%d %H:%M UTC"
                })
                .to_string()
        };
        let s = match (self.bars.first(), self.bars.last()) {
            (Some(first), Some(last)) if first.timestamp_ns != last.timestamp_ns => {
                format!("{} to {}", format(first), format(last))
            }
            (Some(only), _) => format(only),
            _ => "no observations".into(),
        };
        let missing = self.missing_volumes();
        let coverage = if missing == 0 {
            String::new()
        } else {
            format!(" | volume unreported on {missing}/{} bars", self.bars.len())
        };
        format!(
            "Twelve Data | {} {} | {} | {} | may be delayed{}",
            self.identity.exchange, self.identity.mic_code, self.identity.currency, s, coverage
        )
    }
    pub fn into_ohlcv(self) -> Result<LoadedSeries, FeedError> {
        let source_label = self.source_label();
        let candles = self
            .bars
            .into_iter()
            .map(ObservedStockBar::into_ohlcv)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(LoadedSeries {
            symbol: self.symbol,
            source_label,
            asset_class: if self.identity.instrument_type == "ETF" {
                AssetClass::Etf
            } else {
                AssetClass::Stock
            },
            candles,
            is_live_source: false,
        })
    }
    pub fn into_listing(self) -> Result<ListingHistory, FeedError> {
        if self.bars.iter().any(|c| c.volume.is_none()) {
            Ok(ListingHistory::PriceOnly(self))
        } else {
            self.into_ohlcv().map(ListingHistory::Ohlcv)
        }
    }
}

/// Exchange calendar date when a named IANA zone is provided; otherwise use the
/// latest possible local date (UTC+14). A user's desktop zone is never relevant.
fn time_cap(now: i64, day: bool, zone: Option<&str>) -> Result<i64, FeedError> {
    let fail = || malformed("invalid exchange timezone or clock");
    let now_utc = DateTime::<Utc>::from_timestamp(now, 0).ok_or_else(fail)?;
    let tz = zone
        .map(|z| {
            if z.is_empty()
                || z.len() > 100
                || !z
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_-+".contains(&b))
            {
                return Err(fail());
            }
            jiff::tz::TimeZone::get(z).map_err(|_| fail())
        })
        .transpose()?;
    if !day {
        return now_utc
            .timestamp_nanos_opt()
            .map(|n| n.saturating_add(60_000_000_000))
            .ok_or_else(fail);
    }
    let date = if let Some(z) = tz {
        let local = jiff::Timestamp::from_second(now)
            .map_err(|_| fail())?
            .to_zoned(z)
            .date();
        NaiveDate::from_ymd_opt(
            i32::from(local.year()),
            u32::try_from(local.month()).map_err(|_| fail())?,
            u32::try_from(local.day()).map_err(|_| fail())?,
        )
        .ok_or_else(fail)?
    } else {
        (now_utc + chrono::TimeDelta::hours(14)).date_naive()
    };
    date.and_hms_opt(0, 0, 0)
        .and_then(|d| d.and_utc().timestamp_nanos_opt())
        .ok_or_else(fail)
}

fn date_interval(tf: Timeframe) -> bool {
    matches!(
        tf,
        Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_)
    )
}

struct ObservationClock {
    cap_ns: i64,
    grid_ns: i64,
}
impl ObservationClock {
    fn new(tf: Timeframe, zone: Option<&str>, observed_by: i64) -> Result<Self, FeedError> {
        let day = date_interval(tf);
        Ok(Self {
            cap_ns: time_cap(observed_by, day, zone)?,
            grid_ns: if day {
                86_400_000_000_000
            } else {
                60_000_000_000
            },
        })
    }
    fn check(&self, stamp: i64) -> Result<(), FeedError> {
        if stamp > self.cap_ns || stamp % self.grid_ns != 0 {
            Err(malformed("future or off-grid stock bar timestamp"))
        } else {
            Ok(())
        }
    }
}

impl StockHistoryIdentity {
    /// Verify the original listing, interval, observation clocks and OHLC(V)
    /// shape when reopening a stored provider series. The clock is when the
    /// observations were saved, not the current day: today's date cannot
    /// legitimize an observation that was still in the future at receipt.
    pub fn validate_saved_observations(
        &self,
        symbol: &Symbol,
        tf: Timeframe,
        bars: &[ObservedStockBar],
        observed_by: i64,
    ) -> Result<(), FeedError> {
        if !same_listing(
            symbol,
            None,
            &self.symbol,
            &self.exchange,
            &self.mic_code,
            &self.currency,
            Some(&self.instrument_type),
        ) || self.interval != interval(tf)?
        {
            return Err(FeedError::IdentityMismatch("Twelve Data"));
        }
        let clock = ObservationClock::new(tf, self.exchange_timezone.as_deref(), observed_by)?;
        if bars.is_empty()
            || bars
                .windows(2)
                .any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
        {
            return Err(malformed("empty, duplicate or out-of-order saved history"));
        }
        for b in bars {
            clock.check(b.timestamp_ns)?;
            if b.low.raw() <= 0
                || b.low > b.open
                || b.low > b.close
                || b.high < b.open
                || b.high < b.close
                || b.volume.is_some_and(|v| v.0 < 0)
            {
                return Err(malformed("invalid saved OHLC range or volume"));
            }
        }
        Ok(())
    }
}

pub(crate) fn parse(
    body: serde_json::Value,
    symbol: &Symbol,
    hit: Option<&SearchHit>,
    tf: Timeframe,
    limit: usize,
    now: i64,
) -> Result<ObservedStockHistory, FeedError> {
    #[derive(Deserialize)]
    struct Series {
        meta: StockHistoryIdentity,
        values: Vec<WireBar>,
    }
    #[derive(Deserialize)]
    struct WireBar {
        datetime: String,
        open: String,
        high: String,
        low: String,
        close: String,
        volume: Option<String>,
    }
    let Series { meta, values } = serde_json::from_value(body)
        .map_err(|_| malformed("missing stock metadata or exact OHLC values"))?;
    if !same_listing(
        symbol,
        hit,
        &meta.symbol,
        &meta.exchange,
        &meta.mic_code,
        &meta.currency,
        Some(&meta.instrument_type),
    ) || meta.interval != interval(tf)?
    {
        return Err(FeedError::IdentityMismatch("Twelve Data"));
    }
    if values.is_empty() {
        return Err(FeedError::NoData("Twelve Data"));
    }
    if values.len() > 5000 || !(1..=5000).contains(&limit) {
        return Err(malformed("invalid history size"));
    }
    let date_only = date_interval(tf);
    let clock = ObservationClock::new(tf, meta.exchange_timezone.as_deref(), now)?;
    let mut bars = Vec::with_capacity(values.len());
    for r in values {
        let stamp = timestamp_shape(&r.datetime, date_only)?;
        clock.check(stamp)?;
        let [o, h, l, c] = [
            fixed(&r.open)?,
            fixed(&r.high)?,
            fixed(&r.low)?,
            fixed(&r.close)?,
        ];
        if l <= 0 || l > o.min(c) || h < o.max(c) {
            return Err(malformed("invalid observed OHLC range"));
        }
        let volume = r
            .volume
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(fixed)
            .transpose()?
            .map(Quantity);
        bars.push(ObservedStockBar {
            timestamp_ns: stamp,
            open: Price(o),
            high: Price(h),
            low: Price(l),
            close: Price(c),
            volume,
        });
    }
    bars.sort_unstable_by_key(|r| r.timestamp_ns);
    if bars
        .windows(2)
        .any(|p| p[0].timestamp_ns == p[1].timestamp_ns)
    {
        return Err(malformed("duplicate bar timestamps"));
    }
    if bars.len() > limit {
        bars.drain(..bars.len() - limit);
    }
    Ok(ObservedStockHistory {
        symbol: symbol.clone(),
        identity: meta,
        bars,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn hit() -> SearchHit {
        SearchHit {
            reference_provider: Some(crate::ReferenceProvider::TwelveData),
            symbol: Symbol::new("XNGS", "EXM"),
            exchange_name: "NASDAQ".into(),
            kind: "Common Stock".into(),
            currency: Some("USD".into()),
            name: "Example only".into(),
            source: "test fixture".into(),
        }
    }
    fn series(tf: &str, zone: &str, dates: &[&str]) -> Value {
        let rows:Vec<_>=dates.iter().map(|d|json!({"datetime":d,"open":"12.00000005","high":"12.50","low":"11","close":"12.03","volume":"0"})).collect();
        json!({"status":"ok","meta":{"symbol":"EXM","exchange":"NASDAQ","mic_code":"XNGS","type":"Common Stock","currency":"USD","interval":tf,"exchange_timezone":zone},"values":rows})
    }
    fn parse_at(v: Value, tf: Timeframe, when: &str) -> Result<ObservedStockHistory, FeedError> {
        let hit = hit();
        let now = DateTime::parse_from_rfc3339(when).unwrap().timestamp();
        parse(v, &hit.symbol, Some(&hit), tf, 200, now)
    }
    #[test]
    fn omitted_null_and_measured_zero_stay_distinct_through_wire_conversion() {
        let mut d = series(
            "1day",
            "America/New_York",
            &["2024-01-03", "2024-01-02", "2024-01-05"],
        );
        d["values"][0].as_object_mut().unwrap().remove("volume");
        d["values"][2]["volume"] = Value::Null;
        let h = parse_at(d, Timeframe::Days(1), "2024-01-10T12:00:00Z").unwrap();
        assert_eq!(h.symbol, hit().symbol);
        assert_eq!(h.missing_volumes(), 2);
        assert_eq!(
            h.bars.iter().map(|p| p.volume).collect::<Vec<_>>(),
            [Some(Quantity(0)), None, None]
        );
        assert!(h
            .source_label()
            .contains("session 2024-01-02 to session 2024-01-05"));
        assert!(h.source_label().contains("2/3"));
        assert!(matches!(
            h.clone().into_listing(),
            Ok(ListingHistory::PriceOnly(_))
        ));
        assert!(matches!(
            h.clone().into_ohlcv(),
            Err(FeedError::MissingVolume)
        ));
        for bar in h.bars {
            let saved = serde_json::to_value(bar).unwrap();
            assert_eq!(
                bar,
                serde_json::from_value::<ObservedStockBar>(saved.clone()).unwrap()
            );
            assert_eq!(saved["volume"].is_null(), bar.volume.is_none());
        }
    }
    #[test]
    fn fully_observed_candles_keep_eight_place_precision_and_are_backwards_compatible_with_cache_form(
    ) {
        let v = series("1day", "Asia/Hong_Kong", &["2024-01-03"]);
        let h = parse_at(v, Timeframe::Days(1), "2024-01-03T00:00:00Z").unwrap();
        let original = h.bars[0];
        let ListingHistory::Ohlcv(s) = h.into_listing().unwrap() else {
            panic!("expected complete volume")
        };
        assert_eq!(s.candles[0].open.raw(), 1_200_000_005);
        assert_eq!(s.candles[0].volume, Quantity(0));
        assert_eq!(
            serde_json::from_value::<ObservedStockBar>(serde_json::to_value(s.candles[0]).unwrap())
                .unwrap(),
            original
        );
    }
    #[test]
    fn named_exchange_day_not_the_users_zone_offsets_bound_calendars_across_the_date_line_and_dst()
    {
        let date = "2024-03-10";
        let now = "2024-03-10T00:15:00Z";
        assert!(parse_at(
            series("1day", "America/New_York", &[date]),
            Timeframe::Days(1),
            now
        )
        .is_err());
        assert!(parse_at(
            series("1day", "Asia/Taipei", &[date]),
            Timeframe::Days(1),
            now
        )
        .is_ok());
        assert!(parse_at(
            series("1day", "Fake/Zone", &[date]),
            Timeframe::Days(1),
            now
        )
        .is_err());
        let d = series("1day", "Pacific/Kiritimati", &["2024-03-11"]);
        assert!(parse_at(d.clone(), Timeframe::Days(1), "2024-03-10T09:59:59Z").is_err());
        assert!(parse_at(d, Timeframe::Days(1), "2024-03-10T10:00:00Z").is_ok());
        let mut v = series("1day", "UTC", &["2024-03-11"]);
        v["meta"]
            .as_object_mut()
            .unwrap()
            .remove("exchange_timezone");
        assert!(parse_at(v.clone(), Timeframe::Days(1), "2024-03-10T09:59:59Z").is_err());
        assert!(parse_at(v, Timeframe::Days(1), "2024-03-10T10:00:00Z").is_ok());
    }
    #[test]
    fn intraday_rejects_non_minute_clock_and_unknown_quantities_but_not_valid_partial_hour_venue_open(
    ) {
        let now = "2024-01-16T18:00:00Z";
        let d = series("1h", "America/New_York", &["2024-01-16 14:30:00"]);
        assert!(parse_at(d.clone(), Timeframe::Hours(1), now).is_ok());
        for v in [
            json!("-1"),
            json!(false),
            json!("unknown"),
            json!(3.4),
            json!("two"),
        ] {
            let mut s = d.clone();
            s["values"][0]["volume"] = v;
            assert!(parse_at(s, Timeframe::Hours(1), now).is_err());
        }
        let mut s = d.clone();
        s["values"][0]["datetime"] = json!("2024-01-16 14:30:09");
        assert!(parse_at(s, Timeframe::Hours(1), now).is_err());
        let mut m = d;
        m["meta"]["type"] = json!("Physical Currency");
        m["values"][0]["volume"] = Value::Null;
        assert!(matches!(
            parse_at(m, Timeframe::Hours(1), now),
            Err(FeedError::IdentityMismatch(_))
        ));
    }
}
