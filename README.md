# Candel (`candel.app`) — v1.8.0

**Commercial-grade, open-source Rust charting, L2 orderflow, Options GEX & AI trading terminal with 100% Human–AI tool parity.**

Candel combines a ~5 MB frameless native OS desktop shell (`tao` + `wry` backed by an in-process Rust engine), institutional multi-asset charting (**US/Global Stocks, ETFs, and Crypto**), a **Unified 6-Tab Settings Center & `0600` Multi-Service API Key Vault**, **PBKDF-SHA256 Accounts with Pure-Rust Mailcow SMTPS/STARTTLS 6-Digit Email Verification**, **Hard-Coded Pre-Trade Rust `RiskEngine` Guardrails**, **Live Alpaca / Binance / Bybit / Hyperliquid Connectors**, **Options GEX (`Call Wall`, `Put Wall`, `Zero-Gamma Flip`, `±1σ` Expected Move Cone) & X-Axis Macro Catalysts**, **L2 Orderbook DOM Execution Ladder**, **Bid×Ask Footprints & CME TPO**, **Pine Script v5 Transpiler**, a **Zero-Ambient-Authority `.wasm` Plugin Sandbox**, and a **Multimodal Vision AI Copilot & 4-Agent Market Council**.

## Download Native Installers (`v1.8.0`)

