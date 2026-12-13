# Candel (`candel.app`) — Master Engineering Roadmap (`v1.0` → `v3.0`)

## Shipped Baseline: `v1.0.0` GA *(Completed)*
- **Core & Compute (`candel-core`, `candel-compute`, `candel-store`):** `1e-8` fixed-point `Price`/`Quantity`, unified `ChartCommand` event bus with 100% Human–AI parity, `O(1)` incremental indicators, Daily Session & Click-to-Anchor VWAP (`AVWAP`), Visible Range & Fixed-Range Volume Profile (`VPVR`/`FRVP` with POC & 70% Value Area), Heikin Ashi / Renko / Line Break / Kagi transforms, and local binary candle store.
- **Multi-Asset Feeds (`candel-feed`):** Live US & global Stocks and ETFs (Yahoo Finance `query1`/`query2` redundancy + 4H aggregation) and Crypto spot (Binance primary + Coinbase automatic geo-fallback + live trade WebSocket stream).
- **Frameless Native Desktop Shell (`candel-desktop`):** ~4.8 MB `tao` + `wry` native shell styled with the `MA Music` island design system, synced `1×1` / `2×1` / `2×2` multi-chart split grid, Object Tree, disk-persisted per-symbol workspaces (`workspace_v1.json`), and SHA-256 verified GitHub Releases auto-updater.
- **Execution, Scripting & Multimodal AI (`candel-script`, `candel-backtest`, `candel-ai`):** Live Paper Trading desk with Risk-% sizing, draggable on-chart Entry/TP/SL/Limit lines, AI Trade Coach, fuel-sandboxed scripting, 500-run Monte Carlo Strategy Tester, Bar Replay scissor player, `Ctrl+J` Multimodal Vision Copilot, 4-Agent Market Council, 70/30 Walk-Forward Strategy Lab, MCP server (`candel-daemon`), and 1-click `/v1/models` auto-discovery for local `vLLM` / `llama.cpp` / `Ollama` / proxy endpoints.

---

## Phase 1 (`v1.1` – `v1.2`): L2/L3 Microstructure, Footprint Charts & GPU Liquidity Heatmaps

### `v1.1` — True L2/L3 Orderbook Engine & DOM Execution Ladder (`crates/candel-orderflow`)
- **Lock-Free Orderbook Reconstruction (`L2Book` / `L3Queue`):**
  - Sequence-verified WebSocket diff + REST snapshot synchronization for **Binance Futures/Spot (`depth@100ms`)**, **Bybit v5**, **Coinbase Advanced**, **Hyperliquid L2/L4**, and **Polygon/Databento Equities L2**.
  - B-Tree fixed-tick price ladder with SIMD-accelerated depth aggregation, bid/ask imbalance ratios, spoofing/pulling velocity trackers, and iceberg absorption detection.
- **Interactive DOM (Depth of Market) Ladder Pane:**
  - Dockable 1-click DOM ladder next to any chart pane: click Bid column to place resting Buy Limit, click Ask column to place Sell Limit, drag orders up/down price rungs, and display live cumulative delta + resting liquidity bars per tick.

### `v1.2` — Bid×Ask Footprint Clusters, TPO Market Profile & Liquidity Heatmap
- **Footprint / Cluster Chart Modes (`ChartType::VolumeFootprint`):**
  - Per-bar price×side matrix rendering Bid Volume × Ask Volume, Diagonal Imbalances (`>= 300%` stacked imbalance highlights), Bar Delta, Cumulative Volume Delta (`CVD`), and unfinished auction markers.
- **CME TPO (Time Price Opportunity) Market Profile (`ChartType::MarketProfileTpo`):**
  - 30-minute lettered session blocks (`A`–`Z`), Initial Balance (`IBH`/`IBL`), Single Prints, Poor Highs/Lows, Naked POC rays automatically extended across future sessions until tested.
- **Historical Resting Liquidity Heatmap (Bookmap-Style GPU Layer):**
  - Ring-buffered historical L2 depth matrix rendered via WebGL2 / WebGPU texture shaders behind candlesticks so traders and Vision AI can see resting limit walls, liquidity pulls, and stop-runs visually.

---

## Phase 2 (`v1.3` – `v1.4`): Complete TradingView Drawing Catalog, Pine Transpiler & WASM Plugin SDK

### `v1.3` — Advanced Geometric, Harmonic, Elliott & Gann Drawing Suite
- **Interactive Multi-Anchor Geometry (`candel-core` + Canvas Hit-Tester):**
  - Full interactive creation & handle editing for **Andrews / Schiff / Modified Schiff Pitchforks**, **Fib Time Zones**, **Fib Speed Resistance Fans & Circles**, **Trend-Based Fib Extensions (3-point)**, **Gann Box / Square / Fan**, **XABCD Harmonics** (auto-labeled Gartley/Bat/Butterfly/Crab ratio badges), **1-2-3-4-5 / A-B-C Elliott Wave** impulse/correction chains, **Rotated Rectangles**, and **Bars Pattern / Ghost Feed** projections.
