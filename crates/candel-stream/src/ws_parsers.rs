// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Decode caller-supplied exchange messages. Parsing is not authentication,
//! proof that the data came from a live socket, or permission to redistribute.
//! Quotes, ticker snapshots and trades are different observations. Never
//! infer trades, aggressor flags, timestamps or a best price from a depth delta.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const MAX_BYTES: usize = 512 * 1024;
const MAX_TRADES: usize = 1024;
const MAX_LEVELS: usize = 5000;
type Obj = Map<String, Value>;
type Parsed = Result<Vec<NormalizedTickDto>, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamVenue {
    Binance,
    Coinbase,
    Bybit,
    Hyperliquid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    Trade,
    /// Last trade/price snapshot (e.g. ticker or subscription's initial match);
    /// not an additional occurrence on the time-and-sales tape.
    TickerSnapshot,
    BookSnapshot,
}

/// Exact decimal strings emitted by the exchange. Use these for display, export
/// or accounting; the legacy numeric fields are approximate plotting values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDecimals {
    pub price: Option<String>,
    pub size: Option<String>,
    pub best_bid: Option<String>,
    pub best_ask: Option<String>,
    pub bid_size: Option<String>,
    pub ask_size: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedTickDto {
    pub kind: ObservationKind,
    pub source_decimals: SourceDecimals,
    pub venue: StreamVenue,
    pub symbol: String,
    /// Source timestamp only. Some Binance book snapshots do not provide one.
    pub timestamp_ms: Option<i64>,
    /// Last traded price/size. Never derived from the bid/ask or order depth.
    pub price: Option<f64>,
    pub size: Option<f64>,
    pub is_buyer_maker: Option<bool>,
    pub signed_cvd_delta: Option<f64>,
    pub best_bid: Option<f64>,
    pub best_ask: Option<f64>,
    pub micro_price: Option<f64>,
    pub book_imbalance_pct: Option<f64>,
}

pub fn parse_exchange_ws_frame(raw_json: &str) -> Parsed {
    if raw_json.len() > MAX_BYTES {
        return Err("Wire frame exceeds 512 KiB.".into());
    }
    let root: Value =
        serde_json::from_str(raw_json).map_err(|_| "Invalid WebSocket JSON.".to_owned())?;
    let o = root.as_object().ok_or("Expected one exchange message.")?;
    if o.contains_key("venue") || o.contains_key("signed_cvd_delta") {
        return Err("Normalized or synthetic records are not exchange wire frames.".into());
    }
    if o.get("type").and_then(Value::as_str) == Some("error")
        || o.get("success").and_then(Value::as_bool) == Some(false)
        || o.contains_key("error")
    {
        return Err("The venue reported a subscription or protocol error.".into());
    }
    if matches!(
        text(o, "type"),
        Some("subscriptions" | "heartbeat" | "pong" | "subscribed")
    ) || matches!(
        text(o, "op"),
        Some("subscribe" | "unsubscribe" | "ping" | "pong")
    ) || matches!(
        text(o, "channel"),
        Some("subscriptionResponse" | "pong" | "heartbeat")
    ) || (o.get("result").is_some_and(Value::is_null) && o.contains_key("id") && o.len() == 2)
    {
        return Ok(Vec::new());
    }
    if let Some(topic) = text(o, "topic") {
        return bybit(topic, o);
    }
    if let Some(channel) = text(o, "channel") {
        return hyperliquid(channel, o);
    }
    if let Some(kind) = text(o, "type") {
        return coinbase(kind, o);
    }
    let (stream, payload) = match (o.get("stream"), o.get("data")) {
        (None, None) => (None, o),
        (Some(Value::String(name)), Some(Value::Object(payload))) => (Some(name.as_str()), payload),
        _ => return Err("Invalid combined exchange frame.".into()),
    };
    binance(stream, payload)
}

