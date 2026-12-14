# Candel (`candel.app`) — Master Engineering Roadmap (`v1.0` → `v3.0`)

## Shipped Baseline: `v1.0.0` GA *(Completed)*
- **Core & Compute (`candel-core`, `candel-compute`, `candel-store`):** `1e-8` fixed-point `Price`/`Quantity`, unified `ChartCommand` event bus with 100% Human–AI parity, `O(1)` incremental indicators, Daily Session & Click-to-Anchor VWAP (`AVWAP`), Visible Range & Fixed-Range Volume Profile (`VPVR`/`FRVP` with POC & 70% Value Area), Heikin Ashi / Renko / Line Break / Kagi transforms, and local binary candle store.
- **Multi-Asset Feeds & Desktop Shell (`candel-feed`, `candel-desktop`):** Live US & global Stocks/ETFs (Yahoo Finance) + Crypto spot (Binance + Coinbase fallback), ~5 MB `tao` + `wry` frameless shell styled with `MA Music` island tokens, synced `1×1` / `2×1` / `2×2` multi-chart split grid, Object Tree, disk-persisted per-symbol workspaces (`workspace_v1.json`), Live Paper Trading desk with draggable brackets, Multimodal Canvas Vision (`Ctrl+J`), `/v1/models` auto-discovery, and SHA-256 self-updater.

## Phase 1 (`v1.1` – `v1.2`): L2 Microstructure, Footprint Charts, CME TPO & Liquidity Heatmaps *(Completed in `v1.4.0`)*
- **`v1.1` — L2 Orderbook Engine & DOM Execution Ladder (`crates/candel-orderflow/src/book.rs`):**
  - Sequence-verified L2 snapshot + diff engine (`apply_snapshot` / `apply_delta` with gap detection), live Binance Spot L2 + Coinbase Exchange L2 + microstructure synthesis, whale wall & pulling velocity trackers, micro-price & imbalance gauge, and dockable 1-click **DOM Execution Ladder** placing resting Buy/Sell Limit orders on click.
- **`v1.2` — Bid×Ask Footprint Clusters, CME TPO Market Profile & Liquidity Heatmap (`footprint.rs`, `tpo.rs`, `heatmap.rs`):**
  - `Footprint` chart mode rendering per-bar Bid×Ask clusters, `>= 300%` diagonal & 3-level stacked imbalances, per-bar POC, unfinished auctions, and Cumulative Volume Delta (`CVD`).
  - `TPO Market Profile` chart mode rendering 30-minute lettered session blocks (`A`–`Z`), Initial Balance (`IBH`/`IBL`), 70% TPO Value Area, Single Prints, Poor Highs/Lows, and extended **Naked POC** rays.
  - Bookmap-style thermal Resting Liquidity Heatmap layer rendered behind candlesticks.

## Phase 2 (`v1.3` – `v1.4`): Complete TradingView Geometry, Pine v5 Transpiler & `.wasm` Plugin SDK *(Completed in `v1.4.0`)*
- **`v1.3` — Advanced Geometric, Harmonic, Elliott & Gann Suite + Expression/Webhook Alerts:**
  - Interactive multi-anchor creation, handle dragging & AI Copilot generation for **Andrews / Schiff / Modified Schiff Pitchforks**, **3-Point Trend-Based Fib Extensions**, **Fib Time Zones & Speed Fans**, **Gann Boxes & Fans**, auto-classified **`XABCD` Harmonics** (`Gartley`, `Bat`, `Butterfly`, `Crab`, `Shark`), and rule-validated **`(0)–(5)` Elliott Impulse & `(A)–(C)` Correction Waves**.
  - Multi-condition alerts combining static price or **live Trendline / Ray / Pitchfork intersections** (`interpolate_drawing_price_at`) with technical regime filters (`RSI < 35`, `RSI > 68`, `Volume ≥ 1.5× Avg`) and async Discord / Telegram / bot HTTP webhooks.
- **`v1.4` — Pine Script v5 Transpiler & Zero-Ambient-Authority `.wasm` Sandbox (`candel-script/src/pine.rs`, `crates/candel-wasm`):**
  - TradingView Pine Script v5 subset-to-Candel transpiler (`//@version=5`, `indicator()`, `strategy()`, `input.*()`, `ta.bb`, `ta.macd`, `ta.ema/sma/wma/rsi/atr/stdev/vwap/crossover/crossunder`, `strategy.entry/close`, `plot`, `hline`, `alertcondition`) wired directly into the Script Editor & 500-run Monte Carlo Strategy Tester.
  - Pure-Rust `\0asm` binary VM with deterministic per-bar CPU fuel caps, bounded linear memory (`<= 1 MiB`), zero WASI filesystem/socket imports, 3 pre-compiled `.wasm` quant indicators (`kalman_adaptive_trend.wasm`, `ehlers_supersmoother.wasm`, `orderflow_delta_z.wasm`), 1-click folder hot-reload, and custom `.wasm` binary upload.

## Accounts, Mailcow Verification & Pro `0600` API Key Vault *(Completed in `v1.8.0` — `crates/candel-auth`)*
- **Unified 6-Tab Settings Center (`Ctrl+,`) & Multi-Service `0600` API Key Vault (`vault.rs`):**
  - Atomic `0600` local keystore (`vault_v1.json`) supporting 6 AI providers (**OpenAI**, **Anthropic**, **Google Gemini**, **OpenRouter**, **OpenAI-Compatible / vLLM**, **Ollama**) and 4 Live Brokers/DEXs (**Alpaca**, **Binance**, **Bybit v5**, **Hyperliquid L1**), complete with instant key-prefix validation, masked previews, show/hide toggles, 1-click clipboard paste, and live latency + `/v1/models` verification.