- **Multi-Condition Expression Alerts & Webhook Dispatcher:**
  - Visual & DSL alert builder combining price, drawing intersections (*"Alert when NVDA crosses Trendline #1 while RSI 14 < 35"*), indicator crossovers, and volume spikes — with desktop OS notifications, Telegram/Discord webhooks, and `candel-daemon` 24/7 background evaluation.

### `v1.4` — Pine Script v5 Transpiler & Sandboxed WASM Extension Registry (`crates/candel-wasm`)
- **Pine Script Subset-to-Candel Transpiler:**
  - AST translator importing common TradingView Pine v5 `indicator()` and `strategy()` scripts (`ta.ema`, `ta.rsi`, `ta.macd`, `ta.supertrend`, `strategy.entry`, `strategy.exit`, `plot`, `hline`, `fill`) directly into `candel-script`.
- **`wasmtime` Component-Model Plugin Host:**
  - Compile custom indicators, execution algorithms (TWAP/VWAP/Iceberg), and data feed adapters in Rust, C, Zig, or AssemblyScript to `.wasm` modules with deterministic CPU fuel caps, zero filesystem/network ambient authority, and 1-click local folder hot-reload.

---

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
  - **Max Correlated Exposure & Leverage Guard** (blocks stacking 4 correlated crypto/tech longs beyond portfolio beta cap).

---

## Phase 4 (`v1.7` – `v1.8`): Autonomous Macro/Earnings/On-Chain Intelligence & Agent Workflows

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

---

## Phase 5 (`v1.9` – `v2.0`): Distributed Quant Cluster, Portfolio Backtester & WebGPU Terminal

### `v1.9` — Multi-Asset Portfolio Backtester & Parameter Surface Heatmaps
- **Cross-Sectional Portfolio Engine:**
  - Backtest multi-symbol rotation, pairs trading / stat-arb cointegration, dynamic Kelly/volatility-targeted sizing, funding-rate carry, and realistic L2 orderbook queue-position fill simulation.
- **3D Parameter Stability & Walk-Forward Matrix:**
  - Parallel `rayon` multi-core parameter sweep across 10,000+ combinations in seconds, rendering parameter plateau heatmaps (detecting fragile curve-fit spikes vs robust profitable plateaus) + Deflated Sharpe Ratio (`DSR`) & Combinatorial Purged Cross-Validation (`CPCV`).
- **Distributed LAN Worker Offload:**
  - Offload massive tick-level sweeps or local `vLLM` agent council batches from a thin laptop to a home server or `candel-daemon` node over mDNS/TLS.

### `v2.0` — Full Offline-Capable Browser WASM/WebGPU Terminal (`candel.app/app`) & Signed Builds
- **Zero-Install Browser Terminal (`crates/*` compiled to `wasm32-unknown-unknown`):**
  - Run the exact same Rust `CommandBus`, `candel-compute` VPVR/indicators, `candel-script` compiler, and `candel-backtest` Monte Carlo engine inside `candel.app/app` on GitHub Pages with IndexedDB workspace persistence.
- **EV Code Signing & Apple Notarization:**
  - Automated Authenticode signing for Windows `.exe`, Apple Developer ID notarization for macOS Universal (`.dmg` `x86_64` + `aarch64`), and Flathub / WinGet / Homebrew Cask official package formulas.

---

## Phase 6 (`v2.5` – `v3.0`): Encrypted P2P Sync, Mobile Companion & Open Quant Ecosystem

- **End-to-End Encrypted P2P Workspace Sync (`XChaCha20-Poly1305` + CRDT `CommandBus` Log):**
  - Zero-account, zero-cloud-custody sync of drawings, watchlists, alerts, and paper/live journals between your Windows desktop, Linux workstation, headless `candel-daemon` home server, and mobile companion via WireGuard/Tailscale or relay-blinded encrypted snapshots.
- **Mobile Companion (`iOS` & `Android` via `wry`/`tauri-mobile`):**
  - Instant push notifications with rendered chart PNG snapshots when `candel-daemon` fires a structural alert, live position PnL monitor, and 1-tap emergency position flatten / kill-switch.
- **Open Quant Hub:**
  - Git-backed decentralized registry for sharing verified `.candel` strategies, WASM orderflow indicators, and reproducible walk-forward tear sheets with cryptographic dataset hashes.
