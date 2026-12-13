# Candel (`candel.app`) — v1.4.0

**Commercial-grade, open-source Rust charting, L2 orderflow & AI trading terminal with 100% Human–AI tool parity.**

Candel combines a ~5 MB frameless native OS desktop shell (`tao` + `wry` backed by an in-process Rust engine), institutional multi-asset charting (**US/Global Stocks, ETFs, and Crypto**), **L2 Orderbook DOM Execution Ladder**, **Bid×Ask Footprint Clusters & Cumulative Volume Delta (`CVD`)**, **CME TPO Market Profile (`A`–`Z`)**, **Resting Liquidity Heatmaps**, **Pine Script v5 Transpiler**, a **Zero-Ambient-Authority `.wasm` Plugin Sandbox**, **Live Paper Trading with draggable brackets**, and a **Multimodal Vision AI Copilot & 4-Agent Market Council**.

## Download Native Installers (`v1.4.0`)

- **Windows (x86_64 Setup `.exe`):** [`Candel-Setup-windows-x86_64.exe`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-Setup-windows-x86_64.exe)
- **macOS (Apple Silicon `.dmg`):** [`Candel-macos-aarch64.dmg`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-macos-aarch64.dmg)
- **Linux (Portable `.AppImage` / Debian `.deb`):** [`Candel-linux-x86_64.AppImage`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-x86_64.AppImage) · [`Candel-linux-amd64.deb`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-amd64.deb)
- **Headless Server / ARM64 (`candel-daemon`):** [`candel-daemon-v1.4.0-linux-aarch64.tar.gz`](https://github.com/MahanYTT/candel/releases/latest)

All desktop packages verify releases against `SHA256SUMS.txt` through the built-in self-updater.

## Key Capabilities in `v1.4.0`

- **L2 Orderflow, Footprints, CME TPO & Resting Liquidity Heatmaps (`candel-orderflow`):**
  - Sequence-verified L2 Orderbook reconstruction (Binance Spot L2, Coinbase Exchange L2, and candle-calibrated microstructure synthesis), whale wall & liquidity-pull velocity detection, and a 1-click **DOM Execution Ladder** (click Bid rung = Buy Limit, click Ask rung = Sell Limit).
  - **Bid×Ask Footprint (`>= 300%` Stacked Diagonal Imbalances + `CVD`)**, **CME 30-Minute Lettered TPO Market Profile** (`A`–`Z`, Initial Balance `IBH`/`IBL`, Single Prints, Poor Highs/Lows, extended **Naked POC** rays), **Visible-Range & Fixed-Range Volume Profile (`VPVR`/`FRVP`)**, and **Bookmap-style Thermal Liquidity Heatmaps**.
- **Complete Geometry, Harmonics, Elliott Waves & Expression Alerts (`candel-compute`):**
  - Interactive multi-anchor **Andrews / Schiff / Modified Schiff Pitchforks**, **3-Point Trend-Based Fib Extensions**, **Fib Time Zones & Speed Fans**, **Gann Boxes & Fans (`1×8..8×1`)**, auto-classified **`XABCD` Harmonics** (`Gartley`, `Bat`, `Butterfly`, `Crab`, `Shark`), and rule-validated **`(0)–(5)` Elliott Impulse Waves** — all persisted per symbol on disk (`workspace_v1.json`) across `1×1` / `2×1` / `2×2` synced split grids.
  - **Multi-Condition Expression & Drawing-Intersection Alerts** (*"Trigger when price crosses Trendline/Pitchfork #ID AND RSI(14) < 35"*) with async Discord / Telegram / trading-bot HTTP webhooks.
- **Pine Script v5 Transpiler & Pure-Rust `.wasm` Plugin Host (`candel-script`, `candel-wasm`):**
  - Paste TradingView `//@version=5` `indicator()` or `strategy()` scripts and transpile directly into Candel Script + 500-run Monte Carlo Strategy Tester.
  - Pure-Rust `\0asm` binary VM with deterministic per-bar CPU instruction fuel caps and zero filesystem/network ambient authority, pre-seeded with `kalman_adaptive_trend.wasm`, `ehlers_supersmoother.wasm`, and `orderflow_delta_z.wasm` plus 1-click folder hot-reload and custom `.wasm` binary installation.
- **Live Paper Trading Desk & Multimodal Vision AI (`Ctrl+J`):**
  - Market & Limit paper broker with Risk-% sizing, draggable on-chart Entry/TP/SL/Limit lines, AI Trade Coach, live HTML5 Canvas PNG Vision snapshots, 4-Agent Market Council, and 1-click `/v1/models` auto-discovery across OpenAI, Anthropic, Gemini, OpenRouter, Ollama, and custom `vLLM` / `llama.cpp` endpoints.

## Workspace Layout

```text
candel/
├── crates/
│   ├── candel-core/       # 1e-8 fixed-point types, full drawing catalog, unified ChartCommand bus
│   ├── candel-compute/    # O(1) indicators, Pitchfork/Harmonic/Elliott geometry, AVWAP, VPVR/FRVP
│   ├── candel-orderflow/  # Sequence-verified L2 book, DOM ladder, Footprint clusters, CME TPO, heatmaps
│   ├── candel-feed/       # Multi-asset MarketRouter (Yahoo Finance Stocks/ETFs + Binance/Coinbase Crypto)
│   ├── candel-store/      # Binary local candle cache, tick aggregator & gap detection
│   ├── candel-ai/         # BYOK + vLLM/Ollama gateway, /v1/models discovery, Copilot, 4-Agent Council, Strategy Lab
│   ├── candel-script/     # Fuel-sandboxed DSL + TradingView Pine Script v5 transpiler
│   ├── candel-wasm/       # Pure-Rust fuel-metered WebAssembly (.wasm) VM & hot-reloadable plugin host
│   ├── candel-backtest/   # Zero-lookahead backtester, 500-run Monte Carlo & BarReplaySession
│   └── candel-render/     # Instanced wgpu renderer & camera math
├── apps/
│   ├── candel-desktop/    # Frameless native desktop terminal (tao + wry + in-process axum engine + paper broker)
│   ├── candel-daemon/     # Ultra-lean x86_64 / ARM64 headless API, WebSocket fan-out & MCP server
│   └── candel-site/       # candel.app landing page & interactive preview
└── packaging/windows/     # Inno Setup native Windows installer configuration
```

## Build from Source

```bash
# Run full workspace unit tests & strict clippy lint gate
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# Launch native desktop terminal
cargo run --release -p candel-desktop

# Launch headless API + MCP server daemon (default 127.0.0.1:8787)
cargo run --release -p candel-daemon
```

## Roadmap

See [ROADMAP.md](./ROADMAP.md) for shipped `v1.0`–`v1.4` milestones and upcoming **Phases 3–6 (`v1.5` → `v3.0`)**.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT.
