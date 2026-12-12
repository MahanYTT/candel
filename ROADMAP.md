# Candel (`candel.app`) — Master Engineering Roadmap

## v0.1 — Core Foundation, Unified Command Bus & GPU Canvas *(Current)*
- Multi-crate Cargo workspace (`candel-core`, `candel-render`, `candel-desktop`, `candel-daemon`).
- Fixed-point `Price` / `Quantity` types (zero float rounding bugs) and canonical OHLCV/Tick/L2 types.
- Unified `ChartCommand` event-sourced bus with 100% Human–AI tool parity, actor/layer tagging, and atomic undo/redo.
- `wgpu` instanced candlestick renderer + WGSL shaders + camera-relative viewport culling.
- Ultra-lean `candel-daemon` skeleton for Raspberry Pi 5 (`systemd` cgroup limits + Nginx/Caddy configs).
- `candel.app` GitHub Pages landing site + GitHub Actions CI.

## v0.2 — Live Market Feeds & Local Storage
- `candel-feed`: async `DataFeed` trait with Binance, Coinbase, and Yahoo/Polygon adapters.
- `candel-store`: real-time tick-to-bar aggregation (`1s`–`1M`) + local Arrow/Parquet cache with gap backfill.
- Shared upstream WebSocket fan-out in `candel-daemon` on Raspberry Pi 5.

## v0.3 — Full Charting Parity & Complete Drawing Engine
- `candel-compute`: incremental O(1) DAG indicator engine (35+ indicators).
- Full TradingView-grade drawing catalog routed through `ChartCommand`: Trendlines, Channels, Pitchforks, Fibs, Gann, Shapes, Annotations, Harmonics, Elliott Waves, Cycles, Long/Short R:R tools, Anchored VWAP.
- All chart types (Heikin Ashi, Renko, Kagi, Line Break, Point & Figure, Range/Tick Bars), Magnet Mode, Object Tree, Timeframe Visibility Rules, and Multi-Pane Synced Grids.

## v0.4 — AI Core v1: Chart-Native Copilot & Autonomous Drawing
- `candel-ai`: provider-agnostic BYOK API gateway (OpenAI, Anthropic, Gemini, OpenRouter, Ollama/vLLM) with OS keychain storage.
- Dual-modal context serializer (exact OHLCV/indicator JSON + live `wgpu` framebuffer snapshot).
- Auto-exported `ChartCommand` JSON schemas so AI agents draw directly onto toggleable AI layers (`AI: Structure`, `AI: Liquidity`, `AI: Scenarios`).

## v0.5 — Scripting Sandbox, Bar Replay & Deterministic Backtester
- `candel-script`: `wasmtime` WASM sandbox + Pine-inspired DSL with CPU fuel and memory caps.
- Bar Replay (bar-by-bar & tick-by-tick) with simulated trades and blind AI critiques.
- `candel-backtest`: realistic slippage/spread/fee fills, Monte Carlo, and performance tear sheets.

## v0.6 — AI Core v2: Multi-Agent Market Council, Strategy Lab & MCP
- Parallel specialist API council (Technical Structure, Orderflow, Macro/News, Devil's Advocate/Risk).
- Self-evolving AI Strategy Lab (generate -> compile -> backtest -> walk-forward overfitting check -> refine).
- 24/7 Semantic Market Scanners & visual chart-snapshot alerts in `candel-daemon`.
- Built-in MCP Server for external AI agents and bots.

## v0.7 — Institutional Orderflow, Depth & Microstructure
- L2/L3 orderbook delta reconstruction, Volume Profile (VPVR/FRVP/SVP), Market Profile (TPO), Footprint / Bid-Ask Imbalance, CVD, DOM Ladder, and GPU Liquidity Heatmaps.

## v0.8 — Execution, Paper Trading, Risk Guardrails & AI Trade Coach
- `candel-broker`: paper engine + live connectors (crypto + Alpaca/IBKR), visual drag-on-chart SL/TP orders, hard-coded Rust risk guardrails (kill switch, daily drawdown lock), and AI Trade Journal & Behavioral Coach.

## v0.9 — Full WebGPU Terminal (`candel.app/app`), Community Hub & Hardening
- Browser WASM/WebGPU terminal deployed on GitHub Pages.
- Community Hub (`hub.candel.app`) hosted on RPi 5 for WASM indicators, strategies, and AI presets.
- 24h 100k ticks/sec soak tests, fuzzing, and signed cross-platform installers.

## v1.0 — Commercial-Grade Open-Source GA
- Stable `v1` public SDKs (`DataFeed`, `Indicator`, `BrokerAdapter`, `ChartCommand`, MCP schema) and benchmark suite.

## v1.5–v2.0 — Scale & Ecosystem
- SEC/earnings/macro/on-chain intelligence fusion, distributed backtest workers, and mobile companion viewer.
