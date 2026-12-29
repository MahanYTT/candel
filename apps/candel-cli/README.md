# Candel CLI

`candel` is a local tool. It does not look up a ticker, fabricate a quote, place orders, verify a hardware device, or contact a broker. Use the native desktop for supported market-provider lookups.

## Inspect data

```sh
candel inspect --csv daily.csv --symbol AAPL --json
candel backtest --csv daily.csv --script strategy.cndl --json
```

Supply UTF-8 OHLCV, up to 8 MiB / 50,000 rows. Daily files use `Date,Open,High,Low,Close,Volume` or `Date,Open,High,Low,Close,Adj Close,Volume`. They preserve raw close and use a day as a session key, not an exchange-open timestamp. Timestamped files start with `timestamp_s`, `timestamp_ms`, `timestamp_us` or `timestamp_ns`, followed by `open,high,low,close,volume`. A legacy browser `timestamp` header also accepts date-only session rows or RFC3339 instants with explicit UTC offsets. Do not mix formats in one file. Missing volume remains unknown in the browser; this CLI and the native Candle require observed volume and reject such rows rather than replacing it with zero. Unlabelled numeric timestamps are rejected: digit count alone cannot distinguish the unit of a historical observation. Use an explicit unit header for all numeric timestamps. Duplicate timestamps or invalid bars stop the whole import. No result rows are filled in. Exact OHLC extrema, final close and nanosecond timestamps in inspect results are JSON strings.

`--symbol` is an optional unverified user label. The source file does not establish currency, feed latency, trading venue, identity, or completeness. Without a script, backtest simulates the built-in EMA crossover on the supplied data. See the JSON's fee, spread, slippage and size assumptions. No actual order or instrument holding is created. Return ratios are per observation. Annualized Sharpe, Sortino and Calmar are null unless you set an appropriate positive `--periods-per-year`; no daily stock calendar is assumed. Undefined ratios and zero-trade rates remain null. Simulated fees are charged on actual traded notionals. Trade bootstrap uses each closed trade’s measured change relative to account equity, not a fully-invested stock return. If no trades close, the bootstrap result is null, not a forecast. Pine input is a supported subset; unsupported translations return an error.

## Stdio MCP

Run `candel mcp`. The two normal tools, `candel_inspect_bars` and `candel_backtest_strategy`, take an inline `csv` string plus an optional `symbol` label. The second can also take inline `script` or `pine_v5`, `initial_capital`, `monte_carlo_runs` and optional `periods_per_year`. No local file path, URL, credential, trading instruction or live lookup is accepted. Output is one JSON-RPC response line per request; notifications produce no output.

## Indicators and research

`candel wasm init <name>` creates a new, empty project. `candel wasm verify <file.wasm>` and `--builtin` check plugin behavior against explicitly synthetic test vectors. A pass is not certification of plugin security, prediction accuracy or market results.

The former seven synthetic quant scenarios are excluded from the normal executable and stdio server. Developers can build the separate research binary with `cargo build -p candel-cli --features simulation-lab --bin candel-simulation-lab` and invoke it with `--synthetic`. Only `SIM:` labels are accepted. Generated figures and hardware/venue outputs represent a local exercise, never real data or confirmations. Do not distribute that lab binary as Candel.