fn text<'a>(o: &'a Obj, k: &str) -> Option<&'a str> {
    o.get(k)?.as_str()
}
fn symbol(v: Option<&str>) -> Result<&str, String> {
    v.filter(|s| {
        !s.is_empty()
            && s.len() <= 96
            && s.trim() == *s
            && !s.chars().any(|c| c.is_control() || c.is_whitespace())
            && s.chars().any(|c| c.is_alphanumeric())
    })
    .ok_or_else(|| "Missing or invalid instrument identifier.".into())
}
#[derive(Clone, Copy)]
struct Numeric<'a> {
    raw: &'a str,
    value: f64,
    digits: u128,
    power: i16,
}
impl Numeric<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let d1 = self.digits.ilog10();
        let d2 = other.digits.ilog10();
        let rank1 = i32::from(self.power) + d1 as i32;
        let rank2 = i32::from(other.power) + d2 as i32;
        rank1.cmp(&rank2).then_with(|| {
            let max = d1.max(d2);
            (self.digits * 10u128.pow(max - d1)).cmp(&(other.digits * 10u128.pow(max - d2)))
        })
    }
}
/// These four published WebSocket schemas send decimal values as strings. Do
/// not turn a pre-rounded JSON number back into a supposed original decimal.
fn positive(v: Option<&Value>) -> Result<Numeric<'_>, String> {
    let bad = || "Invalid exchange decimal string.".to_owned();
    let raw = v
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 96)
        .ok_or_else(bad)?;
    let (mantissa, exponent) = raw
        .split_once(['e', 'E'])
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    let exponent = exponent
        .map(|e| {
            e.parse::<i16>()
                .ok()
                .filter(|x| (-400..=400).contains(x))
                .ok_or_else(bad)
        })
        .transpose()?
        .unwrap_or(0);
    let mut digits = 0u128;
    let mut after = false;
    let mut fraction = 0i16;
    let mut tail = 0u32;
    for ch in mantissa.strip_prefix('+').unwrap_or(mantissa).bytes() {
        match ch {
            b'.' if !after => after = true,
            b'0'..=b'9' => {
                if after {
                    fraction += 1;
                }
                if ch == b'0' {
                    if digits > 0 {
                        tail += 1;
                    }
                    continue;
                }
                let scale = 10u128.checked_pow(tail + 1).ok_or_else(bad)?;
                digits = digits
                    .checked_mul(scale)
                    .and_then(|v| v.checked_add(u128::from(ch - b'0')))
                    .ok_or_else(bad)?;
                if digits >= 10u128.pow(38) {
                    return Err(bad());
                }
                tail = 0;
            }
            _ => return Err(bad()),
        }
    }
    if digits == 0 {
        return Err(bad());
    }
    let value = raw
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.)
        .ok_or_else(bad)?;
    Ok(Numeric {
        raw,
        value,
        digits,
        power: exponent - fraction + tail as i16,
    })
}
fn optional_positive(v: Option<&Value>) -> Result<Option<Numeric<'_>>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => positive(Some(x)).map(Some),
    }
}
fn millis(v: Option<&Value>) -> Result<i64, String> {
    // These modern exchange wire schemas use milliseconds, not nanoseconds,
    // sequence numbers, or a Unix seconds field. No wall-clock reads in WASM.
    v.and_then(Value::as_i64)
        .filter(|x| (1_000_000_000_000..=i64::MAX / 1_000_000).contains(x))
        .ok_or_else(|| "Missing or invalid source timestamp (Unix ms).".into())
}
fn optional_millis(v: Option<&Value>) -> Result<Option<i64>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(s) => millis(Some(s)).map(Some),
    }
}
fn exact_time(value: Option<&Value>) -> Result<i64, String> {
    let s = value
        .and_then(Value::as_str)
        .ok_or("Missing exchange RFC3339 timestamp.")?;
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.timestamp_millis())
        .filter(|n| (1_000_000_000_000..=i64::MAX / 1_000_000).contains(n))
        .ok_or_else(|| "Malformed or out-of-range RFC3339 timestamp.".into())
}
fn observation(
    venue: StreamVenue,
    id: &str,
    ts: Option<i64>,
    kind: ObservationKind,
) -> NormalizedTickDto {
    NormalizedTickDto {
        kind,
        source_decimals: SourceDecimals::default(),
        venue,
        symbol: id.into(),
        timestamp_ms: ts,
        price: None,
        size: None,
        is_buyer_maker: None,
        signed_cvd_delta: None,
        best_bid: None,
        best_ask: None,
        micro_price: None,
        book_imbalance_pct: None,
    }
}
fn trade(
    venue: StreamVenue,
    id: &str,
    ts: i64,
    price: Numeric<'_>,
    size: Numeric<'_>,
    maker: bool,
) -> NormalizedTickDto {
    let mut t = observation(venue, id, Some(ts), ObservationKind::Trade);
    t.price = Some(price.value);
    t.size = Some(size.value);
    t.source_decimals.price = Some(price.raw.to_owned());
    t.source_decimals.size = Some(size.raw.to_owned());
    t.is_buyer_maker = Some(maker);
    t.signed_cvd_delta = Some(if maker { -size.value } else { size.value });
    t
}
fn two_sides(s: Option<&str>, buy: &str, sell: &str) -> Result<bool, String> {
    match s {
        Some(x) if x == buy => Ok(true),
        Some(x) if x == sell => Ok(false),
        _ => Err("Unknown trade side.".into()),
    }
}
fn array<'a>(v: Option<&'a Value>, limit: usize, label: &str) -> Result<&'a [Value], String> {
    v.and_then(Value::as_array)
        .filter(|a| a.len() <= limit)
        .map(|a| a.as_slice())
        .ok_or_else(|| format!("Invalid or oversized {label}."))
}

