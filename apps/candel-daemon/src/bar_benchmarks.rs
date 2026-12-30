// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// All units below are caller-supplied. Never infer a venue, fee or actual price of execution.
use axum::{http::StatusCode, response::IntoResponse, Json};
use candel_core::Candle;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    #[serde(default)]
    symbol: Option<String>,
    candles: Vec<Candle>,
}
/// A decimal number encoded as a string, without passing through a JavaScript double.
fn fixed(n: u128) -> String {
    let whole = n / 100_000_000;
    let rem = n % 100_000_000;
    if rem == 0 {
        return whole.to_string();
    }
    format!("{whole}.{rem:08}")
        .trim_end_matches('0')
        .to_string()
}
fn calculate(r: &Request) -> Result<Value, &'static str> {
    let b = &r.candles;
    if b.is_empty()
        || b.len() > 50_000
        || b.windows(2).any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
        || b.iter().any(|c| {
            c.volume.0 < 0
                || c.low.0 <= 0
                || c.low > c.open.min(c.close)
                || c.high < c.open.max(c.close)
        })
    {
        return Err("Supply 1 to 50,000 chronological, distinct observed OHLCV bars with positive consistent prices and nonnegative volume.");
    }
    if r.symbol.as_ref().is_some_and(|s| {
        s.trim() != s || s.is_empty() || s.len() > 100 || s.chars().any(char::is_control)
    }) {
        return Err("The optional symbol is an unverified caller label; supply a nonempty label up to 100 bytes.");
    }
    let mut total_volume = 0u128;
    let mut weighted = Some(0_u128);
    let mut low = b[0].low;
    let mut high = b[0].high;
    for c in b {
        let volume = c.volume.0 as u128;
        total_volume += volume; // bounded length and per-row i64 keep the sum inside u128
        weighted = weighted.and_then(|w| w.checked_add(volume * c.close.0 as u128));
        low = low.min(c.low);
        high = high.max(c.high);
    }
    let close_mean = weighted.filter(|_| total_volume > 0).map(|w| {
        let units = w / total_volume;
        let rem = w % total_volume;
        fixed(units + u128::from(rem * 2 >= total_volume))
    });
    let missing = if total_volume == 0 {
        Some("no_positive_volume")
    } else if weighted.is_none() {
        Some("weighted_sum_out_of_range")
    } else {
        None
    };
    let first = &b[0];
    let last = &b[b.len() - 1];
    Ok(json!({
        "mode":"observed_bar_benchmarks","input_source":"caller_provided_candles","symbol":r.symbol,"symbol_verified":false,"currency":null,
        "bars":b.len(),"first_timestamp_ns":first.timestamp_ns.to_string(),"last_timestamp_ns":last.timestamp_ns.to_string(),
        "first_open":fixed(first.open.0 as u128),"last_close":fixed(last.close.0 as u128),"lowest_low":fixed(low.0 as u128),"highest_high":fixed(high.0 as u128),
        "reported_volume_sum":fixed(total_volume),"positive_volume_bars":b.iter().filter(|c|c.volume.0>0).count(),
        "volume_weighted_bar_close":close_mean,"weighted_close_unavailable_reason":missing,
        "basis":"Close weighted by the supplied bar volume; rounded to the nearest 1e-8. Not transaction VWAP, a quote, or an observed execution.",
        "orders_executed":false,"provider_contacted":false
    }))
}
pub(crate) async fn observations(
    Json(req): Json<Request>,
) -> Result<Json<Value>, (StatusCode, &'static str)> {
    calculate(&req)
        .map(Json)
        .map_err(|s| (StatusCode::BAD_REQUEST, s))
}
pub(crate) async fn unavailable_execution() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(
            json!({"ok":false,"code":"execution_observations_unavailable",
        "message":"OHLCV does not establish venue quotes, fills, queue depth, fees, or transaction VWAP. No liquidity or execution is simulated by this production endpoint.",
        "observed_bar_alternative":"/api/v1/research/bar-benchmarks","orders_executed":false}),
        ),
    )
}
pub(crate) async fn unavailable_cube() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({"ok":false,"code":"experimental_cube_not_qualified",
        "message":"The experimental 3D model does not qualify as a production risk comparison. No result or winner was calculated. The separate 2D grid reports measurable in-sample, per-observation ratios only.",
        "in_sample_grid_alternative":"/api/v1/cluster/sweep"})),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Price, Quantity};
    fn bar(t: i64, c: i64, v: i64) -> Candle {
        Candle {
            timestamp_ns: t,
            open: Price(c),
            low: Price(c),
            high: Price(c),
            close: Price(c),
            volume: Quantity(v),
        }
    }
    #[test]
    fn exact_fixed_point_weighting_and_unknown_instrument() {
        let r = calculate(&Request {
            symbol: Some("x:Mx".into()),
            candles: vec![
                bar(1, 1_000_000_001, 100_000_000),
                bar(2, 2_000_000_000, 300_000_000),
            ],
        })
        .unwrap();
        assert_eq!(r["volume_weighted_bar_close"], "17.5");
        assert_eq!(r["first_open"], "10.00000001");
        assert_eq!(r["reported_volume_sum"], "4");
        assert_eq!(r["symbol"], "x:Mx");
        assert!(r["currency"].is_null());
        assert!(!r.as_object().unwrap().contains_key("sor_venues"));
    }
    #[test]
    fn never_replaces_missing_weight_or_rounds_before_weighting() {
        let get = |v: Vec<Candle>| {
            calculate(&Request {
                symbol: None,
                candles: v,
            })
        };
        let z = get(vec![bar(1, 1, 0)]).unwrap();
        assert_eq!(z["reported_volume_sum"], "0");
        assert!(z["volume_weighted_bar_close"].is_null());
        assert_eq!(z["weighted_close_unavailable_reason"], "no_positive_volume");
        let half = get(vec![bar(1, 1, 1), bar(2, 2, 1)]).unwrap();
        assert_eq!(half["volume_weighted_bar_close"], "0.00000002");
        assert!(get(vec![bar(1, 2, 1), bar(1, 2, 0)]).is_err());
        assert!(get(vec![bar(1, 2, -1)]).is_err());
        let overflow = get((0..6).map(|i| bar(i, i64::MAX, i64::MAX)).collect()).unwrap();
        assert_eq!(
            overflow["weighted_close_unavailable_reason"],
            "weighted_sum_out_of_range"
        );
        assert!(overflow["volume_weighted_bar_close"].is_null());
    }
}
