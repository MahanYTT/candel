// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// Stdio only. Tools accept data, not a local path, URL, credential, or order.
use crate::{analysis, dataset};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};

const MAX_FRAME: usize = dataset::MAX_CSV * 2 + dataset::MAX_SCRIPT * 2 + 4096;
const INSPECT: &str = "candel_inspect_bars";
const BACKTEST: &str = "candel_backtest_strategy";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inspect {
    csv: String,
    symbol: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Backtest {
    csv: String,
    symbol: Option<String>,
    script: Option<String>,
    pine_v5: Option<String>,
    initial_capital: Option<f64>,
    monte_carlo_runs: Option<usize>,
    periods_per_year: Option<f64>,
}
fn schema(test: bool) -> Value {
    let mut fields = json!({
        "csv":{"type":"string","maxLength":dataset::MAX_CSV,"description":"Inline UTF-8 OHLCV CSV containing the complete bars; not a path or URL."},
        "symbol":{"type":"string","minLength":1,"maxLength":128,"description":"Optional unverified display label. No quote lookup."}
    });
    if test {
        fields["script"] = json!({"type":"string","minLength":1,"maxLength":dataset::MAX_SCRIPT,"description":"Candel Script source. Mutually exclusive with pine_v5."});
        fields["pine_v5"] = json!({"type":"string","minLength":1,"maxLength":dataset::MAX_SCRIPT,"description":"Supported Pine v5 subset. Mutually exclusive with script."});
        fields["initial_capital"] =
            json!({"type":"number","exclusiveMinimum":0,"maximum":1e15,"default":10000.0});
        fields["periods_per_year"] = json!({"type":"number","minimum":1,"maximum":31557600,"description":"Explicit observation frequency for annualizing; omitted by default."});
        fields["monte_carlo_runs"] =
            json!({"type":"integer","minimum":0,"maximum":1000,"default":500});
    }
    json!({"type":"object","required":["csv"],"properties":fields,"additionalProperties":false})
}
fn call(tool: &str, args: Value) -> Result<Value, String> {
    match tool {
        INSPECT => {
            let a: Inspect = serde_json::from_value(args)
                .map_err(|e| format!("Invalid inspect arguments: {e}."))?;
            let d = dataset::parse(&a.csv)?;
            Ok(json!(d.summary(
                "inline_csv",
                dataset::label(a.symbol.as_deref())?
            )))
        }
        BACKTEST => {
            let a: Backtest = serde_json::from_value(args)
                .map_err(|e| format!("Invalid backtest arguments: {e}."))?;
            let d = dataset::parse(&a.csv)?;
            analysis::backtest(
                &d,
                "inline_csv",
                dataset::label(a.symbol.as_deref())?,
                a.script.as_deref(),
                a.pine_v5.as_deref(),
                analysis::Assumptions {
                    capital: a.initial_capital.unwrap_or(10000.0),
                    runs: a.monte_carlo_runs.unwrap_or(500),
                    periods_per_year: a.periods_per_year,
                },
            )
        }
        _ => Err("Unknown tool.".into()),
    }
}
fn err(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn line(data: &[u8]) -> Option<Value> {
    let v: Value = match serde_json::from_slice(data) {
        Ok(v) => v,
        Err(_) => return Some(err(&Value::Null, -32700, "Invalid JSON.")),
    };
    if v.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || v.get("method").and_then(Value::as_str).is_none()
    {
        return Some(err(
            &Value::Null,
            -32600,
            "Expected JSON-RPC 2.0 request and method.",
        ));
    }
    let id = v.get("id")?; // valid notification
    if !id.is_string() && !id.is_number() && !id.is_null() {
        return Some(err(&Value::Null, -32600, "Invalid JSON-RPC id."));
    }
    let result = match v["method"].as_str().unwrap() {
        "initialize" => {
            json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"candel-mcp","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":[
            {"name":INSPECT,"description":"Inspect supplied bars and unverified labels without querying a provider.","inputSchema":schema(false)},
            {"name":BACKTEST,"description":"Simulate a historical strategy on supplied OHLCV rows. No orders or external data.","inputSchema":schema(true)}]}),
        "tools/call" => {
            let Some(name) = v["params"]["name"].as_str() else {
                return Some(err(id, -32602, "Missing tool name."));
            };
            if !matches!(name, INSPECT | BACKTEST) {
                return Some(err(id, -32602, "Unknown or unsupported production tool."));
            }
            match call(name, v["params"]["arguments"].clone()) {
                Ok(data) => {
                    json!({"isError":false,"content":[{"type":"text","text":data.to_string()}]})
                }
                Err(message) => {
                    json!({"isError":true,"content":[{"type":"text","text":json!({"error":message}).to_string()}]})
                }
            }
        }
        _ => return Some(err(id, -32601, "Method not found.")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub(crate) fn serve(mut reader: impl BufRead, mut writer: impl Write) -> Result<(), String> {
    let err_io = |e: std::io::Error| e.to_string();
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let size = reader
            .by_ref()
            .take(MAX_FRAME as u64 + 1)
            .read_until(b'\n', &mut buffer)
            .map_err(err_io)?;
        if size == 0 {
            return Ok(());
        }
        let reply = if size > MAX_FRAME {
            if buffer.last() != Some(&b'\n') {
                reader.skip_until(b'\n').map_err(err_io)?;
            }
            Some(err(&Value::Null, -32600, "Message too large."))
        } else if buffer.iter().all(u8::is_ascii_whitespace) {
            None
        } else {
            line(&buffer)
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut writer, &reply).map_err(|e| e.to_string())?;
            writer
                .write_all(b"\n")
                .and_then(|_| writer.flush())
                .map_err(err_io)?;
        }
    }
}
