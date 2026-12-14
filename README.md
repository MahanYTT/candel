# Candel (`candel.app`) — v3.0.0

**Commercial-grade, open-source Rust charting, L2 orderflow, Options GEX, multi-core Quant Cluster, E2EE `XChaCha20-Poly1305` CRDT Sync & AI trading terminal — available as a ~5 MB native OS desktop app, a zero-install Rust WebAssembly/WebGPU terminal at [`candel.app/app`](https://candel.app/app/), and a 1-tap Kill-Switch Mobile Companion at [`candel.app/mobile`](https://candel.app/mobile/).**

Candel `v3.0.0` completes the entire **Generation I (`v1.0` → `v3.0`)** roadmap: a frameless native OS desktop shell (`tao` + `wry` backed by an in-process Rust engine), a **standalone `wasm32-unknown-unknown` Browser Terminal (`candel.app/app/`)**, **End-to-End Encrypted `XChaCha20-Poly1305` CRDT Workspace Sync (`crates/candel-sync`)**, a **Content-Addressed SHA-256 Open Quant Hub**, an **Installable Mobile Companion PWA (`candel.app/mobile/` & `/mobile`) with 1-Tap Emergency Position Flatten & Pre-Trade Lockout Kill-Switch**, **Multi-Core `rayon` 2D Parameter Surface Sweeps (`DSR` + `CPCV` + LAN `candel-daemon` Worker Offload)**, **Cross-Sectional Multi-Asset Portfolio Backtesting**, a **Unified 6-Tab Settings Center & `0600` Multi-Service API Key Vault**, **PBKDF-SHA256 Accounts with Pure-Rust Mailcow SMTPS/STARTTLS 6-Digit Email Verification**, **Options GEX**, **L2 DOM & Bid×Ask Footprints**, **Pine Script v5 Transpiler**, and a **Multimodal Vision AI Copilot & 4-Agent Market Council**.

## Launch or Download (`v3.0.0`)

- **Zero-Install Browser WASM/WebGPU Terminal:** **[`https://candel.app/app/`](https://candel.app/app/)** *(Standalone Rust `.wasm` + IndexedDB + E2EE Sync)*
- **Mobile Companion & 1-Tap Emergency Kill-Switch:** **[`https://candel.app/mobile/`](https://candel.app/mobile/)** *(Installable OLED PWA & `/mobile` on any Desktop/Daemon node)*
- **Windows (x86_64 Setup `.exe`):** [`Candel-Setup-windows-x86_64.exe`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-Setup-windows-x86_64.exe)
- **macOS (Apple Silicon `.dmg`):** [`Candel-macos-aarch64.dmg`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-macos-aarch64.dmg)
- **Linux (Portable `.AppImage` / Debian `.deb`):** [`Candel-linux-x86_64.AppImage`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-x86_64.AppImage) · [`Candel-linux-amd64.deb`](https://github.com/MahanYTT/candel/releases/latest/download/Candel-linux-amd64.deb)
- **Headless Cluster / Blinded E2EE Relay / ARM64 Daemon (`candel-daemon`):** [`candel-daemon-v3.0.0-linux-aarch64.tar.gz`](https://github.com/MahanYTT/candel/releases/latest)

All desktop packages verify releases against `SHA256SUMS.txt` through the built-in self-updater.

## Key Capabilities in `v3.0.0`

- **End-to-End Encrypted CRDT Sync, Open Quant Hub & Mobile Kill-Switch (`crates/candel-sync` — Phase 6 `v2.5`–`v3.0`):**
  - **Pure-Rust `XChaCha20-Poly1305` + `LWW-Element-Map` CRDT (`xchacha20poly1305.rs`, `crdt.rs`):** 100,000-round `PBKDF2-HMAC-SHA256` derives a client-only 256-bit key and blinded `ch_<hex>` channel ID; `HChaCha20` + 192-bit nonce `XChaCha20-Poly1305` seals Lamport-clocked CRDT workspace snapshots (drawings, tombstones, watchlists, alerts, and kill-switch state) across `candel-desktop`, `candel-daemon` zero-knowledge relays (`/api/v1/sync/{push,pull}`), and `candel.app/app/`.
  - **Content-Addressed Open Quant Hub (`hub.rs`):** Verified registry of Candel DSL, Pine Script v5, and Orderflow strategies carrying canonical `SHA-256` integrity manifests and walk-forward tear-sheet badges (`OOS Sharpe`, `OOS Return`, `DSR %`, `Max DD %`) with 1-click verification, transpilation, and Studio publishing.
  - **Mobile Companion & 1-Tap Emergency Kill-Switch (`/mobile` & `candel.app/mobile/`):** Monitor live equity, open uPnL, alerts, and WebSocket candlesticks from iOS/Android and trigger an immediate **Flatten All Positions + Cancel Working Orders + Pre-Trade `RiskEngine` Lockout** across paired nodes.
- **Quant Cluster, 2D Parameter Stability Heatmaps & Portfolio Engine (`candel-backtest` — Phase 5 `v1.9`–`v2.0`):**
  - Multi-core `rayon` 2D parameter sweeps (`DSR %`, `CPCV`, `PBO %`, 8-neighbor plateau scoring, LAN `candel-daemon` offload) + Cross-Sectional Multi-Asset Portfolio Engine (`Inverse-Vol Risk Parity 1/σ` + `N × N` Pearson correlation matrix) + standalone `wasm32-unknown-unknown` Browser Terminal.
- **Settings Center (`Ctrl+,`), `0600` API Key Vault, Mailcow Auth, `RiskEngine`, Options GEX & L2 Orderflow:**
  - 10-service `0600` vault, Mailcow `:465` `SMTPS` / `:587` `STARTTLS` 6-digit OTP verification, unbypassable Rust `RiskEngine`, Options GEX walls & `±1σ` cone, `1D→4H→15m` Desk Prep, 1-click L2 DOM ladder, Bid×Ask Footprints, CME TPO, Pitchforks/Harmonics/Elliott Waves, Pine v5 transpiler, and pure-Rust `\0asm` plugin VM.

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
│   ├── candel-sync/       # Pure-Rust XChaCha20-Poly1305 AEAD, LWW-Element-Map CRDT & SHA-256 Open Quant Hub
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
│   ├── candel-daemon/     # Headless x86_64 / ARM64 API, Blinded E2EE CRDT relay, Quant worker, Mailcow & MCP
│   └── candel-site/       # candel.app landing page, /app WebAssembly terminal & /mobile Companion PWA
└── packaging/windows/     # Inno Setup native Windows installer configuration
```

## Build from Source

```bash
# Run full workspace unit tests, strict clippy lint gate & wasm32 check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --profile rpi5 --target wasm32-unknown-unknown -p candel-web-wasm

# Launch native desktop terminal (serves Mobile Companion on http://127.0.0.1:<port>/mobile)
cargo run --release -p candel-desktop

# Launch headless API + Blinded E2EE Relay + LAN Quant Cluster worker + Mailcow auth + MCP daemon
cargo run --release -p candel-daemon
```

## Generation II Master Roadmap (`v3.1` → `v5.0`)

See [ROADMAP.md](./ROADMAP.md) for all completed Generation I milestones (`v1.0` → `v3.0`, Phases 1–6) and the **Generation II Institutional Master Roadmap (`v3.1` → `v5.0`, Phases 7–12)** covering Parquet Tick Lakehouse & `wgpu` Compute Shaders, 3D Options `SVI`/`SABR` Volatility Surfaces, `TWAP`/`VWAP`/`Almgren-Chriss` Smart Order Routing, Autonomous Multi-Agent Alpha Discovery, Point-in-Time SEC EDGAR / On-Chain Temporal RAG, and `FIDO2` Hardware Enclave + `FIX 4.4` Gateways.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT.
