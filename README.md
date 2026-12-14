# Candel (`candel.app`) — v5.0.0 GA

[![Release v5.0.0 GA](https://img.shields.io/badge/release-v5.0.0_GA-4f46e5)](https://github.com/MahanYTT/candel/releases/tag/v5.0.0)
[![Master Roadmap](https://img.shields.io/badge/roadmap-100%25_Shipped_(Phases_1--12)-16a34a)](./ROADMAP.md)
[![Workspace](https://img.shields.io/badge/rust_workspace-23_crates_%26_apps-0f172a)](./Cargo.toml)
[![License: AGPL-3.0-or-later](https://img.shields.io/badge/license-AGPL--3.0--or--later-2563eb)](./LICENSE)

**Commercial-grade, open-source Rust charting, L2/L3 orderflow, 3D `SVI`+`SABR` Options Volatility, `Almgren-Chriss` Smart Order Routing & `TCA`, 5-Agent Autonomous Alpha & `HMM`/`BOCPD` Lab, Sovereign `NSS` Yield Curves & Zero-Lookahead Temporal RAG, `FIX 4.4` Wire Gateway + `FIDO2` Enclave + Multi-Seat Prop-Desk `CRO` Crossing, E2EE `XChaCha20-Poly1305` CRDT Sync & AI trading terminal — available as a ~5 MB native OS desktop app, a zero-install Rust WebAssembly/WebGPU terminal at [`candel.app/app`](https://candel.app/app/), and a 1-tap Kill-Switch Mobile Companion at [`candel.app/mobile`](https://candel.app/mobile/).**

Candel `v5.0.0` GA completes **100% of the 12-Phase Master Engineering Roadmap** across **Generation I (`v1.0` → `v3.0`, Phases 1–6)** and **Generation II (`v3.1` → `v5.0`, Phases 7–12)** across **23 Rust workspace crates and applications**: **Sovereign Nelson-Siegel-Svensson (`NSS`) Yield Curves, Point-in-Time SEC EDGAR / On-Chain Whale Flow & Zero-Lookahead Temporal Vector RAG (`crates/candel-macro`)**, **Pure-Rust `FIX 4.4` Wire Gateway, `FIDO2` / TPM 2.0 / Secure Enclave Hardware Attestation & `QUIC / TLS 1.3 mTLS` Prop-Desk `CRO` Internal Crossing (`crates/candel-fix`)**, **Institutional Execution Algos (`TWAP`, U-Curve `VWAP`, `POV`, `Iceberg`, `Almgren-Chriss` IS), Cross-Venue `SOR` & Post-Trade `TCA` (`crates/candel-exec`)**, **5-Agent Closed-Loop Autonomous Alpha Lab, Barra 6-Factor Risk Neutralizer & Pure-Rust 3-State `HMM` + `BOCPD` + `GELU`/`tanh` Tensor Regime Engine (`crates/candel-alpha`)**, **3D `SVI`+`SABR` Options Volatility & 1st–3rd Order Greeks (`crates/candel-options`)**, **Columnar `.clake` L3 MBO Lakehouse, `VPIN` Bars & `wgpu` WGSL 3D Sweeps (`crates/candel-lake`)**, **End-to-End Encrypted `XChaCha20-Poly1305` CRDT Workspace Sync & SHA-256 Open Quant Hub (`crates/candel-sync`)**, an **Installable Mobile Companion PWA (`candel.app/mobile/` & `/mobile`) with 1-Tap Emergency Kill-Switch**, and a **Multimodal Vision AI Copilot & 4-Agent Market Council**.

## Launch or Download (`v5.0.0` GA)

- **GitHub Release (`v5.0.0` GA Notes & Assets):** **[`github.com/MahanYTT/candel/releases/tag/v5.0.0`](https://github.com/MahanYTT/candel/releases/tag/v5.0.0)** · [`SHA256SUMS.txt`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/SHA256SUMS.txt)
- **Zero-Install Browser WASM/WebGPU Terminal:** **[`https://candel.app/app/`](https://candel.app/app/)** *(Deep-links: [`?dock=macro`](https://candel.app/app/?dock=macro) · [`?dock=fix`](https://candel.app/app/?dock=fix))*
- **Mobile Companion & 1-Tap Emergency Kill-Switch:** **[`https://candel.app/mobile/`](https://candel.app/mobile/)** *(Installable OLED PWA & `/mobile` on any Desktop/Daemon node)*
- **Windows (`x86_64` Setup `.exe`):** [`Candel-Setup-windows-x86_64.exe`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/Candel-Setup-windows-x86_64.exe)
- **macOS (Apple Silicon `.dmg`):** [`Candel-macos-aarch64.dmg`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/Candel-macos-aarch64.dmg)
- **Linux (Portable `.AppImage` / Debian `.deb`):** [`Candel-linux-x86_64.AppImage`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/Candel-linux-x86_64.AppImage) · [`Candel-linux-amd64.deb`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/Candel-linux-amd64.deb)
- **Headless Cluster / Blinded E2EE Relay / `x86_64` & `ARM64` Daemon (`candel-daemon`):** [`candel-daemon-v5.0.0-linux-x86_64.tar.gz`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/candel-daemon-v5.0.0-linux-x86_64.tar.gz) · [`candel-daemon-v5.0.0-linux-aarch64.tar.gz`](https://github.com/MahanYTT/candel/releases/download/v5.0.0/candel-daemon-v5.0.0-linux-aarch64.tar.gz)

All desktop packages verify releases against `SHA256SUMS.txt` through the built-in self-updater.

## Key Capabilities in `v5.0.0` GA

- **Pure-Rust `FIX 4.4` Wire Gateway, `FIDO2` Enclave Attestation & Multi-Seat Prop-Desk `CRO` Mesh (`crates/candel-fix` — Phase 12 `v5.0.0`):**
  - **Pure-Rust `FIX 4.4` Framing & Session Engine:** Deterministic wire framing (`8=FIX.4.4`, exact `9=BodyLength`, modulo-256 `10=CheckSum`) and full session lifecycle (`35=A` Logon, `35=0` Heartbeat, `35=2` ResendRequest gap recovery, `35=D` NewOrderSingle, and `35=8` Drop-Copy ExecutionReports).
  - **Hardware Security Enclave Attestation & Multi-Seat Prop `CRO` Crossing:** Cryptographic attestation across **`FIDO2 / YubiKey`**, **`Windows Hello TPM 2.0`**, and **`macOS Secure Enclave`** sealing high-privilege order routing and risk actions, paired with a **`QUIC / TLS 1.3 mTLS`** 4-pod `CRO` mesh computing firm-wide **`99% VaR` & `99% CVaR` (Expected Shortfall)**, drawdown auto-throttling (`0.50×` / lockout), and an **Internal Pod Crossing Engine** netting opposite pod orders at consolidated Mid before routing external residual flow.
- **Sovereign `NSS` Yield Curves, Point-in-Time SEC EDGAR / On-Chain Flow & Zero-Lookahead Temporal Vector RAG (`crates/candel-macro` — Phase 11 `v5.0.0`):**
  - **Svensson (1994) 6-Parameter `NSS` Sovereign Curves & Central-Bank Liquidity:** Calibrates US Treasury & ECB Bund curves (`1M`–`30Y`) with interactive FOMC/CPI shock simulation, `2s10s` / `3m10y` inversion telemetry, SOFR-IORB spread, and Federal Reserve Net Liquidity (`Fed Balance Sheet - TGA - RRP`).
  - **Point-in-Time SEC EDGAR, On-Chain Overlays & Temporal Vector RAG:** Ingests `as-reported` SEC EDGAR (`10-Q`, `8-K`, `Form 4`, `13F`) equity disclosures and On-Chain Whale / Hyperliquid L1 liquidation / CEX+DEX Open-Interest & Funding-Rate overlays, backed by **Zero-Lookahead Candle-Pinned Temporal Vector RAG** (`<= bar.timestamp_ns` strict future-document masking + L2-normalized TF-IDF/semantic cosine similarity citations explaining historical multi-sigma candle spikes).
- **Institutional Execution Algos, Cross-Venue `SOR` & Post-Trade `TCA` (`crates/candel-exec` — Phase 9 `v4.0.0`):**
  - **Parent→Child Trajectory Slicers & `FIFO`/`OFI` Toxicity Re-Pegging:** Deterministic Rust execution engines for **`TWAP`**, **Intraday U-Curve `VWAP`**, **`POV`**, **Synthetic `Iceberg`**, and **`Almgren-Chriss` Optimal Implementation Shortfall (`IS`)** trajectories, paired with `FIFO` queue-position simulation and `OFI` adverse-selection toxicity guards.
  - **Cross-Venue Smart Order Router (`SOR`) & Post-Trade `TCA` Attribution:** Fee-, rebate-, and impact-aware routing across **Binance**, **Bybit**, **Coinbase**, **Hyperliquid**, and **OKX** (crypto) plus **NASDAQ**, **Arca**, **BZX**, and **IEX** (US equities), with full post-trade **`TCA`** decomposing Arrival Mid Slippage, VWAP Benchmark Slippage, Spread Capture, Temporary/Permanent Impact, Timing Delay, and Net Fee/Rebate Drag.
- **5-Agent Autonomous Alpha Lab, Barra 6-Factor Risk & Pure-Rust `HMM`/`BOCPD` Tensor Regime Engine (`crates/candel-alpha` — Phase 10 `v4.0.0`):**
  - **5-Agent Closed-Loop Alpha Discovery Pipeline:** End-to-end autonomous pipeline running **Hypothesis Agent → Symbolic AST Genetic Evolver → Purged `CPCV`/`DSR` Auditor → `3×` Spread-Widening Stress-Tester → Shadow-Paper Candel Script Promoter**, plus a **6-Factor Barra Risk Model & Neutralizer** and pure-Rust **3-State Gaussian `HMM` + `BOCPD` + 2-Layer `GELU`/`tanh` Tensor Regime Scorer**.
- **3D `SVI` + `SABR` Options Volatility Surface, 1st–3rd Order Greeks & Multi-Leg Desk (`crates/candel-options` — Phase 8 `v3.5.0`):**
  - **Arbitrage-Free 3D Implied Volatility Surface & BAW American Greeks:** Calibrates 119 strike×tenor surface nodes (`1D/0DTE`..`180D` × `0.80`..`1.20` moneyness) combining Gatheral raw `SVI` and Hagan `SABR` with `25Δ Risk Reversal`/`25Δ Butterfly`, Barone-Adesi-Whaley American pricing, **`Δ`, `Γ`, `Θ/day`, `ν/1%`, `ρ`, `Vanna`, `Charm`, `Vomma`, and `Speed`**, multi-leg payoff & `5 × 7` `Spot × IV` Stress Matrix, and **IBKR**, **Tastytrade**, and **Deribit** connectors.
- **Columnar `.clake` L3 MBO Lakehouse, Information-Driven `VPIN` Bars & WGSL 3D Sweeps (`crates/candel-lake` — Phase 7 `v3.5.0`):**
  - Lossless `CLK1` Structure-of-Arrays binary blocks with `SHA-256` manifests, cache-line-aligned (`#[repr(align(64))]`) lock-free `SPSC` tick ring buffers, L3 Market-By-Order (`Add`/`Modify`/`Cancel`/`Trade`) replay, López de Prado **Volume / Dollar / Tick-Imbalance Bars**, **`VPIN`** toxicity alerts, and `@compute @workgroup_size(64)` WGSL 3D parameter cube sweeps.
- **Generation I Core Platform (`v1.0` → `v3.0`, Phases 1–6):**
  - **E2EE `XChaCha20-Poly1305` CRDT Sync, SHA-256 Open Quant Hub & Mobile 1-Tap Kill-Switch (`candel-sync`)**, **Multi-Core `rayon` 2D Parameter Sweeps (`DSR`/`CPCV`), Portfolio Engine & Standalone `wasm32` Terminal (`candel-backtest`, `candel-web-wasm`)**, **13-Service `0600` API Key Vault & Pure-Rust Mailcow SMTPS/STARTTLS Auth (`candel-auth`)**, **Unbypassable Pre-Trade `RiskEngine` (`candel-broker`)**, **Options GEX & `1D→4H→15m` Desk Prep (`candel-intel`)**, **L2 DOM Ladder, Bid×Ask Footprints & CME TPO (`candel-orderflow`)**, and **Pine Script v5 Transpiler + Fuel-Metered `.wasm` VM (`candel-script`, `candel-wasm`)**.

## `v5.0.0` Macro, Temporal RAG & `FIX 4.4` / `CRO` Endpoints & Deep-Links

- **Headless Daemon REST API (`candel-daemon`):**
  - `POST /api/v1/macro/analyze` — Runs Svensson 6-parameter `NSS` US Treasury & ECB Bund yield curve calibration (`1M`–`30Y`) with FOMC/CPI shock deltas, Fed Net Liquidity / SOFR-IORB telemetry, point-in-time SEC EDGAR & On-Chain Whale/Hyperliquid overlays, and `<= bar.timestamp_ns` zero-lookahead Temporal Vector RAG spike attribution.
  - `POST /api/v1/fix/simulate` — Executes pure-Rust `FIX 4.4` session & order wire framing (`35=A/0/2/D/8` with exact `9=BodyLength` and `10=CheckSum`), verifies `FIDO2` / TPM 2.0 / Secure Enclave hardware attestation envelopes, and runs the 4-Pod `QUIC / TLS 1.3 mTLS` `CRO` Risk Mesh (`99% VaR`/`CVaR`, drawdown throttling, and Internal Pod Crossing at Mid).
- **In-Process Desktop Shell API (`candel-desktop`):**
  - `POST /api/macro/analyze` — Desktop in-process `axum` route powering the Sovereign Macro & Temporal RAG dock.
  - `POST /api/fix/simulate` — Desktop in-process `axum` route powering the `FIX 4.4`, `FIDO2` Enclave & Prop `CRO` Crossing dock.
- **Desktop & Browser WebAssembly Deep-Links:**
  - `?dock=macro` (e.g. [`https://candel.app/app/?dock=macro`](https://candel.app/app/?dock=macro)) — Opens the Sovereign `NSS` Yield Curve, SEC EDGAR / On-Chain & Candle-Pinned Temporal Vector RAG dock directly.
  - `?dock=fix` (e.g. [`https://candel.app/app/?dock=fix`](https://candel.app/app/?dock=fix)) — Opens the `FIX 4.4` Wire Inspector, `FIDO2` Enclave Attestation & 4-Pod Prop `CRO` Internal Crossing dock directly.

## Workspace Layout (23 Cargo Workspace Crates & Apps)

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
│   ├── candel-lake/       # Columnar CLK1 L3 MBO Lakehouse, Lock-Free SPSC ring, Info/VPIN Bars & WGSL 3D sweeps
│   ├── candel-options/    # Arbitrage-free 3D SVI/SABR surface, BAW American pricing, Vanna/Charm/Speed & Multi-Leg
│   ├── candel-exec/       # TWAP/U-VWAP/POV/Iceberg/Almgren-Chriss IS, FIFO/OFI re-pegging, Cross-Venue SOR & TCA
│   ├── candel-alpha/      # 5-Agent Autonomous Alpha Lab, Barra 6-Factor Risk Neutralizer & 3-State HMM/BOCPD/MLP
│   ├── candel-macro/      # Svensson 6-param NSS yield curves, Fed Net Liquidity, Pit SEC EDGAR/On-Chain & Temporal RAG
│   ├── candel-fix/        # Pure-Rust FIX 4.4 wire engine, FIDO2/TPM/Enclave attestation & QUIC 4-Pod CRO Crossing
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
│   └── candel-site/       # Static candel.app landing site, /app WebAssembly terminal & /mobile Companion PWA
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

# Launch headless API + Blinded E2EE Relay + LAN Quant Cluster worker + Macro/FIX + Mailcow + MCP daemon
cargo run --release -p candel-daemon
```

## Master Engineering Roadmap (`v1.0` → `v5.0` — 100% Shipped)

See [ROADMAP.md](./ROADMAP.md) for the complete, 100% shipped **Generation I (`v1.0` → `v3.0`, Phases 1–6)** and **Generation II (`v3.1` → `v5.0`, Phases 7–12)** institutional engineering architecture delivered in `Candel v5.0.0` GA.

## License & Attribution

Candel is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** with Section 7(b) attribution preservation terms. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Copyright (C) 2026 **MahanYTT**. The **Candel** name, logo, and `candel.app` domain remain trademarks of MahanYTT.