type Level<'a> = (Numeric<'a>, Numeric<'a>);
/// Validate every published level. An empty side of a true snapshot is allowed;
/// no best volume, imbalance or midpoint is fabricated from absent/zero depth.
fn best_level(
    items: &[Value],
    bid: bool,
    object_levels: bool,
) -> Result<Option<Level<'_>>, String> {
    let mut best: Option<Level<'_>> = None;
    let mut prices = std::collections::HashSet::with_capacity(items.len());
    for item in items {
        let (p, q) = if object_levels {
            let o = item.as_object().ok_or("Invalid order book level.")?;
            (positive(o.get("px"))?, positive(o.get("sz"))?)
        } else {
            let row = item
                .as_array()
                .filter(|r| r.len() == 2)
                .ok_or("Invalid order book price/size pair.")?;
            (positive(row.first())?, positive(row.get(1))?)
        };
        if !prices.insert((p.digits, p.power)) {
            return Err("Duplicate price level in a book snapshot.".into());
        }
        if let Some((cur, _)) = best {
            if (bid && p.cmp(&cur).is_gt()) || (!bid && p.cmp(&cur).is_lt()) {
                best = Some((p, q));
            }
        } else {
            best = Some((p, q));
        }
    }
    Ok(best)
}
fn set_book(
    row: &mut NormalizedTickDto,
    bid: Option<Numeric<'_>>,
    ask: Option<Numeric<'_>>,
    bq: Option<Numeric<'_>>,
    aq: Option<Numeric<'_>>,
) -> Result<(), String> {
    if (bq.is_some() && bid.is_none()) || (aq.is_some() && ask.is_none()) {
        return Err("Book quantity without its price.".into());
    }
    row.best_bid = bid.map(|n| n.value);
    row.best_ask = ask.map(|n| n.value);
    row.source_decimals.best_bid = bid.map(|n| n.raw.to_owned());
    row.source_decimals.best_ask = ask.map(|n| n.raw.to_owned());
    row.source_decimals.bid_size = bq.map(|n| n.raw.to_owned());
    row.source_decimals.ask_size = aq.map(|n| n.raw.to_owned());
    if let (Some(b), Some(a)) = (bid, ask) {
        if b.cmp(&a).is_gt() {
            return Err("Crossed best bid/ask in snapshot.".into());
        }
        if let (Some(x), Some(y)) = (bq, aq) {
            // Normalize first to avoid overflow in sizes and weighted prices.
            let (b, a, x, y) = (b.value, a.value, x.value, y.value);
            let scale = x.max(y);
            let weight = (x / scale) / (x / scale + y / scale);
            row.micro_price = Some(b + (a - b) * weight);
            row.book_imbalance_pct = Some((2.0 * weight - 1.0) * 100.0);
        }
    }
    Ok(())
}
fn book(
    venue: StreamVenue,
    id: &str,
    ts: Option<i64>,
    bid: Option<Level<'_>>,
    ask: Option<Level<'_>>,
) -> Parsed {
    if bid.is_none() && ask.is_none() {
        return Err("Snapshot contains no active bid or ask.".into());
    }
    let mut row = observation(venue, id, ts, ObservationKind::BookSnapshot);
    set_book(
        &mut row,
        bid.map(|v| v.0),
        ask.map(|v| v.0),
        bid.map(|v| v.1),
        ask.map(|v| v.1),
    )?;
    Ok(vec![row])
}

