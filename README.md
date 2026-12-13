# Candel (`candel.app`) — v1.0.0

**Commercial-grade, open-source Rust charting & AI trading terminal with 100% Human–AI tool parity.**

Candel combines a ~4.8 MB frameless native OS desktop shell (`tao` + `wry` backed by an in-process Rust engine), institutional multi-asset charting (**US/Global Stocks, ETFs, and Crypto**), **Visible Range & Fixed-Range Volume Profile (VPVR / FRVP)**, **Click-to-Anchor VWAP**, **Live Paper Trading with draggable on-chart brackets**, deterministic **500-path Monte Carlo backtesting**, and a **Multimodal Vision AI Copilot & 4-Agent Market Council** that plots directly onto an undoable `ChartCommand` bus.

## Download Native Installers (`v1.0.0`)

- **Windows (x86_64 Setup `.exe`):** [`Candel-Setup-windows-x86_64.exe`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-Setup-windows-x86_64.exe)
- **macOS (Apple Silicon `.dmg`):** [`Candel-macos-aarch64.dmg`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-macos-aarch64.dmg)
- **Linux (Portable `.AppImage` / Debian `.deb`):** [`Candel-linux-x86_64.AppImage`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-x86_64.AppImage) · [`Candel-linux-amd64.deb`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-amd64.deb)
- **Headless Server / Raspberry Pi 5 (`candel-daemon`):** [`candel-daemon-v1.0.0-linux-aarch64.tar.gz`](https://github.com/MahanYTT/candel/releases/latest)

All desktop packages verify releases against `SHA256SUMS.txt` through the built-in self-updater.

## Key Capabilities in `v1.0.0`

- **TradingView-Grade Charting & Multi-Chart Grid (`1×1`, `2×1`, `2×2`):**
  - 9 chart styles (`Candles`, `Hollow Candles`, `Bars OHLC`, `Heikin Ashi`, `Line`, `Step Line`, `Area`, `Baseline`, `Renko`), `%` / `log` / `auto` price scales, Y-axis & X-axis drag-to-scale, free 2D pan, live bar-close countdown timer, and synced multi-timeframe split grids.
  - Full interactive drawing suite with circular anchor handles, handle-draggable Long/Short Position R:R boxes, `Shift+Drag` Measure ruler, **Click-to-Anchor VWAP (`AVWAP`)**, **Fixed-Range Volume Profile (`FRVP`)**, **VPVR** (POC & 70% Value Area), **Object Tree**, and atomic `Ctrl+Z` / `Ctrl+Y` Undo/Redo persisted per symbol on disk (`workspace_v1.json`).
- **Live Paper Trading Desk & AI Trade Coach:**
  - Market & Limit orders with automatic account Risk-% sizing (`1.0%` risk normalized to stop distance), **draggable on-chart Stop-Loss, Take-Profit, and Working Limit lines**, live tick fill matching, R-multiple journal, and 1-click **AI Trade Coach** execution critique.
- **Multimodal Vision AI (`Ctrl+J`) & 1-Click `/v1/models` Discovery:**
  - Built-in offline Rust Quantitative Structure Engine out-of-the-box (zero API key required), plus BYOK support for **OpenAI**, **Anthropic**, **Google Gemini**, **OpenRouter**, **Ollama (`:11434`)**, and **any OpenAI-compatible server (`vLLM`, `llama.cpp`, LM Studio, local proxies on `:8000/v1`)** with automatic `/v1/models` model detection and live Canvas PNG Vision snapshots.
  - Parallel **4-Agent Market Council** (`Technical Structure`, `Orderflow & Liquidity`, `Macro Volatility`, `Devil's Advocate`) and **70/30 Walk-Forward AI Strategy Lab**.
- **Sandboxed Scripting, Strategy Tester & Zero-Lookahead Bar Replay:**
  - Fuel-metered `candel-script` DSL (`ema`, `sma`, `rsi`, `highest`, `lowest`, `crossover`, `crossunder`, `plot`, `signal_long`, `signal_short`), next-bar-open execution with fee/slippage/spread modeling, 500-run Monte Carlo tear sheets, and interactive Bar Replay scissor transport.

## Workspace Layout

```text
candel/
├── crates/
│   ├── candel-core/       # 1e-8 fixed-point types, drawing catalog, unified ChartCommand bus
│   ├── candel-compute/    # O(1) indicators, Daily/Anchored VWAP, Volume Profile (POC/VAH/VAL), transforms
│   ├── candel-feed/       # Multi-asset MarketRouter (Yahoo Finance Stocks/ETFs + Binance/Coinbase Crypto)
│   ├── candel-store/      # Binary local candle cache, tick aggregator & gap detection
│   ├── candel-ai/         # BYOK + vLLM/Ollama gateway, /v1/models discovery, Copilot, 4-Agent Council, Strategy Lab
│   ├── candel-script/     # Fuel-sandboxed Pine-inspired indicator & strategy DSL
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
# Linux prerequisites (Ubuntu/Debian):
# sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev pkg-config

# Run full workspace unit tests & clippy lint gate
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# Launch native desktop terminal
cargo run --release -p candel-desktop

# Launch headless API + MCP server daemon (default 127.0.0.1:8787)
cargo run --release -p candel-daemon
```

## Roadmap

See [ROADMAP.md](./ROADMAP.md) for the complete **`v1.1` → `v3.0`** next-generation institutional roadmap.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT.
