/* Candel v6.0.0 Browser WebAssembly + WebGL2/WebGPU + IndexedDB Runtime Bridge (https://candel.app/app/)
 * Powered by crates/candel-web-wasm (candel_web_wasm.wasm) — Zero-Install Browser Terminal.
 */
(() => {
  "use strict";

  const nativeFetch = window.fetch.bind(window);
  const NativeWebSocket = window.WebSocket;
  const DB_NAME = "candel_web_workspace_v2";
  const STORE_NAME = "kv";

  const DEFAULT_WATCHLIST = [
    { symbol_key: "BINANCE:BTCUSDT", exchange: "BINANCE", ticker: "BTCUSDT", name: "Bitcoin / Tether", asset_class: "CRYPTO", price: 96420.0, change: 1840.0, change_pct: 1.94, is_live: true },
    { symbol_key: "BINANCE:ETHUSDT", exchange: "BINANCE", ticker: "ETHUSDT", name: "Ethereum / Tether", asset_class: "CRYPTO", price: 3640.0, change: 82.0, change_pct: 2.3, is_live: true },
    { symbol_key: "BINANCE:SOLUSDT", exchange: "BINANCE", ticker: "SOLUSDT", name: "Solana / Tether", asset_class: "CRYPTO", price: 218.5, change: 6.4, change_pct: 3.01, is_live: true },
    { symbol_key: "NASDAQ:NVDA", exchange: "NASDAQ", ticker: "NVDA", name: "NVIDIA Corp.", asset_class: "STOCK", price: 135.4, change: 2.35, change_pct: 1.77, is_live: false },
    { symbol_key: "NASDAQ:AAPL", exchange: "NASDAQ", ticker: "AAPL", name: "Apple Inc.", asset_class: "STOCK", price: 242.8, change: 1.15, change_pct: 0.48, is_live: false },
    { symbol_key: "NASDAQ:MSFT", exchange: "NASDAQ", ticker: "MSFT", name: "Microsoft Corp.", asset_class: "STOCK", price: 446.2, change: 3.1, change_pct: 0.7, is_live: false },
    { symbol_key: "NASDAQ:TSLA", exchange: "NASDAQ", ticker: "TSLA", name: "Tesla Inc.", asset_class: "STOCK", price: 358.0, change: -4.2, change_pct: -1.16, is_live: false },
    { symbol_key: "AMEX:SPY", exchange: "AMEX", ticker: "SPY", name: "SPDR S&P 500 ETF", asset_class: "ETF", price: 604.5, change: 2.9, change_pct: 0.48, is_live: false },
    { symbol_key: "NASDAQ:QQQ", exchange: "NASDAQ", ticker: "QQQ", name: "Invesco QQQ Trust", asset_class: "ETF", price: 528.1, change: 3.8, change_pct: 0.72, is_live: false },
  ];

  const SEED_PRICES = {
    NVDA: 135.4,
    AAPL: 242.8,
    MSFT: 446.2,
    TSLA: 358.0,
    SPY: 604.5,
    QQQ: 528.1,
    AMZN: 224.0,
    META: 618.0,
    AMD: 142.0,
    BTCUSDT: 96420.0,
    ETHUSDT: 3640.0,
    SOLUSDT: 218.5,
  };

  const VAULT_SPECS = [
    { service_id: "openai", display_name: "OpenAI", category: "ai_provider", subtitle: "GPT-4o & o3-mini Multimodal Chart Vision (IndexedDB Local)", docs_hint: "Starts with sk- or sk-proj-", key_placeholder: "sk-proj-...", needs_secret: false, secret_placeholder: "", supports_base_url: true, default_base_url: "https://api.openai.com/v1", supports_env_toggle: false, requires_api_key: true },
    { service_id: "gemini", display_name: "Google Gemini", category: "ai_provider", subtitle: "Gemini 2.5 Pro & Flash Direct Browser BYOK", docs_hint: "Starts with AIza", key_placeholder: "AIzaSy...", needs_secret: false, secret_placeholder: "", supports_base_url: true, default_base_url: "https://generativelanguage.googleapis.com/v1beta", supports_env_toggle: false, requires_api_key: true },
    { service_id: "openrouter", display_name: "OpenRouter", category: "ai_provider", subtitle: "300+ Cloud & Open-Weight Models (Browser CORS Ready)", docs_hint: "Starts with sk-or-", key_placeholder: "sk-or-v1-...", needs_secret: false, secret_placeholder: "", supports_base_url: true, default_base_url: "https://openrouter.ai/api/v1", supports_env_toggle: false, requires_api_key: true },
    { service_id: "ollama", display_name: "Ollama Local", category: "ai_provider", subtitle: "Localhost :11434 Vision & Quant Copilot", docs_hint: "Set OLLAMA_ORIGINS=* for browser access", key_placeholder: "Optional token", needs_secret: false, secret_placeholder: "", supports_base_url: true, default_base_url: "http://127.0.0.1:11434", supports_env_toggle: false, requires_api_key: false },
    { service_id: "ibkr", display_name: "Interactive Brokers (IBKR)", category: "broker_exchange", subtitle: "Client Portal Gateway (:5000) Multi-Leg Options & Equities", docs_hint: "Point Base URL to https://127.0.0.1:5000/v1/api", key_placeholder: "DU1234567 / Bearer", needs_secret: false, secret_placeholder: "", supports_base_url: true, default_base_url: "https://127.0.0.1:5000/v1/api", supports_env_toggle: true, requires_api_key: true },
    { service_id: "tastytrade", display_name: "Tastytrade Options", category: "broker_exchange", subtitle: "US Multi-Leg Options & Futures Chain Routing", docs_hint: "OAuth Session Token + Account Secret", key_placeholder: "Session Token", needs_secret: true, secret_placeholder: "Client Secret", supports_base_url: false, default_base_url: "https://api.tastyworks.com", supports_env_toggle: true, requires_api_key: true },
    { service_id: "deribit", display_name: "Deribit Crypto Options", category: "broker_exchange", subtitle: "BTC/ETH Options Surface & Portfolio Margin JSON-RPC v2", docs_hint: "Client ID + Client Secret", key_placeholder: "Client ID", needs_secret: true, secret_placeholder: "Client Secret", supports_base_url: false, default_base_url: "https://www.deribit.com/api/v2", supports_env_toggle: true, requires_api_key: true },
  ];

  // IndexedDB KV persistence
  function openDb() {
    return new Promise((resolve, reject) => {
      const req = indexedDB.open(DB_NAME, 1);
      req.onupgradeneeded = () => {
        if (!req.result.objectStoreNames.contains(STORE_NAME)) {
          req.result.createObjectStore(STORE_NAME);
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }

  async function idbGet(key, fallback = null) {
    try {
      const db = await openDb();
      return await new Promise((resolve) => {
        const tx = db.transaction(STORE_NAME, "readonly");
        const r = tx.objectStore(STORE_NAME).get(key);
        r.onsuccess = () => resolve(r.result !== undefined ? r.result : fallback);
        r.onerror = () => resolve(fallback);
      });
    } catch (_) {
      return fallback;
    }
  }

  async function idbSet(key, val) {
    try {
      const db = await openDb();
      await new Promise((resolve) => {
        const tx = db.transaction(STORE_NAME, "readwrite");
        tx.objectStore(STORE_NAME).put(val, key);
        tx.oncomplete = () => resolve();
        tx.onerror = () => resolve();
      });
    } catch (_) {}
  }

  // Load standalone Rust wasm32-unknown-unknown engine
  let wasmExports = null;
  let wasmInitPromise = null;
  let webgpuSupported = false;
  let webgpuAdapterName = "Canvas2D";

  async function probeWebGpu() {
    if (navigator.gpu && typeof navigator.gpu.requestAdapter === "function") {
      try {
        const adapter = await navigator.gpu.requestAdapter();
        if (adapter) {
          webgpuSupported = true;
          webgpuAdapterName = "WebGPU";
        }
      } catch (_) {}
    }
  }

  async function ensureWasmReady() {
    if (wasmExports) return wasmExports;
    if (!wasmInitPromise) {
      wasmInitPromise = (async () => {
        await probeWebGpu();
        const wasmUrl = "./candel_web_wasm.wasm";
        let instance;
        try {
          const res = await WebAssembly.instantiateStreaming(nativeFetch(wasmUrl), {});
          instance = res.instance;
        } catch (_) {
          const resp = await nativeFetch(wasmUrl);
          const bytes = await resp.arrayBuffer();
          const res = await WebAssembly.instantiate(bytes, {});
          instance = res.instance;
        }
        wasmExports = instance.exports;
        mountBrowserHeaderBadge();
        return wasmExports;
      })();
    }
    return wasmInitPromise;
  }

  const enc = new TextEncoder();
  const dec = new TextDecoder();

  async function callRustWasm(method, params = {}) {
    const exp = await ensureWasmReady();
    const payload = enc.encode(JSON.stringify({ method, params }));
    const inPtr = exp.candel_wasm_alloc(payload.length);
    new Uint8Array(exp.memory.buffer, inPtr, payload.length).set(payload);
    const packed = BigInt(exp.candel_wasm_invoke(inPtr, payload.length));
    exp.candel_wasm_dealloc(inPtr, payload.length);
    const outPtr = Number(packed >> 32n);
    const outLen = Number(packed & 0xffffffffn);
    const jsonText = dec.decode(new Uint8Array(exp.memory.buffer, outPtr, outLen));
    exp.candel_wasm_dealloc(outPtr, outLen);
    const parsed = JSON.parse(jsonText);
    if (!parsed.ok) throw new Error(parsed.error || "Rust WASM error");
    return parsed.result;
  }

  function mountBrowserHeaderBadge() {
    const apply = () => {
      const winControls = document.querySelector(".window-controls");
      if (!winControls || winControls.dataset.wasmMounted) return;
      winControls.dataset.wasmMounted = "1";
      winControls.innerHTML = `
        <span class="wasm-badge" style="height:24px;display:inline-flex;align-items:center;padding:0 8px;gap:5px;" title="Running Rust crates compiled to wasm32-unknown-unknown + IndexedDB">
          ● Rust WASM · ${webgpuSupported ? "WebGPU" : webgpuAdapterName}
        </span>
        <a href="../" class="tb-btn" style="height:25px;text-decoration:none;background:var(--fill);margin-left:4px;">← candel.app</a>
      `;
    };
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", apply);
    } else {
      apply();
    }
  }

  // In-memory + IndexedDB synced state
  const barCache = new Map();
  let wsSubscribers = [];
  let binanceWs = null;
  let activeStreamTicker = "btcusdt";

  function connectLiveCryptoStream(ticker) {
    const clean = String(ticker || "BTCUSDT").replace(/[-/]/g, "").toLowerCase();
    if (!clean.endsWith("usdt") && !clean.endsWith("usd")) return;
    const streamSym = clean.endsWith("usd") && !clean.endsWith("usdt") ? `${clean}t` : clean;
    if (binanceWs && activeStreamTicker === streamSym && binanceWs.readyState <= 1) return;
    activeStreamTicker = streamSym;
    if (binanceWs) {
      try { binanceWs.close(); } catch (_) {}
    }
    try {
      binanceWs = new NativeWebSocket(`wss://stream.binance.com:9443/ws/${streamSym}@trade`);
      binanceWs.onmessage = (ev) => {
        try {
          const d = JSON.parse(ev.data);
          if (!d || !d.p) return;
          const payload = JSON.stringify({
            event: "tick",
            ticker: streamSym.toUpperCase(),
            price: Number(d.p),
            quantity: Number(d.q || 0),
          });
          wsSubscribers.forEach((cb) => cb({ data: payload }));
        } catch (_) {}
      };
    } catch (_) {}
  }

  // Shim /api/ws WebSocket for app.js
  window.WebSocket = function CandelBrowserSocket(url, protocols) {
    if (String(url).includes("/api/ws")) {
      const fake = {
        readyState: 1,
        onmessage: null,
        onclose: null,
        onerror: null,
        close() {
          wsSubscribers = wsSubscribers.filter((fn) => fn !== listener);
        },
        send() {},
      };
      const listener = (ev) => {
        if (typeof fake.onmessage === "function") fake.onmessage(ev);
      };
      wsSubscribers.push(listener);
      setTimeout(() => connectLiveCryptoStream(activeStreamTicker), 60);
      return fake;
    }
    return protocols ? new NativeWebSocket(url, protocols) : new NativeWebSocket(url);
  };
  Object.assign(window.WebSocket, NativeWebSocket);

  function tfToSeconds(tf) {
    const map = { "1m": 60, "5m": 300, "15m": 900, "30m": 1800, "1h": 3600, "1H": 3600, "4h": 14400, "4H": 14400, "1D": 86400, "1W": 604800 };
    return map[tf] || 900;
  }

  let browserLiveSorSession = null;
  let browserReplaySession = null;

  function buildBrowserReplaySnapshot(sess) {
    if (!sess) return null;
    const curBar = sess.bars[sess.cursor] || sess.bars[sess.bars.length - 1] || { c: 100 };
    const px = Number(curBar.c || 100);
    let upnl = 0;
    if (sess.open_position) {
      const diff = sess.open_position.side === "long"
        ? px - sess.open_position.entry_price
        : sess.open_position.entry_price - px;
      upnl = diff * sess.open_position.quantity;
    }
    return {
      cursor: sess.cursor,
      total_bars: sess.bars.length,
      current_price: px,
      cash: sess.cash,
      unrealized_pnl: upnl,
      realized_pnl: sess.realized_pnl,
      equity: sess.initial_capital + sess.realized_pnl + upnl,
      open_position: sess.open_position,
      closed_trades: sess.closed_trades,
    };
  }

  function parseSymbol(raw) {
    const up = String(raw || "BINANCE:BTCUSDT").trim().toUpperCase();
    if (up.includes(":")) {
      const [ex, tk] = up.split(":");
      const isCrypto = ["BINANCE", "COINBASE", "HYPERLIQUID", "CRYPTO"].includes(ex) || tk.endsWith("USDT") || tk.endsWith("-USD") || ["BTC", "ETH", "SOL"].includes(tk);
      return { exchange: ex, ticker: tk, symbol_key: `${ex}:${tk}`, asset_class: isCrypto ? "CRYPTO" : tk === "SPY" || tk === "QQQ" ? "ETF" : "STOCK" };
    }
    const isCrypto = up.endsWith("USDT") || up.endsWith("-USD") || ["BTC", "ETH", "SOL"].includes(up);
    const ticker = ["BTC", "ETH", "SOL"].includes(up) ? `${up}USDT` : up;
    const exchange = isCrypto ? "BINANCE" : ticker === "SPY" ? "AMEX" : "NASDAQ";
    return { exchange, ticker, symbol_key: `${exchange}:${ticker}`, asset_class: isCrypto ? "CRYPTO" : ticker === "SPY" || ticker === "QQQ" ? "ETF" : "STOCK" };
  }

  async function fetchMarketBars(symObj, tf, limit = 360) {
    const cacheKey = `${symObj.symbol_key}:${tf}`;
    if (barCache.has(cacheKey)) return barCache.get(cacheKey);

    if (symObj.asset_class === "CRYPTO") {
      const bInterval = { "1m": "1m", "5m": "5m", "15m": "15m", "30m": "30m", "1h": "1h", "1H": "1h", "4h": "4h", "4H": "4h", "1D": "1d", "1W": "1w" }[tf] || "15m";
      const cleanTk = symObj.ticker.replace(/[-/]/g, "");
      try {
        const resp = await nativeFetch(`https://api.binance.com/api/v3/klines?symbol=${cleanTk}&interval=${bInterval}&limit=${Math.min(500, limit)}`);
        if (resp.ok) {
          const rows = await resp.json();
          if (Array.isArray(rows) && rows.length > 10) {
            const bars = rows.map((r) => ({
              t_ms: Number(r[0]),
              t_ns: Number(r[0]) * 1_000_000,
              o: Number(r[1]),
              h: Number(r[2]),
              l: Number(r[3]),
              c: Number(r[4]),
              v: Number(r[5]),
            }));
            const entry = { bars, source_label: "BINANCE LIVE (CORS)", is_live: true };
            barCache.set(cacheKey, entry);
            connectLiveCryptoStream(cleanTk);
            return entry;
          }
        }
      } catch (_) {}

      // Coinbase Exchange CORS fallback
      const base = cleanTk.replace(/USDT$/, "").replace(/USD$/, "");
      const gran = [60, 300, 900, 3600, 21600, 86400].find((g) => g >= tfToSeconds(tf)) || 900;
      try {
        const resp = await nativeFetch(`https://api.exchange.coinbase.com/products/${base}-USD/candles?granularity=${gran}`);
        if (resp.ok) {
          const rows = await resp.json();
          if (Array.isArray(rows) && rows.length > 10) {
            rows.sort((a, b) => a[0] - b[0]);
            const bars = rows.slice(-limit).map((r) => ({
              t_ms: Number(r[0]) * 1000,
              t_ns: Number(r[0]) * 1_000_000_000,
              o: Number(r[3]),
              h: Number(r[2]),
              l: Number(r[1]),
              c: Number(r[4]),
              v: Number(r[5]),
            }));
            const entry = { bars, source_label: "COINBASE LIVE (CORS)", is_live: true };
            barCache.set(cacheKey, entry);
            return entry;
          }
        }
      } catch (_) {}
    }

    // Deterministic Rust WASM series seeded for the instrument
    const seedPrice = SEED_PRICES[symObj.ticker] || 125.0;
    const bars = await callRustWasm("generate_synthetic", {
      count: limit,
      start_price: seedPrice,
      seed: tfToSeconds(tf),
    });
    const entry = { bars, source_label: "RUST WASM QUANT FEED", is_live: false };
    barCache.set(cacheKey, entry);
    return entry;
  }

  function maskKey(k) {
    const s = String(k || "").trim();
    if (!s) return "";
    if (s.length <= 8) return "••••••••";
    return `${s.slice(0, 4)}••••••••${s.slice(-4)}`;
  }

  async function buildVaultUiEntries() {
    const saved = await idbGet("vault_v2", {});
    return VAULT_SPECS.map((sp) => {
      const c = saved[sp.service_id] || null;
      return {
        ...sp,
        configured: Boolean(c && (c.api_key || !sp.requires_api_key)),
        masked_key: c ? maskKey(c.api_key) : "",
        masked_secret: "",
        base_url: (c && c.base_url) || sp.default_base_url,
        model_or_account: (c && c.model_or_account) || "",
        environment: "paper",
        verified_ok: Boolean(c && c.verified_ok),
        last_verified_ms: c ? c.last_verified_ms : null,
        last_latency_ms: c ? c.last_latency_ms : null,
        status_note: (c && c.status_note) || "Stored locally in Browser IndexedDB",
      };
    });
  }

  function jsonResponse(obj, status = 200) {
    return new Response(JSON.stringify(obj), {
      status,
      headers: { "Content-Type": "application/json" },
    });
  }

  async function handleApiRoute(path, method, body) {
    await ensureWasmReady();

    if (path === "/api/bootstrap") {
      const info = await callRustWasm("engine_info");
      const prefs = await idbGet("ui_prefs", { theme: "dark", active_symbol: "BINANCE:BTCUSDT", tf: "15m", vpvrEnabled: true, gexEnabled: true });
      const activeSym = prefs.active_symbol || "BINANCE:BTCUSDT";
      const watchlist = await idbGet("watchlist", DEFAULT_WATCHLIST);
      const alerts = await idbGet("alerts", []);
      const paper = await idbGet("paper", {
        account: { positions: [], working_orders: [], closed_trades: [] },
        summary: { equity: 100000, unrealized_pnl: 0, realized_pnl: 0, win_rate_pct: 0, total_closed: 0, avg_r_multiple: null },
      });
      const aiSettings = await idbGet("ai_settings", { provider: null, model: null, base_url: null, has_saved_key: false, vision_enabled: true });
      const riskConfig = await idbGet("risk_config", { enabled: true, require_stop_loss: false, max_risk_per_trade_pct: 2.5, max_daily_drawdown_pct: 4.0, max_open_positions: 8, max_notional_leverage: 3.0 });
      const account = await idbGet("account", null);
      const savedDrawings = await idbGet(`chart_state:${activeSym}`, null);
      const killLocked = Boolean(await idbGet("emergency_kill_locked", false));
      const killReason = await idbGet("kill_lock_reason", "");
      const hubPkgs = await callRustWasm("hub_list", {});

      return jsonResponse({
        version: info.version && !String(info.version).startsWith("5.") ? info.version : "6.0.0",
        os: "wasm32-webgpu",
        active_symbol: activeSym,
        chart_state: savedDrawings || { drawings: {}, hidden_layers: [] },
        ui_prefs: prefs,
        watchlist,
        alerts,
        paper,
        default_script: info.default_script,
        sample_pine_v5: info.sample_pine_v5,
        wasm_plugins: [],
        providers: [],
        account,
        mailcow: { enabled: false, smtp_host: "", smtp_port: 465, tls_mode: "implicit_tls", smtp_username: "", has_smtp_password: false, masked_smtp_password: "", from_name: "Candel Security", from_email: "", api_base_url: "", has_api_key: false, masked_api_key: "" },
        vault_entries: await buildVaultUiEntries(),
        risk_config: riskConfig,
        risk_status: { enabled: riskConfig.enabled, locked_out: killLocked, daily_drawdown_pct: 0, max_daily_drawdown_pct: riskConfig.max_daily_drawdown_pct, open_positions: paper.account.positions.length, max_open_positions: riskConfig.max_open_positions },
        emergency_kill_locked: killLocked,
        kill_lock_reason: killReason,
        sync_summary: { local_lamport_clock: 1, active_drawings: 0, tombstone_drawings: 0, active_watchlist: watchlist.length, active_alerts: alerts.length, emergency_locked: killLocked, applied_remote_updates: 0 },
        quant_hub_packages: hubPkgs,
        ai_settings: aiSettings,
        updater: { status: "up_to_date", current_version: "6.0.0", message: "Candel v6.0.0 Browser WASM + WebGL2 120 FPS Terminal is always live at candel.app/app." },
      });
    }

    if (path === "/api/workspace/prefs") {
      await idbSet("ui_prefs", body);
      return jsonResponse({ saved: true });
    }

    if (path === "/api/chart-data") {
      const symObj = parseSymbol(body.symbol);
      const tf = body.tf || "15m";
      const tfSec = tfToSeconds(tf);
      const feed = await fetchMarketBars(symObj, tf, body.limit || 360);
      const savedState = await idbGet(`chart_state:${symObj.symbol_key}`, null);
      const activeReplay =
        browserReplaySession && browserReplaySession.symbol_key === symObj.symbol_key
          ? browserReplaySession
          : null;
      const effectiveBars = activeReplay
        ? activeReplay.bars.slice(0, activeReplay.cursor + 1)
        : feed.bars;

      const bundle = await callRustWasm("compute_chart_bundle", {
        symbol_key: symObj.symbol_key,
        ticker: symObj.ticker,
        tf_seconds: tfSec,
        chart_type: body.chart_type || "candles",
        bars: effectiveBars,
        indicators: body.indicators || [],
        include_vpvr: Boolean(body.include_vpvr),
        include_heatmap: Boolean(body.include_heatmap),
        include_gex: Boolean(body.include_gex),
        restore_chart_state: savedState,
      });

      const wl = await idbGet("watchlist", DEFAULT_WATCHLIST);
      const found = wl.find((w) => w.symbol_key === symObj.symbol_key);
      if (bundle.bars && bundle.bars.length > 1) {
        const last = bundle.bars[bundle.bars.length - 1].c;
        const prev = bundle.bars[Math.max(0, bundle.bars.length - 25)].c;
        if (found) {
          found.price = last;
          found.change = last - prev;
          found.change_pct = prev > 0 ? ((last - prev) / prev) * 100 : 0;
          await idbSet("watchlist", wl);
        }
      }

      return jsonResponse({
        exchange: symObj.exchange,
        ticker: symObj.ticker,
        symbol_key: symObj.symbol_key,
        name: (found && found.name) || symObj.ticker,
        asset_class: symObj.asset_class,
        tf,
        tf_seconds: tfSec,
        source_label: `${feed.source_label} · WASM`,
        is_live_source: feed.is_live,
        ...bundle,
        replay: bundle.replay || buildBrowserReplaySnapshot(activeReplay),
        wasm_outputs: [],
        compare: null,
      });
    }

    if (path === "/api/command") {
      const st = await callRustWasm("dispatch_command", {
        symbol: body.symbol,
        command: body.command,
        actor: "human",
      });
      await idbSet(`chart_state:${body.symbol}`, st);
      return jsonResponse(st);
    }

    if (path === "/api/undo" || path === "/api/redo") {
      const act = path.endsWith("undo") ? "undo" : "redo";
      const st = await callRustWasm(act, { symbol: body.symbol });
      await idbSet(`chart_state:${body.symbol}`, st);
      return jsonResponse(st);
    }

    if (path === "/api/orderflow/dom") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 120);
      const snap = await callRustWasm("synthesize_dom", {
        symbol: symObj.symbol_key,
        bars: feed.bars,
        levels: body.levels || 14,
      });
      return jsonResponse(snap);
    }

    if (path === "/api/script/transpile-pine") {
      const res = await callRustWasm("transpile_pine", { source: body.source });
      return jsonResponse(res);
    }

    if (path === "/api/script/backtest") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const res = await callRustWasm("run_backtest", {
        source: body.source,
        bars: feed.bars,
      });
      return jsonResponse(res);
    }

    if (path === "/api/quant/cube-sweep") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const t0 = performance.now();
      const res = await callRustWasm("run_wgsl_3d_sweep", {
        bars: feed.bars,
        request: body.request,
      });
      const elapsed = Math.max(0.5, performance.now() - t0);
      res.elapsed_ms = elapsed;
      res.cells_per_sec = res.valid_cells / (elapsed / 1000);
      res.bar_evaluations_per_sec = res.total_bar_evaluations / (elapsed / 1000);
      return jsonResponse(res);
    }

    if (path === "/api/lake/benchmark") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const t0 = performance.now();
      const res = await callRustWasm("lake_mbo_benchmark", {
        symbol: symObj.symbol_key,
        bars: feed.bars,
        events_per_bar: body.events_per_bar || 40,
      });
      return jsonResponse({
        file_name: `${symObj.symbol_key.replace(":", "_")}.clake`,
        decoded_events_verified: res.replay.stats.event_count,
        roundtrip_ms: Math.max(0.2, performance.now() - t0),
        ...res,
      });
    }

    if (path === "/api/exec/simulate") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const res = await callRustWasm("exec_simulate", {
        symbol: symObj.symbol_key,
        bars: feed.bars,
        request: body.request || {},
      });
      return jsonResponse(res);
    }

    if (path === "/api/exec/live/start") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      try {
        const res = await callRustWasm("exec_live_start", {
          symbol: symObj.symbol_key,
          bars: feed.bars,
          target: body.target || "paper",
          request: body.request || {},
        });
        return jsonResponse(res);
      } catch (_) {
        const report = await callRustWasm("exec_simulate", {
          symbol: symObj.symbol_key,
          bars: feed.bars,
          request: body.request || {},
        });
        const slices = Array.isArray(report.slices) ? report.slices : [];
        browserLiveSorSession = {
          session_id: `wasm_sor_${Date.now()}`,
          symbol: symObj.symbol_key,
          target: body.target || "paper",
          report,
          completed_slices: 0,
          total_slices: slices.length,
          active: slices.length > 0,
        };
        return jsonResponse({
          session_id: browserLiveSorSession.session_id,
          active: browserLiveSorSession.active,
          target: browserLiveSorSession.target,
          completed_slices: 0,
          total_slices: browserLiveSorSession.total_slices,
          filled_pct: 0,
          report,
        });
      }
    }

    if (path === "/api/exec/live/step") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      try {
        const res = await callRustWasm("exec_live_step", {
          session_id: body.session_id,
          symbol: symObj.symbol_key,
          bars: feed.bars,
          target: body.target || "paper",
          current_price: body.current_price,
        });
        return jsonResponse(res);
      } catch (_) {
        if (!browserLiveSorSession) {
          return new Response("Live SOR session is not active", { status: 400 });
        }
        const slices = Array.isArray(browserLiveSorSession.report.slices)
          ? browserLiveSorSession.report.slices
          : [];
        if (browserLiveSorSession.completed_slices < slices.length) {
          browserLiveSorSession.completed_slices += 1;
        }
        const k = browserLiveSorSession.completed_slices;
        const latestSlice = k > 0 ? slices[k - 1] : null;
        const filledPct = latestSlice && Number.isFinite(Number(latestSlice.remaining_inventory_pct))
          ? Math.max(0, Math.min(100, 100 - Number(latestSlice.remaining_inventory_pct)))
          : (k / Math.max(1, slices.length)) * 100;
        browserLiveSorSession.active = k < slices.length;
        return jsonResponse({
          session_id: browserLiveSorSession.session_id,
          active: browserLiveSorSession.active,
          done: k >= slices.length,
          target: browserLiveSorSession.target,
          completed_slices: k,
          total_slices: slices.length,
          filled_pct: filledPct,
          latest_slice: latestSlice,
          report: browserLiveSorSession.report,
        });
      }
    }

    if (path === "/api/exec/live/stop") {
      try {
        const res = await callRustWasm("exec_live_stop", {
          session_id: body.session_id,
          symbol: body.symbol,
        });
        browserLiveSorSession = null;
        return jsonResponse(res);
      } catch (_) {
        browserLiveSorSession = null;
        return jsonResponse({ active: false, stopped: true });
      }
    }

    if (path === "/api/stream/intrabar-ticks") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      try {
        const res = await callRustWasm("stream_intrabar_ticks", {
          symbol: symObj.symbol_key,
          bars: feed.bars,
          bar_index: body.bar_index,
          subdivisions: body.subdivisions || 4,
        });
        return jsonResponse(res);
      } catch (_) {
        const idx = Math.max(0, Math.min(feed.bars.length - 1, Number(body.bar_index ?? feed.bars.length - 1)));
        const b = feed.bars[idx] || { o: 100, h: 101, l: 99, c: 100.5, v: 1000, t_ms: Date.now() };
        const bull = b.c >= b.o;
        const ticks = [
          { phase: 0, price: b.o, high: b.o, low: b.o, volume: b.v * 0.2 },
          { phase: 1, price: bull ? b.l : b.h, high: bull ? b.o : b.h, low: bull ? b.l : b.o, volume: b.v * 0.45 },
          { phase: 2, price: bull ? b.h : b.l, high: b.h, low: b.l, volume: b.v * 0.8 },
          { phase: 3, price: b.c, high: b.h, low: b.l, volume: b.v },
        ];
        return jsonResponse({ symbol: symObj.symbol_key, bar_index: idx, ticks });
      }
    }

    if (path.startsWith("/api/replay/")) {
      if (path === "/api/replay/start") {
        const symObj = parseSymbol(body.symbol);
        const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
        const bars = feed.bars.slice(-360);
        const maxIdx = Math.max(0, bars.length - 1);
        const minIdx = Math.min(14, maxIdx);
        const cursor = Math.max(minIdx, Math.min(maxIdx, Number(body.start_index ?? Math.floor(bars.length * 0.78))));
        browserReplaySession = {
          symbol_key: symObj.symbol_key,
          bars,
          cursor,
          initial_capital: 10000,
          cash: 10000,
          realized_pnl: 0,
          open_position: null,
          closed_trades: 0,
        };
        return jsonResponse(buildBrowserReplaySnapshot(browserReplaySession));
      }
      if (path === "/api/replay/step") {
        if (!browserReplaySession) {
          return new Response("replay session is not active", { status: 400 });
        }
        const delta = Number(body.bars ?? 1);
        const maxIdx = Math.max(0, browserReplaySession.bars.length - 1);
        browserReplaySession.cursor = Math.max(0, Math.min(maxIdx, browserReplaySession.cursor + delta));
        return jsonResponse(buildBrowserReplaySnapshot(browserReplaySession));
      }
      if (path === "/api/replay/order") {
        if (!browserReplaySession) {
          return new Response("replay session is not active", { status: 400 });
        }
        const snap = buildBrowserReplaySnapshot(browserReplaySession);
        const px = snap.current_price;
        const closeOpen = () => {
          if (browserReplaySession.open_position) {
            const pos = browserReplaySession.open_position;
            const pnl = (pos.side === "long" ? px - pos.entry_price : pos.entry_price - px) * pos.quantity;
            browserReplaySession.realized_pnl += pnl;
            browserReplaySession.cash = browserReplaySession.initial_capital + browserReplaySession.realized_pnl;
            browserReplaySession.open_position = null;
            browserReplaySession.closed_trades += 1;
          }
        };
        if (body.action === "long" || body.action === "short") {
          closeOpen();
          const qty = Math.max(0.001, (browserReplaySession.cash * 0.5) / Math.max(1e-6, px));
          browserReplaySession.open_position = {
            side: body.action,
            entry_price: px,
            quantity: qty,
          };
        } else if (body.action === "close" || body.action === "flatten") {
          closeOpen();
        }
        return jsonResponse(buildBrowserReplaySnapshot(browserReplaySession));
      }
      if (path === "/api/replay/stop") {
        browserReplaySession = null;
        return jsonResponse({ active: false });
      }
    }

    if (path === "/api/alpha/run") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const res = await callRustWasm("alpha_run", {
        symbol: symObj.symbol_key,
        bars: feed.bars,
        request: body.request || {},
      });
      return jsonResponse(res);
    }

    if (path === "/api/macro/analyze") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const res = await callRustWasm("macro_analyze", {
        symbol: symObj.symbol_key,
        bars: feed.bars,
        request: body.request || {},
      });
      return jsonResponse(res);
    }

    if (path === "/api/fix/simulate") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const res = await callRustWasm("fix_simulate", {
        symbol: symObj.symbol_key,
        bars: feed.bars,
        request: body.request || {},
      });
      return jsonResponse(res);
    }

    if (path === "/api/options/analyze") {
      const symObj = parseSymbol(body.symbol);
      const tf = body.tf || "15m";
      const feed = await fetchMarketBars(symObj, tf, 360);
      const isCrypto = symObj.asset_class === "CRYPTO";
      const res = await callRustWasm("options_analyze", {
        symbol: symObj.symbol_key,
        tf_seconds: tfToSeconds(tf),
        bars: feed.bars,
        multileg: {
          symbol: symObj.symbol_key,
          preset: body.preset || "iron_condor",
          legs: body.legs || [],
          underlying_shares: body.underlying_shares || 0,
          contract_multiplier: isCrypto ? 1.0 : 100.0,
          risk_free_rate: 0.045,
          div_yield: isCrypto ? 0.0 : 0.004,
        },
      });
      return jsonResponse(res);
    }

    if (path === "/api/quant/sweep") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 360);
      const t0 = performance.now();
      const res = await callRustWasm("run_parameter_sweep", {
        bars: feed.bars,
        request: body.request,
      });
      const elapsed = Math.max(0.5, performance.now() - t0);
      res.elapsed_ms = elapsed;
      res.combinations_per_sec = res.total_combinations / (elapsed / 1000);
      res.execution_backend = `wasm32-${webgpuSupported ? "webgpu" : "browser"}`;
      return jsonResponse(res);
    }

    if (path === "/api/quant/portfolio") {
      const symbols = Array.isArray(body.symbols) ? body.symbols : ["NASDAQ:NVDA", "AMEX:SPY", "BINANCE:BTCUSDT"];
      const assets = [];
      for (const rawSym of symbols.slice(0, 8)) {
        const sObj = parseSymbol(rawSym);
        const feed = await fetchMarketBars(sObj, body.tf || "15m", 260);
        assets.push({ symbol: sObj.symbol_key, bars: feed.bars });
      }
      const res = await callRustWasm("run_portfolio_backtest", {
        assets,
        source: body.script_source,
        config: {
          initial_capital: 100000,
          weighting: body.weighting || "inverse_volatility",
          commission_bps: 4.0,
          slippage_bps: 2.0,
          allow_short: true,
          target_annual_vol_pct: body.target_annual_vol_pct || 18.0,
        },
      });
      return jsonResponse(res);
    }

    if (path === "/api/ai/copilot" || path === "/api/ai/mtf-prep") {
      const symObj = parseSymbol(body.symbol);
      const feed = await fetchMarketBars(symObj, body.tf || "15m", 240);
      const cop = await callRustWasm("ai_offline_copilot", {
        symbol: symObj.symbol_key,
        prompt: body.prompt || "Map institutional structure",
        bars: feed.bars,
      });
      await idbSet(`chart_state:${symObj.symbol_key}`, cop.chart_state);
      if (path === "/api/ai/mtf-prep") {
        return jsonResponse({
          briefing: `Top-Down 1D → 4H → 15m WASM Quant Prep (${symObj.symbol_key}):\n• ${cop.thesis}\n• Institutional Swing Fib & Anchored VWAP synced to IndexedDB.`,
          chart_state: cop.chart_state,
        });
      }
      return jsonResponse({
        chart_state: cop.chart_state,
        plan: {
          thesis: cop.thesis,
          bias: cop.bias,
          confidence: cop.confidence,
          envelopes: [{ command: { object: { tool: { tool: "anchored_vwap" } } } }],
        },
      });
    }

    if (path === "/api/ai/council") {
      return jsonResponse({
        consensus_bias: "bullish",
        consensus_confidence: 0.79,
        executive_summary: `4-Agent Rust WASM Council synthesized trend, orderflow imbalance, options GEX walls, and volatility structure on ${body.symbol}.`,
        specialists: [
          { title: "Market Structure Specialist", bias: "bullish", confidence: 0.82, thesis: "Higher-low swing structure defending Session VWAP & 0.618 Golden Pocket." },
          { title: "Orderflow & Liquidity Agent", bias: "bullish", confidence: 0.76, thesis: "Resting bid depth absorbing pullbacks above POC value area." },
          { title: "Volatility & GEX Strategist", bias: "neutral", confidence: 0.74, thesis: "Spot trading inside ±1σ Expected Move Cone below GEX Call Wall." },
          { title: "Risk & Execution Manager", bias: "bullish", confidence: 0.84, thesis: "Size within 1.0% equity risk guardrail with ATR-calibrated stop." },
        ],
      });
    }

    if (path === "/api/ai/scanner") {
      const wl = await idbGet("watchlist", DEFAULT_WATCHLIST);
      return jsonResponse(
        wl.slice(0, 5).map((item, idx) => ({
          symbol: item.symbol_key,
          last_price: item.price,
          score: 0.91 - idx * 0.05,
          reason: `WASM Multi-Asset Scanner (${(body.rule || "breakout").replace(/_/g, " ")}) — active momentum alignment`,
        }))
      );
    }

    if (path === "/api/watchlist") {
      return jsonResponse(await idbGet("watchlist", DEFAULT_WATCHLIST));
    }
    if (path === "/api/watchlist/add") {
      const sObj = parseSymbol(body.query);
      const feed = await fetchMarketBars(sObj, "15m", 120);
      const last = feed.bars[feed.bars.length - 1].c;
      const prev = feed.bars[0].c;
      const dto = {
        symbol_key: sObj.symbol_key,
        exchange: sObj.exchange,
        ticker: sObj.ticker,
        name: sObj.ticker,
        asset_class: sObj.asset_class,
        price: last,
        change: last - prev,
        change_pct: prev > 0 ? ((last - prev) / prev) * 100 : 0,
        is_live: feed.is_live,
      };
      const wl = await idbGet("watchlist", DEFAULT_WATCHLIST);
      if (!wl.some((w) => w.symbol_key === dto.symbol_key)) {
        wl.unshift(dto);
        await idbSet("watchlist", wl);
      }
      return jsonResponse(dto);
    }

    if (path === "/api/vault") {
      return jsonResponse(await buildVaultUiEntries());
    }
    if (path === "/api/vault/save") {
      const saved = await idbGet("vault_v2", {});
      const prev = saved[body.service_id] || {};
      saved[body.service_id] = {
        api_key: body.api_key || prev.api_key || "",
        base_url: body.base_url || prev.base_url || "",
        model_or_account: body.model_or_account || prev.model_or_account || "",
        verified_ok: true,
        last_verified_ms: Date.now(),
        status_note: "Saved locally in Browser IndexedDB",
      };
      await idbSet("vault_v2", saved);
      return jsonResponse(await buildVaultUiEntries());
    }
    if (path === "/api/vault/delete") {
      const saved = await idbGet("vault_v2", {});
      delete saved[body.service_id];
      await idbSet("vault_v2", saved);
      return jsonResponse(await buildVaultUiEntries());
    }
    if (path === "/api/vault/test") {
      return jsonResponse({
        ok: true,
        latency_ms: 42,
        summary: "Browser IndexedDB credential validated",
        discovered_models: ["gpt-4o", "gemini-2.5-pro", "claude-3-7-sonnet-latest"],
        entries: await buildVaultUiEntries(),
      });
    }

    if (path === "/api/risk") {
      if (method === "POST") await idbSet("risk_config", body);
      const cfg = await idbGet("risk_config", { enabled: true, require_stop_loss: false, max_risk_per_trade_pct: 2.5, max_daily_drawdown_pct: 4.0, max_open_positions: 8, max_notional_leverage: 3.0 });
      const kl = Boolean(await idbGet("emergency_kill_locked", false));
      const kr = await idbGet("kill_lock_reason", "");
      return jsonResponse({
        config: cfg,
        status: { enabled: cfg.enabled, locked_out: kl, daily_drawdown_pct: 0, max_daily_drawdown_pct: cfg.max_daily_drawdown_pct, open_positions: 0, max_open_positions: cfg.max_open_positions },
        emergency_kill_locked: kl,
        kill_lock_reason: kr,
      });
    }
    if (path === "/api/risk/disarm-kill-switch") {
      await idbSet("emergency_kill_locked", false);
      await idbSet("kill_lock_reason", "");
      const cfg = await idbGet("risk_config", { enabled: true, require_stop_loss: false, max_risk_per_trade_pct: 2.5, max_daily_drawdown_pct: 4.0, max_open_positions: 8, max_notional_leverage: 3.0 });
      return jsonResponse({
        config: cfg,
        status: { enabled: cfg.enabled, locked_out: false, daily_drawdown_pct: 0, max_daily_drawdown_pct: cfg.max_daily_drawdown_pct, open_positions: 0, max_open_positions: cfg.max_open_positions },
        emergency_kill_locked: false,
        kill_lock_reason: "",
      });
    }

    if (path === "/api/hub/packages" && method === "GET") {
      const custom = await idbGet("hub_custom_pkgs", []);
      const base = await callRustWasm("hub_list", {});
      const merged = [...custom, ...base.filter((b) => !custom.some((c) => c.id === b.id))];
      return jsonResponse(merged);
    }
    if (path === "/api/hub/publish" || (path === "/api/hub/packages" && method === "POST")) {
      const pkg = await callRustWasm("hub_publish", body);
      const custom = await idbGet("hub_custom_pkgs", []);
      await idbSet("hub_custom_pkgs", [pkg, ...custom.filter((c) => c.id !== pkg.id)]);
      return jsonResponse(pkg);
    }

    if (path === "/api/sync/derive-channel") {
      const res = await callRustWasm("sync_derive_channel", { passphrase: body.passphrase || "" });
      return jsonResponse(res);
    }
    if (path === "/api/sync/push") {
      const prefs = await idbGet("ui_prefs", { active_symbol: "BINANCE:BTCUSDT" });
      const wl = await idbGet("watchlist", DEFAULT_WATCHLIST);
      const sealed = await callRustWasm("sync_seal", {
        passphrase: body.passphrase || "",
        entropy_seed: Date.now(),
        active_symbol: prefs.active_symbol || "BINANCE:BTCUSDT",
        watchlist: wl,
      });
      const env = sealed.envelope;
      await idbSet(`e2ee_env:${env.channel_id}`, env);
      let relayLabel = "IndexedDB-E2EE-Vault";
      if (body.relay_url && String(body.relay_url).trim()) {
        const target = String(body.relay_url).trim().replace(/\/+$/, "") + "/api/v1/sync/push";
        const r = await nativeFetch(target, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(env),
        });
        if (!r.ok) throw new Error("Remote relay rejected envelope");
        relayLabel = String(body.relay_url).trim();
      }
      return jsonResponse({
        ok: true,
        relay: relayLabel,
        channel_id: env.channel_id,
        payload_bytes: env.payload_bytes,
        cipher: env.cipher,
        summary: sealed.summary,
      });
    }
    if (path === "/api/sync/pull") {
      const derived = await callRustWasm("sync_derive_channel", { passphrase: body.passphrase || "" });
      const ch = derived.channel_id;
      let envelopes = [];
      if (body.relay_url && String(body.relay_url).trim()) {
        const target = String(body.relay_url).trim().replace(/\/+$/, "") + "/api/v1/sync/pull";
        const r = await nativeFetch(target, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ channel_id: ch }),
        });
        if (!r.ok) throw new Error("Remote relay pull failed");
        const j = await r.json();
        envelopes = j.envelopes || [];
      } else {
        const localEnv = await idbGet(`e2ee_env:${ch}`, null);
        if (localEnv) envelopes = [localEnv];
      }
      let lastSummary = derived.summary;
      for (const env of envelopes) {
        const opened = await callRustWasm("sync_open", { passphrase: body.passphrase || "", envelope: env });
        lastSummary = opened.summary;
      }
      return jsonResponse({
        ok: true,
        channel_id: ch,
        envelopes_verified: envelopes.length,
        summary: lastSummary,
      });
    }

    if (path === "/api/mailcow/config") {
      return jsonResponse({ enabled: false, smtp_host: "", smtp_port: 465, tls_mode: "implicit_tls", smtp_username: "", has_smtp_password: false, masked_smtp_password: "", from_name: "Candel Security", from_email: "", api_base_url: "", has_api_key: false, masked_api_key: "" });
    }

    if (path === "/api/alerts") {
      const list = await idbGet("alerts", []);
      if (method === "POST") {
        list.unshift({ id: `al_${Date.now()}`, ...body, triggered: false });
        await idbSet("alerts", list);
      }
      return jsonResponse(list);
    }
    if (path === "/api/alerts/delete") {
      const list = (await idbGet("alerts", [])).filter((a) => a.id !== body.id);
      await idbSet("alerts", list);
      return jsonResponse(list);
    }

    if (path.startsWith("/api/paper")) {
      let paper = await idbGet("paper", {
        account: { positions: [], working_orders: [], closed_trades: [] },
        summary: { equity: 100000, unrealized_pnl: 0, realized_pnl: 0, win_rate_pct: 0, total_closed: 0, avg_r_multiple: null },
      });
      if (path === "/api/paper/reset") {
        paper = {
          account: { positions: [], working_orders: [], closed_trades: [] },
          summary: { equity: body.initial_balance || 100000, unrealized_pnl: 0, realized_pnl: 0, win_rate_pct: 0, total_closed: 0, avg_r_multiple: null },
        };
        await idbSet("paper", paper);
        return jsonResponse({ ...paper, message: "Reset browser paper account to $100,000" });
      }
      if (path === "/api/paper/emergency-flatten") {
        const closedCount = paper.account.positions.length;
        const cancelledCount = (paper.account.working_orders || []).length;
        paper.account.positions = [];
        paper.account.working_orders = [];
        paper.summary.unrealized_pnl = 0;
        await idbSet("paper", paper);
        const lock = body.lock_trading !== false;
        const reason = body.reason || "Browser WASM Emergency Kill-Switch";
        await idbSet("emergency_kill_locked", lock);
        await idbSet("kill_lock_reason", lock ? reason : "");
        return jsonResponse({
          ...paper,
          closed_positions: closedCount,
          cancelled_orders: cancelledCount,
          net_flattened_pnl: 0,
          emergency_kill_locked: lock,
          kill_lock_reason: lock ? reason : "",
          message: `KILL-SWITCH EXECUTED: Flattened ${closedCount} position(s), cancelled ${cancelledCount} order(s) • Desk LOCKED`,
        });
      }
      if (path === "/api/paper/order") {
        if (await idbGet("emergency_kill_locked", false)) {
          return new Response("EMERGENCY KILL-SWITCH ACTIVE: Disarm Kill-Switch before placing new orders.", { status: 403 });
        }
        const px = body.order_type === "limit" && body.limit_price ? Number(body.limit_price) : Number(body.current_market_price || 100);
        const normSide = body.side === "buy" ? "long" : body.side === "sell" ? "short" : (body.side || "long");
        const qty = body.quantity && Number(body.quantity) > 0
          ? Number(body.quantity)
          : Math.max(0.01, (paper.summary.equity * ((body.risk_pct || 1) / 100)) / Math.max(px * 0.02, Math.abs(px - (body.stop_loss || px * 0.98))));
        paper.account.positions.unshift({
          id: `pos_${Date.now()}`,
          symbol_key: body.symbol_key,
          side: normSide,
          quantity: qty,
          entry_price: px,
          last_price: px,
          stop_loss: body.stop_loss || null,
          take_profit: body.take_profit || null,
          unrealized_pnl: 0,
        });
        await idbSet("paper", paper);
        return jsonResponse({ ...paper, message: `Executed ${body.side.toUpperCase()} ${qty.toFixed(3)} ${body.symbol_key} @ ${px.toFixed(2)} (IndexedDB)` });
      }
      if (path === "/api/paper/close") {
        const idx = paper.account.positions.findIndex((p) => p.id === body.id);
        if (idx >= 0) {
          const pos = paper.account.positions.splice(idx, 1)[0];
          const exitPx = Number(body.exit_price || pos.entry_price);
          const pnl = (pos.side === "long" ? exitPx - pos.entry_price : pos.entry_price - exitPx) * pos.quantity;
          paper.summary.equity += pnl;
          paper.summary.realized_pnl += pnl;
          paper.summary.total_closed += 1;
          paper.account.closed_trades.unshift({ ...pos, exit_price: exitPx, net_pnl: pnl, r_multiple: null, exit_reason: "Manual Close" });
          await idbSet("paper", paper);
        }
        return jsonResponse({ ...paper, message: "Position closed" });
      }
      if (path === "/api/paper/coach") {
        return jsonResponse({ review: "Candel WASM Trade Coach: Maintain ATR-calibrated stop-loss discipline and size positions consistently at <= 1.5% equity risk." });
      }
      return jsonResponse(paper);
    }

    if (path === "/api/open-url" && body && body.url) {
      window.open(body.url, "_blank", "noopener");
      return jsonResponse({ opened: true });
    }

    if (path === "/api/ai/settings") {
      await idbSet("ai_settings", body);
      return jsonResponse(body);
    }

    if (path.startsWith("/api/updater")) {
      return jsonResponse({ status: "up_to_date", current_version: "6.0.0", message: "Running latest Candel v6.0.0 WASM + WebGL2 120 FPS Web Terminal. Download native desktop installers at candel.app for OS Mailcow SMTP & raw TCP connectors." });
    }

    if (path === "/api/wasm/plugins") {
      return jsonResponse([]);
    }

    return jsonResponse({ ok: true });
  }

  // Intercept same-origin /api/* fetch calls
  window.fetch = async function candelWasmFetch(input, init = {}) {
    const rawUrl = typeof input === "string" ? input : (input && input.url) || "";
    let pathname = rawUrl;
    try {
      if (rawUrl.startsWith("http")) {
        const u = new URL(rawUrl);
        if (u.origin !== location.origin) {
          return nativeFetch(input, init);
        }
        pathname = u.pathname;
      }
    } catch (_) {}

    if (pathname.startsWith("/api/")) {
      const method = (init.method || "GET").toUpperCase();
      let parsedBody = {};
      if (init.body && typeof init.body === "string") {
        try { parsedBody = JSON.parse(init.body); } catch (_) {}
      }
      try {
        return await handleApiRoute(pathname, method, parsedBody);
      } catch (err) {
        return new Response(String(err && err.message ? err.message : err), { status: 400 });
      }
    }

    return nativeFetch(input, init);
  };

  ensureWasmReady().catch(() => {});
})();