fn binance(stream: Option<&str>, o: &Obj) -> Parsed {
    let routing = stream
        .map(|s| s.split_once('@').ok_or("Invalid Binance stream name."))
        .transpose()?;
    let id = symbol(match o.get("s") {
        Some(v) => v.as_str(),
        None => routing.map(|(symbol, _)| symbol),
    })?;
    if routing.is_some_and(|(outer, _)| !outer.eq_ignore_ascii_case(id)) {
        return Err("Binance wrapper and instrument disagree.".into());
    }
    let id = id.to_ascii_uppercase();
    let e = text(o, "e");
    let channel = routing.map(|(_, c)| c);
    if let Some(kind @ ("trade" | "aggTrade")) = e {
        if channel.is_some_and(|c| c != kind) {
            return Err("Binance wrapper and event type disagree.".into());
        }
        // T is execution time; E is message emission time, not an alternative.
        let side = o
            .get("m")
            .and_then(Value::as_bool)
            .ok_or("Missing Binance maker side.")?;
        return Ok(vec![trade(
            StreamVenue::Binance,
            &id,
            millis(o.get("T"))?,
            positive(o.get("p"))?,
            positive(o.get("q"))?,
            side,
        )]);
    }
    if e == Some("depthUpdate") {
        return Err("A depth delta requires a sequenced snapshot; not a top-of-book quote.".into());
    }
    if e == Some("bookTicker")
        || (e.is_none()
            && o.get("u").and_then(Value::as_u64).is_some()
            && o.contains_key("B")
            && o.contains_key("A"))
    {
        if channel.is_some_and(|c| c != "bookTicker") {
            return Err("Expected Binance bookTicker stream.".into());
        }
        let ts = optional_millis(o.get("T").or_else(|| o.get("E")))?;
        return book(
            StreamVenue::Binance,
            &id,
            ts,
            Some((positive(o.get("b"))?, positive(o.get("B"))?)),
            Some((positive(o.get("a"))?, positive(o.get("A"))?)),
        );
    }
    if e.is_none() && o.get("lastUpdateId").and_then(Value::as_u64).is_some() {
        if channel
            .is_some_and(|c| !matches!(c.split('@').next(), Some("depth5" | "depth10" | "depth20")))
        {
            return Err("Expected Binance partial-depth snapshot stream.".into());
        }
        let b = best_level(array(o.get("bids"), MAX_LEVELS, "bids")?, true, false)?;
        let a = best_level(array(o.get("asks"), MAX_LEVELS, "asks")?, false, false)?;
        return book(
            StreamVenue::Binance,
            &id,
            optional_millis(o.get("E"))?,
            b,
            a,
        );
    }
    Err("Unsupported Binance wire message.".into())
}
fn coinbase(kind: &str, o: &Obj) -> Parsed {
    let id = symbol(text(o, "product_id"))?;
    match kind {
        "match" | "last_match" | "ticker" => {
            let ts = exact_time(o.get("time"))?;
            let price = positive(o.get("price"))?;
            if kind == "match" {
                let side = two_sides(text(o, "side"), "buy", "sell")?;
                return Ok(vec![trade(
                    StreamVenue::Coinbase,
                    id,
                    ts,
                    price,
                    positive(o.get("size"))?,
                    side,
                )]);
            }
            // Coinbase ticker messages may be batched. An initial last_match
            // also is not a new execution. Neither contributes signed volume.
            let mut row = observation(
                StreamVenue::Coinbase,
                id,
                Some(ts),
                ObservationKind::TickerSnapshot,
            );
            row.price = Some(price.value);
            row.source_decimals.price = Some(price.raw.to_owned());
            let size = if kind == "last_match" {
                Some(positive(o.get("size"))?)
            } else {
                optional_positive(o.get("last_size"))?
            };
            row.size = size.map(|n| n.value);
            row.source_decimals.size = size.map(|n| n.raw.to_owned());
            if kind == "last_match" {
                row.is_buyer_maker = Some(two_sides(text(o, "side"), "buy", "sell")?);
            }
            set_book(
                &mut row,
                optional_positive(o.get("best_bid"))?,
                optional_positive(o.get("best_ask"))?,
                optional_positive(o.get("best_bid_size"))?,
                optional_positive(o.get("best_ask_size"))?,
            )?;
            Ok(vec![row])
        }
        "snapshot" => {
            let bid = best_level(array(o.get("bids"), MAX_LEVELS, "bids")?, true, false)?;
            let ask = best_level(array(o.get("asks"), MAX_LEVELS, "asks")?, false, false)?;
            let t = o.get("time").map(|v| exact_time(Some(v))).transpose()?;
            book(StreamVenue::Coinbase, id, t, bid, ask)
        }
        "l2update" => Err("Coinbase L2 deltas require the original book and sequence.".into()),
        _ => Err("Unsupported Coinbase Exchange message.".into()),
    }
}
fn bybit(topic: &str, o: &Obj) -> Parsed {
    if let Some(outer) = topic.strip_prefix("publicTrade.") {
        let outer = symbol(Some(outer))?;
        let trades = array(o.get("data"), MAX_TRADES, "Bybit trade batch")?;
        let mut out = Vec::with_capacity(trades.len());
        for v in trades {
            let r = v.as_object().ok_or("Invalid Bybit trade.")?;
            let id = symbol(text(r, "s"))?;
            // Option subscriptions use the *base coin* as a topic. For these
            // only, the instrument in the payload is a base-prefixed contract.
            let option_base = id.strip_prefix(outer).is_some_and(|tail| {
                tail.starts_with('-')
                    && (tail.ends_with("-C")
                        || tail.ends_with("-P")
                        || tail.ends_with("-C-USDT")
                        || tail.ends_with("-P-USDT"))
            });
            if outer != id && !option_base {
                return Err("Bybit topic/instrument mismatch.".into());
            }
            let taker_buy = two_sides(text(r, "S"), "Buy", "Sell")?;
            out.push(trade(
                StreamVenue::Bybit,
                id,
                millis(r.get("T"))?,
                positive(r.get("p"))?,
                positive(r.get("v"))?,
                !taker_buy,
            ));
        }
        return Ok(out);
    }
    if let Some(t) = topic.strip_prefix("orderbook.") {
        if text(o, "type") != Some("snapshot") {
            return Err("Bybit depth delta requires a maintained order book.".into());
        }
        let (depth, outer) = t.split_once('.').ok_or("Invalid Bybit orderbook topic.")?;
        if depth.parse::<u32>().ok().filter(|n| *n > 0).is_none() {
            return Err("Invalid Bybit depth.".into());
        }
        let r = o
            .get("data")
            .and_then(Value::as_object)
            .ok_or("Invalid Bybit book object.")?;
        let id = symbol(text(r, "s"))?;
        if id != outer {
            return Err("Bybit topic/instrument mismatch.".into());
        }
        let b = best_level(array(r.get("b"), MAX_LEVELS, "bids")?, true, false)?;
        let a = best_level(array(r.get("a"), MAX_LEVELS, "asks")?, false, false)?;
        return book(
            StreamVenue::Bybit,
            id,
            Some(millis(o.get("cts").or_else(|| o.get("ts")))?),
            b,
            a,
        );
    }
    Err("Unsupported Bybit v5 topic.".into())
}
fn hyperliquid(channel: &str, o: &Obj) -> Parsed {
    match channel {
        "trades" => {
            let trades = array(o.get("data"), MAX_TRADES, "Hyperliquid trade batch")?;
            let mut out = Vec::with_capacity(trades.len());
            for v in trades {
                let r = v.as_object().ok_or("Invalid Hyperliquid trade.")?;
                let id = symbol(text(r, "coin"))?;
                let buy = two_sides(text(r, "side"), "B", "A")?;
                out.push(trade(
                    StreamVenue::Hyperliquid,
                    id,
                    millis(r.get("time"))?,
                    positive(r.get("px"))?,
                    positive(r.get("sz"))?,
                    !buy,
                ));
            }
            Ok(out)
        }
        "l2Book" => {
            let r = o
                .get("data")
                .and_then(Value::as_object)
                .ok_or("Invalid Hyperliquid book.")?;
            let id = symbol(text(r, "coin"))?;
            let levels = array(r.get("levels"), 2, "sides")?;
            if levels.len() != 2 {
                return Err("Expected explicit bid and ask arrays.".into());
            }
            let b = best_level(array(levels.first(), MAX_LEVELS, "bids")?, true, true)?;
            let a = best_level(array(levels.get(1), MAX_LEVELS, "asks")?, false, true)?;
            book(
                StreamVenue::Hyperliquid,
                id,
                Some(millis(r.get("time"))?),
                b,
                a,
            )
        }
        _ => Err("Unsupported Hyperliquid channel.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn parse(v: Value) -> Parsed {
        parse_exchange_ws_frame(&v.to_string())
    }
    fn bt() -> Value {
        json!({"e":"trade","s":"BTCUSDT","T":1760000000095_i64,"p":"201.35","q":"1.0","m":false})
    }
    #[test]
    fn wire_timestamps_never_use_sequence_envelope_or_unit_guessing() {
        let mut b = bt();
        b.as_object_mut().unwrap().remove("T");
        b["E"] = json!(1760000000100_i64);
        assert!(parse(b).is_err());
        for stamp in [
            0_i64,
            -1,
            1760000000,
            1_760_000_000_000_000,
            9_999_999_999_999,
        ] {
            let mut b = bt();
            b["T"] = json!(stamp);
            assert!(parse(b).is_err());
        }
        let mut snapshot = json!({"type":"ticker","product_id":"BTC-USD","sequence":1760000000095_i64,"price":"2"});
        assert!(parse(snapshot.clone()).is_err());
        for bad in [
            "2026-02-29T12:30:00Z",
            "2026-01-31junk",
            "2026-01-01T10:00:00",
            "2026-01-01T12:00:00Z???",
            "0000-01-01T00:00:00Z",
        ] {
            snapshot["time"] = json!(bad);
            assert!(parse(snapshot.clone()).is_err(), "{bad}");
        }
        snapshot["time"] = json!("2024-02-29T13:15:40.123456+05:30");
        assert_eq!(
            parse(snapshot).unwrap()[0].timestamp_ms,
            Some(1709192740123)
        );
    }
    #[test]
    fn exact_source_figures_survive_display_rounding_and_enforce_exact_prices() {
        let mut b = bt();
        b["p"] = json!("9007199254740993.00000001");
        b["q"] = json!("1.00000000001");
        let t = &parse(b.clone()).unwrap()[0];
        assert_eq!(
            t.source_decimals.price.as_deref(),
            Some("9007199254740993.00000001")
        );
        assert_eq!(t.source_decimals.size.as_deref(), Some("1.00000000001"));
        b["p"] = json!(9007199254740993_u64);
        assert!(parse(b).is_err());
        let mut book = json!({"type":"snapshot","product_id":"ETH-USD","bids":[["9007199254740992.01","2"]],
              "asks":[["9007199254740992.00","1"]]});
        assert!(parse(book.clone()).is_err());
        book["asks"][0][0] = json!("9007199254740992.02");
        assert_eq!(
            parse(book).unwrap()[0].source_decimals.best_ask.as_deref(),
            Some("9007199254740992.02")
        );
    }
    #[test]
    fn quote_is_not_trade_and_absent_book_clock_is_null() {
        let t =
            &parse(json!({"s":"SOLUSDT","u":323,"b":"21","B":"4","a":"22","A":"2"})).unwrap()[0];
        let value = serde_json::to_value(t).unwrap();
        assert_eq!(value["kind"], "book_snapshot");
        for key in [
            "timestamp_ms",
            "price",
            "size",
            "is_buyer_maker",
            "signed_cvd_delta",
        ] {
            assert!(value[key].is_null(), "{key}");
        }
        assert!(t.micro_price.is_some());
        assert!(t.book_imbalance_pct.is_some());
        let t = &parse(
            json!({"type":"snapshot","product_id":"ETH-USD","bids":[["2.5","9"]],"asks":[]}),
        )
        .unwrap()[0];
        assert_eq!(t.best_bid, Some(2.5));
        assert_eq!(t.best_ask, None);
        assert_eq!(t.micro_price, None);
        assert_eq!(t.book_imbalance_pct, None);
    }
    #[test]
    fn midpoint_math_stays_finite_and_validates_every_level() {
        let t = &parse(
            json!({"type":"snapshot","product_id":"ETH-USD","bids":[["1.2e308","1e308"]],
              "asks":[["1.6e308","1e308"]]}),
        )
        .unwrap()[0];
        let p = t.micro_price.unwrap();
        assert!(p.is_finite() && p > 1.3e308 && p < 1.5e308);
        for bids in [
            json!([["2", "1"], ["1", "bad"]]),
            json!([["3", "1"], ["2", "2"], ["2", "4"]]),
            json!([["2", "1", "unknown"]]),
            json!([["-2", "3"]]),
            json!([["5", "1"]]),
        ] {
            assert!(parse(
                json!({"type":"snapshot","product_id":"ETH-USD","bids":bids,"asks":[["4","1"]]})
            )
            .is_err());
        }
    }
    #[test]
    fn mutable_book_and_topic_mismatch_do_not_become_complete_market_observations() {
        for v in [
            json!({"e":"depthUpdate","s":"BTCUSDT","b":[["3","7"]],"a":[["9","1"]]}),
            json!({"stream":"ethusdt@trade","data":bt()}),
            json!({"stream":"btcusdt@aggTrade","data":bt()}),
            json!({"type":"l2update","product_id":"BTC-USD","changes":[["sell","3","5"]]}),
            json!({"topic":"orderbook.1.XRPUSDT","type":"delta","data":{"s":"XRPUSDT","b":[],"a":[["8","4"]]}}),
            json!({"topic":"orderbook.1.XRPUSDT","type":"snapshot","ts":1760000000000_i64,"data":{"s":"XRPUSD","b":[],"a":[["8","4"]]}}),
        ] {
            assert!(parse(v.clone()).is_err(), "{v}");
        }
    }
    #[test]
    fn no_partial_batch_unknown_side_or_synthetic_input() {
        let trade = json!({"T":1760000000000_i64,"s":"ETHUSDT","S":"Buy","p":"7","v":"2"});
        for bad in ["", "UNKNOWN", "BUY", "sell"] {
            let mut second = trade.clone();
            second["S"] = json!(bad);
            assert!(parse(json!({"topic":"publicTrade.ETHUSDT","data":[trade,second]})).is_err());
        }
        for bad in [Value::Null, json!(""), json!(-1), json!(false)] {
            let mut b = bt();
            b["m"] = bad.clone();
            if !bad.is_boolean() {
                assert!(parse(b).is_err());
            }
        }
        assert!(parse(json!({"channel":"trades","data":[{"coin":"BTC","side":"buy","px":"4","sz":"3","time":1760000000000_i64}]})).is_err());
        assert!(parse(json!({"venue":"coinbase","symbol":"AAPL","price":20,"size":1,"timestamp_ms":1760000000000_i64})).is_err());
        assert!(
            parse(json!({"e":"trade","p":"1","q":"4","m":false,"T":1760000000000_i64})).is_err()
        );
        for value in ["NaN", "inf", "0", "-3", "1e999"] {
            let mut b = bt();
            b["p"] = json!(value);
            assert!(parse(b).is_err());
        }
    }
    #[test]
    fn envelope_size_batch_size_and_non_observation_control_limits() {
        assert!(parse_exchange_ws_frame(&" ".repeat(MAX_BYTES + 1)).is_err());
        let xs = vec![Value::Null; MAX_TRADES + 1];
        assert!(parse(json!({"channel":"trades","data":xs})).is_err());
        let bids = vec![json!(["3", "7"]); MAX_LEVELS + 1];
        assert!(
            parse(json!({"type":"snapshot","product_id":"ETH-USD","bids":bids,"asks":[]})).is_err()
        );
        assert!(parse(json!({"type":"heartbeat","product_id":"BTC-USD"}))
            .unwrap()
            .is_empty());
        assert!(!parse(
            json!({"type":"error","message":"secret user-provided text not for downstream logs"})
        )
        .unwrap_err()
        .contains("secret"));
    }
    #[test]
    fn recent_match_is_snapshot_then_real_maker_side_is_explicit() {
        let mut s = json!({"type":"last_match","product_id":"ETH-USD","side":"sell","price":"8","size":"2","time":"2026-12-01T12:00:00Z"});
        let t = &parse(s.clone()).unwrap()[0];
        assert_eq!(t.kind, ObservationKind::TickerSnapshot);
        assert_eq!(t.is_buyer_maker, Some(false));
        assert_eq!(t.signed_cvd_delta, None);
        s["type"] = json!("match");
        let t = &parse(s).unwrap()[0];
        assert_eq!(t.kind, ObservationKind::Trade);
        assert_eq!(t.signed_cvd_delta, Some(2.));
    }
}
