# Candel (`candel.app`) — v2.0.0

**Commercial-grade, open-source Rust charting, L2 orderflow, Options GEX, multi-core Quant Cluster & AI trading terminal — available as a ~5 MB native OS desktop app and a zero-install Rust WebAssembly/WebGPU terminal at [`candel.app/app`](https://candel.app/app/).**

Candel combines a frameless native OS desktop shell (`tao` + `wry` backed by an in-process Rust engine), a **standalone `wasm32-unknown-unknown` Browser Terminal (`candel.app/app/`) with IndexedDB persistence**, **Multi-Core `rayon` 2D Parameter Surface Sweeps (`DSR` + `CPCV` + LAN `candel-daemon` Worker Offload)**, **Cross-Sectional Multi-Asset Portfolio Backtesting (`Inverse-Vol Risk Parity` + `N × N` Correlation Matrix)**, a **Unified 6-Tab Settings Center & `0600` Multi-Service API Key Vault**, **PBKDF-SHA256 Accounts with Pure-Rust Mailcow SMTPS/STARTTLS 6-Digit Email Verification**, **Pre-Trade Rust `RiskEngine` Guardrails**, **Options GEX (`Call Wall`, `Put Wall`, `Zero-Gamma Flip`, `±1σ` Cone)**, **L2 DOM & Bid×Ask Footprints**, **Pine Script v5 Transpiler**, and a **Multimodal Vision AI Copilot & 4-Agent Market Council**.

## Launch or Download (`v2.0.0`)

- **Zero-Install Browser WASM/WebGPU Terminal:** **[`https://candel.app/app/`](https://candel.app/app/)** *(874 KB standalone Rust `.wasm` + IndexedDB)*
- **Windows (x86_64 Setup `.exe`):** [`Candel-Setup-windows-x86_64.exe`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-Setup-windows-x86_64.exe)
- **macOS (Apple Silicon `.dmg`):** [`Candel-macos-aarch64.dmg`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-macos-aarch64.dmg)
- **Linux (Portable `.AppImage` / Debian `.deb`):** [`Candel-linux-x86_64.AppImage`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-x86_64.AppImage) · [`Candel-linux-amd64.deb`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-amd64.deb)
- **Headless Cluster / ARM64 Daemon (`candel-daemon`):** [`candel-daemon-v2.0.0-linux-aarch64.tar.gz`](https://github.com/MahanYTT/candel/releases/latest)

All desktop packages verify releases against `SHA256SUMS.txt` through the built-in self-updater.

## Key Capabilities in `v2.0.0`

- **Quant Cluster, 2D Parameter Stability Heatmaps & Portfolio Engine (`candel-backtest` — Phase 5 `v1.9`):**
  - **Multi-Core `rayon` 2D Parameter Surface Sweep (`sweep.rs`):** Evaluates hundreds of strategy parameter combinations in milliseconds across all CPU cores (or offloads over LAN HTTP to a home-server `candel-daemon` worker via `/api/v1/cluster/sweep`), computing **8-Neighbor Plateau Stability Scores**, **Bailey & López de Prado Deflated Sharpe Ratio (`DSR %`)**, and **Combinatorial Purged Cross-Validation (`CPCV` Median OOS Sharpe & `PBO %`)**.
  - **Cross-Sectional Multi-Asset Portfolio Engine (`portfolio.rs`):** Simulates multi-symbol baskets (`Equal-Weight`, `Inverse-Volatility Risk Parity 1/σ`, and `Momentum-Tilted Parity`) with portfolio volatility targeting, Diversification Ratio, Effective Uncorrelated Bets (`N_eff`), sleeve PnL attribution, and an `N × N` Pearson return correlation matrix.
- **Zero-Install Browser WASM/WebGPU Terminal (`crates/candel-web-wasm` -> `candel.app/app/` — Phase 5 `v2.0`):**
  - Compiles `candel-core`, `candel-compute`, `candel-orderflow`, `candel-intel`, `candel-script`, and `candel-backtest` directly to standalone `wasm32-unknown-unknown` (`candel_web_wasm.wasm`), paired with live Binance/Coinbase CORS market streams, WebGPU hardware detection, and local IndexedDB workspace persistence.
- **Settings Center (`Ctrl+,`), `0600` API Key Vault & Mailcow Account Verification (`candel-auth`):**
  - 10-service local `0600` vault (OpenAI, Anthropic, Gemini, OpenRouter, vLLM/OpenAI-Compat, Ollama, Alpaca, Binance, Bybit v5, Hyperliquid) with live prefix validation & `ms` latency probes, plus PBKDF-SHA256 accounts verified via pure-Rust Mailcow `:465` `SMTPS` / `:587` `STARTTLS` 6-digit OTP emails.
- **Pre-Trade Rust `RiskEngine`, Options GEX, L2 Orderflow, Geometry, Pine v5 & `.wasm` Plugins:**
  - Unbypassable pre-trade risk guardrails, Options GEX Call/Put Walls + 14-bar `±1σ` Expected Move Cone + X-axis catalysts, `1D→4H→15m` Desk Prep, 1-click L2 DOM ladder, Bid×Ask Footprints, CME TPO, Pitchforks/Harmonics/Elliott Waves, Pine v5 transpiler, and pure-Rust `\0asm` indicator sandbox.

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
│   ├── candel-backtest/   # Zero-lookahead backtester, Monte Carlo, rayon 2D sweeps (DSR/CPCV) & Portfolio engine
│   ├── candel-web-wasm/   # Standalone wasm32-unknown-unknown browser terminal engine for candel.app/app/
│   └── candel-render/     # Instanced wgpu renderer & camera math
├── apps/
│   ├── candel-desktop/    # Frameless native desktop terminal (tao + wry + in-process axum engine)
│   ├── candel-daemon/     # Headless x86_64 / ARM64 API, LAN Quant Cluster worker, Mailcow auth & MCP server
│   └── candel-site/       # candel.app landing page & /app WebAssembly deployment root
└── packaging/windows/     # Inno Setup native Windows installer configuration
```

## Build from Source

```bash
# Run full workspace unit tests, strict clippy lint gate & wasm32 check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --profile rpi5 --target wasm32-unknown-unknown -p candel-web-wasm

# Launch native desktop terminal
cargo run --release -p candel-desktop

# Launch headless API + LAN Quant Cluster worker + Mailcow auth + MCP daemon
cargo run --release -p candel-daemon
```

## Roadmap

See [ROADMAP.md](./ROADMAP.md) for shipped `v1.0`–`v2.0` milestones (Phases 1–5) and upcoming **Phase 6 (`v2.5` → `v3.0`)**.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT.