- **PBKDF-SHA256 Accounts & Pure-Rust Mailcow SMTPS/STARTTLS OTP Delivery (`accounts.rs`, `mailcow.rs`):**
  - 100,000-round PBKDF-HMAC-SHA256 registration & session management across both `candel-desktop` and self-hosted `candel-daemon`.
  - Pure-Rust `tokio-rustls` (`ring`) Mailcow SMTP client supporting `:465` Implicit TLS (`SMTPS`), `:587` `STARTTLS`, multipart MIME HTML+text 6-digit OTP verification emails, and Mailcow REST `X-API-Key` health diagnostics.

## Phase 3 (`v1.5` – `v1.6`): Live Multi-Broker Connectors & Hard-Coded Rust Risk Guardrails *(Completed in `v1.8.0`)*
- **`v1.5` — Live Broker & DEX Connectors (`crates/candel-broker/src/connectors.rs`):**
  - Pure-Rust RFC-4231 HMAC-SHA256 & bearer connectors with live equity/balance & latency diagnostics for **Alpaca Markets** (`Paper` & `Live`), **Binance**, **Bybit Unified v5**, and **Hyperliquid L1** (`clearinghouseState`).
- **`v1.6` — Hard-Coded Rust Risk Engine (`crates/candel-broker/src/risk.rs`):**
  - Unbypassable pre-trade Rust `RiskEngine` enforced ahead of order execution: optional mandatory Stop-Loss enforcement, max risk `%` of equity per trade, daily drawdown lockout circuit breaker, max concurrent open positions, and max portfolio notional leverage.

## Phase 4 (`v1.7` – `v1.8`): Options GEX Intelligence, Catalyst Timeline & Top-Down MTF Desk Prep *(Completed in `v1.8.0`)*
- **`v1.7` — Options Gamma Exposure (`GEX`), `±1σ` Expected Move Cone & X-Axis Catalysts (`crates/candel-intel`):**
  - Parkinson annualized volatility estimator, **GEX Call Wall**, **Put Wall**, **Zero-Gamma Flip** (`+Γ Pin` vs `-Γ Vol`), 14-bar forward **`±1σ` Expected Move Cone**, and X-axis **Earnings (`E`), `FOMC`, `CPI`, `13F`, and `OPEX`** catalyst badges plotted directly on the chart.
- **`v1.8` — Multi-Timeframe (`1D → 4H → 15m`) Autonomous Desk Prep (`/api/ai/mtf-prep`):**
  - 1-click **`1D→4H→15m Desk Prep`** fetches Daily, 4-Hour, and 15-Minute structure simultaneously in Rust, maps institutional HTF swings onto the active chart via `CommandBus`, and synthesizes a multi-timeframe confluence briefing.

## Phase 5 (`v1.9` – `v2.0`): Distributed Quant Cluster, Portfolio Backtester & Browser WASM/WebGPU Terminal *(Completed in `v2.0.0`)*

### `v1.9` — Multi-Asset Portfolio Backtester & Parameter Surface Heatmaps
- **Cross-Sectional Portfolio Engine:**
  - Backtest multi-symbol rotation, pairs trading / stat-arb cointegration, dynamic Kelly/volatility-targeted sizing, funding-rate carry, and realistic L2 orderbook queue-position fill simulation.
- **3D Parameter Stability & Walk-Forward Matrix:**
  - Parallel `rayon` multi-core parameter sweep across 10,000+ combinations in seconds, rendering parameter plateau heatmaps + Deflated Sharpe Ratio (`DSR`) & Combinatorial Purged Cross-Validation (`CPCV`).
- **Distributed LAN Worker Offload:**
  - Offload massive tick-level sweeps or local `vLLM` agent council batches from a thin laptop to a home server or `candel-daemon` node over mDNS/TLS.

### `v2.0` — Full Offline-Capable Browser WASM/WebGPU Terminal (`candel.app/app`) & Signed Builds
- **Zero-Install Browser Terminal (`crates/*` compiled to `wasm32-unknown-unknown`):**
  - Run the exact same Rust `CommandBus`, `candel-compute`, `candel-orderflow`, `candel-script`, and `candel-backtest` Monte Carlo engine inside `candel.app/app` on GitHub Pages with IndexedDB workspace persistence.
- **EV Code Signing & Apple Notarization:**
  - Automated Authenticode signing for Windows `.exe`, Apple Developer ID notarization for macOS Universal (`.dmg` `x86_64` + `aarch64`), and Flathub / WinGet / Homebrew Cask official package formulas.

## Phase 6 (`v2.5` – `v3.0`): Encrypted P2P Sync, Mobile Companion & Open Quant Ecosystem
- **End-to-End Encrypted P2P Workspace Sync (`XChaCha20-Poly1305` + CRDT `CommandBus` Log):**
  - Zero-cloud-custody encrypted sync of drawings, watchlists, alerts, and paper/live journals between desktop, headless `candel-daemon` home server, and mobile companion via WireGuard/Tailscale or relay-blinded encrypted snapshots.
- **Mobile Companion (`iOS` & `Android` via `wry`/`tauri-mobile`):**
  - Instant push notifications with rendered chart PNG snapshots when `candel-daemon` fires a structural alert, live position PnL monitor, and 1-tap emergency position flatten / kill-switch.
- **Open Quant Hub:**
  - Git-backed decentralized registry for sharing verified `.candel` strategies, `.wasm` orderflow indicators, and reproducible walk-forward tear sheets with cryptographic dataset hashes.
