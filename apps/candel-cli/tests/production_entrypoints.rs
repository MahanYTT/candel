// Production entry-point tests. All rows and labels below are explicit deterministic fixtures.
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};
const EXE: &str = env!("CARGO_BIN_EXE_candel");
const DATA: &str = "Date,Open,High,Low,Close,Adj Close,Volume\n2024-01-03,12.00000001,14,11,13.12345678,2,100\n2024-01-02,10,12,9.5,11,1,80\n";
static TEMP: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "candel-cli-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, text).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run(args: &[&str]) -> Output {
    Command::new(EXE).args(args).output().unwrap()
}
fn success(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn failed(out: Output) {
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "no partial figures on error");
    assert!(!out.stderr.is_empty());
}
fn as_s(path: &Path) -> &str {
    path.to_str().unwrap()
}
#[test]
fn no_ticker_produces_a_quote_news_attestation_or_order() {
    for sub in [
        "inspect", "backtest", "alpha", "exec", "options", "macro", "fix", "lake",
    ] {
        failed(run(&[sub, "--symbol", "NASDAQ:NVDA", "--json"]));
    }
}
#[test]
fn csv_metadata_is_exact_and_never_treated_as_a_ticker_proof() {
    let dir = Fixture::new();
    let path = dir.file("not-a-verified-symbol.csv", DATA);
    let s = success(run(&[
        "inspect",
        "--csv",
        as_s(&path),
        "--symbol",
        "QA:ORIGINAL",
        "--json",
    ]));
    assert_eq!(s["source"], "local_csv");
    assert_eq!(s["symbol"], "QA:ORIGINAL");
    assert_eq!(s["symbol_verified"], false);
    assert_eq!(s["live"], false);
    assert!(s["currency"].is_null());
    assert_eq!(s["bars"], 2);
    assert_eq!(s["lowest_low"], "9.5");
    assert_eq!(s["highest_high"], "14");
    assert_eq!(s["last_close"], "13.12345678");
    assert_eq!(s["time_basis"], "exchange_session_date");
    assert_eq!(s["first_timestamp_ns"], "1704153600000000000");
    assert_eq!(s["last_timestamp_ns"], "1704240000000000000");
    let s = success(run(&["inspect", "--csv", as_s(&path), "--json"]));
    assert!(s["symbol"].is_null());
}
#[test]
fn epoch_units_remain_distinct_and_exact_for_a_historical_bar() {
    let dir = Fixture::new();
    for (unit, stamp) in [
        ("timestamp_s", "1700000000"),
        ("timestamp_ms", "1700000000000"),
        ("timestamp_us", "1700000000000000"),
        ("timestamp_ns", "1700000000000000000"),
    ] {
        let path = dir.file(
            "ticks.csv",
            &format!("{unit},open,high,low,close,volume\n{stamp},1,2.1,0.00000001,2,0\n"),
        );
        let s = success(run(&["inspect", "--csv", as_s(&path), "--json"]));
        assert_eq!(s["first_timestamp_ns"], "1700000000000000000");
        assert_eq!(s["lowest_low"], "0.00000001");
        assert_eq!(s["time_basis"], "unix_instant");
    }
}
#[test]
fn previous_browser_exports_keep_date_or_explicit_zone_semantics() {
    let dir = Fixture::new();
    let numeric = dir.file(
        "ambiguous.csv",
        "timestamp,open,high,low,close,volume\n1700000000,1,2,1,2,0\n",
    );
    failed(run(&["inspect", "--csv", as_s(&numeric), "--json"]));
    let prefix = "timestamp,open,high,low,close,volume\n";
    for (timestamp, basis, ns) in [
        ("2024-01-02", "exchange_session_date", "1704153600000000000"),
        (
            "2024-01-02T00:00:00.123Z",
            "unix_instant",
            "1704153600123000000",
        ),
        (
            "2024-01-02T01:00:00.123456789+01:00",
            "unix_instant",
            "1704153600123456789",
        ),
        (
            "1960-01-01T00:00:00Z",
            "unix_instant",
            "-315619200000000000",
        ),
    ] {
        let path = dir.file("prior-web.csv", &format!("{prefix}{timestamp},1,2,1,1,0\n"));
        let summary = success(run(&["inspect", "--csv", as_s(&path), "--json"]));
        assert_eq!(summary["time_basis"], basis);
        assert_eq!(summary["last_timestamp_ns"], ns);
    }
    for body in [
        "2024-01-02T00:00:00,1,2,1,1,1",
        "2024-01-02T00:00:00Z,1,2,1,1,",
        "2099-01-02T00:00:00Z,1,2,1,1,1",
        "2024-01-02T00:00:00Z,1,2,1,1,1\n1704153602000,1,2,1,1,1",
        "2024-01-02,1,2,1,1,1\n2024-01-03T00:00:00Z,1,2,1,1,1",
    ] {
        let path = dir.file("invalid-prior-web.csv", &format!("{prefix}{body}"));
        failed(run(&["inspect", "--csv", as_s(&path)]));
    }
}
#[test]
fn rejects_partial_invalid_or_ambiguous_data_instead_of_fill_or_guess() {
    let dir = Fixture::new();
    for text in [
        "timestamp_ms,open,high,low,close,volume\n1700000000000,1,2,1,1,0\n1700000000000,1,2,1,1,0",
        "timestamp_ms,open,high,low,close,volume\n9223372036854775807,1,2,1,1,0",
        "timestamp_s,open,high,low,close,volume\n1700000000,1,0.8,0.7,1,0",
        "timestamp_s,open,high,low,close,volume\n1700000000,1,1,1,1,NaN",
        "timestamp,open,high,low,close,volume\n300,1,1,1,1,0",
        "Date,Open,High,Low,Close,Volume\n2024-01-02,1,2,1,1,3\n2024-02-31,1,2,1,1,3",
        "Date,Open,High,Low,Close,Volume\n2024-01-02,1,2,1,1,-1",
        "Date,Open,High,Low,Close,Volume\n2024-01-02,0.000000001,2,0.000000001,1,3",
        "Date,Open,High,Low,Close,Volume\n2024-01-02,1,2,1,1,",
    ] {
        let p = dir.file("bad.csv", text);
        failed(run(&["inspect", "--csv", as_s(&p), "--json"]));
        failed(run(&["backtest", "--csv", as_s(&p)]));
    }
}
#[test]
fn strategy_uses_supplied_rows_and_discloses_assumptions() {
    let dir = Fixture::new();
    let mut csv = String::from("timestamp_s,open,high,low,close,volume\n");
    for i in 0..128 {
        let a = 99 + (i / 15) % 4;
        csv += &format!(
            "{},{a},130,85,{},33\n",
            1700000000 + i * 300,
            100 + (i % 29) - 10
        );
    }
    let p = dir.file("input.csv", &csv);
    let r = success(run(&[
        "backtest",
        "--csv",
        as_s(&p),
        "--capital",
        "1000",
        "--monte-carlo-runs",
        "0",
        "--json",
    ]));
    assert_eq!(r["mode"], "historical_strategy_simulation");
    assert_eq!(r["data"]["bars"], 128);
    assert_eq!(r["data"]["source"], "local_csv");
    assert!(r["data"]["symbol"].is_null());
    assert_eq!(r["strategy"], "built_in_ema_crossover");
    assert_eq!(r["assumptions"]["orders_sent"], false);
    assert_eq!(r["metrics"]["initial_equity"], 1000.0);
    assert!(r["metrics"]["annualized_sharpe"].is_null());
    let annual = success(run(&[
        "backtest",
        "--csv",
        as_s(&p),
        "--periods-per-year",
        "4",
        "--json",
    ]));
    assert_eq!(annual["assumptions"]["periods_per_year"], 4.0);
    if let Some(sr) = annual["metrics"]["sharpe_per_observation"].as_f64() {
        assert!((annual["metrics"]["annualized_sharpe"].as_f64().unwrap() - sr * 2.).abs() < 1e-8);
    }
    failed(run(&[
        "backtest",
        "--csv",
        as_s(&p),
        "--periods-per-year",
        "0",
        "--json",
    ]));
    failed(run(&[
        "backtest",
        "--csv",
        as_s(&p),
        "--monte-carlo-runs",
        "1001",
        "--json",
    ]));
    let flat = dir.file(
        "flat.csv",
        "Date,Open,High,Low,Close,Volume\n2024-01-02,10,10,10,10,0\n2024-01-03,10,10,10,10,0\n",
    );
    let empty = success(run(&["backtest", "--csv", as_s(&flat), "--json"]));
    assert_eq!(empty["metrics"]["closed_trades"], 0);
    assert_eq!(empty["metrics"]["net_profit"], 0.);
    for metric in [
        "profit_factor",
        "win_rate_pct",
        "annualized_sharpe",
        "sharpe_per_observation",
    ] {
        assert!(empty["metrics"][metric].is_null());
    }
    assert!(empty["trade_bootstrap"].is_null());

    assert!(r["metrics"]["final_equity"].is_number());
    assert!(r["trade_bootstrap"].is_null());
    for (flag, value) in [
        ("--capital", "NaN"),
        ("--capital", "-1"),
        ("--monte-carlo-runs", "1001"),
    ] {
        failed(run(&["backtest", "--csv", as_s(&p), flag, value, "--json"]));
    }
}
#[test]
fn mcp_accepts_inline_data_only_and_reports_absence_per_request() {
    let calls = [
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":10,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"candel_inspect_bars","arguments":{"csv":DATA}}}),
        json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"candel_backtest_strategy","arguments":{"symbol":"NASDAQ:NVDA"}}}),
        json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"candel_inspect_bars","arguments":{"path":"private.csv"}}}),
        json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"candel_fix44_prop_cro","arguments":{}}}),
        json!({"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"candel_backtest_strategy","arguments":{"csv":DATA,"monte_carlo_runs":0}}}),
        json!({"jsonrpc":"2.0","id":16,"method":"ping"}),
    ];
    let mut child = Command::new(EXE)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for c in calls {
        writeln!(stdin, "{c}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines = String::from_utf8(out.stdout).unwrap();
    let v: Vec<Value> = lines
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(v.len(), 7, "notifications emit no reply");
    assert_eq!(v[0]["result"]["tools"].as_array().unwrap().len(), 2);
    assert_eq!(
        v[0]["result"]["tools"][0]["inputSchema"]["required"],
        json!(["csv"])
    );
    let payload = |i: usize| {
        serde_json::from_str::<Value>(v[i]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    };
    assert_eq!(payload(1)["last_close"], "13.12345678");
    assert_eq!(payload(1)["source"], "inline_csv");
    assert_eq!(v[2]["result"]["isError"], true);
    assert_eq!(v[3]["result"]["isError"], true);
    assert_eq!(v[4]["error"]["code"], -32602);
    assert_eq!(payload(5)["mode"], "historical_strategy_simulation");
    assert_eq!(payload(5)["data"]["source"], "inline_csv");
    assert_eq!(v[6]["id"], 16);
}
#[test]
fn wasm_scaffolding_does_not_replace_an_existing_project() {
    let dir = Fixture::new();
    let original = dir.file("Cargo.toml", "do not overwrite");
    failed(run(&[
        "wasm",
        "init",
        "example",
        "--dir",
        as_s(&dir.0),
        "--json",
    ]));
    assert_eq!(fs::read_to_string(original).unwrap(), "do not overwrite");
    assert!(!dir.0.join("src").exists());
    let target = dir.0.join("brand-new-project");
    let r = success(run(&[
        "wasm",
        "init",
        "example",
        "--dir",
        as_s(&target),
        "--json",
    ]));
    assert_eq!(r["crate_name"], "example");
    assert!(target.join("src/lib.rs").is_file());
    failed(run(&["wasm", "verify", "--builtin", "--bars", "10001"]));
    let v = success(run(&[
        "wasm",
        "verify",
        "--builtin",
        "--bars",
        "4",
        "--json",
    ]));
    assert_eq!(v["input"], "synthetic_plugin_test_vectors_only");
    assert_eq!(v["verification"]["all_verified"], true);
}
