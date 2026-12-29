// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// The normal binary never uses the optional research fixture runner.
mod analysis;
mod dataset;
mod mcp;
mod wasm_sdk;

use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const VERSION: &str = concat!("candel ", env!("CARGO_PKG_VERSION"));
const HELP: &str = "\
Candel | local market-data inspection and historical simulation

  candel inspect --csv <file> [--symbol <label>] [--json]
  candel backtest --csv <file> [--symbol <label>] [--script <file> | --pine <file>]
                  [--capital <amount>] [--monte-carlo-runs <0..1000>] [--periods-per-year <frequency>] [--json]
  candel mcp
  candel wasm init <name> [--dir <new-directory>] [--json]
  candel wasm verify <file.wasm> | --builtin [--bars <1..10000>] [--fuel <1..1000000>] [--json]
  candel --version

CSV: Date,Open,High,Low,Close,[Adj Close,]Volume or timestamp_ms,open,high,low,close,volume.
Date rows use the raw close. Prices, symbol and currency are not independently verified.
A ticker alone cannot provide history. Backtesting never places orders. Without a script
it uses the documented built-in EMA crossover. The MCP tools take inline CSV and cannot
read local files. WASM verification uses explicitly synthetic test inputs, not market prices.";

struct Flags {
    values: BTreeMap<String, String>,
    switches: BTreeSet<String>,
    positional: Vec<String>,
}
impl Flags {
    fn parse(args: &[String], values: &[&str], switches: &[&str]) -> Result<Self, String> {
        let mut f = Self {
            values: Default::default(),
            switches: Default::default(),
            positional: vec![],
        };
        let mut args = args.iter();
        while let Some(token) = args.next() {
            if !token.starts_with('-') {
                f.positional.push(token.clone());
                continue;
            }
            let (k, inline) = token
                .split_once('=')
                .map_or((token.as_str(), None), |(k, v)| (k, Some(v)));
            if switches.contains(&k) {
                if inline.is_some() || !f.switches.insert(k.to_owned()) {
                    return Err(format!("Invalid or repeated switch {k}."));
                }
            } else if values.contains(&k) {
                let v = match inline {
                    Some(v) => v,
                    None => args
                        .next()
                        .filter(|v| !v.starts_with("--"))
                        .map(String::as_str)
                        .ok_or_else(|| format!("{k} needs a value."))?,
                };
                if v.is_empty() || f.values.insert(k.to_owned(), v.to_owned()).is_some() {
                    return Err(format!("Empty or repeated {k}."));
                }
            } else {
                return Err(format!("Unknown flag {k}."));
            }
        }
        Ok(f)
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str)
    }
    fn number<T: std::str::FromStr>(&self, k: &str, default: T) -> Result<T, String> {
        self.get(k).map_or(Ok(default), |v| {
            v.parse().map_err(|_| format!("Invalid value for {k}."))
        })
    }
    fn exact_positionals(&self, n: usize) -> Result<(), String> {
        if self.positional.len() == n {
            Ok(())
        } else {
            Err("Wrong number of positional arguments. Use candel --help.".into())
        }
    }
}

fn display(
    value: Value,
    summary: impl FnOnce(&Value) -> String,
    as_json: bool,
) -> Result<String, String> {
    if as_json {
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
    } else {
        Ok(summary(&value))
    }
}

