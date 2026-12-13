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

## Phase 3 (`v1.5` – `v1.6`): Live Multi-Broker Execution & Hard-Coded Rust Risk Guardrails

### `v1.5` — Live Broker & DEX Connectors (`crates/candel-broker`)
- **Unified `BrokerAdapter` Trait (REST + Private Execution WebSockets):**
  - **Equities & Options:** **Alpaca Markets** (Paper & Live US Stocks/ETFs/Options), **Interactive Brokers (IBKR TWS / Client Portal Gateway)**, and **Tradier**.
  - **Crypto CEX & Perp DEX:** **Binance Spot/USD-M Futures**, **Bybit Unified**, **Coinbase Advanced**, **Kraken**, and **Hyperliquid** (native EIP-712 signing in pure Rust — keys never leave local OS Keychain).
- **Unified OCO / OTOCO Bracket Engine:**
  - Server-side or daemon-monitored One-Cancels-the-Other (`OCO`) brackets so dragging a TP or SL line on the chart atomically amends the live exchange order ID with sub-50ms round-trip confirmation.

### `v1.6` — Hard-Coded Rust Risk Engine ("Unbypassable Prop-Desk Guardrails")
- **Pre-Trade Rust Gatekeeper (`RiskEngine` sitting strictly between UI/AI and `BrokerAdapter`):**
  - **Max Risk Per Trade Cap** (e.g., hard reject any order risking `> 1.5%` of account equity or missing a Stop-Loss).
  - **Daily Drawdown Lockout & Tilt Circuit Breaker** (e.g., if realized + unrealized daily loss hits `-3.0%`, automatically flatten open exposure and lock live order submission until next UTC/session reset — cannot be overridden by AI agents).
  - **Max Correlated Exposure & Leverage Guard** (blocks stacking correlated longs beyond portfolio beta cap).

## Phase 4 (`v1.7` – `v1.8`): Autonomous Macro/Earnings/Options GEX Intelligence & Voice Agents

### `v1.7` — Fundamental, SEC Filing, Options Flow & Macro Calendar Fusion (`crates/candel-intel`)
- **On-Chart Catalyst & Event Timeline:**
  - Plot **Earnings (`EPS` est vs actual)**, **FOMC / CPI / NFP macro releases**, **Dividends/Splits**, and **SEC Form 4 / 13F / 8-K filings** directly along the chart X-axis with 1-click AI summary popovers.
- **Options Chain, GEX (Gamma Exposure) & Implied Volatility Surface:**
  - Compute Zero-Gamma flip level, Call Wall, Put Wall, and Expected Move cones (`±1σ` Friday expiry cone) plotted directly on the underlying equity/ETF price chart.

### `v1.8` — Multi-Timeframe Autonomous Research Agents & Voice-to-Chart Copilot
- **Top-Down MTF Synthesis Pipeline:**
  - Single prompt (`"Run full top-down desk prep on NVDA"`) autonomously fetches `1W` + `1D` + `4H` + `15m` candles in Rust, maps HTF institutional supply/demand & AVWAPs onto timeframe-scoped layers (`TimeframeVisibility`), runs walk-forward regime backtests, and outputs an actionable session gameplan.
- **Streaming Tool-Call Execution & Local Whisper/STT Hotkey (`Alt+Space`):**
  - Push-to-talk voice commands (*"Anchor VWAP to yesterday's low and size a 1% risk long to session high"*) transcribed locally and executed live on the `CommandBus`.

## Phase 5 (`v1.9` – `v2.0`): Distributed Quant Cluster, Portfolio Backtester & WebGPU Terminal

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
  - Zero-account, zero-cloud-custody sync of drawings, watchlists, alerts, and paper/live journals between desktop, headless `candel-daemon` home server, and mobile companion via WireGuard/Tailscale or relay-blinded encrypted snapshots.
- **Mobile Companion (`iOS` & `Android` via `wry`/`tauri-mobile`):**
  - Instant push notifications with rendered chart PNG snapshots when `candel-daemon` fires a structural alert, live position PnL monitor, and 1-tap emergency position flatten / kill-switch.
- **Open Quant Hub:**
  - Git-backed decentralized registry for sharing verified `.candel` strategies, `.wasm` orderflow indicators, and reproducible walk-forward tear sheets with cryptographic dataset hashes.