- **Windows (x86_64 Setup `.exe`):** [`Candel-Setup-windows-x86_64.exe`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-Setup-windows-x86_64.exe)
- **macOS (Apple Silicon `.dmg`):** [`Candel-macos-aarch64.dmg`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-macos-aarch64.dmg)
- **Linux (Portable `.AppImage` / Debian `.deb`):** [`Candel-linux-x86_64.AppImage`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-x86_64.AppImage) · [`Candel-linux-amd64.deb`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-amd64.deb)
- **Headless Server / ARM64 (`candel-daemon`):** [`candel-daemon-v1.8.0-linux-aarch64.tar.gz`](https://github.com/MahanYTT/candel/releases/latest)

All desktop packages verify releases against `SHA256SUMS.txt` through the built-in self-updater.

## Key Capabilities in `v1.8.0`

- **Unified Settings Center (`Ctrl+,`), `0600` API Key Vault & Mailcow Account Verification (`candel-auth`):**
  - **Multi-Service `0600` API Key Vault (`vault_v1.json`):** Dedicated credential cards for 6 AI engines (**OpenAI**, **Anthropic**, **Google Gemini**, **OpenRouter**, **OpenAI-Compatible / vLLM**, **Ollama**) and 4 Live Brokers/DEXs (**Alpaca Markets**, **Binance**, **Bybit v5**, **Hyperliquid L1**) with instant key-prefix mismatch detection, masked previews (`sk-p••••••••1234`), show/hide toggles, 1-click clipboard paste, and live round-trip `Verify & Test` latency probes + `/v1/models` auto-discovery.
  - **Accounts & Pure-Rust Mailcow Verification (`accounts_v1.json`):** 100,000-round PBKDF-HMAC-SHA256 local & `candel-daemon` accounts paired with a native `tokio-rustls` **Mailcow** SMTP client (`:465` Implicit TLS `SMTPS`, `:587` `STARTTLS`, plus optional Mailcow `X-API-Key` `/api/v1/get/status/containers` health probes) dispatching branded multipart HTML+text 6-digit OTP verification emails.
- **Live Broker Connectors & Unbypassable Rust `RiskEngine` Guardrails (`candel-broker` — Phase 3):**
  - RFC-4231 HMAC-SHA256 & bearer authentication probes for **Alpaca** (`Paper`/`Live`), **Binance**, **Bybit Unified v5**, and **Hyperliquid L1**.
  - Pre-trade deterministic **`RiskEngine`** sitting strictly ahead of execution: enforces optional mandatory Stop-Loss brackets, max per-trade equity risk `%`, daily drawdown circuit-breaker lockouts, max concurrent open positions, and max portfolio notional leverage.
- **Options GEX, `±1σ` Expected Move Cone, On-Chart Catalysts & Top-Down MTF Desk Prep (`candel-intel` — Phase 4):**
  - Parkinson annualized volatility estimator, **GEX Call Wall**, **Put Wall**, **Zero-Gamma Flip** (`+Γ Pin` vs `-Γ Expansion`), 14-bar forward **`±1σ` Expected Move Cone**, and X-axis **Earnings / FOMC / CPI / 13F / OPEX** catalyst markers.
  - **`1D → 4H → 15m` Top-Down Institutional Desk Prep** (`Ctrl+J` -> `1D→4H→15m Desk Prep`), mapping higher-timeframe swings directly onto active drawings alongside an actionable multi-timeframe gameplan.
- **L2 Orderflow, Footprints, CME TPO, Geometry, Pine v5 & `.wasm` Sandbox (`candel-orderflow`, `candel-compute`, `candel-script`, `candel-wasm`):**
  - Sequence-verified L2 Orderbook & 1-click DOM Execution Ladder, Bid×Ask Footprints + `CVD`, CME `A`–`Z` TPO Market Profile, Thermal Liquidity Heatmaps, Pitchforks, `XABCD` Harmonics, `(0)–(5)` Elliott Waves, Drawing-Intersection Webhook Alerts, Pine Script v5 transpiler, and pure-Rust `\0asm` fuel-metered plugins.

## Workspace Layout

```text
candel/
├── crates/
│   ├── candel-core/       # 1e-8 fixed-point types, full drawing catalog, unified ChartCommand bus
│   ├── candel-compute/    # O(1) indicators, Pitchfork/Harmonic/Elliott geometry, AVWAP, VPVR/FRVP
│   ├── candel-orderflow/  # Sequence-verified L2 book, DOM ladder, Footprint clusters, CME TPO, heatmaps
│   ├── candel-auth/       # PBKDF-SHA256 accounts, pure-Rust Mailcow SMTPS/STARTTLS + API, 0600 API Key Vault
│   ├── candel-broker/     # Unbypassable pre-trade Rust RiskEngine + Alpaca/Binance/Bybit/Hyperliquid connectors
│   ├── candel-intel/      # Options GEX (Call/Put Wall, Zero-Gamma, ±1σ Cone) & Macro/Earnings catalyst overlay
│   ├── candel-feed/       # Multi-asset MarketRouter (Yahoo Finance Stocks/ETFs + Binance/Coinbase Crypto)
│   ├── candel-store/      # Binary local candle cache, tick aggregator & gap detection
│   ├── candel-ai/         # BYOK + vLLM/Ollama gateway, /v1/models discovery, Copilot, 4-Agent Council, Strategy Lab
│   ├── candel-script/     # Fuel-sandboxed DSL + TradingView Pine Script v5 transpiler
│   ├── candel-wasm/       # Pure-Rust fuel-metered WebAssembly (.wasm) VM & hot-reloadable plugin host
│   ├── candel-backtest/   # Zero-lookahead backtester, 500-run Monte Carlo & BarReplaySession
│   └── candel-render/     # Instanced wgpu renderer & camera math
├── apps/
│   ├── candel-desktop/    # Frameless native desktop terminal (tao + wry + in-process axum engine + paper/risk desk)
│   ├── candel-daemon/     # Ultra-lean x86_64 / ARM64 headless API, Mailcow auth server, WebSocket & MCP server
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

# Launch headless API + Mailcow auth + MCP server daemon (default 127.0.0.1:8787)
cargo run --release -p candel-daemon
```

## Roadmap

See [ROADMAP.md](./ROADMAP.md) for shipped `v1.0`–`v1.8` milestones (Phases 1–4) and upcoming **Phases 5–6 (`v1.9` → `v3.0`)**.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT.