fn execute(args: &[String]) -> Result<String, String> {
    let Some(command) = args.first().map(String::as_str) else {
        return Ok(HELP.into());
    };
    if matches!(command, "-h" | "--help" | "help") && args.len() == 1 {
        return Ok(HELP.into());
    }
    if matches!(command, "-V" | "--version" | "version") && args.len() == 1 {
        return Ok(VERSION.into());
    }
    match command {
        "mcp" if args.len()==1 => {mcp::serve(std::io::stdin().lock(), std::io::stdout().lock())?; Ok(String::new())}
        "inspect" | "backtest" => {
            if args.len()==2 && matches!(args[1].as_str(),"--help"|"-h") {return Ok(HELP.into());}
            let mut allowed=vec!["--csv", "--symbol"];
            if command=="backtest" {allowed.extend(["--script","--pine","--capital","--monte-carlo-runs","--periods-per-year"]);}
            let f=Flags::parse(&args[1..],&allowed,&["--json"])?;
            f.exact_positionals(0)?;
            let path=f.get("--csv").ok_or("Supply --csv <file>. Candel does not generate market history for a ticker.")?;
            let label=dataset::label(f.get("--symbol"))?;
            let data=dataset::parse(&dataset::read_text(Path::new(path), dataset::MAX_CSV)?)?;
            let as_json=f.switches.contains("--json");
            if command=="inspect" {
                display(json!(data.summary("local_csv", label)),|v|format!(
                    "Local CSV: {} bars | {} | Last close {} | Range {} to {}.\nSymbol and currency are unverified. Not a live quote.",
                    v["bars"],data.time_basis,v["last_close"].as_str().unwrap(),v["lowest_low"].as_str().unwrap(),v["highest_high"].as_str().unwrap()
                ),as_json)
            } else {
                if f.get("--script").is_some() && f.get("--pine").is_some() { return Err("Supply Candel Script or Pine v5, not both.".into()); }
                let s=f.get("--script").map(|p|dataset::read_text(Path::new(p), dataset::MAX_SCRIPT)).transpose()?;
                let p=f.get("--pine").map(|p|dataset::read_text(Path::new(p), dataset::MAX_SCRIPT)).transpose()?;
                let value=analysis::backtest(&data,"local_csv",label,s.as_deref(),p.as_deref(),
                    analysis::Assumptions{capital:f.number("--capital",10000.0)?,runs:f.number("--monte-carlo-runs",500)?,periods_per_year:f.get("--periods-per-year").map(|v|v.parse::<f64>().map_err(|_|"Invalid --periods-per-year".to_owned())).transpose()?})?;
                display(value,|v|format!(
                    "Historical simulation on {} local CSV bars; strategy: {}.\n{} closed trades | Return {:.2}% | Maximum drawdown {:.2}%.\nNo orders placed. Inputs and currency are unverified.",
                    v["data"]["bars"],v["strategy"].as_str().unwrap(),v["metrics"]["closed_trades"],
                    v["metrics"]["total_return_pct"].as_f64().unwrap_or_default(),
                    v["metrics"]["max_drawdown_pct"].as_f64().unwrap_or_default()),as_json)
            }
        }
        "wasm" => {
            let action=args.get(1).map(String::as_str).unwrap_or("--help");
            if matches!(action,"-h"|"--help"){return Ok(HELP.into());}
            match action {
                "init" => {
                    let f=Flags::parse(&args[2..],&["--dir"],&["--json"])?; f.exact_positionals(1)?;
                    let out=wasm_sdk::scaffold_wasm_plugin(&f.positional[0], f.get("--dir").map(Path::new))?;
                    if f.switches.contains("--json") {serde_json::to_string_pretty(&out).map_err(|e|e.to_string())}
                    else {Ok(wasm_sdk::format_wasm_init_text(&out))}
                }
                "verify" => {
                    let f=Flags::parse(&args[2..],&["--bars","--fuel"],&["--json","--builtin"])?;
                    let builtin=f.switches.contains("--builtin"); f.exact_positionals(if builtin{0}else{1})?;
                    let bars=f.number("--bars",wasm_sdk::DEFAULT_VERIFY_BARS)?;
                    let fuel=f.number("--fuel",wasm_sdk::DEFAULT_FUEL_LIMIT_PER_BAR)?;
                    let out=wasm_sdk::verify_wasm_target(f.positional.first().map(Path::new),builtin,bars,fuel)?;
                    if !out.all_verified {return Err("Plugin failed the bounded verification checks.".into());}
                    if f.switches.contains("--json") {
                        Ok(json!({"input":"synthetic_plugin_test_vectors_only","verification":out}).to_string())
                    } else {Ok(wasm_sdk::format_wasm_verify_text(&out))}
                }
                _ => Err("Unknown WASM subcommand. Use candel --help.".into())
            }
        }
        "alpha"|"exec"|"fix"|"options"|"macro"|"lake" => Err(format!("{command} was a generated research scenario, not an available market feed or execution service. Use inspect or backtest with --csv.")),
        _ => Err("Unknown command or arguments. Use candel --help.".into())
    }
}
fn main() {
    let args = std::env::args_os()
        .skip(1)
        .map(|a| {
            a.into_string()
                .map_err(|_| "Arguments must be valid Unicode.".to_string())
        })
        .collect::<Result<Vec<_>, _>>();
    match args.and_then(|a| execute(&a)) {
        Ok(s) if !s.is_empty() => println!("{s}"),
        Ok(_) => (),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    }
}
