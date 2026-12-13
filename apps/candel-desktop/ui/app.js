/* Candel Desktop Frontend Engine — TradingView Pro Canvas + Native AI + MA Music Polish */
(() => {
  "use strict";

  const PRICE_SCALE = 100_000_000;
  const toRawPrice = (v) => Math.round(Number(v || 0) * PRICE_SCALE);
  const fromRawPrice = (raw) => Number(raw || 0) / PRICE_SCALE;

  // ==========================================================================
  // 1. NATIVE FRAMELESS SHELL IPC (tao + wry)
  // ==========================================================================
  const postIpc = (msg) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(msg);
    }
  };

  window.__candelOnWindowState = (st) => {
    const shell = document.getElementById("appShell");
    const svg = document.getElementById("winMaxSvg");
    if (!shell || !svg) return;
    if (st && st.maximized) {
      shell.classList.add("is-maximized");
      svg.innerHTML =
        '<rect x="2" y="4.25" width="7.75" height="7.75" rx="1.75" stroke="currentColor" stroke-width="1.5"/>' +
        '<path d="M4.5 2H10.25C11.22 2 12 2.78 12 3.75V9.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>';
    } else {
      shell.classList.remove("is-maximized");
      svg.innerHTML =
        '<rect x="2" y="2" width="10" height="10" rx="2" stroke="currentColor" stroke-width="1.5"/>';
    }
    requestRender();
  };

  // Borderless 8-edge resize + titlebar drag
  document.addEventListener("mousemove", (e) => {
    if (
      e.clientX < 7 ||
      e.clientY < 7 ||
      e.clientX > window.innerWidth - 7 ||
      e.clientY > window.innerHeight - 7
    ) {
      postIpc(`mousemove:${Math.round(e.clientX)},${Math.round(e.clientY)}`);
    } else if (state.borderCursorActive) {
      postIpc(`mousemove:${Math.round(e.clientX)},${Math.round(e.clientY)}`);
    }
    state.borderCursorActive =
      e.clientX < 7 ||
      e.clientY < 7 ||
      e.clientX > window.innerWidth - 7 ||
      e.clientY > window.innerHeight - 7;
  });

  document.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    const onBorder =
      e.clientX < 6 ||
      e.clientY < 6 ||
      e.clientX > window.innerWidth - 6 ||
      e.clientY > window.innerHeight - 6;
    if (onBorder) {
      postIpc(`mousedown:${Math.round(e.clientX)},${Math.round(e.clientY)}`);
      return;
    }
    if (e.target && e.target.hasAttribute("data-drag-region")) {
      if (e.detail === 2) {
        postIpc("maximize");
      } else {
        postIpc("drag_window");
      }
    }
  });

  // ==========================================================================
  // 2. APPLICATION STATE
  // ==========================================================================
  const PRESET_SCRIPTS = {
    ema_cross: `// Candel EMA 9/21 Momentum Strategy
let fast = ema(close, 9)
let slow = ema(close, 21)
let trend_rsi = rsi(close, 14)

plot(fast, "Script EMA 9", "#06b6d4")
plot(slow, "Script EMA 21", "#f59e0b")

let go_long = crossover(fast, slow) and trend_rsi > 45
let go_short = crossunder(fast, slow) and trend_rsi < 55

signal_long(go_long, "EMA 9 crossed above EMA 21")
signal_short(go_short, "EMA 9 crossed below EMA 21")`,
    rsi_rev: `// RSI 14 Institutional Mean Reversion
let r = rsi(close, 14)
let baseline = ema(close, 50)

plot(baseline, "Script EMA 50", "#b4c5ff")

signal_long(r < 32 and close > baseline * 0.96, "Oversold RSI bounce")
signal_short(r > 68 and close < baseline * 1.04, "Overbought RSI fade")`,
    donchian: `// Donchian 20-Bar Volatility Breakout
let hi = highest(high, 20)
let lo = lowest(low, 20)

plot(hi, "Donchian High 20", "#14b897")
plot(lo, "Donchian Low 20", "#f23645")

signal_long(close > hi[1], "20-bar high breakout")
signal_short(close < lo[1], "20-bar low breakdown")`,
    fast_impulse: `// Fast EMA 5/13 Impulse Scalper
let f = ema(close, 5)
let s = ema(close, 13)

plot(f, "EMA 5", "#38bdf8")
plot(s, "EMA 13", "#e879f9")

signal_long(crossover(f, s), "Impulse bull cross")
signal_short(crossunder(f, s), "Impulse bear cross")`,
  };

  const INDICATOR_CATALOG = [
    { kind: "ema", name: "EMA — Exponential Moving Average", pane: "main", period: 20, color: "#f59e0b", desc: "Weighted trend moving average (ta.ema)" },
    { kind: "sma", name: "SMA — Simple Moving Average", pane: "main", period: 50, color: "#38bdf8", desc: "Arithmetic rolling average (ta.sma)" },
    { kind: "wma", name: "WMA — Weighted Moving Average", pane: "main", period: 21, color: "#e879f9", desc: "Linearly weighted moving average (ta.wma)" },
    { kind: "bb", name: "BB — Bollinger Bands", pane: "main", period: 20, mult: 2.0, color: "#6366f1", desc: "Mean +/- K standard deviation envelope" },
    { kind: "vwap", name: "VWAP — Daily Session Anchored VWAP", pane: "main", period: 1, daily_session: true, color: "#b4c5ff", desc: "Institutional 00:00 UTC daily session VWAP + 1σ bands" },
    { kind: "supertrend", name: "Supertrend (ATR Regime)", pane: "main", period: 10, mult: 3.0, color: "#14b897", desc: "ATR trailing trend-flip stop line" },
    { kind: "volume", name: "Volume Histogram", pane: "main", period: 1, color: "#089981", desc: "Main-pane volume columns" },
    { kind: "rsi", name: "RSI — Relative Strength Index", pane: "sub", period: 14, color: "#a78bfa", desc: "Wilder RMA momentum oscillator (0-100)" },
    { kind: "macd", name: "MACD — Convergence / Divergence", pane: "sub", fast: 12, slow: 26, signal: 9, color: "#38bdf8", desc: "12/26/9 MACD line, Signal & 4-color Histogram" },
    { kind: "stoch", name: "Stochastic Oscillator (%K / %D)", pane: "sub", period: 14, signal: 3, color: "#fbbf24", desc: "14/3 Stochastic momentum oscillator" },
    { kind: "adx", name: "ADX — Average Directional Index", pane: "sub", period: 14, color: "#f472b6", desc: "Trend strength ADX with +DI / -DI" },
    { kind: "atr", name: "ATR — Average True Range", pane: "sub", period: 14, color: "#fb923c", desc: "Wilder True Range volatility" },
  ];

  const state = {
    theme: "dark",
    borderCursorActive: false,
    symbol: "NASDAQ:NVDA",
    exchange: "NASDAQ",
    ticker: "NVDA",
    instrumentName: "NVIDIA Corp.",
    assetClass: "STOCK",
    tf: "15m",
    tfSeconds: 900,
    chartType: "candles",
    compareSymbol: null,
    compareData: null,
    sourceLabel: "LOADING...",
    isLiveSource: true,

    bars: [],
    displayBars: [],
    computedIndicators: {},
    keyStats: null,
    watchlist: [],
    watchlistFilter: "ALL",
    symbolModalFilter: "ALL",
    symbolModalMode: "switch", // "switch" | "compare"
    alerts: [],

    // Active indicators (TradingView multi-instance list)
    indicators: [
      { id: "vol_main", kind: "volume", label: "Vol", pane: "main", period: 1, color: "#089981", visible: true },
      { id: "ema_20", kind: "ema", label: "EMA 20", pane: "main", period: 20, color: "#f59e0b", visible: true },
      { id: "ema_50", kind: "ema", label: "EMA 50", pane: "main", period: 50, color: "#38bdf8", visible: true },
      { id: "vwap_d", kind: "vwap", label: "VWAP (Session)", pane: "main", period: 1, daily_session: true, color: "#b4c5ff", visible: true },
      { id: "rsi_14", kind: "rsi", label: "RSI 14", pane: "sub", period: 14, color: "#a78bfa", visible: true },
    ],

    // CommandBus state synced from Rust
    chartState: {
      drawings: {},
      hidden_layers: [],
    },
    allDrawingsHidden: false,
    magnetMode: false,

    // Script & Backtest overlays
    scriptPlots: [],
    scriptSignals: [],
    backtestTrades: [],
    equityCurve: [],

    // Viewport & Camera Physics (TradingView coordinates)
    barSpacing: 10.5,
    rightOffsetBars: 10, // positive = empty space to right of latest bar
    scaleMode: "linear", // "linear" | "log" | "percent"
    autoFitY: true,
    manualPriceMin: 0,
    manualPriceMax: 100,
    subPaneHeight: 125,

    // Pointer & Interaction state
    activeTool: "cursor",
    mouseX: -1,
    mouseY: -1,
    mouseInside: false,
    hoveredBarIdx: -1,
    crosshairPrice: null,

    // Active drag modes
    dragMode: null, // "pan" | "scale_y" | "scale_x" | "splitter" | "draw_create" | "obj_move" | "obj_handle" | "measure"
    dragStart: null,
    draftDrawing: null,
    measureRect: null,
    hoveredDrawingId: null,
    hoveredHandleIdx: -1,
    selectedDrawingId: null,

    // Bar Replay state
    replaySelectingBar: false,
    replaySnapshot: null,
    replayTimer: null,
    replaySpeedIdx: 1, // [0.5, 1, 2, 5]

    // AI & Updater state
    aiSettings: { provider: null, model: null, base_url: null, has_saved_key: false },
    updaterStatus: null,
    rafPending: false,
  };

  const REPLAY_SPEEDS = [0.5, 1, 2, 5];

  // ==========================================================================
  // 3. HTTP & WEBSOCKET ENGINE CLIENT
  // ==========================================================================
  async function apiGet(path) {
    const res = await fetch(path);
    if (!res.ok) throw new Error(await res.text());
    return res.json();
  }

  async function apiPost(path, body = {}) {
    const res = await fetch(path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) throw new Error(await res.text());
    return res.json();
  }

  function connectWebSocket() {
    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    const ws = new WebSocket(`${proto}//${location.host}/api/ws`);
    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data);
        if (msg.event === "tick") {
          handleLiveTick(msg);
        } else if (msg.event === "quote" && msg.item) {
          const idx = state.watchlist.findIndex((w) => w.symbol_key === msg.item.symbol_key);
          if (idx >= 0) {
            state.watchlist[idx] = msg.item;
          } else {
            state.watchlist.push(msg.item);
          }
          renderWatchlist();
        } else if (msg.event === "alert_triggered" && msg.alert) {
          showToast(`Alert Triggered: ${msg.alert.symbol_key} ${msg.alert.condition} ${formatPrice(msg.alert.target_price)}`, "warn");
          refreshAlerts();
        } else if (msg.event === "update_available") {
          state.updaterStatus = {
            status: "available",
            new_version: msg.version,
            asset_name: msg.asset_name,
            asset_size_bytes: msg.asset_size_bytes,
            html_url: msg.html_url,
          };
          const vBtn = document.getElementById("updaterBtn");
          vBtn.classList.add("is-expressive");
          document.getElementById("versionLabel").textContent = `Update ${msg.version}`;
          showToast(`Candel ${msg.version} is available — click to update`, "info", () => openModal("updateModal"));
        }
      } catch (_) {}
    };
    ws.onclose = () => {
      setTimeout(connectWebSocket, 2500);
    };
  }

  function handleLiveTick(msg) {
    // Update watchlist price live
    const wl = state.watchlist.find((w) => w.ticker === msg.ticker);
    if (wl) {
      const openBase = wl.price - wl.change;
      wl.price = msg.price;
      if (openBase > 0) {
        wl.change = msg.price - openBase;
        wl.change_pct = (wl.change / openBase) * 100;
      }
      renderWatchlist();
    }

    // If active chart matches & not in Bar Replay, update latest bar in real time!
    if (state.ticker.replace(/[-/]/g, "") === msg.ticker && !state.replaySnapshot && state.bars.length > 0) {
      const last = state.bars[state.bars.length - 1];
      const dispLast = state.displayBars[state.displayBars.length - 1];
      last.c = msg.price;
      if (msg.price > last.h) last.h = msg.price;
      if (msg.price < last.l) last.l = msg.price;
      last.v += Number(msg.quantity || 0);

      if (dispLast && state.chartType !== "renko" && state.chartType !== "line_break") {
        if (state.chartType === "heikin_ashi") {
          dispLast.c = (last.o + last.h + last.l + last.c) * 0.25;
          dispLast.h = Math.max(last.h, dispLast.o, dispLast.c);
          dispLast.l = Math.min(last.l, dispLast.o, dispLast.c);
        } else {
          dispLast.c = last.c;
          dispLast.h = last.h;
          dispLast.l = last.l;
        }
      }
      if (state.keyStats) {
        state.keyStats.last_price = msg.price;
        state.keyStats.change = msg.price - state.keyStats.prev_close;
        state.keyStats.change_pct =
          state.keyStats.prev_close > 0 ? (state.keyStats.change / state.keyStats.prev_close) * 100 : 0;
        renderKeyStats();
      }
      requestRender();
    }
  }

  // ==========================================================================
  // 4. BOOTSTRAP & CHART DATA LOADING
  // ==========================================================================
  async function initApp() {
    bindUiEvents();
    resizeCanvas();
    window.addEventListener("resize", () => {
      resizeCanvas();
      renderEquityCurve();
    });

    try {
      const boot = await apiGet("/api/bootstrap");
      document.getElementById("versionLabel").textContent = `v${boot.version}`;
      document.getElementById("scriptSourceEditor").value = boot.default_script || PRESET_SCRIPTS.ema_cross;
      state.watchlist = boot.watchlist || [];
      state.alerts = boot.alerts || [];
      state.chartState = boot.chart_state || { drawings: {}, hidden_layers: [] };
      state.aiSettings = boot.ai_settings || state.aiSettings;
      state.updaterStatus = boot.updater;

      if (boot.chart_state && boot.chart_state.symbol) {
        state.exchange = boot.chart_state.symbol.exchange;
        state.ticker = boot.chart_state.symbol.ticker;
        state.symbol = `${state.exchange}:${state.ticker}`;
      }

      updateAiBadge();
      renderWatchlist();
      renderAlertsTable();
      addWelcomeCopilotCard();

      await loadChartData(false);
      connectWebSocket();

      // Live 1-second bar countdown timer tick
      setInterval(() => {
        if (state.bars.length > 0 && !state.replaySnapshot) {
          requestRender();
        }
      }, 1000);
    } catch (err) {
      setStatus(`Startup error: ${err.message}`);
    }
  }

  async function loadChartData(forceRefresh = false, resetCamera = false) {
    try {
      setStatus(`Loading ${state.symbol} (${state.tf})...`);
      const reqIndicators = state.indicators
        .filter((i) => i.kind !== "volume")
        .map((i) => ({
          id: i.id,
          kind: i.kind,
          period: Number(i.period || 20),
          fast: Number(i.fast || 12),
          slow: Number(i.slow || 26),
          signal: Number(i.signal || 9),
          mult: Number(i.mult || 2.0),
          daily_session: Boolean(i.daily_session),
        }));

      const data = await apiPost("/api/chart-data", {
        symbol: state.symbol,
        tf: state.tf,
        limit: 420,
        chart_type: state.chartType,
        compare_symbol: state.compareSymbol,
        indicators: reqIndicators,
        force_refresh: forceRefresh,
      });

      state.exchange = data.exchange;
      state.ticker = data.ticker;
      state.symbol = data.symbol_key;
      state.instrumentName = data.name;
      state.assetClass = data.asset_class;
      state.tf = data.tf;
      state.tfSeconds = data.tf_seconds || 900;
      state.sourceLabel = data.source_label;
      state.isLiveSource = data.is_live_source;
      state.bars = data.bars || [];
      state.displayBars = data.display_bars || state.bars;
      state.computedIndicators = data.indicators || {};
      state.keyStats = data.key_stats;
      state.compareData = data.compare || null;
      state.replaySnapshot = data.replay || null;
      if (data.chart_state) {
        state.chartState = data.chart_state;
      }

      if (resetCamera) {
        state.autoFitY = true;
        state.rightOffsetBars = 10;
        document.getElementById("scaleAutoBtn").classList.add("is-active");
      }

      syncHeaderBadges();
      renderKeyStats();
      renderWatchlist();
      renderLegend();
      syncLayerSwitches();
      syncReplayUi();
      requestRender();
      setStatus(`${state.symbol} · ${state.bars.length} bars loaded via ${state.sourceLabel}`);
    } catch (err) {
      setStatus(`Data error: ${err.message}`);
      showToast(`Failed to load ${state.symbol}: ${err.message}`, "error");
    }
  }

  function syncHeaderBadges() {
    document.getElementById("topTickerText").textContent = state.ticker;
    const badge = document.getElementById("topClassBadge");
    badge.textContent = state.assetClass;
    badge.className = `symbol-badge ${state.assetClass.toLowerCase()}`;

    const dot = document.getElementById("liveDot");
    dot.className = state.isLiveSource ? "live-dot" : "live-dot offline";
    const compSuffix = state.compareData ? ` vs ${state.compareData.ticker}` : "";
    document.getElementById("legendTitleText").textContent =
      `${state.ticker} · ${state.instrumentName} · ${state.tf} · ${state.sourceLabel}${compSuffix}`;

    document.querySelectorAll("#tfStrip .tf-btn").forEach((b) => {
      b.classList.toggle("is-active", b.dataset.tf.toLowerCase() === state.tf.toLowerCase());
    });

    const alertPrice = document.getElementById("alertPriceInput");
    if (state.bars.length > 0 && !alertPrice.value) {
      alertPrice.value = state.bars[state.bars.length - 1].c.toFixed(2);
    }
  }

  // ==========================================================================
  // 5. TRADINGVIEW MULTI-PANE CANVAS RENDERING ENGINE
  // ==========================================================================
  const canvas = document.getElementById("chartCanvas");
  const ctx = canvas.getContext("2d");

  function resizeCanvas() {
    const stage = document.getElementById("chartStage");
    if (!stage) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = stage.getBoundingClientRect();
    canvas.width = Math.max(1, Math.floor(rect.width * dpr));
    canvas.height = Math.max(1, Math.floor(rect.height * dpr));
    requestRender();
  }

  function requestRender() {
    if (state.rafPending) return;
    state.rafPending = true;
    requestAnimationFrame(() => {
      state.rafPending = false;
      renderChart();
    });
  }

  function getLayout(width, height) {
    const priceAxisW = 76;
    const timeAxisH = 26;
    const plotW = Math.max(80, width - priceAxisW);
    const activeSubs = state.indicators.filter((i) => i.pane === "sub" && i.visible);
    const totalPlotH = Math.max(100, height - timeAxisH);

    let subTotalH = 0;
    const subPanes = [];
    if (activeSubs.length > 0) {
      const maxAllowed = Math.floor(totalPlotH * 0.52);
      const eachH = Math.min(
        Math.max(76, state.subPaneHeight),
        Math.floor(maxAllowed / activeSubs.length)
      );
      subTotalH = eachH * activeSubs.length;
      const mainH = totalPlotH - subTotalH;
      activeSubs.forEach((ind, idx) => {
        subPanes.push({
          ind,
          top: mainH + idx * eachH,
          height: eachH,
          bottom: mainH + (idx + 1) * eachH,
        });
      });
    }

    const mainH = totalPlotH - subTotalH;
    return {
      width,
      height,
      plotW,
      priceAxisW,
      timeAxisH,
      mainTop: 0,
      mainH,
      mainBottom: mainH,
      subPanes,
      timeTop: totalPlotH,
    };
  }

  function getThemeColors() {
    const light = state.theme === "light";
    return {
      bg: light ? "#ffffff" : "#0b0c10",
      axisBg: light ? "#f7f7fa" : "#0a0a0d",
      grid: light ? "rgba(0,0,0,0.05)" : "rgba(255,255,255,0.04)",
      border: light ? "rgba(0,0,0,0.1)" : "rgba(255,255,255,0.085)",
      text: light ? "#18181b" : "#ffffff",
      textSec: light ? "rgba(24,24,27,0.65)" : "rgba(255,255,255,0.64)",
      textMuted: light ? "rgba(24,24,27,0.42)" : "rgba(255,255,255,0.38)",
      up: "#089981",
      upBright: "#14b897",
      down: "#f23645",
      downBright: "#ff4d5b",
      accent: light ? "#3b5bdb" : "#b4c5ff",
      accentFg: light ? "#ffffff" : "#0b101b",
      crosshair: light ? "rgba(59,91,219,0.45)" : "rgba(180,197,255,0.42)",
    };
  }

  // Bar Index <-> Screen X conversions
  function barIndexToX(idx, totalBars, plotW) {
    const lastIdx = Math.max(0, totalBars - 1);
    const rightAnchorX = plotW - state.rightOffsetBars * state.barSpacing;
    return rightAnchorX - (lastIdx - idx) * state.barSpacing;
  }

  function xToBarFloat(x, totalBars, plotW) {
    const lastIdx = Math.max(0, totalBars - 1);
    const rightAnchorX = plotW - state.rightOffsetBars * state.barSpacing;
    return lastIdx - (rightAnchorX - x) / state.barSpacing;
  }

  function timestampNsToBarFloat(tsNs, bars) {
    if (!bars.length) return 0;
    const stepNs = Math.max(1, state.tfSeconds * 1_000_000_000);
    if (tsNs <= bars[0].t_ns) {
      return (tsNs - bars[0].t_ns) / stepNs;
    }
    const last = bars[bars.length - 1];
    if (tsNs >= last.t_ns) {
      return bars.length - 1 + (tsNs - last.t_ns) / stepNs;
    }
    // Binary search exact bar
    let lo = 0;
    let hi = bars.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (bars[mid].t_ns <= tsNs) lo = mid + 1;
      else hi = mid - 1;
    }
    const idx = Math.max(0, hi);
    const next = Math.min(bars.length - 1, idx + 1);
    if (next === idx) return idx;
    const span = Math.max(1, bars[next].t_ns - bars[idx].t_ns);
    return idx + (tsNs - bars[idx].t_ns) / span;
  }

  function barFloatToTimestampNs(barF, bars) {
    if (!bars.length) return Date.now() * 1_000_000;
    const stepNs = Math.max(1, state.tfSeconds * 1_000_000_000);
    if (barF < 0) {
      return Math.round(bars[0].t_ns + barF * stepNs);
    }
    if (barF >= bars.length - 1) {
      return Math.round(bars[bars.length - 1].t_ns + (barF - (bars.length - 1)) * stepNs);
    }
    const idx = Math.floor(barF);
    const frac = barF - idx;
    return Math.round(bars[idx].t_ns + frac * (bars[idx + 1].t_ns - bars[idx].t_ns));
  }

  function computeVisiblePriceBounds(bars, layout) {
    if (!bars.length) return { minP: 0, maxP: 100, basePrice: 100 };
    const startIdx = Math.max(0, Math.floor(xToBarFloat(0, bars.length, layout.plotW)) - 1);
    const endIdx = Math.min(bars.length - 1, Math.ceil(xToBarFloat(layout.plotW, bars.length, layout.plotW)) + 1);
    const firstVis = bars[Math.min(bars.length - 1, Math.max(0, startIdx))];
    const basePrice = firstVis ? firstVis.o : bars[0].o;

    if (!state.autoFitY && state.manualPriceMax > state.manualPriceMin) {
      return { minP: state.manualPriceMin, maxP: state.manualPriceMax, basePrice };
    }

    let minP = Infinity;
    let maxP = -Infinity;
    for (let i = startIdx; i <= endIdx; i++) {
      const b = bars[i];
      if (!b) continue;
      if (b.l < minP) minP = b.l;
      if (b.h > maxP) maxP = b.h;
    }

    // Include visible main-pane indicators in auto-fit bounds
    for (const ind of state.indicators) {
      if (!ind.visible || ind.pane !== "main" || ind.kind === "volume") continue;
      const comp = state.computedIndicators[ind.id];
      if (!comp) continue;
      const arrays = [];
      if (comp.kind === "line" || comp.kind === "supertrend") arrays.push(comp.values);
      else if (comp.kind === "bands") arrays.push(comp.upper, comp.lower);
      else if (comp.kind === "vwap") arrays.push(comp.vwap);
      for (const arr of arrays) {
        if (!arr) continue;
        for (let i = startIdx; i <= endIdx; i++) {
          const v = arr[i];
          if (v != null && Number.isFinite(v)) {
            if (v < minP) minP = v;
            if (v > maxP) maxP = v;
          }
        }
      }
    }

    if (!Number.isFinite(minP) || !Number.isFinite(maxP)) {
      minP = 90;
      maxP = 110;
    }
    const span = Math.max(maxP - minP, Math.abs(maxP) * 0.004, 1e-6);
    minP -= span * 0.11;
    maxP += span * 0.11;
    if (state.scaleMode === "log" && minP <= 0) {
      minP = Math.max(1e-6, maxP * 0.05);
    }
    state.manualPriceMin = minP;
    state.manualPriceMax = maxP;
    return { minP, maxP, basePrice };
  }

  function priceToY(price, bounds, top, height) {
    const { minP, maxP } = bounds;
    if (state.scaleMode === "log") {
      const lMin = Math.log(Math.max(1e-8, minP));
      const lMax = Math.log(Math.max(1e-7, maxP));
      const lVal = Math.log(Math.max(1e-8, price));
      const t = (lVal - lMin) / Math.max(1e-9, lMax - lMin);
      return top + height * (1 - t);
    }
    const t = (price - minP) / Math.max(1e-12, maxP - minP);
    return top + height * (1 - t);
  }

  function yToPrice(y, bounds, top, height) {
    const { minP, maxP } = bounds;
    const t = 1 - (y - top) / Math.max(1, height);
    if (state.scaleMode === "log") {
      const lMin = Math.log(Math.max(1e-8, minP));
      const lMax = Math.log(Math.max(1e-7, maxP));
      return Math.exp(lMin + t * (lMax - lMin));
    }
    return minP + t * (maxP - minP);
  }

  function renderChart() {
    const dpr = window.devicePixelRatio || 1;
    const width = canvas.width / dpr;
    const height = canvas.height / dpr;
    if (width < 40 || height < 40) return;

    ctx.save();
    ctx.scale(dpr, dpr);

    const colors = getThemeColors();
    const layout = getLayout(width, height);
    const bars = state.displayBars.length ? state.displayBars : state.bars;

    // Clear canvas
    ctx.fillStyle = colors.bg;
    ctx.fillRect(0, 0, width, height);

    // Toggle "Jump to Latest" button visibility
    const jumpBtn = document.getElementById("jumpLatestBtn");
    if (jumpBtn) {
      jumpBtn.classList.toggle("is-visible", state.rightOffsetBars < -4);
    }

    if (!bars.length) {
      ctx.fillStyle = colors.textMuted;
      ctx.font = '500 13px "Inter", sans-serif';
      ctx.textAlign = "center";
      ctx.fillText("Loading market series...", layout.plotW * 0.5, layout.mainH * 0.5);
      ctx.restore();
      return;
    }

    const bounds = computeVisiblePriceBounds(bars, layout);
    const priceTicks = generateNiceTicks(bounds.minP, bounds.maxP, Math.max(4, Math.floor(layout.mainH / 54)));

    // ------------------------------------------------------------------------
    // A. GRID LINES (Horizontal Price + Vertical Time)
    // ------------------------------------------------------------------------
    ctx.strokeStyle = colors.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (const tick of priceTicks) {
      const y = Math.round(priceToY(tick, bounds, layout.mainTop, layout.mainH)) + 0.5;
      if (y >= 0 && y <= layout.mainBottom) {
        ctx.moveTo(0, y);
        ctx.lineTo(layout.plotW, y);
      }
    }

    const barPixelStride = Math.max(1, Math.round(105 / state.barSpacing));
    const visStart = Math.max(0, Math.floor(xToBarFloat(0, bars.length, layout.plotW)));
    const visEnd = Math.min(bars.length - 1, Math.ceil(xToBarFloat(layout.plotW, bars.length, layout.plotW)));
    const firstGridIdx = Math.floor(visStart / barPixelStride) * barPixelStride;
    const timeTicks = [];
    for (let i = Math.max(0, firstGridIdx); i <= visEnd; i += barPixelStride) {
      const x = Math.round(barIndexToX(i, bars.length, layout.plotW)) + 0.5;
      if (x >= 0 && x <= layout.plotW) {
        ctx.moveTo(x, 0);
        ctx.lineTo(x, layout.timeTop);
        timeTicks.push({ idx: i, x, t_ms: bars[i].t_ms });
      }
    }
    ctx.stroke();

    // ------------------------------------------------------------------------
    // B. MAIN PANE CLIPPING REGION: Volume, Candlesticks, Overlays, Drawings
    // ------------------------------------------------------------------------
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, layout.mainTop, layout.plotW, layout.mainH);
    ctx.clip();

    // 1. Volume Histogram (bottom 18% of main pane)
    const volInd = state.indicators.find((i) => i.kind === "volume" && i.visible);
    if (volInd) {
      let maxVol = 1;
      for (let i = visStart; i <= visEnd; i++) {
        if (bars[i] && bars[i].v > maxVol) maxVol = bars[i].v;
      }
      const volMaxH = layout.mainH * 0.17;
      const colW = Math.max(1, state.barSpacing * 0.68);
      for (let i = visStart; i <= visEnd; i++) {
        const b = bars[i];
        if (!b) continue;
        const x = barIndexToX(i, bars.length, layout.plotW);
        const h = (b.v / maxVol) * volMaxH;
        ctx.fillStyle = b.c >= b.o ? "rgba(8, 153, 129, 0.22)" : "rgba(242, 54, 69, 0.22)";
        ctx.fillRect(x - colW * 0.5, layout.mainBottom - h, colW, h);
      }
    }

    // 2. Main Price Series (9 TradingView chart styles)
    drawPriceSeries(bars, visStart, visEnd, bounds, layout, colors);

    // 3. Compare Symbol Overlay (% normalized to left visible bar)
    if (state.compareData && state.compareData.values && state.compareData.values.length) {
      const cVals = state.compareData.values;
      const baseC = cVals[visStart] || cVals.find((v) => v != null) || 1;
      const baseMain = bounds.basePrice || 1;
      ctx.strokeStyle = "#f59e0b";
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      let started = false;
      for (let i = visStart; i <= visEnd; i++) {
        const cv = cVals[i];
        if (cv == null || baseC <= 0) continue;
        const mappedPrice = baseMain * (cv / baseC);
        const x = barIndexToX(i, bars.length, layout.plotW);
        const y = priceToY(mappedPrice, bounds, layout.mainTop, layout.mainH);
        if (!started) {
          ctx.moveTo(x, y);
          started = true;
        } else {
          ctx.lineTo(x, y);
        }
      }
      ctx.stroke();
    }

    // 4. Main-Pane Technical Indicators (Rust-computed)
    drawMainIndicators(bars, visStart, visEnd, bounds, layout);

    // 5. Custom Candel Script Plots & Backtest Trade Markers
    drawScriptOverlays(bars, visStart, visEnd, bounds, layout, colors);

    // 6. Active Price Alert Lines
    drawAlertLines(bounds, layout, colors);

    // 7. Interactive User & AI Drawings + Selection Handles
    if (!state.allDrawingsHidden) {
      drawAllObjects(bars, bounds, layout, colors);
    }

    // 8. Active Draft Drawing or Shift+Drag Measure Ruler
    if (state.draftDrawing) {
      drawSingleObject(state.draftDrawing, bars, bounds, layout, colors, false, true);
    }
    if (state.measureRect) {
      drawMeasureBox(state.measureRect, bars, bounds, layout, colors);
    }

    // 9. Bar Replay Scissor Selector Overlay
    if (state.replaySelectingBar && state.mouseInside && state.hoveredBarIdx >= 0) {
      const sx = Math.round(barIndexToX(state.hoveredBarIdx, bars.length, layout.plotW)) + 0.5;
      ctx.fillStyle = "rgba(180, 197, 255, 0.09)";
      ctx.fillRect(sx, 0, layout.plotW - sx, layout.mainH);
      ctx.strokeStyle = colors.accent;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.moveTo(sx, 0);
      ctx.lineTo(sx, layout.mainH);
      ctx.stroke();

      drawBadgePill(ctx, sx + 8, 52, "✂ Click to Start Replay Here", colors.accent, colors.accentFg);
    }

    // 10. Current Live Price Dotted Hairline
    const lastBar = bars[bars.length - 1];
    const lastY = Math.round(priceToY(lastBar.c, bounds, layout.mainTop, layout.mainH)) + 0.5;
    const isLastUp = lastBar.c >= lastBar.o;
    ctx.save();
    ctx.strokeStyle = isLastUp ? colors.upBright : colors.downBright;
    ctx.lineWidth = 1;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(0, lastY);
    ctx.lineTo(layout.plotW, lastY);
    ctx.stroke();
    ctx.restore();

    ctx.restore(); // end main pane clip

    // ------------------------------------------------------------------------
    // C. RIGHT PRICE AXIS BACKGROUND + BORDER (Before Sub-Panes so sub-pane Y ticks & pills render on top!)
    // ------------------------------------------------------------------------
    ctx.fillStyle = colors.axisBg;
    ctx.fillRect(layout.plotW, 0, layout.priceAxisW, layout.timeTop);
    ctx.strokeStyle = colors.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(layout.plotW + 0.5, 0);
    ctx.lineTo(layout.plotW + 0.5, height);
    ctx.stroke();

    // ------------------------------------------------------------------------
    // D. OSCILLATOR SUB-PANES (RSI, MACD, Stochastic, ADX, ATR) + SPLITTERS & Y-PILLS
    // ------------------------------------------------------------------------
    for (const sp of layout.subPanes) {
      drawSubPane(sp, bars, visStart, visEnd, layout, colors);
    }

    ctx.fillStyle = colors.textSec;
    ctx.font = '500 10.5px "JetBrains Mono", monospace';
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    for (const tick of priceTicks) {
      const y = priceToY(tick, bounds, layout.mainTop, layout.mainH);
      if (y < 10 || y > layout.mainBottom - 12) continue;
      const lbl =
        state.scaleMode === "percent" && bounds.basePrice > 0
          ? `${(((tick - bounds.basePrice) / bounds.basePrice) * 100 >= 0 ? "+" : "")}${(((tick - bounds.basePrice) / bounds.basePrice) * 100).toFixed(2)}%`
          : formatPrice(tick);
      ctx.fillText(lbl, layout.plotW + 7, y);
    }

    // Live Price Pill + Countdown Timer on Y-Axis
    if (lastY >= 8 && lastY <= layout.mainBottom - 8) {
      const pillBg = isLastUp ? colors.up : colors.down;
      const countdown = computeBarCountdown(lastBar.t_ms, state.tfSeconds);
      const pillH = countdown && !state.replaySnapshot ? 31 : 19;
      const pillY = Math.min(layout.mainBottom - pillH - 2, Math.max(2, lastY - 9.5));
      roundRect(ctx, layout.plotW + 2, pillY, layout.priceAxisW - 4, pillH, 5);
      ctx.fillStyle = pillBg;
      ctx.fill();

      ctx.fillStyle = "#ffffff";
      ctx.font = '600 10.5px "JetBrains Mono", monospace';
      ctx.fillText(formatPrice(lastBar.c), layout.plotW + 7, pillY + 9.5);
      if (countdown && !state.replaySnapshot) {
        ctx.fillStyle = "rgba(255,255,255,0.84)";
        ctx.font = '500 9.5px "JetBrains Mono", monospace';
        ctx.fillText(countdown, layout.plotW + 7, pillY + 22.5);
      }
    }

    // ------------------------------------------------------------------------
    // E. BOTTOM TIME AXIS
    // ------------------------------------------------------------------------
    ctx.fillStyle = colors.axisBg;
    ctx.fillRect(0, layout.timeTop, width, layout.timeAxisH);
    ctx.strokeStyle = colors.border;
    ctx.beginPath();
    ctx.moveTo(0, layout.timeTop + 0.5);
    ctx.lineTo(width, layout.timeTop + 0.5);
    ctx.stroke();

    ctx.fillStyle = colors.textMuted;
    ctx.font = '500 10.5px "Inter", sans-serif';
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    for (const tt of timeTicks) {
      if (tt.x < 35 || tt.x > layout.plotW - 35) continue;
      ctx.fillText(formatAxisTime(tt.t_ms, state.tfSeconds), tt.x, layout.timeTop + layout.timeAxisH * 0.5);
    }

    // ------------------------------------------------------------------------
    // F. CROSSHAIR + X/Y PILLS + "+" QUICK-ACTION BUTTON
    // ------------------------------------------------------------------------
    const plusBtn = document.getElementById("crosshairPlusBtn");
    if (
      state.mouseInside &&
      state.mouseX >= 0 &&
      state.mouseX <= layout.plotW &&
      state.mouseY >= 0 &&
      state.mouseY <= layout.timeTop
    ) {
      const rawIdx = Math.round(xToBarFloat(state.mouseX, bars.length, layout.plotW));
      const clampedIdx = Math.max(0, Math.min(bars.length - 1, rawIdx));
      state.hoveredBarIdx = clampedIdx;
      const snapX = Math.round(barIndexToX(clampedIdx, bars.length, layout.plotW)) + 0.5;
      const snapY = Math.round(state.mouseY) + 0.5;

      ctx.save();
      ctx.strokeStyle = colors.crosshair;
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(snapX, 0);
      ctx.lineTo(snapX, layout.timeTop);
      ctx.moveTo(0, snapY);
      ctx.lineTo(layout.plotW, snapY);
      ctx.stroke();
      ctx.restore();

      // Time Pill on X-axis
      const tText = formatFullTimestamp(bars[clampedIdx].t_ms);
      const tw = Math.max(108, tText.length * 6.4 + 16);
      const tx = Math.max(4, Math.min(layout.plotW - tw - 4, snapX - tw * 0.5));
      roundRect(ctx, tx, layout.timeTop + 3, tw, 20, 5);
      ctx.fillStyle = colors.accent;
      ctx.fill();
      ctx.fillStyle = colors.accentFg;
      ctx.font = '600 10.5px "JetBrains Mono", monospace';
      ctx.textAlign = "center";
      ctx.fillText(tText, tx + tw * 0.5, layout.timeTop + 13);

      // Price Pill on Y-axis (if inside main pane)
      if (state.mouseY <= layout.mainBottom) {
        const hPrice = yToPrice(state.mouseY, bounds, layout.mainTop, layout.mainH);
        state.crosshairPrice = hPrice;
        const py = Math.max(2, Math.min(layout.mainBottom - 20, state.mouseY - 9.5));
        roundRect(ctx, layout.plotW + 2, py, layout.priceAxisW - 4, 19, 5);
        ctx.fillStyle = state.theme === "light" ? "#27272a" : "#272935";
        ctx.fill();
        ctx.fillStyle = "#ffffff";
        ctx.textAlign = "left";
        ctx.fillText(formatPrice(hPrice), layout.plotW + 7, py + 9.5);

        if (plusBtn && !state.dragMode) {
          plusBtn.style.display = "inline-flex";
          plusBtn.style.left = `${layout.plotW - 22}px`;
          plusBtn.style.top = `${py}px`;
        }
      } else if (plusBtn) {
        plusBtn.style.display = "none";
      }

      updateLegendValues(clampedIdx);
    } else {
      if (plusBtn) plusBtn.style.display = "none";
      updateLegendValues(bars.length - 1);
    }

    ctx.restore();
  }

  function drawPriceSeries(bars, visStart, visEnd, bounds, layout, colors) {
    const ct = state.chartType;
    const bodyW = Math.max(1.5, Math.min(28, state.barSpacing * 0.72));

    if (ct === "line" || ct === "step_line" || ct === "area" || ct === "baseline") {
      const firstP = bars[visStart] ? bars[visStart].c : bars[0].c;
      const lastP = bars[visEnd] ? bars[visEnd].c : bars[bars.length - 1].c;
      const lineCol = ct === "area" || ct === "line" ? (lastP >= firstP ? colors.upBright : colors.downBright) : colors.accent;

      ctx.beginPath();
      let firstX = 0;
      let lastX = 0;
      let started = false;
      for (let i = visStart; i <= visEnd; i++) {
        const b = bars[i];
        if (!b) continue;
        const x = barIndexToX(i, bars.length, layout.plotW);
        const y = priceToY(b.c, bounds, layout.mainTop, layout.mainH);
        if (!started) {
          ctx.moveTo(x, y);
          firstX = x;
          started = true;
        } else if (ct === "step_line") {
          const prevY = priceToY(bars[i - 1].c, bounds, layout.mainTop, layout.mainH);
          ctx.lineTo(x, prevY);
          ctx.lineTo(x, y);
        } else {
          ctx.lineTo(x, y);
        }
        lastX = x;
      }
      ctx.strokeStyle = ct === "baseline" ? colors.upBright : lineCol;
      ctx.lineWidth = 2;
      ctx.stroke();

      if (ct === "area" && started) {
        ctx.lineTo(lastX, layout.mainBottom);
        ctx.lineTo(firstX, layout.mainBottom);
        ctx.closePath();
        const grad = ctx.createLinearGradient(0, 0, 0, layout.mainBottom);
        grad.addColorStop(0, lastP >= firstP ? "rgba(20, 184, 151, 0.28)" : "rgba(242, 54, 69, 0.28)");
        grad.addColorStop(1, "rgba(0, 0, 0, 0.0)");
        ctx.fillStyle = grad;
        ctx.fill();
      } else if (ct === "baseline") {
        const midPrice = (bounds.minP + bounds.maxP) * 0.5;
        const midY = Math.round(priceToY(midPrice, bounds, layout.mainTop, layout.mainH)) + 0.5;
        ctx.save();
        ctx.strokeStyle = colors.textMuted;
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(0, midY);
        ctx.lineTo(layout.plotW, midY);
        ctx.stroke();
        ctx.restore();
      }
      return;
    }

    // Candlestick / Hollow Candles / OHLC Bars / Heikin Ashi / Renko
    for (let i = visStart; i <= visEnd; i++) {
      const b = bars[i];
      if (!b) continue;
      const x = Math.round(barIndexToX(i, bars.length, layout.plotW)) + 0.5;
      const yO = priceToY(b.o, bounds, layout.mainTop, layout.mainH);
      const yC = priceToY(b.c, bounds, layout.mainTop, layout.mainH);
      const yH = priceToY(b.h, bounds, layout.mainTop, layout.mainH);
      const yL = priceToY(b.l, bounds, layout.mainTop, layout.mainH);
      const isUp = b.c >= b.o;
      const col = isUp ? colors.up : colors.down;

      if (ct === "bars_ohlc") {
        ctx.strokeStyle = col;
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.moveTo(x, yH);
        ctx.lineTo(x, yL);
        ctx.moveTo(x - bodyW * 0.5, yO);
        ctx.lineTo(x, yO);
        ctx.moveTo(x, yC);
        ctx.lineTo(x + bodyW * 0.5, yC);
        ctx.stroke();
        continue;
      }

      // Wick
      ctx.strokeStyle = col;
      ctx.lineWidth = 1.15;
      ctx.beginPath();
      ctx.moveTo(x, yH);
      ctx.lineTo(x, yL);
      ctx.stroke();

      const top = Math.min(yO, yC);
      const bh = Math.max(1.4, Math.abs(yC - yO));
      if (ct === "hollow_candles" && isUp) {
        ctx.fillStyle = colors.bg;
        ctx.fillRect(x - bodyW * 0.5, top, bodyW, bh);
        ctx.strokeStyle = col;
        ctx.lineWidth = 1.3;
        ctx.strokeRect(x - bodyW * 0.5, top, bodyW, bh);
      } else {
        ctx.fillStyle = col;
        ctx.fillRect(x - bodyW * 0.5, top, bodyW, bh);
      }
    }
  }

  function drawMainIndicators(bars, visStart, visEnd, bounds, layout) {
    for (const ind of state.indicators) {
      if (!ind.visible || ind.pane !== "main" || ind.kind === "volume") continue;
      const comp = state.computedIndicators[ind.id];
      if (!comp) continue;

      if (comp.kind === "line") {
        strokeValueArray(comp.values, bars.length, visStart, visEnd, bounds, layout, ind.color, 1.6);
      } else if (comp.kind === "bands") {
        // Shaded Bollinger channel
        ctx.save();
        ctx.beginPath();
        let started = false;
        const ptsLower = [];
        for (let i = visStart; i <= visEnd; i++) {
          const u = comp.upper[i];
          const l = comp.lower[i];
          if (u == null || l == null) continue;
          const x = barIndexToX(i, bars.length, layout.plotW);
          const yu = priceToY(u, bounds, layout.mainTop, layout.mainH);
          const yl = priceToY(l, bounds, layout.mainTop, layout.mainH);
          if (!started) {
            ctx.moveTo(x, yu);
            started = true;
          } else {
            ctx.lineTo(x, yu);
          }
          ptsLower.push([x, yl]);
        }
        for (let k = ptsLower.length - 1; k >= 0; k--) {
          ctx.lineTo(ptsLower[k][0], ptsLower[k][1]);
        }
        if (started) {
          ctx.closePath();
          ctx.fillStyle = hexWithAlpha(ind.color, 0.09);
          ctx.fill();
        }
        ctx.restore();
        strokeValueArray(comp.upper, bars.length, visStart, visEnd, bounds, layout, hexWithAlpha(ind.color, 0.7), 1.2);
        strokeValueArray(comp.middle, bars.length, visStart, visEnd, bounds, layout, ind.color, 1.3);
        strokeValueArray(comp.lower, bars.length, visStart, visEnd, bounds, layout, hexWithAlpha(ind.color, 0.7), 1.2);
      } else if (comp.kind === "vwap") {
        // Break lines cleanly across daily session resets when jump is sharp
        strokeSessionVwap(comp.vwap, bars, visStart, visEnd, bounds, layout, ind.color, 1.75);
      } else if (comp.kind === "supertrend") {
        for (let i = Math.max(1, visStart); i <= visEnd; i++) {
          const v0 = comp.values[i - 1];
          const v1 = comp.values[i];
          const b1 = comp.bullish[i];
          if (v0 == null || v1 == null || comp.bullish[i - 1] !== b1) continue;
          ctx.strokeStyle = b1 ? "#14b897" : "#f23645";
          ctx.lineWidth = 1.8;
          ctx.beginPath();
          ctx.moveTo(barIndexToX(i - 1, bars.length, layout.plotW), priceToY(v0, bounds, layout.mainTop, layout.mainH));
          ctx.lineTo(barIndexToX(i, bars.length, layout.plotW), priceToY(v1, bounds, layout.mainTop, layout.mainH));
          ctx.stroke();
        }
      }
    }
  }

  function strokeValueArray(values, totalBars, visStart, visEnd, bounds, layout, color, width) {
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.beginPath();
    let started = false;
    for (let i = visStart; i <= visEnd; i++) {
      const v = values[i];
      if (v == null || !Number.isFinite(v)) {
        started = false;
        continue;
      }
      const x = barIndexToX(i, totalBars, layout.plotW);
      const y = priceToY(v, bounds, layout.mainTop, layout.mainH);
      if (!started) {
        ctx.moveTo(x, y);
        started = true;
      } else {
        ctx.lineTo(x, y);
      }
    }
    ctx.stroke();
  }

  function strokeSessionVwap(values, bars, visStart, visEnd, bounds, layout, color, width) {
    const DAY_MS = 86_400_000;
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.beginPath();
    let started = false;
    let prevDay = -1;
    for (let i = visStart; i <= visEnd; i++) {
      const v = values[i];
      if (v == null || !bars[i]) {
        started = false;
        continue;
      }
      const day = Math.floor(bars[i].t_ms / DAY_MS);
      const x = barIndexToX(i, bars.length, layout.plotW);
      const y = priceToY(v, bounds, layout.mainTop, layout.mainH);
      if (!started || day !== prevDay) {
        ctx.moveTo(x, y);
        started = true;
      } else {
        ctx.lineTo(x, y);
      }
      prevDay = day;
    }
    ctx.stroke();
  }

  function drawScriptOverlays(bars, visStart, visEnd, bounds, layout, colors) {
    for (const pl of state.scriptPlots) {
      if (!pl.values) continue;
      strokeValueArray(pl.values, bars.length, visStart, visEnd, bounds, layout, pl.color || "#38bdf8", 1.7);
    }

    for (const sig of state.scriptSignals) {
      const idx = sig.bar_index;
      if (idx < visStart || idx > visEnd || !bars[idx]) continue;
      const b = bars[idx];
      const x = barIndexToX(idx, bars.length, layout.plotW);
      const isLong = sig.side === "Long";
      const y = isLong
        ? priceToY(b.l, bounds, layout.mainTop, layout.mainH) + 14
        : priceToY(b.h, bounds, layout.mainTop, layout.mainH) - 14;

      ctx.fillStyle = isLong ? colors.upBright : colors.downBright;
      ctx.beginPath();
      if (isLong) {
        ctx.moveTo(x, y - 7);
        ctx.lineTo(x - 5.5, y + 4);
        ctx.lineTo(x + 5.5, y + 4);
      } else {
        ctx.moveTo(x, y + 7);
        ctx.lineTo(x - 5.5, y - 4);
        ctx.lineTo(x + 5.5, y - 4);
      }
      ctx.closePath();
      ctx.fill();
    }
  }

  function drawAlertLines(bounds, layout, colors) {
    for (const al of state.alerts) {
      if (al.symbol_key !== state.symbol) continue;
      const y = Math.round(priceToY(al.target_price, bounds, layout.mainTop, layout.mainH)) + 0.5;
      if (y < 0 || y > layout.mainBottom) continue;
      ctx.save();
      ctx.strokeStyle = al.triggered ? colors.upBright : "#f59e0b";
      ctx.lineWidth = 1.2;
      ctx.setLineDash([5, 4]);
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(layout.plotW, y);
      ctx.stroke();
      drawBadgePill(
        ctx,
        layout.plotW - 128,
        y - 9,
        `🔔 ${al.condition === "below" ? "≤" : "≥"} ${formatPrice(al.target_price)}`,
        "#f59e0b",
        "#0b101b"
      );
      ctx.restore();
    }
  }

  // ==========================================================================
  // 6. OSCILLATOR SUB-PANES (RSI, MACD, STOCH, ADX, ATR)
  // ==========================================================================
  function drawSubPane(sp, bars, visStart, visEnd, layout, colors) {
    const { ind, top, height, bottom } = sp;
    const comp = state.computedIndicators[ind.id];

    // Splitter border line
    ctx.strokeStyle = colors.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, top + 0.5);
    ctx.lineTo(layout.width, top + 0.5);
    ctx.stroke();

    // Pane title label
    ctx.fillStyle = colors.textMuted;
    ctx.font = '600 10.5px "Inter", sans-serif';
    ctx.textAlign = "left";
    ctx.textBaseline = "top";
    ctx.fillText(ind.label, 12, top + 6);

    if (!comp) return;

    ctx.save();
    ctx.beginPath();
    ctx.rect(0, top, layout.plotW, height);
    ctx.clip();

    const padTop = top + 12;
    const padH = Math.max(24, height - 20);

    if (ind.kind === "rsi" || ind.kind === "stoch") {
      const upperLvl = ind.kind === "rsi" ? 70 : 80;
      const lowerLvl = ind.kind === "rsi" ? 30 : 20;
      const mapY = (v) => padTop + padH * (1 - v / 100);

      const yHi = Math.round(mapY(upperLvl)) + 0.5;
      const yLo = Math.round(mapY(lowerLvl)) + 0.5;
      const yMid = Math.round(mapY(50)) + 0.5;
      ctx.fillStyle = hexWithAlpha(ind.color, 0.07);
      ctx.fillRect(0, yHi, layout.plotW, yLo - yHi);

      ctx.strokeStyle = colors.grid;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(0, yHi);
      ctx.lineTo(layout.plotW, yHi);
      ctx.moveTo(0, yMid);
      ctx.lineTo(layout.plotW, yMid);
      ctx.moveTo(0, yLo);
      ctx.lineTo(layout.plotW, yLo);
      ctx.stroke();
      ctx.setLineDash([]);

      const seriesA = comp.kind === "stoch" ? comp.k : comp.values;
      strokeMappedSubSeries(seriesA, bars.length, visStart, visEnd, layout.plotW, mapY, ind.color, 1.55);
      if (comp.kind === "stoch" && comp.d) {
        strokeMappedSubSeries(comp.d, bars.length, visStart, visEnd, layout.plotW, mapY, "#f43f5e", 1.3);
      }

      ctx.restore();
      ctx.fillStyle = colors.textMuted;
      ctx.font = '500 10px "JetBrains Mono", monospace';
      ctx.textBaseline = "middle";
      ctx.fillText(String(upperLvl), layout.plotW + 7, yHi);
      ctx.fillText("50", layout.plotW + 7, yMid);
      ctx.fillText(String(lowerLvl), layout.plotW + 7, yLo);
      const latestVal = seriesA && seriesA[bars.length - 1];
      if (latestVal != null && Number.isFinite(latestVal)) {
        const ly = Math.max(top + 10, Math.min(bottom - 10, mapY(latestVal)));
        roundRect(ctx, layout.plotW + 2, ly - 8.5, layout.priceAxisW - 4, 17, 4);
        ctx.fillStyle = ind.color;
        ctx.fill();
        ctx.fillStyle = "#0b101b";
        ctx.font = '600 10px "JetBrains Mono", monospace';
        ctx.fillText(latestVal.toFixed(2), layout.plotW + 7, ly);
      }
      return;
    }

    if (comp.kind === "macd") {
      let minV = -0.01;
      let maxV = 0.01;
      for (let i = visStart; i <= visEnd; i++) {
        for (const arr of [comp.macd, comp.signal, comp.histogram]) {
          const v = arr && arr[i];
          if (v != null) {
            if (v < minV) minV = v;
            if (v > maxV) maxV = v;
          }
        }
      }
      const mapY = (v) => padTop + padH * (1 - (v - minV) / Math.max(1e-9, maxV - minV));
      const yZero = Math.round(mapY(0)) + 0.5;
      ctx.strokeStyle = colors.grid;
      ctx.beginPath();
      ctx.moveTo(0, yZero);
      ctx.lineTo(layout.plotW, yZero);
      ctx.stroke();

      const colW = Math.max(1.2, state.barSpacing * 0.62);
      for (let i = visStart; i <= visEnd; i++) {
        const h = comp.histogram[i];
        if (h == null) continue;
        const prev = i > 0 && comp.histogram[i - 1] != null ? comp.histogram[i - 1] : 0;
        const x = barIndexToX(i, bars.length, layout.plotW);
        const yh = mapY(h);
        if (h >= 0) {
          ctx.fillStyle = h >= prev ? "rgba(20, 184, 151, 0.78)" : "rgba(20, 184, 151, 0.36)";
          ctx.fillRect(x - colW * 0.5, yh, colW, Math.max(1, yZero - yh));
        } else {
          ctx.fillStyle = h <= prev ? "rgba(242, 54, 69, 0.78)" : "rgba(242, 54, 69, 0.36)";
          ctx.fillRect(x - colW * 0.5, yZero, colW, Math.max(1, yh - yZero));
        }
      }
      strokeMappedSubSeries(comp.macd, bars.length, visStart, visEnd, layout.plotW, mapY, "#38bdf8", 1.5);
      strokeMappedSubSeries(comp.signal, bars.length, visStart, visEnd, layout.plotW, mapY, "#f59e0b", 1.35);
      ctx.restore();
      return;
    }

    // Generic dynamic sub-pane (ADX, ATR, OBV)
    const primaryArr = comp.kind === "adx" ? comp.adx : comp.values;
    if (primaryArr) {
      let minV = Infinity;
      let maxV = -Infinity;
      for (let i = visStart; i <= visEnd; i++) {
        const v = primaryArr[i];
        if (v != null) {
          if (v < minV) minV = v;
          if (v > maxV) maxV = v;
        }
      }
      if (!Number.isFinite(minV)) {
        minV = 0;
        maxV = 100;
      }
      const mapY = (v) => padTop + padH * (1 - (v - minV) / Math.max(1e-9, maxV - minV));
      strokeMappedSubSeries(primaryArr, bars.length, visStart, visEnd, layout.plotW, mapY, ind.color, 1.55);
      if (comp.kind === "adx") {
        strokeMappedSubSeries(comp.plus_di, bars.length, visStart, visEnd, layout.plotW, mapY, "#14b897", 1.15);
        strokeMappedSubSeries(comp.minus_di, bars.length, visStart, visEnd, layout.plotW, mapY, "#f23645", 1.15);
      }
    }
    ctx.restore();
    void bottom;
  }

  function strokeMappedSubSeries(arr, totalBars, visStart, visEnd, plotW, mapY, color, width) {
    if (!arr) return;
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.beginPath();
    let started = false;
    for (let i = visStart; i <= visEnd; i++) {
      const v = arr[i];
      if (v == null || !Number.isFinite(v)) {
        started = false;
        continue;
      }
      const x = barIndexToX(i, totalBars, plotW);
      const y = mapY(v);
      if (!started) {
        ctx.moveTo(x, y);
        started = true;
      } else {
        ctx.lineTo(x, y);
      }
    }
    ctx.stroke();
  }

  // ==========================================================================
  // 7. AUTHENTIC TRADINGVIEW INTERACTIVE DRAWINGS & HIT-TESTING
  // ==========================================================================
  function getVisibleDrawings() {
    const map = (state.chartState && state.chartState.drawings) || {};
    const hidden = new Set((state.chartState && state.chartState.hidden_layers) || []);
    return Object.values(map).filter((obj) => obj && obj.visible !== false && !hidden.has(obj.layer_id));
  }

  function getObjectScreenHandles(obj, bars, bounds, layout) {
    const anchors = obj.anchors || [];
    const toScreen = (a) => ({
      x: barIndexToX(timestampNsToBarFloat(a.timestamp_ns, bars), bars.length, layout.plotW),
      y: priceToY(fromRawPrice(a.price), bounds, layout.mainTop, layout.mainH),
    });

    const tName = obj.tool && obj.tool.tool;
    if (tName === "long_position" || tName === "short_position") {
      const a0 = anchors[0] || { timestamp_ns: bars[0].t_ns, price: obj.tool.entry };
      const a1 = anchors[1] || { timestamp_ns: bars[bars.length - 1].t_ns, price: obj.tool.take_profit };
      const x1 = barIndexToX(timestampNsToBarFloat(a0.timestamp_ns, bars), bars.length, layout.plotW);
      const x2 = Math.max(x1 + 48, barIndexToX(timestampNsToBarFloat(a1.timestamp_ns, bars), bars.length, layout.plotW));
      const xm = (x1 + x2) * 0.5;
      const yEntry = priceToY(fromRawPrice(obj.tool.entry), bounds, layout.mainTop, layout.mainH);
      const yTp = priceToY(fromRawPrice(obj.tool.take_profit), bounds, layout.mainTop, layout.mainH);
      const ySl = priceToY(fromRawPrice(obj.tool.stop_loss), bounds, layout.mainTop, layout.mainH);
      return [
        { x: x1, y: yEntry, role: "left_entry" },
        { x: x2, y: yEntry, role: "right_entry" },
        { x: xm, y: yTp, role: "tp" },
        { x: xm, y: ySl, role: "sl" },
      ];
    }

    return anchors.map((a, idx) => ({ ...toScreen(a), role: `anchor_${idx}` }));
  }

  function drawAllObjects(bars, bounds, layout, colors) {
    const list = getVisibleDrawings();
    for (const obj of list) {
      const isSelected = obj.id === state.selectedDrawingId;
      const isHovered = obj.id === state.hoveredDrawingId;
      drawSingleObject(obj, bars, bounds, layout, colors, isSelected || isHovered, false);
      if (isSelected) {
        const handles = getObjectScreenHandles(obj, bars, bounds, layout);
        for (const h of handles) {
          ctx.beginPath();
          ctx.arc(h.x, h.y, 4.8, 0, Math.PI * 2);
          ctx.fillStyle = "#ffffff";
          ctx.fill();
          ctx.lineWidth = 2;
          ctx.strokeStyle = colors.accent;
          ctx.stroke();
        }
      }
    }
  }

  function drawSingleObject(obj, bars, bounds, layout, colors, highlighted, isDraft) {
    if (!obj || !obj.tool || !obj.anchors || !obj.anchors.length) return;
    const t = obj.tool;
    const style = obj.style || {};
    const stroke = style.stroke_color || "#b4c5ff";
    const width = (style.line_width || 1.6) + (highlighted ? 0.7 : 0);
    const pts = obj.anchors.map((a) => ({
      x: barIndexToX(timestampNsToBarFloat(a.timestamp_ns, bars), bars.length, layout.plotW),
      y: priceToY(fromRawPrice(a.price), bounds, layout.mainTop, layout.mainH),
      price: fromRawPrice(a.price),
    }));

    ctx.save();
    if (style.dashed || isDraft) ctx.setLineDash([6, 4]);
    ctx.strokeStyle = stroke;
    ctx.lineWidth = width;

    const isAi = obj.author && obj.author.kind === "ai";
    const badgePrefix = isAi ? "✦ " : "";

    switch (t.tool) {
      case "horizontal_line": {
        const y = Math.round(pts[0].y) + 0.5;
        ctx.beginPath();
        ctx.moveTo(0, y);
        ctx.lineTo(layout.plotW, y);
        ctx.stroke();
        if (style.label) {
          drawBadgePill(ctx, 14, y - 18, `${badgePrefix}${style.label} (${formatPrice(pts[0].price)})`, stroke, "#0b101b");
        }
        break;
      }
      case "horizontal_ray": {
        const y = Math.round(pts[0].y) + 0.5;
        ctx.beginPath();
        ctx.moveTo(pts[0].x, y);
        ctx.lineTo(layout.plotW, y);
        ctx.stroke();
        if (style.label) {
          drawBadgePill(ctx, Math.max(12, Math.min(layout.plotW - 150, pts[0].x + 6)), y - 19, `${badgePrefix}${style.label}`, stroke, "#0b101b");
        }
        break;
      }
      case "vertical_line": {
        const x = Math.round(pts[0].x) + 0.5;
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x, layout.mainBottom);
        ctx.stroke();
        break;
      }
      case "trend_line":
      case "ray":
      case "extended_line":
      case "info_line": {
        if (pts.length < 2) break;
        let x1 = pts[0].x;
        let y1 = pts[0].y;
        let x2 = pts[1].x;
        let y2 = pts[1].y;
        const extRight = t.tool === "ray" || t.tool === "extended_line" || t.extend_right;
        if (extRight && Math.abs(x2 - x1) > 0.5) {
          const slope = (y2 - y1) / (x2 - x1);
          const targetX = x2 >= x1 ? layout.plotW : 0;
          y2 = y1 + slope * (targetX - x1);
          x2 = targetX;
        }
        ctx.beginPath();
        ctx.moveTo(x1, y1);
        ctx.lineTo(x2, y2);
        ctx.stroke();
        if (style.label) {
          drawBadgePill(ctx, (pts[0].x + pts[1].x) * 0.5, (pts[0].y + pts[1].y) * 0.5 - 20, `${badgePrefix}${style.label}`, stroke, "#0b101b");
        }
        break;
      }
      case "parallel_channel": {
        if (pts.length < 2) break;
        const p0 = pts[0];
        const p1 = pts[1];
        const dy = pts[2] ? pts[2].y - p0.y : -42;
        let endX = p1.x;
        let endY = p1.y;
        if (t.extend_right && p1.x > p0.x + 1) {
          const slope = (p1.y - p0.y) / (p1.x - p0.x);
          endY = p0.y + slope * (layout.plotW - p0.x);
          endX = layout.plotW;
        }
        ctx.fillStyle = style.fill_color || hexWithAlpha(stroke, 0.12);
        ctx.beginPath();
        ctx.moveTo(p0.x, p0.y);
        ctx.lineTo(endX, endY);
        ctx.lineTo(endX, endY + dy);
        ctx.lineTo(p0.x, p0.y + dy);
        ctx.closePath();
        ctx.fill();

        ctx.beginPath();
        ctx.moveTo(p0.x, p0.y);
        ctx.lineTo(endX, endY);
        ctx.moveTo(p0.x, p0.y + dy);
        ctx.lineTo(endX, endY + dy);
        ctx.stroke();

        // Midline
        ctx.setLineDash([4, 4]);
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(p0.x, p0.y + dy * 0.5);
        ctx.lineTo(endX, endY + dy * 0.5);
        ctx.stroke();
        break;
      }
      case "rectangle": {
        if (pts.length < 2) break;
        const rx = Math.min(pts[0].x, pts[1].x);
        const ry = Math.min(pts[0].y, pts[1].y);
        const rw = Math.max(4, Math.abs(pts[1].x - pts[0].x));
        const rh = Math.max(3, Math.abs(pts[1].y - pts[0].y));
        ctx.fillStyle = style.fill_color || hexWithAlpha(stroke, 0.15);
        ctx.fillRect(rx, ry, rw, rh);
        ctx.strokeRect(rx, ry, rw, rh);
        if (style.label) {
          ctx.fillStyle = stroke;
          ctx.font = '600 10.5px "Inter", sans-serif';
          ctx.fillText(`${badgePrefix}${style.label}`, rx + 6, ry + 13);
        }
        break;
      }
      case "fib_retracement": {
        if (pts.length < 2) break;
        const levels = t.levels && t.levels.length ? t.levels : [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1];
        const x1 = Math.min(pts[0].x, pts[1].x);
        const x2 = t.extend_right ? layout.plotW : Math.max(pts[0].x + 60, pts[1].x);
        const pStart = pts[0].price;
        const pEnd = pts[1].price;

        // Shaded Golden Pocket (0.5 - 0.618)
        const gp5 = pEnd - (pEnd - pStart) * 0.5;
        const gp6 = pEnd - (pEnd - pStart) * 0.618;
        const y5 = priceToY(gp5, bounds, layout.mainTop, layout.mainH);
        const y6 = priceToY(gp6, bounds, layout.mainTop, layout.mainH);
        ctx.fillStyle = hexWithAlpha("#f59e0b", 0.13);
        ctx.fillRect(x1, Math.min(y5, y6), x2 - x1, Math.abs(y6 - y5));

        // Diagonal anchor guide
        ctx.save();
        ctx.setLineDash([3, 3]);
        ctx.strokeStyle = hexWithAlpha(stroke, 0.5);
        ctx.beginPath();
        ctx.moveTo(pts[0].x, pts[0].y);
        ctx.lineTo(pts[1].x, pts[1].y);
        ctx.stroke();
        ctx.restore();

        ctx.font = '500 10px "JetBrains Mono", monospace';
        for (const lv of levels) {
          const lp = pEnd - (pEnd - pStart) * lv;
          const ly = Math.round(priceToY(lp, bounds, layout.mainTop, layout.mainH)) + 0.5;
          const isGolden = Math.abs(lv - 0.618) < 0.01 || Math.abs(lv - 0.5) < 0.01;
          ctx.strokeStyle = isGolden ? "#f59e0b" : hexWithAlpha(stroke, 0.72);
          ctx.lineWidth = isGolden ? 1.5 : 1;
          ctx.beginPath();
          ctx.moveTo(x1, ly);
          ctx.lineTo(x2, ly);
          ctx.stroke();
          ctx.fillStyle = isGolden ? "#fbbf24" : colors.textSec;
          ctx.fillText(`${lv.toFixed(3)} (${formatPrice(lp)})`, x1 + 6, ly - 4);
        }
        break;
      }
      case "long_position":
      case "short_position": {
        const isLong = t.tool === "long_position";
        const entryP = fromRawPrice(t.entry);
        const tpP = fromRawPrice(t.take_profit);
        const slP = fromRawPrice(t.stop_loss);
        const x1 = pts[0].x;
        const x2 = Math.max(x1 + 72, pts[1] ? pts[1].x : x1 + 130);
        const yEntry = Math.round(priceToY(entryP, bounds, layout.mainTop, layout.mainH)) + 0.5;
        const yTp = Math.round(priceToY(tpP, bounds, layout.mainTop, layout.mainH)) + 0.5;
        const ySl = Math.round(priceToY(slP, bounds, layout.mainTop, layout.mainH)) + 0.5;

        // Profit Zone (TradingView emerald)
        ctx.fillStyle = "rgba(8, 153, 129, 0.20)";
        ctx.fillRect(x1, Math.min(yEntry, yTp), x2 - x1, Math.abs(yTp - yEntry));
        ctx.strokeStyle = "rgba(20, 184, 151, 0.75)";
        ctx.lineWidth = 1.2;
        ctx.strokeRect(x1, Math.min(yEntry, yTp), x2 - x1, Math.abs(yTp - yEntry));

        // Stop Zone (TradingView crimson)
        ctx.fillStyle = "rgba(242, 54, 69, 0.20)";
        ctx.fillRect(x1, Math.min(yEntry, ySl), x2 - x1, Math.abs(ySl - yEntry));
        ctx.strokeStyle = "rgba(242, 54, 69, 0.75)";
        ctx.strokeRect(x1, Math.min(yEntry, ySl), x2 - x1, Math.abs(ySl - yEntry));

        // Entry Divider Line
        ctx.strokeStyle = "#ffffff";
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(x1, yEntry);
        ctx.lineTo(x2, yEntry);
        ctx.stroke();

        const reward = Math.abs(tpP - entryP);
        const risk = Math.max(1e-8, Math.abs(entryP - slP));
        const rr = (reward / risk).toFixed(2);
        const tpPct = entryP > 0 ? ((reward / entryP) * 100).toFixed(2) : "0.00";
        const slPct = entryP > 0 ? ((risk / entryP) * 100).toFixed(2) : "0.00";

        drawBadgePill(
          ctx,
          x1 + 6,
          yEntry - 10,
          `${badgePrefix}${isLong ? "LONG" : "SHORT"} · ${rr}R`,
          isLong ? "#14b897" : "#f23645",
          "#ffffff"
        );
        drawBadgePill(ctx, x1 + 6, isLong ? yTp + 4 : yTp - 20, `TP ${formatPrice(tpP)} (+${tpPct}%)`, "#089981", "#ffffff");
        drawBadgePill(ctx, x1 + 6, isLong ? ySl - 20 : ySl + 4, `SL ${formatPrice(slP)} (-${slPct}%)`, "#f23645", "#ffffff");
        break;
      }
      case "callout":
      case "text": {
        const txt = t.content || style.label || "Note";
        drawBadgePill(ctx, pts[0].x, pts[0].y - 12, `${badgePrefix}${txt}`, stroke, "#0b101b");
        break;
      }
      default: {
        if (pts.length >= 2) {
          ctx.beginPath();
          ctx.moveTo(pts[0].x, pts[0].y);
          ctx.lineTo(pts[1].x, pts[1].y);
          ctx.stroke();
        }
      }
    }
    ctx.restore();
  }

  function drawMeasureBox(rect, bars, bounds, layout, colors) {
    const x1 = barIndexToX(rect.b1, bars.length, layout.plotW);
    const x2 = barIndexToX(rect.b2, bars.length, layout.plotW);
    const y1 = priceToY(rect.p1, bounds, layout.mainTop, layout.mainH);
    const y2 = priceToY(rect.p2, bounds, layout.mainTop, layout.mainH);
    const dp = rect.p2 - rect.p1;
    const pct = rect.p1 !== 0 ? (dp / rect.p1) * 100 : 0;
    const barCount = Math.round(Math.abs(rect.b2 - rect.b1));
    const isUp = dp >= 0;

    ctx.save();
    ctx.fillStyle = isUp ? "rgba(59, 130, 246, 0.18)" : "rgba(242, 54, 69, 0.18)";
    ctx.strokeStyle = isUp ? "#60a5fa" : "#f23645";
    ctx.lineWidth = 1.4;
    const rx = Math.min(x1, x2);
    const ry = Math.min(y1, y2);
    const rw = Math.abs(x2 - x1);
    const rh = Math.abs(y2 - y1);
    ctx.fillRect(rx, ry, rw, rh);
    ctx.strokeRect(rx, ry, rw, rh);

    const summary = `${dp >= 0 ? "+" : ""}${formatPrice(dp)} (${pct >= 0 ? "+" : ""}${pct.toFixed(2)}%) · ${barCount} bars`;
    drawBadgePill(ctx, rx + Math.max(0, rw * 0.5 - 95), ry - 26, summary, isUp ? "#3b82f6" : "#f23645", "#ffffff");
    ctx.restore();
    void colors;
  }

  function hitTestDrawings(mx, my, bars, bounds, layout) {
    if (state.allDrawingsHidden) return { obj: null, handleIdx: -1 };
    const list = getVisibleDrawings();

    // 1. Check selected object's handles first (8.5px radius)
    if (state.selectedDrawingId) {
      const sel = list.find((o) => o.id === state.selectedDrawingId);
      if (sel) {
        const handles = getObjectScreenHandles(sel, bars, bounds, layout);
        for (let i = 0; i < handles.length; i++) {
          if (Math.hypot(mx - handles[i].x, my - handles[i].y) <= 9.5) {
            return { obj: sel, handleIdx: i };
          }
        }
      }
    }

    // 2. Check object bodies in reverse draw order (top-most first)
    for (let k = list.length - 1; k >= 0; k--) {
      const obj = list[k];
      const handles = getObjectScreenHandles(obj, bars, bounds, layout);
      for (let i = 0; i < handles.length; i++) {
        if (Math.hypot(mx - handles[i].x, my - handles[i].y) <= 8.5) {
          return { obj, handleIdx: i };
        }
      }

      const t = obj.tool && obj.tool.tool;
      const pts = (obj.anchors || []).map((a) => ({
        x: barIndexToX(timestampNsToBarFloat(a.timestamp_ns, bars), bars.length, layout.plotW),
        y: priceToY(fromRawPrice(a.price), bounds, layout.mainTop, layout.mainH),
      }));
      if (!pts.length) continue;

      if (t === "horizontal_line" && Math.abs(my - pts[0].y) <= 6) return { obj, handleIdx: -1 };
      if (t === "horizontal_ray" && mx >= pts[0].x - 6 && Math.abs(my - pts[0].y) <= 6) return { obj, handleIdx: -1 };
      if (t === "vertical_line" && Math.abs(mx - pts[0].x) <= 6) return { obj, handleIdx: -1 };
      if (t === "callout" || t === "text") {
        if (mx >= pts[0].x - 6 && mx <= pts[0].x + 150 && Math.abs(my - pts[0].y) <= 16) {
          return { obj, handleIdx: -1 };
        }
      }
      if ((t === "long_position" || t === "short_position") && handles.length === 4) {
        const minX = Math.min(handles[0].x, handles[1].x);
        const maxX = Math.max(handles[0].x, handles[1].x);
        const minY = Math.min(handles[2].y, handles[3].y);
        const maxY = Math.max(handles[2].y, handles[3].y);
        if (mx >= minX && mx <= maxX && my >= minY && my <= maxY) {
          return { obj, handleIdx: -1 };
        }
      }
      if (pts.length >= 2) {
        if (t === "rectangle" || t === "fib_retracement" || t === "parallel_channel") {
          const minX = Math.min(pts[0].x, pts[1].x) - 4;
          const maxX = (obj.tool.extend_right ? layout.plotW : Math.max(pts[0].x, pts[1].x)) + 4;
          const minY = Math.min(pts[0].y, pts[1].y) - 6;
          const maxY = Math.max(pts[0].y, pts[1].y) + (t === "parallel_channel" ? 48 : 6);
          if (mx >= minX && mx <= maxX && my >= minY && my <= maxY) {
            return { obj, handleIdx: -1 };
          }
        }
        if (distToSegment(mx, my, pts[0].x, pts[0].y, pts[1].x, pts[1].y) <= 6.5) {
          return { obj, handleIdx: -1 };
        }
      }
    }

    return { obj: null, handleIdx: -1 };
  }

  // ==========================================================================
  // 8. CANVAS POINTER, ZOOM, AXIS DRAG & DRAWING CREATION EVENTS
  // ==========================================================================
  function snapPoint(mx, my, bars, bounds, layout) {
    const barF = xToBarFloat(mx, bars.length, layout.plotW);
    const barIdx = Math.max(0, Math.min(bars.length - 1, Math.round(barF)));
    let price = yToPrice(my, bounds, layout.mainTop, layout.mainH);
    let tsNs = barFloatToTimestampNs(Math.round(barF), bars);

    if (state.magnetMode && bars[barIdx]) {
      const b = bars[barIdx];
      const candidates = [b.o, b.h, b.l, b.c];
      let best = b.c;
      let bestDist = Infinity;
      for (const c of candidates) {
        const d = Math.abs(c - price);
        if (d < bestDist) {
          bestDist = d;
          best = c;
        }
      }
      price = best;
      tsNs = b.t_ns;
    }
    return { barF, barIdx, price, tsNs };
  }

  function createDraftDrawing(toolName, anchor) {
    const id = crypto.randomUUID ? crypto.randomUUID() : `00000000-0000-4000-8000-${Date.now().toString().slice(-12)}`;
    const baseAnchor = { timestamp_ns: anchor.tsNs, price: toRawPrice(anchor.price) };
    const stepNs = state.tfSeconds * 1_000_000_000;
    const atrGuess = (state.keyStats && state.keyStats.atr14) || anchor.price * 0.014;

    let tool = { tool: "trend_line", extend_left: false, extend_right: false };
    let anchors = [baseAnchor, { ...baseAnchor }];
    let stroke = "#b4c5ff";

    switch (toolName) {
      case "horizontal_line":
        tool = { tool: "horizontal_line" };
        anchors = [baseAnchor];
        break;
      case "horizontal_ray":
        tool = { tool: "horizontal_ray" };
        anchors = [baseAnchor];
        break;
      case "vertical_line":
        tool = { tool: "vertical_line" };
        anchors = [baseAnchor];
        break;
      case "ray":
        tool = { tool: "ray" };
        break;
      case "parallel_channel":
        tool = { tool: "parallel_channel", extend_right: false };
        anchors = [
          baseAnchor,
          { timestamp_ns: anchor.tsNs + stepNs * 12, price: toRawPrice(anchor.price) },
          { timestamp_ns: anchor.tsNs, price: toRawPrice(anchor.price + atrGuess * 1.4) },
        ];
        break;
      case "fib_retracement":
        tool = { tool: "fib_retracement", levels: [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1], extend_right: false };
        break;
      case "rectangle":
        tool = { tool: "rectangle" };
        stroke = "#38bdf8";
        break;
      case "long_position": {
        const tp = anchor.price + atrGuess * 2.5;
        const sl = Math.max(0.0001, anchor.price - atrGuess * 1.1);
        tool = {
          tool: "long_position",
          entry: toRawPrice(anchor.price),
          take_profit: toRawPrice(tp),
          stop_loss: toRawPrice(sl),
          risk_percent: 1.0,
        };
        anchors = [baseAnchor, { timestamp_ns: anchor.tsNs + stepNs * 18, price: toRawPrice(tp) }];
        stroke = "#14b897";
        break;
      }
      case "short_position": {
        const tp = Math.max(0.0001, anchor.price - atrGuess * 2.5);
        const sl = anchor.price + atrGuess * 1.1;
        tool = {
          tool: "short_position",
          entry: toRawPrice(anchor.price),
          take_profit: toRawPrice(tp),
          stop_loss: toRawPrice(sl),
          risk_percent: 1.0,
        };
        anchors = [baseAnchor, { timestamp_ns: anchor.tsNs + stepNs * 18, price: toRawPrice(tp) }];
        stroke = "#f23645";
        break;
      }
      case "callout": {
        const text = window.prompt("Annotation text:", "Key liquidity zone") || "Note";
        tool = { tool: "callout", content: text };
        anchors = [baseAnchor];
        break;
      }
      default:
        break;
    }

    return {
      id,
      layer_id: "Human",
      author: { kind: "human" },
      tool,
      anchors,
      style: {
        stroke_color: stroke,
        fill_color: hexWithAlpha(stroke, 0.15),
        line_width: 1.8,
        dashed: false,
        opacity: 1.0,
        label: null,
      },
      visibility: { min_seconds: null, max_seconds: null },
      locked: false,
      visible: true,
    };
  }

  function bindCanvasInteractions() {
    canvas.addEventListener("mouseenter", () => {
      state.mouseInside = true;
      requestRender();
    });

    canvas.addEventListener("mouseleave", () => {
      state.mouseInside = false;
      requestRender();
    });

    canvas.addEventListener("dblclick", (e) => {
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;
      const layout = getLayout(rect.width, rect.height);
      if (mx >= layout.plotW) {
        // TradingView double-click Y-axis -> Auto-fit price scale
        state.autoFitY = true;
        document.getElementById("scaleAutoBtn").classList.add("is-active");
        requestRender();
      } else if (my >= layout.timeTop) {
        // TradingView double-click X-axis -> Reset horizontal spacing & offset
        state.barSpacing = 10.5;
        state.rightOffsetBars = 10;
        requestRender();
      }
    });

    canvas.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      closeMenus();
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;
      const layout = getLayout(rect.width, rect.height);
      const bars = state.displayBars.length ? state.displayBars : state.bars;
      if (!bars.length) return;
      const bounds = computeVisiblePriceBounds(bars, layout);
      const hit = hitTestDrawings(mx, my, bars, bounds, layout);
      const price = yToPrice(Math.min(my, layout.mainBottom), bounds, layout.mainTop, layout.mainH);
      const barIdx = Math.max(0, Math.min(bars.length - 1, Math.round(xToBarFloat(mx, bars.length, layout.plotW))));
      if (hit.obj) {
        selectDrawing(hit.obj.id);
      }
      openChartContextMenu(e.clientX, e.clientY, price, barIdx, hit.obj);
    });

    canvas.addEventListener("mousedown", async (e) => {
      if (e.button !== 0) return;
      closeMenus();
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;
      const layout = getLayout(rect.width, rect.height);
      const bars = state.displayBars.length ? state.displayBars : state.bars;
      if (!bars.length) return;
      const bounds = computeVisiblePriceBounds(bars, layout);

      // 1. Bar Replay Scissor Click
      if (state.replaySelectingBar && mx < layout.plotW && my < layout.mainBottom) {
        const idx = Math.max(15, Math.min(bars.length - 2, Math.round(xToBarFloat(mx, bars.length, layout.plotW))));
        state.replaySelectingBar = false;
        document.getElementById("replayModeBtn").classList.remove("is-expressive");
        await startReplayAtIndex(idx);
        return;
      }

      // 2. Sub-pane Horizontal Splitter Drag
      for (const sp of layout.subPanes) {
        if (Math.abs(my - sp.top) <= 5 && mx < layout.plotW) {
          state.dragMode = "splitter";
          state.dragStart = { my, startH: state.subPaneHeight };
          return;
        }
      }

      // 3. Right Price Axis Drag (Manual Y-Scale Zoom)
      if (mx >= layout.plotW && my < layout.mainBottom) {
        state.autoFitY = false;
        document.getElementById("scaleAutoBtn").classList.remove("is-active");
        state.dragMode = "scale_y";
        state.dragStart = { my, minP: bounds.minP, maxP: bounds.maxP };
        return;
      }

      // 4. Bottom Time Axis Drag (Horizontal Bar Spacing Zoom)
      if (my >= layout.timeTop && mx < layout.plotW) {
        state.dragMode = "scale_x";
        state.dragStart = { mx, spacing: state.barSpacing };
        return;
      }

      // 5. Shift + Drag Ruler / Measure Tool
      if ((e.shiftKey || state.activeTool === "measure") && mx < layout.plotW && my < layout.mainBottom) {
        const snap = snapPoint(mx, my, bars, bounds, layout);
        state.dragMode = "measure";
        state.measureRect = { b1: snap.barF, p1: snap.price, b2: snap.barF, p2: snap.price };
        requestRender();
        return;
      }

      // 6. Active Drawing Creation Tool
      if (state.activeTool !== "cursor" && mx < layout.plotW && my < layout.mainBottom) {
        const snap = snapPoint(mx, my, bars, bounds, layout);
        const draft = createDraftDrawing(state.activeTool, snap);
        const singleClickTools = ["horizontal_line", "horizontal_ray", "vertical_line", "callout", "long_position", "short_position"];
        if (singleClickTools.includes(state.activeTool)) {
          await commitCommand({ action: "draw_object", object: draft });
          selectDrawing(draft.id);
          setActiveTool("cursor");
        } else {
          state.draftDrawing = draft;
          state.dragMode = "draw_create";
          requestRender();
        }
        return;
      }

      // 7. Hit-test existing drawing handles or body
      if (mx < layout.plotW && my < layout.mainBottom) {
        const hit = hitTestDrawings(mx, my, bars, bounds, layout);
        if (hit.obj) {
          selectDrawing(hit.obj.id);
          if (!hit.obj.locked) {
            const snap = snapPoint(mx, my, bars, bounds, layout);
            state.dragMode = hit.handleIdx >= 0 ? "obj_handle" : "obj_move";
            state.dragStart = {
              mx,
              my,
              snap,
              handleIdx: hit.handleIdx,
              origObj: JSON.parse(JSON.stringify(hit.obj)),
            };
          }
          requestRender();
          return;
        } else {
          selectDrawing(null);
          state.measureRect = null;
        }
      }

      // 8. Default: Pan Chart (X + free 2D Y when manual scale is active!)
      state.dragMode = "pan";
      state.dragStart = {
        mx,
        my,
        rightOffset: state.rightOffsetBars,
        minP: bounds.minP,
        maxP: bounds.maxP,
        mainH: layout.mainH,
      };
    });

    window.addEventListener("mousemove", (e) => {
      const rect = canvas.getBoundingClientRect();
      const mx = e.clientX - rect.left;
      const my = e.clientY - rect.top;
      state.mouseX = mx;
      state.mouseY = my;

      const layout = getLayout(rect.width, rect.height);
      const bars = state.displayBars.length ? state.displayBars : state.bars;
      if (!bars.length) return;
      const bounds = computeVisiblePriceBounds(bars, layout);

      if (!state.dragMode) {
        // Update cursor feedback accurately like TradingView
        let cursor = "crosshair";
        if (layout.subPanes.some((sp) => Math.abs(my - sp.top) <= 5 && mx < layout.plotW)) {
          cursor = "ns-resize";
        } else if (mx >= layout.plotW && my < layout.timeTop) {
          cursor = "ns-resize";
        } else if (my >= layout.timeTop) {
          cursor = "ew-resize";
        } else if (state.activeTool === "cursor" && my < layout.mainBottom) {
          const hit = hitTestDrawings(mx, my, bars, bounds, layout);
          state.hoveredDrawingId = hit.obj ? hit.obj.id : null;
          state.hoveredHandleIdx = hit.handleIdx;
          if (hit.handleIdx >= 0) cursor = "grab";
          else if (hit.obj) cursor = "move";
        }
        canvas.style.cursor = cursor;
        if (state.mouseInside) requestRender();
        return;
      }

      if (state.dragMode === "pan") {
        const dxBars = (mx - state.dragStart.mx) / state.barSpacing;
        state.rightOffsetBars = state.dragStart.rightOffset + dxBars;
        if (!state.autoFitY) {
          const span = state.dragStart.maxP - state.dragStart.minP;
          const dPrice = ((my - state.dragStart.my) / Math.max(1, state.dragStart.mainH)) * span;
          state.manualPriceMin = state.dragStart.minP + dPrice;
          state.manualPriceMax = state.dragStart.maxP + dPrice;
        }
        requestRender();
      } else if (state.dragMode === "scale_y") {
        const dy = my - state.dragStart.my;
        const factor = Math.exp(dy * 0.0065);
        const mid = (state.dragStart.minP + state.dragStart.maxP) * 0.5;
        const half = (state.dragStart.maxP - state.dragStart.minP) * 0.5 * factor;
        state.manualPriceMin = mid - half;
        state.manualPriceMax = mid + half;
        requestRender();
      } else if (state.dragMode === "scale_x") {
        const dx = mx - state.dragStart.mx;
        state.barSpacing = Math.max(2.5, Math.min(56, state.dragStart.spacing * Math.exp(dx * 0.005)));
        requestRender();
      } else if (state.dragMode === "splitter") {
        const dy = state.dragStart.my - my;
        state.subPaneHeight = Math.max(76, Math.min(280, state.dragStart.startH + dy));
        requestRender();
      } else if (state.dragMode === "measure" && state.measureRect) {
        const snap = snapPoint(mx, my, bars, bounds, layout);
        state.measureRect.b2 = snap.barF;
        state.measureRect.p2 = snap.price;
        requestRender();
      } else if (state.dragMode === "draw_create" && state.draftDrawing) {
        const snap = snapPoint(mx, my, bars, bounds, layout);
        state.draftDrawing.anchors[1] = { timestamp_ns: snap.tsNs, price: toRawPrice(snap.price) };
        if (state.draftDrawing.tool.tool === "parallel_channel" && state.draftDrawing.anchors[2]) {
          const atrGuess = (state.keyStats && state.keyStats.atr14) || snap.price * 0.015;
          state.draftDrawing.anchors[2] = {
            timestamp_ns: state.draftDrawing.anchors[0].timestamp_ns,
            price: toRawPrice(fromRawPrice(state.draftDrawing.anchors[0].price) + atrGuess * 1.4),
          };
        }
        requestRender();
      } else if (state.dragMode === "obj_move" && state.selectedDrawingId) {
        const cur = state.chartState.drawings[state.selectedDrawingId];
        if (!cur) return;
        const snap = snapPoint(mx, my, bars, bounds, layout);
        const dTs = snap.tsNs - state.dragStart.snap.tsNs;
        const dRawP = toRawPrice(snap.price - state.dragStart.snap.price);
        const orig = state.dragStart.origObj;
        cur.anchors = orig.anchors.map((a) => ({
          timestamp_ns: a.timestamp_ns + dTs,
          price: a.price + dRawP,
        }));
        if (cur.tool.tool === "long_position" || cur.tool.tool === "short_position") {
          cur.tool.entry = orig.tool.entry + dRawP;
          cur.tool.take_profit = orig.tool.take_profit + dRawP;
          cur.tool.stop_loss = orig.tool.stop_loss + dRawP;
        }
        requestRender();
      } else if (state.dragMode === "obj_handle" && state.selectedDrawingId) {
        const cur = state.chartState.drawings[state.selectedDrawingId];
        if (!cur) return;
        const snap = snapPoint(mx, my, bars, bounds, layout);
        const hIdx = state.dragStart.handleIdx;
        const t = cur.tool.tool;
        if (t === "long_position" || t === "short_position") {
          if (hIdx === 0) {
            cur.anchors[0].timestamp_ns = snap.tsNs;
            cur.tool.entry = toRawPrice(snap.price);
          } else if (hIdx === 1) {
            if (cur.anchors[1]) cur.anchors[1].timestamp_ns = snap.tsNs;
            cur.tool.entry = toRawPrice(snap.price);
          } else if (hIdx === 2) {
            cur.tool.take_profit = toRawPrice(snap.price);
          } else if (hIdx === 3) {
            cur.tool.stop_loss = toRawPrice(snap.price);
          }
        } else if (cur.anchors[hIdx]) {
          cur.anchors[hIdx] = { timestamp_ns: snap.tsNs, price: toRawPrice(snap.price) };
        }
        requestRender();
      }
    });

    window.addEventListener("mouseup", async () => {
      if (!state.dragMode) return;
      const mode = state.dragMode;
      state.dragMode = null;

      if (mode === "draw_create" && state.draftDrawing) {
        const created = state.draftDrawing;
        state.draftDrawing = null;
        await commitCommand({ action: "draw_object", object: created });
        selectDrawing(created.id);
        setActiveTool("cursor");
      } else if ((mode === "obj_move" || mode === "obj_handle") && state.selectedDrawingId) {
        const updated = state.chartState.drawings[state.selectedDrawingId];
        if (updated) {
          await commitCommand({ action: "update_object", object: updated });
        }
      }
      requestRender();
    });

    // Smooth Wheel / Trackpad Zoom Anchored at Cursor X
    canvas.addEventListener(
      "wheel",
      (e) => {
        e.preventDefault();
        const rect = canvas.getBoundingClientRect();
        const mx = Math.min(e.clientX - rect.left, rect.width - 76);
        const layout = getLayout(rect.width, rect.height);
        const bars = state.displayBars.length ? state.displayBars : state.bars;
        if (!bars.length) return;

        // Horizontal trackpad swipe pans cleanly
        if (Math.abs(e.deltaX) > Math.abs(e.deltaY) * 1.2) {
          state.rightOffsetBars -= e.deltaX / state.barSpacing;
          requestRender();
          return;
        }

        const anchorBar = xToBarFloat(mx, bars.length, layout.plotW);
        const zoomFactor = e.deltaY < 0 ? 1.11 : 0.9;
        const nextSpacing = Math.max(2.5, Math.min(56, state.barSpacing * zoomFactor));
        const lastIdx = bars.length - 1;
        // Preserve anchorBar at cursor mx after changing barSpacing!
        const newRightAnchorX = mx + (lastIdx - anchorBar) * nextSpacing;
        state.barSpacing = nextSpacing;
        state.rightOffsetBars = (layout.plotW - newRightAnchorX) / nextSpacing;
        requestRender();
      },
      { passive: false }
    );
  }

  // ==========================================================================
  // 9. COMMANDBUS DISPATCH, SELECTION BAR & CONTEXT MENU
  // ==========================================================================
  async function commitCommand(command, actor = { kind: "human" }) {
    try {
      const next = await apiPost("/api/command", { actor, command });
      state.chartState = next;
      syncLayerSwitches();
      syncFloatingObjectBar();
      requestRender();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  function selectDrawing(id) {
    state.selectedDrawingId = id;
    syncFloatingObjectBar();
    requestRender();
  }

  function syncFloatingObjectBar() {
    const bar = document.getElementById("floatingObjBar");
    const obj = state.selectedDrawingId && state.chartState.drawings && state.chartState.drawings[state.selectedDrawingId];
    if (!obj) {
      bar.classList.remove("is-open");
      return;
    }
    bar.classList.add("is-open");
    const isAi = obj.author && obj.author.kind === "ai";
    const tLabel = (obj.tool.tool || "object").replace(/_/g, " ");
    document.getElementById("objBarType").textContent = isAi ? `✦ AI ${tLabel}` : tLabel;
    document.getElementById("objWidthBtn").textContent = `${Math.round(obj.style.line_width || 2)}px`;
    document.getElementById("objDashBtn").textContent = obj.style.dashed ? "Dashed" : "Solid";
    document.getElementById("objLockBtn").textContent = obj.locked ? "Locked" : "Lock";
    document.getElementById("objPromoteBtn").style.display = isAi ? "inline-flex" : "none";
  }

  function openChartContextMenu(clientX, clientY, price, barIdx, hitObj) {
    const menu = document.getElementById("chartContextMenu");
    const pFmt = formatPrice(price);
    const items = [];

    if (hitObj) {
      items.push({
        label: `${hitObj.locked ? "Unlock" : "Lock"} Drawing`,
        fn: () => commitCommand({ action: "update_object", object: { ...hitObj, locked: !hitObj.locked } }),
      });
      if (hitObj.author && hitObj.author.kind === "ai") {
        items.push({
          label: "✦ Promote AI Drawing to Human Layer",
          fn: () => commitCommand({ action: "promote_ai_object_to_human", id: hitObj.id }),
        });
      }
      items.push({
        label: "Delete Drawing",
        kbd: "Del",
        danger: true,
        fn: async () => {
          await commitCommand({ action: "delete_object", id: hitObj.id });
          selectDrawing(null);
        },
      });
      items.push({ sep: true });
    }

    items.push({
      label: `🔔 Add Alert on ${state.ticker} at ${pFmt}`,
      kbd: "Alt+A",
      fn: () => createQuickAlertAt(price),
    });
    items.push({
      label: `— Draw Horizontal Line at ${pFmt}`,
      kbd: "Alt+H",
      fn: async () => {
        const bars = state.bars;
        const tsNs = bars[barIdx] ? bars[barIdx].t_ns : Date.now() * 1_000_000;
        const obj = createDraftDrawing("horizontal_line", { tsNs, price });
        obj.style.label = `${state.ticker} Level`;
        await commitCommand({ action: "draw_object", object: obj });
      },
    });
    items.push({
      label: `✦ Ask Candel AI about ${pFmt} level`,
      kbd: "Ctrl+J",
      fn: () => runCopilotPrompt(`Evaluate ${state.ticker} structure and reaction probability around ${pFmt}, and plot key levels`, true),
    });
    items.push({
      label: `▲ Plan Long Position from ${pFmt}`,
      fn: async () => {
        const tsNs = state.bars[barIdx] ? state.bars[barIdx].t_ns : Date.now() * 1_000_000;
        const obj = createDraftDrawing("long_position", { tsNs, price });
        await commitCommand({ action: "draw_object", object: obj });
        selectDrawing(obj.id);
      },
    });
    items.push({
      label: `▼ Plan Short Position from ${pFmt}`,
      fn: async () => {
        const tsNs = state.bars[barIdx] ? state.bars[barIdx].t_ns : Date.now() * 1_000_000;
        const obj = createDraftDrawing("short_position", { tsNs, price });
        await commitCommand({ action: "draw_object", object: obj });
        selectDrawing(obj.id);
      },
    });
    items.push({ sep: true });
    items.push({
      label: `✂ Start Bar Replay from Bar #${barIdx}`,
      fn: () => startReplayAtIndex(barIdx),
    });
    items.push({
      label: "Reset Chart Scale & View",
      kbd: "Alt+R",
      fn: () => {
        state.autoFitY = true;
        state.barSpacing = 10.5;
        state.rightOffsetBars = 10;
        document.getElementById("scaleAutoBtn").classList.add("is-active");
        requestRender();
      },
    });

    menu.innerHTML = "";
    for (const it of items) {
      if (it.sep) {
        const d = document.createElement("div");
        d.className = "menu-sep";
        menu.appendChild(d);
        continue;
      }
      const btn = document.createElement("button");
      btn.className = "menu-item";
      if (it.danger) btn.style.color = "var(--tv-down-bright)";
      btn.innerHTML = `<span class="menu-item-left">${escapeHtml(it.label)}</span>${it.kbd ? `<span class="menu-kbd mono">${it.kbd}</span>` : ""}`;
      btn.onclick = () => {
        closeMenus();
        it.fn();
      };
      menu.appendChild(btn);
    }

    menu.classList.add("is-open");
    const mw = 250;
    const mh = items.length * 30;
    menu.style.left = `${Math.min(window.innerWidth - mw - 10, clientX)}px`;
    menu.style.top = `${Math.min(window.innerHeight - mh - 10, clientY)}px`;
  }

  // ==========================================================================
  // 10. INTERACTIVE TOP-LEFT LEGEND & INDICATORS (fx) MODAL
  // ==========================================================================
  function renderLegend() {
    const container = document.getElementById("legendIndicators");
    container.innerHTML = "";

    for (const ind of state.indicators) {
      const row = document.createElement("div");
      row.className = `tv-ind-row${ind.visible ? "" : " is-hidden"}`;
      row.dataset.indId = ind.id;

      row.innerHTML = `
        <span class="tv-ind-dot" style="background:${ind.color}"></span>
        <span style="font-weight:500;">${escapeHtml(ind.label)}</span>
        <span class="mono" id="legval_${ind.id}" style="color:${ind.color};font-weight:600;"></span>
        <span class="tv-ind-actions">
          <button class="tv-mini-act" data-act="toggle" title="Show / Hide">👁</button>
          ${ind.kind !== "volume" ? '<button class="tv-mini-act" data-act="config" title="Settings">⚙</button>' : ""}
          <button class="tv-mini-act" data-act="remove" title="Remove">✕</button>
        </span>
      `;

      row.querySelector('[data-act="toggle"]').onclick = (e) => {
        e.stopPropagation();
        ind.visible = !ind.visible;
        renderLegend();
        requestRender();
      };
      const cfgBtn = row.querySelector('[data-act="config"]');
      if (cfgBtn) {
        cfgBtn.onclick = (e) => {
          e.stopPropagation();
          openIndicatorConfigModal(ind);
        };
      }
      row.querySelector('[data-act="remove"]').onclick = (e) => {
        e.stopPropagation();
        state.indicators = state.indicators.filter((x) => x.id !== ind.id);
        renderLegend();
        requestRender();
      };

      container.appendChild(row);
    }
  }

  function updateLegendValues(idx) {
    const bars = state.displayBars.length ? state.displayBars : state.bars;
    const b = bars[idx];
    if (!b) return;

    const prev = idx > 0 ? bars[idx - 1].c : b.o;
    const chg = b.c - prev;
    const pct = prev !== 0 ? (chg / prev) * 100 : 0;
    const colClass = b.c >= b.o ? "up-text" : "down-text";

    const ohlcEl = document.getElementById("legendOhlc");
    ohlcEl.innerHTML =
      `<span><span class="tv-ohlc-lbl">O</span><span class="${colClass}">${formatPrice(b.o)}</span></span>` +
      `<span><span class="tv-ohlc-lbl">H</span><span class="${colClass}">${formatPrice(b.h)}</span></span>` +
      `<span><span class="tv-ohlc-lbl">L</span><span class="${colClass}">${formatPrice(b.l)}</span></span>` +
      `<span><span class="tv-ohlc-lbl">C</span><span class="${colClass}">${formatPrice(b.c)}</span></span>` +
      `<span class="${colClass}">${chg >= 0 ? "+" : ""}${formatPrice(chg)} (${pct >= 0 ? "+" : ""}${pct.toFixed(2)}%)</span>`;

    for (const ind of state.indicators) {
      const slot = document.getElementById(`legval_${ind.id}`);
      if (!slot) continue;
      if (ind.kind === "volume") {
        slot.textContent = formatCompactVolume(b.v);
        continue;
      }
      const comp = state.computedIndicators[ind.id];
      if (!comp) {
        slot.textContent = "";
        continue;
      }
      if (comp.kind === "line" || comp.kind === "supertrend") {
        const v = comp.values[idx];
        slot.textContent = v != null ? formatPrice(v) : "—";
      } else if (comp.kind === "vwap") {
        const v = comp.vwap[idx];
        slot.textContent = v != null ? formatPrice(v) : "—";
      } else if (comp.kind === "bands") {
        const u = comp.upper[idx];
        const l = comp.lower[idx];
        slot.textContent = u != null && l != null ? `${formatPrice(u)} / ${formatPrice(l)}` : "—";
      } else if (comp.kind === "macd") {
        const m = comp.macd[idx];
        const s = comp.signal[idx];
        slot.textContent = m != null ? `${m.toFixed(2)} / ${s != null ? s.toFixed(2) : "—"}` : "—";
      } else if (comp.kind === "stoch") {
        const k = comp.k[idx];
        slot.textContent = k != null ? k.toFixed(1) : "—";
      } else if (comp.kind === "adx") {
        const a = comp.adx[idx];
        slot.textContent = a != null ? a.toFixed(1) : "—";
      }
    }
  }

  function renderIndicatorCatalog(filter = "") {
    const q = filter.trim().toLowerCase();
    const list = document.getElementById("indCatalogList");
    list.innerHTML = "";
    for (const item of INDICATOR_CATALOG) {
      if (q && !item.name.toLowerCase().includes(q) && !item.kind.includes(q)) continue;
      const row = document.createElement("div");
      row.className = "catalog-row";
      row.innerHTML = `
        <div>
          <div style="font-weight:600;font-size:12.5px;">${escapeHtml(item.name)}</div>
          <div style="font-size:11px;color:var(--text-tertiary);">${escapeHtml(item.desc)}</div>
        </div>
        <span class="symbol-badge">${item.pane === "sub" ? "OSCILLATOR" : "OVERLAY"}</span>
      `;
      row.onclick = async () => {
        const id = `${item.kind}_${Date.now().toString().slice(-4)}`;
        const pSuffix = item.kind === "macd" ? ` ${item.fast}/${item.slow}/${item.signal}` : item.period > 1 ? ` ${item.period}` : "";
        state.indicators.push({
          id,
          kind: item.kind,
          label: `${item.kind.toUpperCase()}${pSuffix}`,
          pane: item.pane,
          period: item.period || 14,
          fast: item.fast || 12,
          slow: item.slow || 26,
          signal: item.signal || 9,
          mult: item.mult || 2.0,
          daily_session: Boolean(item.daily_session),
          color: item.color,
          visible: true,
        });
        closeModal("indicatorsModal");
        await loadChartData(false);
        showToast(`Added ${item.kind.toUpperCase()}${pSuffix} to chart`, "info");
      };
      list.appendChild(row);
    }
  }

  function openIndicatorConfigModal(ind) {
    document.getElementById("indConfigTitle").textContent = `Configure ${ind.label}`;
    const body = document.getElementById("indConfigBody");
    body.innerHTML = `
      ${
        ind.kind === "macd"
          ? `<label style="font-size:11.5px;color:var(--text-tertiary);">Fast / Slow / Signal</label>
             <div class="input-row">
               <input id="cfgFast" type="number" class="text-input mono" value="${ind.fast || 12}" />
               <input id="cfgSlow" type="number" class="text-input mono" value="${ind.slow || 26}" />
               <input id="cfgSig" type="number" class="text-input mono" value="${ind.signal || 9}" />
             </div>`
          : ind.kind !== "vwap"
          ? `<label style="font-size:11.5px;color:var(--text-tertiary);">Length / Period</label>
             <input id="cfgPeriod" type="number" min="2" max="500" class="text-input mono" value="${ind.period || 14}" />`
          : ""
      }
      ${
        ind.kind === "bb" || ind.kind === "supertrend"
          ? `<label style="font-size:11.5px;color:var(--text-tertiary);">Multiplier</label>
             <input id="cfgMult" type="number" step="0.1" class="text-input mono" value="${ind.mult || 2.0}" />`
          : ""
      }
      <label style="font-size:11.5px;color:var(--text-tertiary);">Color (Hex)</label>
      <input id="cfgColor" type="text" class="text-input mono" value="${ind.color}" />
      <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:8px;">
        <button class="tb-btn" data-close-modal="indConfigModal">Cancel</button>
        <button class="tb-btn is-expressive" id="cfgApplyBtn">Apply</button>
      </div>
    `;
    body.querySelector('[data-close-modal="indConfigModal"]').onclick = () => closeModal("indConfigModal");
    body.querySelector("#cfgApplyBtn").onclick = async () => {
      if (body.querySelector("#cfgPeriod")) {
        ind.period = Math.max(2, Number(body.querySelector("#cfgPeriod").value || ind.period));
        ind.label = `${ind.kind.toUpperCase()} ${ind.period}`;
      }
      if (body.querySelector("#cfgFast")) {
        ind.fast = Math.max(2, Number(body.querySelector("#cfgFast").value || 12));
        ind.slow = Math.max(3, Number(body.querySelector("#cfgSlow").value || 26));
        ind.signal = Math.max(2, Number(body.querySelector("#cfgSig").value || 9));
        ind.label = `MACD ${ind.fast}/${ind.slow}/${ind.signal}`;
      }
      if (body.querySelector("#cfgMult")) {
        ind.mult = Math.max(0.2, Number(body.querySelector("#cfgMult").value || 2.0));
      }
      ind.color = body.querySelector("#cfgColor").value.trim() || ind.color;
      closeModal("indConfigModal");
      await loadChartData(false);
    };
    openModal("indConfigModal");
  }

  // ==========================================================================
  // 11. RIGHT SIDEBAR: WATCHLIST, KEY STATS, AI COPILOT & 4-AGENT COUNCIL
  // ==========================================================================
  function renderWatchlist() {
    const container = document.getElementById("watchlistContainer");
    const q = (document.getElementById("wlFilterInput").value || "").trim().toUpperCase();
    container.innerHTML = "";

    const filtered = state.watchlist.filter((item) => {
      if (state.watchlistFilter !== "ALL" && item.asset_class !== state.watchlistFilter) return false;
      if (q && !item.ticker.includes(q) && !item.name.toUpperCase().includes(q)) return false;
      return true;
    });

    for (const item of filtered) {
      const row = document.createElement("div");
      row.className = `wl-item${item.symbol_key === state.symbol ? " is-active" : ""}`;
      const isUp = item.change_pct >= 0;
      row.innerHTML = `
        <div style="min-width:0;">
          <div class="wl-sym-row">
            <span class="wl-ticker">${escapeHtml(item.ticker)}</span>
            <span class="symbol-badge ${item.asset_class.toLowerCase()}" style="font-size:8.5px;padding:1px 4px;">${item.asset_class}</span>
          </div>
          <div class="wl-name">${escapeHtml(item.name)}</div>
        </div>
        <svg width="52" height="22" viewBox="0 0 52 22">${buildSparklineSvg(item.sparkline, isUp)}</svg>
        <div class="wl-price-col mono">
          <span class="wl-price">${formatPrice(item.price)}</span>
          <span class="wl-chg ${isUp ? "up" : "down"}">${isUp ? "+" : ""}${item.change_pct.toFixed(2)}%</span>
        </div>
      `;
      row.onclick = async () => {
        state.symbol = item.symbol_key;
        await loadChartData(false, true);
      };
      container.appendChild(row);
    }
  }

  function buildSparklineSvg(pts, isUp) {
    if (!pts || pts.length < 2) return "";
    let min = Infinity;
    let max = -Infinity;
    for (const p of pts) {
      if (p < min) min = p;
      if (p > max) max = p;
    }
    const span = Math.max(1e-8, max - min);
    const coords = pts
      .map((p, i) => {
        const x = (i / (pts.length - 1)) * 50 + 1;
        const y = 19 - ((p - min) / span) * 16;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
    const col = isUp ? "#14b897" : "#f23645";
    return `<polyline fill="none" stroke="${col}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" points="${coords}"/>`;
  }

  function renderKeyStats() {
    const ks = state.keyStats;
    if (!ks) return;
    document.getElementById("ksTitle").textContent = `${state.ticker} · ${state.instrumentName}`;
    document.getElementById("ksRegime").textContent = `Regime: ${ks.regime}`;
    document.getElementById("ksPrice").textContent = formatPrice(ks.last_price);
    const chgEl = document.getElementById("ksChange");
    const isUp = ks.change_pct >= 0;
    chgEl.textContent = `${isUp ? "+" : ""}${formatPrice(ks.change)} (${isUp ? "+" : ""}${ks.change_pct.toFixed(2)}%)`;
    chgEl.className = `mono ${isUp ? "up-text" : "down-text"}`;

    document.getElementById("ksLow").textContent = `L ${formatPrice(ks.session_low)}`;
    document.getElementById("ksHigh").textContent = `H ${formatPrice(ks.session_high)}`;
    const pos =
      ks.session_high > ks.session_low
        ? Math.max(2, Math.min(98, ((ks.last_price - ks.session_low) / (ks.session_high - ks.session_low)) * 100))
        : 50;
    document.getElementById("ksRangeDot").style.left = `${pos}%`;

    document.getElementById("ksVwap").textContent = ks.vwap_daily != null ? formatPrice(ks.vwap_daily) : "—";
    document.getElementById("ksRsi").textContent = ks.rsi14 != null ? ks.rsi14.toFixed(1) : "—";
    document.getElementById("ksAtr").textContent = ks.atr14 != null ? formatPrice(ks.atr14) : "—";
    document.getElementById("ksAdx").textContent = ks.adx14 != null ? ks.adx14.toFixed(1) : "—";
  }

  function addWelcomeCopilotCard() {
    const feed = document.getElementById("copilotFeed");
    feed.innerHTML = `
      <div class="ai-card">
        <div class="ai-card-head">
          <span style="font-weight:600;font-size:12px;">✦ Candel Chart-Native AI</span>
          <span class="bias-pill neutral">READY</span>
        </div>
        <div class="ai-card-body">
          Press <b>Ctrl+J</b> anywhere on the chart (or right-click any price level) to plot institutional Order Blocks, Swing Fibonacci Golden Pockets, Trend Channels, or ATR-calibrated Long/Short R:R setups directly onto the shared Rust <code>CommandBus</code>.
        </div>
      </div>
    `;
  }

  async function runCopilotPrompt(prompt, applyToChart = true) {
    if (!prompt || !prompt.trim()) return;
    const clean = prompt.trim();
    const feed = document.getElementById("copilotFeed");

    // Append user prompt bubble
    const uCard = document.createElement("div");
    uCard.className = "ai-card user-msg";
    uCard.innerHTML = `<div class="ai-card-body" style="color:var(--text-primary);">${escapeHtml(clean)}</div>`;
    feed.appendChild(uCard);
    feed.scrollTop = feed.scrollHeight;

    setStatus(`Candel AI analyzing ${state.symbol} (${state.tf})...`);
    try {
      const resp = await apiPost("/api/ai/copilot", {
        symbol: state.symbol,
        tf: state.tf,
        prompt: clean,
        apply_to_chart: applyToChart,
      });

      state.chartState = resp.chart_state;
      requestRender();

      const plan = resp.plan;
      const card = document.createElement("div");
      card.className = "ai-card";
      const levelsHtml = (plan.key_levels || [])
        .slice(0, 4)
        .map((lv) => `<span class="ai-chip mono" style="height:20px;font-size:10.5px;">${formatPrice(lv)}</span>`)
        .join("");

      card.innerHTML = `
        <div class="ai-card-head">
          <span style="font-weight:600;font-size:11.5px;">✦ ${escapeHtml(plan.agent_id)}</span>
          <span class="bias-pill ${plan.bias}">${plan.bias} · ${Math.round((plan.confidence || 0) * 100)}%</span>
        </div>
        <div class="ai-card-body">${escapeHtml(plan.summary)}</div>
        ${levelsHtml ? `<div class="ai-level-chips">${levelsHtml}</div>` : ""}
        <div style="display:flex;justify-content:space-between;align-items:center;font-size:10.5px;color:var(--text-tertiary);">
          <span>${plan.envelopes.length} chart command(s) plotted</span>
          <button class="tb-btn" style="height:22px;font-size:11px;" data-undo-ai="true">Undo (Ctrl+Z)</button>
        </div>
      `;
      card.querySelector("[data-undo-ai]").onclick = () => triggerUndo();
      feed.appendChild(card);
      feed.scrollTop = feed.scrollHeight;

      showToast(`AI plotted ${plan.envelopes.length} object(s) (${plan.bias.toUpperCase()})`, "info");
      setStatus(`AI (${plan.agent_id}): ${plan.summary}`);
    } catch (err) {
      showToast(`AI error: ${err.message}`, "error");
      setStatus(`AI error: ${err.message}`);
    }
  }

  async function conveneCouncil() {
    switchSidebarTab("council");
    const feed = document.getElementById("councilFeed");
    feed.innerHTML = `<div style="padding:24px;text-align:center;color:var(--text-secondary);">Convening 4 specialists on ${state.symbol} (${state.tf})...</div>`;
    try {
      const resp = await apiPost("/api/ai/council", {
        symbol: state.symbol,
        tf: state.tf,
        prompt: "Evaluate institutional market structure, orderflow liquidity, volatility regime, and trap risks.",
        apply_to_chart: false,
      });
      const v = resp.verdict;
      feed.innerHTML = "";

      const headCard = document.createElement("div");
      headCard.className = "ai-card";
      headCard.innerHTML = `
        <div class="ai-card-head">
          <span style="font-weight:700;font-size:12.5px;">Council Consensus (${Math.round(v.agreement_score * 100)}% Agreement)</span>
          <span class="bias-pill ${v.consensus_bias}">${v.consensus_bias} · ${Math.round(v.consensus_confidence * 100)}%</span>
        </div>
        <div class="ai-card-body">${escapeHtml(v.executive_summary)}</div>
        <div style="padding:7px 9px;border-radius:8px;background:var(--tv-down-soft);color:var(--tv-down-bright);font-size:11px;">
          <b>⚠ Devil's Advocate:</b> ${escapeHtml(v.devils_advocate_warning)}
        </div>
        <button class="tb-btn is-expressive" id="plotCouncilPlanBtn" style="width:100%;height:28px;">Plot Consensus Drawings (${v.envelopes.length})</button>
      `;
      headCard.querySelector("#plotCouncilPlanBtn").onclick = async () => {
        state.chartState = await apiPost("/api/commands/batch", v.envelopes);
        requestRender();
        showToast("Plotted 4-Agent Council structure & scenario onto chart", "info");
      };
      feed.appendChild(headCard);

      for (const sp of v.specialists) {
        const sc = document.createElement("div");
        sc.className = "ai-card";
        sc.innerHTML = `
          <div class="ai-card-head">
            <span style="font-weight:600;font-size:11.5px;">${escapeHtml(sp.title)}</span>
            <span class="bias-pill ${sp.bias}">${sp.bias} · ${Math.round(sp.confidence * 100)}%</span>
          </div>
          <div class="ai-card-body">${escapeHtml(sp.thesis)}</div>
        `;
        feed.appendChild(sc);
      }
    } catch (err) {
      feed.innerHTML = `<div style="padding:18px;color:var(--tv-down-bright);">Council error: ${escapeHtml(err.message)}</div>`;
    }
  }

  function syncLayerSwitches() {
    const hidden = new Set((state.chartState && state.chartState.hidden_layers) || []);
    document.querySelectorAll(".ma-switch[data-layer]").forEach((btn) => {
      const layer = btn.dataset.layer;
      btn.classList.toggle("is-on", !hidden.has(layer));
    });
  }

  function updateAiBadge() {
    const badge = document.getElementById("aiEngineBadge");
    if (state.aiSettings && state.aiSettings.provider) {
      badge.textContent = `BYOK: ${state.aiSettings.provider.toUpperCase()} · Settings`;
    } else {
      badge.textContent = "Rust Quant Engine · Configure BYOK";
    }
  }

  // ==========================================================================
  // 12. BAR REPLAY, CANDEL SCRIPT BACKTESTER, SCREENER & ALERTS
  // ==========================================================================
  async function startReplayAtIndex(idx) {
    try {
      stopReplayTimer();
      const snap = await apiPost("/api/replay/start", {
        symbol: state.symbol,
        tf: state.tf,
        start_index: idx,
      });
      state.replaySnapshot = snap;
      await loadChartData(false);
      showToast(`Bar Replay started at bar #${snap.cursor} of ${snap.total_bars}`, "info");
    } catch (err) {
      showToast(`Replay error: ${err.message}`, "error");
    }
  }

  async function stepReplay(bars = 1) {
    try {
      const snap = await apiPost("/api/replay/step", { bars });
      state.replaySnapshot = snap;
      await loadChartData(false);
      if (snap.cursor >= snap.total_bars - 1) {
        stopReplayTimer();
      }
    } catch (_) {
      stopReplayTimer();
    }
  }

  function stopReplayTimer() {
    if (state.replayTimer) {
      clearInterval(state.replayTimer);
      state.replayTimer = null;
    }
    const playBtn = document.getElementById("replayPlayBtn");
    if (playBtn) playBtn.textContent = "▶ Play";
  }

  function syncReplayUi() {
    const bar = document.getElementById("replayBar");
    if (!state.replaySnapshot) {
      bar.classList.remove("is-open");
      return;
    }
    bar.classList.add("is-open");
    const s = state.replaySnapshot;
    const posTag = s.open_position
      ? ` · ${s.open_position.side.toUpperCase()} (${s.unrealized_pnl >= 0 ? "+" : ""}$${s.unrealized_pnl.toFixed(2)})`
      : "";
    document.getElementById("replayStatsText").textContent =
      `Bar ${s.cursor + 1}/${s.total_bars} · Eq $${s.equity.toFixed(2)}${posTag}`;
  }

  async function runScriptBacktest() {
    const source = document.getElementById("scriptSourceEditor").value;
    try {
      setStatus("Compiling Candel Script & running 500-path Monte Carlo backtest...");
      const resp = await apiPost("/api/script/backtest", {
        symbol: state.symbol,
        tf: state.tf,
        source,
      });

      const rep = resp.report;
      const m = rep.metrics;
      state.scriptPlots = (resp.script_output && resp.script_output.plots) || [];
      state.scriptSignals = (resp.script_output && resp.script_output.signals) || [];
      state.backtestTrades = rep.trades || [];
      state.equityCurve = rep.equity_curve || [];

      const npEl = document.getElementById("kpiNetProfit");
      npEl.textContent = `${m.net_profit >= 0 ? "+" : ""}$${m.net_profit.toFixed(2)} (${m.total_return_pct >= 0 ? "+" : ""}${m.total_return_pct.toFixed(2)}%)`;
      npEl.className = `kpi-val mono ${m.net_profit >= 0 ? "up-text" : "down-text"}`;
      document.getElementById("kpiWinRate").textContent = `${m.win_rate_pct.toFixed(1)}% (${m.total_trades} trades)`;
      document.getElementById("kpiPf").textContent = Number.isFinite(m.profit_factor) ? m.profit_factor.toFixed(2) : "∞";
      document.getElementById("kpiSharpe").textContent = m.sharpe_ratio.toFixed(2);
      document.getElementById("kpiDd").textContent = `-${m.max_drawdown_pct.toFixed(2)}%`;
      document.getElementById("kpiMc").textContent = `${rep.monte_carlo.probability_of_profit_pct.toFixed(1)}% (P50 $${rep.monte_carlo.p50_final_equity.toFixed(0)})`;

      const tbody = document.getElementById("tradesTableBody");
      tbody.innerHTML = "";
      state.backtestTrades.forEach((tr, i) => {
        const trEl = document.createElement("tr");
        const up = tr.net_pnl >= 0;
        trEl.innerHTML = `
          <td class="mono">${i + 1}</td>
          <td style="font-weight:600;color:${tr.side === "Long" ? "var(--tv-up-bright)" : "var(--tv-down-bright)"};">${tr.side.toUpperCase()}</td>
          <td class="mono">${formatPrice(tr.entry_price)}</td>
          <td class="mono">${formatPrice(tr.exit_price)}</td>
          <td class="mono ${up ? "up-text" : "down-text"}">${up ? "+" : ""}${tr.return_pct.toFixed(2)}%</td>
          <td class="mono ${up ? "up-text" : "down-text"}">${up ? "+" : ""}$${tr.net_pnl.toFixed(2)}</td>
          <td>${escapeHtml(tr.exit_reason)}</td>
        `;
        trEl.onclick = () => {
          // TradingView click-trade -> center chart directly on that trade!
          state.rightOffsetBars = -(state.bars.length - 1 - tr.entry_bar) + 18;
          requestRender();
        };
        tbody.appendChild(trEl);
      });

      openDockTab("tester");
      setTimeout(renderEquityCurve, 40);
      requestRender();
      showToast(`Backtest complete: ${m.total_trades} trades, ${m.total_return_pct >= 0 ? "+" : ""}${m.total_return_pct.toFixed(2)}%`, "info");
      setStatus(`Backtest (${state.symbol}): Net $${m.net_profit.toFixed(2)}, Sharpe ${m.sharpe_ratio.toFixed(2)}`);
    } catch (err) {
      showToast(`Script error: ${err.message}`, "error");
      setStatus(`Script error: ${err.message}`);
    }
  }

  function renderEquityCurve() {
    const eqCanvas = document.getElementById("equityCanvas");
    if (!eqCanvas || !state.equityCurve.length) return;
    const rect = eqCanvas.parentElement.getBoundingClientRect();
    if (rect.width < 20 || rect.height < 20) return;
    const dpr = window.devicePixelRatio || 1;
    eqCanvas.width = Math.floor(rect.width * dpr);
    eqCanvas.height = Math.floor(rect.height * dpr);
    const ec = eqCanvas.getContext("2d");
    ec.save();
    ec.scale(dpr, dpr);

    const pts = state.equityCurve;
    let minE = Infinity;
    let maxE = -Infinity;
    for (const p of pts) {
      if (p.equity < minE) minE = p.equity;
      if (p.equity > maxE) maxE = p.equity;
    }
    const span = Math.max(1, maxE - minE);
    const isProfit = pts[pts.length - 1].equity >= pts[0].equity;
    const col = isProfit ? "#14b897" : "#f23645";

    ec.beginPath();
    pts.forEach((p, idx) => {
      const x = (idx / Math.max(1, pts.length - 1)) * (rect.width - 16) + 8;
      const y = rect.height - 10 - ((p.equity - minE) / span) * (rect.height - 22);
      if (idx === 0) ec.moveTo(x, y);
      else ec.lineTo(x, y);
    });
    ec.strokeStyle = col;
    ec.lineWidth = 1.8;
    ec.stroke();
    ec.restore();
  }

  async function runScreener(rule) {
    const tbody = document.getElementById("screenerTableBody");
    tbody.innerHTML = `<tr><td colspan="4" style="text-align:center;padding:18px;color:var(--text-secondary);">Scanning live Stocks, ETFs & Crypto for ${rule}...</td></tr>`;
    try {
      const hits = await apiPost("/api/ai/scanner", { rule, tf: state.tf });
      document.getElementById("screenerSummary").textContent = `${hits.length} qualifying instrument(s) on ${state.tf}`;
      if (!hits.length) {
        tbody.innerHTML = `<tr><td colspan="4" style="text-align:center;padding:18px;color:var(--text-tertiary);">No active ${rule.replace(/_/g, " ")} setups on ${state.tf} right now.</td></tr>`;
        return;
      }
      tbody.innerHTML = "";
      for (const h of hits) {
        const tr = document.createElement("tr");
        tr.innerHTML = `
          <td style="font-weight:600;color:var(--text-primary);">${escapeHtml(h.symbol)}</td>
          <td class="mono">${formatPrice(h.last_price)}</td>
          <td class="mono" style="color:var(--accent-pill);">${Math.round(h.score * 100)}%</td>
          <td>${escapeHtml(h.reason)}</td>
        `;
        tr.onclick = async () => {
          state.symbol = h.symbol;
          await loadChartData(false, true);
        };
        tbody.appendChild(tr);
      }
    } catch (err) {
      tbody.innerHTML = `<tr><td colspan="4" style="color:var(--tv-down-bright);padding:14px;">${escapeHtml(err.message)}</td></tr>`;
    }
  }

  async function createQuickAlertAt(price) {
    const last = state.bars.length ? state.bars[state.bars.length - 1].c : price;
    const cond = price >= last ? "above" : "below";
    state.alerts = await apiPost("/api/alerts", {
      symbol_key: state.symbol,
      condition: cond,
      target_price: Number(price),
      note: "Chart quick alert",
    });
    renderAlertsTable();
    requestRender();
    showToast(`Alert set: ${state.symbol} ${cond} ${formatPrice(price)}`, "info");
  }

  async function refreshAlerts() {
    state.alerts = await apiGet("/api/alerts");
    renderAlertsTable();
    requestRender();
  }

  function renderAlertsTable() {
    document.getElementById("alertsCountBadge").textContent = `(${state.alerts.length})`;
    const tbody = document.getElementById("alertsTableBody");
    tbody.innerHTML = "";
    if (!state.alerts.length) {
      tbody.innerHTML = `<tr><td colspan="6" style="text-align:center;color:var(--text-tertiary);padding:16px;">No active price alerts. Click "+" next to the crosshair Y-axis or press Alt+A.</td></tr>`;
      return;
    }
    for (const al of state.alerts) {
      const tr = document.createElement("tr");
      tr.innerHTML = `
        <td style="font-weight:600;">${escapeHtml(al.symbol_key)}</td>
        <td>Crossing ${al.condition}</td>
        <td class="mono">${formatPrice(al.target_price)}</td>
        <td><span class="bias-pill ${al.triggered ? "bullish" : "neutral"}">${al.triggered ? "TRIGGERED" : "ACTIVE"}</span></td>
        <td>${escapeHtml(al.note || "—")}</td>
        <td style="text-align:right;"><button class="tb-btn" style="height:22px;color:var(--tv-down-bright);">Delete</button></td>
      `;
      tr.querySelector("button").onclick = async (e) => {
        e.stopPropagation();
        state.alerts = await apiPost("/api/alerts/delete", { id: al.id });
        renderAlertsTable();
        requestRender();
      };
      tbody.appendChild(tr);
    }
  }

  // ==========================================================================
  // 13. UI EVENT BINDINGS, KEYBOARD SHORTCUTS & MODALS
  // ==========================================================================
  function bindUiEvents() {
    bindCanvasInteractions();

    // Window controls
    document.getElementById("winMinBtn").onclick = () => postIpc("minimize");
    document.getElementById("winMaxBtn").onclick = () => postIpc("maximize");
    document.getElementById("winCloseBtn").onclick = () => postIpc("close");
    document.getElementById("brandHomeBtn").onclick = () => apiPost("/api/open-url", { url: "https://candel.app" });

    // Symbol Search & Compare
    document.getElementById("symbolSearchBtn").onclick = () => openSymbolModal("switch");
    document.getElementById("legendSymbolBtn").onclick = () => openSymbolModal("switch");
    document.getElementById("compareBtn").onclick = () => {
      if (state.compareSymbol) {
        state.compareSymbol = null;
        state.compareData = null;
        document.getElementById("compareBtn").classList.remove("is-active");
        loadChartData(false);
        showToast("Cleared comparison overlay", "info");
      } else {
        openSymbolModal("compare");
      }
    };

    document.getElementById("symbolModalInput").oninput = () => renderSymbolModalList();
    document.getElementById("symbolModalInput").onkeydown = (e) => {
      if (e.key === "Enter") document.getElementById("symbolModalGoBtn").click();
    };
    document.getElementById("symbolModalGoBtn").onclick = async () => {
      const val = document.getElementById("symbolModalInput").value.trim();
      if (!val) return;
      await applySymbolSelection(val);
    };
    document.querySelectorAll("#symbolModalTabs .seg-btn").forEach((b) => {
      b.onclick = () => {
        document.querySelectorAll("#symbolModalTabs .seg-btn").forEach((x) => x.classList.remove("is-active", "expressive"));
        b.classList.add("is-active", "expressive");
        state.symbolModalFilter = b.dataset.mfilter;
        renderSymbolModalList();
      };
    });

    // Timeframes
    document.querySelectorAll("#tfStrip .tf-btn").forEach((btn) => {
      btn.onclick = async () => {
        state.tf = btn.dataset.tf;
        await loadChartData(false, true);
      };
    });

    // Chart Types Menu
    document.getElementById("chartTypeBtn").onclick = (e) => {
      e.stopPropagation();
      const r = e.currentTarget.getBoundingClientRect();
      const menu = document.getElementById("chartTypeMenu");
      menu.style.left = `${r.left}px`;
      menu.style.top = `${r.bottom + 6}px`;
      menu.classList.toggle("is-open");
    };
    document.querySelectorAll("#chartTypeMenu .menu-item").forEach((item) => {
      item.onclick = async () => {
        state.chartType = item.dataset.ctype;
        document.getElementById("chartTypeLabel").textContent = item.textContent.trim();
        document.querySelectorAll("#chartTypeMenu .menu-item").forEach((x) => x.classList.toggle("is-selected", x === item));
        closeMenus();
        await loadChartData(false);
      };
    });

    // Indicators Modal
    document.getElementById("indicatorsModalBtn").onclick = () => {
      document.getElementById("indSearchInput").value = "";
      renderIndicatorCatalog("");
      openModal("indicatorsModal");
      setTimeout(() => document.getElementById("indSearchInput").focus(), 40);
    };
    document.getElementById("indSearchInput").oninput = (e) => renderIndicatorCatalog(e.target.value);

    // Quick Alert
    document.getElementById("quickAlertBtn").onclick = () => {
      const p = state.bars.length ? state.bars[state.bars.length - 1].c : 100;
      document.getElementById("alertPriceInput").value = p.toFixed(2);
      openDockTab("alerts");
    };
    document.getElementById("createAlertSubmitBtn").onclick = async () => {
      const price = Number(document.getElementById("alertPriceInput").value);
      if (!Number.isFinite(price) || price <= 0) return;
      state.alerts = await apiPost("/api/alerts", {
        symbol_key: state.symbol,
        condition: document.getElementById("alertCondSelect").value,
        target_price: price,
        note: document.getElementById("alertNoteInput").value.trim(),
      });
      renderAlertsTable();
      requestRender();
      showToast(`Created alert on ${state.symbol} at ${formatPrice(price)}`, "info");
    };

    // Bar Replay controls
    document.getElementById("replayModeBtn").onclick = async () => {
      if (state.replaySnapshot) {
        stopReplayTimer();
        await apiPost("/api/replay/stop");
        state.replaySnapshot = null;
        await loadChartData(false);
        return;
      }
      state.replaySelectingBar = !state.replaySelectingBar;
      document.getElementById("replayModeBtn").classList.toggle("is-expressive", state.replaySelectingBar);
      if (state.replaySelectingBar) {
        showToast("Click any historical bar on the chart to slice & begin Bar Replay", "info");
      }
      requestRender();
    };
    document.getElementById("replayStepBtn").onclick = () => stepReplay(1);
    document.getElementById("replayPlayBtn").onclick = () => {
      if (state.replayTimer) {
        stopReplayTimer();
      } else {
        const mult = REPLAY_SPEEDS[state.replaySpeedIdx];
        document.getElementById("replayPlayBtn").textContent = "⏸ Pause";
        state.replayTimer = setInterval(() => stepReplay(1), Math.round(700 / mult));
      }
    };
    document.getElementById("replaySpeedBtn").onclick = () => {
      state.replaySpeedIdx = (state.replaySpeedIdx + 1) % REPLAY_SPEEDS.length;
      const mult = REPLAY_SPEEDS[state.replaySpeedIdx];
      document.getElementById("replaySpeedBtn").textContent = `${mult}x`;
      if (state.replayTimer) {
        stopReplayTimer();
        document.getElementById("replayPlayBtn").click();
      }
    };
    document.getElementById("replayBuyBtn").onclick = async () => {
      state.replaySnapshot = await apiPost("/api/replay/order", { action: "long" });
      syncReplayUi();
    };
    document.getElementById("replaySellBtn").onclick = async () => {
      state.replaySnapshot = await apiPost("/api/replay/order", { action: "short" });
      syncReplayUi();
    };
    document.getElementById("replayFlatBtn").onclick = async () => {
      state.replaySnapshot = await apiPost("/api/replay/order", { action: "close" });
      syncReplayUi();
    };
    document.getElementById("replayExitBtn").onclick = async () => {
      stopReplayTimer();
      await apiPost("/api/replay/stop");
      state.replaySnapshot = null;
      await loadChartData(false);
    };

    // Inline AI Command Bar (Ctrl+J)
    document.getElementById("inlineAiToggleBtn").onclick = () => toggleInlineAiBar();
    document.getElementById("inlineAiCloseBtn").onclick = () => toggleInlineAiBar(false);
    document.getElementById("inlineAiRunBtn").onclick = () => {
      const inp = document.getElementById("inlineAiInput");
      const val = inp.value.trim();
      if (!val) return;
      inp.value = "";
      toggleInlineAiBar(false);
      runCopilotPrompt(val, true);
    };
    document.getElementById("inlineAiInput").onkeydown = (e) => {
      if (e.key === "Enter") document.getElementById("inlineAiRunBtn").click();
      if (e.key === "Escape") toggleInlineAiBar(false);
    };
    document.querySelectorAll("[data-ai-prompt]").forEach((chip) => {
      chip.onclick = () => {
        toggleInlineAiBar(false);
        runCopilotPrompt(chip.dataset.aiPrompt, true);
      };
    });
    document.querySelectorAll("[data-ai-council]").forEach((chip) => {
      chip.onclick = () => {
        toggleInlineAiBar(false);
        conveneCouncil();
      };
    });

    // Undo / Redo / Theme / Sidebar
    document.getElementById("undoBtn").onclick = () => triggerUndo();
    document.getElementById("redoBtn").onclick = () => triggerRedo();
    document.getElementById("themeToggleBtn").onclick = () => {
      state.theme = state.theme === "dark" ? "light" : "dark";
      document.documentElement.setAttribute("data-theme", state.theme);
      requestRender();
      renderEquityCurve();
    };
    document.getElementById("sidebarToggleBtn").onclick = (e) => {
      const sb = document.getElementById("rightSidebar");
      sb.classList.toggle("is-collapsed");
      e.currentTarget.classList.toggle("is-active", !sb.classList.contains("is-collapsed"));
      setTimeout(resizeCanvas, 20);
    };

    // Drawing Rail Tools
    document.querySelectorAll("#drawingRail .tool-btn[data-tool]").forEach((btn) => {
      btn.onclick = () => setActiveTool(btn.dataset.tool);
    });
    document.getElementById("magnetBtn").onclick = (e) => {
      state.magnetMode = !state.magnetMode;
      e.currentTarget.classList.toggle("is-toggled", state.magnetMode);
      showToast(`Magnet OHLC snap ${state.magnetMode ? "enabled" : "disabled"}`, "info");
    };
    document.getElementById("railAiStructureBtn").onclick = () =>
      runCopilotPrompt("Map institutional order blocks, VWAP levels, and R:R setup", true);
    document.getElementById("hideDrawingsBtn").onclick = (e) => {
      state.allDrawingsHidden = !state.allDrawingsHidden;
      e.currentTarget.classList.toggle("is-toggled", state.allDrawingsHidden);
      requestRender();
    };
    document.getElementById("clearDrawingsBtn").onclick = async () => {
      for (const layer of ["Human", "AI: Structure", "AI: Liquidity", "AI: Scenarios"]) {
        await commitCommand({ action: "delete_layer", layer_id: layer });
      }
      selectDrawing(null);
      showToast("Cleared unlocked drawings", "info");
    };

    // Floating Object Property Bar
    document.querySelectorAll("#floatingObjBar .swatch-btn").forEach((sw) => {
      sw.onclick = async () => {
        const obj = state.selectedDrawingId && state.chartState.drawings[state.selectedDrawingId];
        if (!obj) return;
        const c = sw.dataset.color;
        const updated = {
          ...obj,
          style: { ...obj.style, stroke_color: c, fill_color: hexWithAlpha(c, 0.15) },
        };
        await commitCommand({ action: "update_object", object: updated });
      };
    });
    document.getElementById("objWidthBtn").onclick = async () => {
      const obj = state.selectedDrawingId && state.chartState.drawings[state.selectedDrawingId];
      if (!obj) return;
      const nextW = ((Math.round(obj.style.line_width || 1.8) % 4) + 1);
      await commitCommand({ action: "update_object", object: { ...obj, style: { ...obj.style, line_width: nextW } } });
    };
    document.getElementById("objDashBtn").onclick = async () => {
      const obj = state.selectedDrawingId && state.chartState.drawings[state.selectedDrawingId];
      if (!obj) return;
      await commitCommand({ action: "update_object", object: { ...obj, style: { ...obj.style, dashed: !obj.style.dashed } } });
    };
    document.getElementById("objLabelBtn").onclick = async () => {
      const obj = state.selectedDrawingId && state.chartState.drawings[state.selectedDrawingId];
      if (!obj) return;
      const cur = (obj.tool.tool === "callout" ? obj.tool.content : obj.style.label) || "";
      const next = window.prompt("Object label / text:", cur);
      if (next === null) return;
      const copy = JSON.parse(JSON.stringify(obj));
      if (copy.tool.tool === "callout" || copy.tool.tool === "text") copy.tool.content = next;
      copy.style.label = next || null;
      await commitCommand({ action: "update_object", object: copy });
    };
    document.getElementById("objPromoteBtn").onclick = async () => {
      if (!state.selectedDrawingId) return;
      await commitCommand({ action: "promote_ai_object_to_human", id: state.selectedDrawingId });
      showToast("Promoted AI drawing to permanent Human layer", "info");
    };
    document.getElementById("objLockBtn").onclick = async () => {
      const obj = state.selectedDrawingId && state.chartState.drawings[state.selectedDrawingId];
      if (!obj) return;
      state.chartState.drawings[obj.id].locked = !obj.locked;
      syncFloatingObjectBar();
      requestRender();
    };
    document.getElementById("objDeleteBtn").onclick = async () => {
      if (!state.selectedDrawingId) return;
      await commitCommand({ action: "delete_object", id: state.selectedDrawingId });
      selectDrawing(null);
    };

    // Crosshair "+" Quick Action Button
    document.getElementById("crosshairPlusBtn").onclick = (e) => {
      e.stopPropagation();
      if (state.crosshairPrice == null) return;
      const r = e.currentTarget.getBoundingClientRect();
      openChartContextMenu(r.left - 245, r.top, state.crosshairPrice, Math.max(0, state.hoveredBarIdx), null);
    };

    // Scale Mode Controls (%, log, auto) & Jump Latest
    document.getElementById("scalePctBtn").onclick = (e) => {
      state.scaleMode = state.scaleMode === "percent" ? "linear" : "percent";
      e.currentTarget.classList.toggle("is-active", state.scaleMode === "percent");
      document.getElementById("scaleLogBtn").classList.remove("is-active");
      requestRender();
    };
    document.getElementById("scaleLogBtn").onclick = (e) => {
      state.scaleMode = state.scaleMode === "log" ? "linear" : "log";
      e.currentTarget.classList.toggle("is-active", state.scaleMode === "log");
      document.getElementById("scalePctBtn").classList.remove("is-active");
      requestRender();
    };
    document.getElementById("scaleAutoBtn").onclick = (e) => {
      state.autoFitY = !state.autoFitY;
      e.currentTarget.classList.toggle("is-active", state.autoFitY);
      requestRender();
    };
    document.getElementById("jumpLatestBtn").onclick = () => {
      state.rightOffsetBars = 10;
      state.autoFitY = true;
      document.getElementById("scaleAutoBtn").classList.add("is-active");
      requestRender();
    };

    // Bottom Dock Tabs
    document.querySelectorAll(".dock-tab[data-dock]").forEach((tab) => {
      tab.onclick = () => {
        const dock = document.getElementById("bottomDock");
        if (dock.classList.contains("is-expanded") && tab.classList.contains("is-active")) {
          dock.classList.remove("is-expanded");
          setTimeout(resizeCanvas, 200);
        } else {
          openDockTab(tab.dataset.dock);
        }
      };
    });
    document.getElementById("dockToggleBtn").onclick = () => {
      const dock = document.getElementById("bottomDock");
      dock.classList.toggle("is-expanded");
      setTimeout(() => {
        resizeCanvas();
        renderEquityCurve();
      }, 200);
    };

    // Script Editor & Screener
    document.getElementById("scriptPresetSelect").onchange = (e) => {
      const src = PRESET_SCRIPTS[e.target.value];
      if (src) document.getElementById("scriptSourceEditor").value = src;
    };
    document.getElementById("runBacktestBtn").onclick = () => runScriptBacktest();
    document.getElementById("clearScriptPlotsBtn").onclick = () => {
      state.scriptPlots = [];
      state.scriptSignals = [];
      requestRender();
    };
    document.getElementById("evolveStrategyBtn").onclick = async () => {
      setStatus("Running 70/30 Walk-Forward AI Strategy Lab...");
      try {
        const rep = await apiPost("/api/ai/strategy-lab", { symbol: state.symbol, tf: state.tf });
        if (rep.winner) {
          document.getElementById("scriptSourceEditor").value = rep.winner.source;
          showToast(`Evolved Winner: ${rep.winner.name} (OOS ${rep.winner.out_of_sample.total_return_pct.toFixed(2)}%)`, "info");
          await runScriptBacktest();
        } else {
          showToast("Need more historical bars to run walk-forward evolution", "warn");
        }
      } catch (err) {
        showToast(err.message, "error");
      }
    };
    document.querySelectorAll("#screenerRuleBtns button[data-rule]").forEach((btn) => {
      btn.onclick = () => {
        document.querySelectorAll("#screenerRuleBtns button").forEach((x) => x.classList.remove("is-expressive"));
        btn.classList.add("is-expressive");
        runScreener(btn.dataset.rule);
      };
    });

    // Right Sidebar Tabs & Watchlist Filter
    document.querySelectorAll("#sidebarTabs .seg-btn").forEach((btn) => {
      btn.onclick = () => switchSidebarTab(btn.dataset.side);
    });
    document.querySelectorAll("#assetFilterTabs .seg-btn").forEach((btn) => {
      btn.onclick = () => {
        document.querySelectorAll("#assetFilterTabs .seg-btn").forEach((x) => x.classList.remove("is-active", "expressive"));
        btn.classList.add("is-active", "expressive");
        state.watchlistFilter = btn.dataset.filter;
        renderWatchlist();
      };
    });
    document.getElementById("wlFilterInput").oninput = () => renderWatchlist();
    document.getElementById("wlFilterInput").onkeydown = (e) => {
      if (e.key === "Enter") document.getElementById("wlAddBtn").click();
    };
    document.getElementById("wlAddBtn").onclick = async () => {
      const q = document.getElementById("wlFilterInput").value.trim();
      if (!q) return;
      try {
        const added = await apiPost("/api/watchlist/add", { query: q });
        document.getElementById("wlFilterInput").value = "";
        if (!state.watchlist.some((w) => w.symbol_key === added.symbol_key)) {
          state.watchlist.unshift(added);
        }
        state.symbol = added.symbol_key;
        renderWatchlist();
        await loadChartData(false, true);
      } catch (err) {
        showToast(err.message, "error");
      }
    };

    // AI Copilot & Council Sidebar Actions
    document.querySelectorAll(".ma-switch[data-layer]").forEach((sw) => {
      sw.onclick = async () => {
        const isOn = sw.classList.contains("is-on");
        await commitCommand({
          action: "set_layer_visibility",
          layer_id: sw.dataset.layer,
          visible: !isOn,
        });
      };
    });
    document.querySelectorAll("[data-side-prompt]").forEach((c) => {
      c.onclick = () => runCopilotPrompt(c.dataset.sidePrompt, true);
    });
    document.getElementById("copilotSendBtn").onclick = () => {
      const inp = document.getElementById("copilotInput");
      const val = inp.value.trim();
      if (!val) return;
      inp.value = "";
      runCopilotPrompt(val, true);
    };
    document.getElementById("copilotInput").onkeydown = (e) => {
      if (e.key === "Enter") document.getElementById("copilotSendBtn").click();
    };
    document.getElementById("conveneCouncilBtn").onclick = () => conveneCouncil();

    // AI Settings & Auto-Updater Modals
    document.getElementById("aiSettingsBtn").onclick = () => openAiSettingsModal();
    document.getElementById("aiEngineBadge").onclick = () => openAiSettingsModal();
    document.getElementById("saveAiSettingsBtn").onclick = async () => {
      const prov = document.getElementById("aiProviderSelect").value;
      const res = await apiPost("/api/ai/settings", {
        provider: prov === "offline" ? null : prov,
        model: document.getElementById("aiModelInput").value.trim(),
        api_key: document.getElementById("aiKeyInput").value.trim(),
        base_url: document.getElementById("aiBaseUrlInput").value.trim(),
      });
      state.aiSettings.provider = res.provider;
      state.aiSettings.model = res.model;
      state.aiSettings.base_url = res.base_url;
      document.getElementById("aiKeyInput").value = "";
      updateAiBadge();
      closeModal("aiSettingsModal");
      showToast("Saved AI Copilot settings locally", "info");
    };

    document.getElementById("updaterBtn").onclick = async () => {
      openModal("updateModal");
      await refreshUpdaterModal(true);
    };

    // Close modals / menus on backdrop click
    document.querySelectorAll("[data-close-modal]").forEach((b) => {
      b.onclick = () => closeModal(b.dataset.closeModal);
    });
    document.querySelectorAll(".modal-backdrop").forEach((bd) => {
      bd.onclick = (e) => {
        if (e.target === bd) bd.classList.remove("is-open");
      };
    });
    window.addEventListener("click", (e) => {
      if (!e.target.closest(".glass-menu") && !e.target.closest("#chartTypeBtn") && !e.target.closest("#crosshairPlusBtn")) {
        closeMenus();
      }
    });

    // Global TradingView + Cursor AI Keyboard Shortcuts
    window.addEventListener("keydown", async (e) => {
      const inInput = ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement && document.activeElement.tagName);

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openSymbolModal("switch");
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "j") {
        e.preventDefault();
        toggleInlineAiBar();
        return;
      }
      if (inInput) return;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) await triggerRedo();
        else await triggerUndo();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") {
        e.preventDefault();
        await triggerRedo();
      } else if ((e.key === "Delete" || e.key === "Backspace") && state.selectedDrawingId) {
        e.preventDefault();
        await commitCommand({ action: "delete_object", id: state.selectedDrawingId });
        selectDrawing(null);
      } else if (e.key === "Escape") {
        state.draftDrawing = null;
        state.measureRect = null;
        state.replaySelectingBar = false;
        document.getElementById("replayModeBtn").classList.remove("is-expressive");
        setActiveTool("cursor");
        selectDrawing(null);
        toggleInlineAiBar(false);
        closeMenus();
        document.querySelectorAll(".modal-backdrop.is-open").forEach((m) => m.classList.remove("is-open"));
      } else if (e.key === "/") {
        e.preventDefault();
        document.getElementById("indicatorsModalBtn").click();
      } else if (e.altKey && e.key.toLowerCase() === "t") {
        e.preventDefault();
        setActiveTool("trend_line");
      } else if (e.altKey && e.key.toLowerCase() === "h") {
        e.preventDefault();
        setActiveTool("horizontal_line");
      } else if (e.altKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        setActiveTool("fib_retracement");
      } else if (e.altKey && e.key.toLowerCase() === "a") {
        e.preventDefault();
        if (state.bars.length) createQuickAlertAt(state.bars[state.bars.length - 1].c);
      } else if (e.altKey && e.key.toLowerCase() === "r") {
        e.preventDefault();
        state.autoFitY = true;
        state.barSpacing = 10.5;
        state.rightOffsetBars = 10;
        document.getElementById("scaleAutoBtn").classList.add("is-active");
        requestRender();
      }
    });
  }

  async function triggerUndo() {
    state.chartState = await apiPost("/api/undo");
    selectDrawing(null);
    syncLayerSwitches();
    requestRender();
  }

  async function triggerRedo() {
    state.chartState = await apiPost("/api/redo");
    syncLayerSwitches();
    requestRender();
  }

  function setActiveTool(toolName) {
    state.activeTool = toolName;
    document.querySelectorAll("#drawingRail .tool-btn[data-tool]").forEach((b) => {
      b.classList.toggle("is-active", b.dataset.tool === toolName);
    });
  }

  function toggleInlineAiBar(force) {
    const bar = document.getElementById("inlineAiBar");
    const open = typeof force === "boolean" ? force : !bar.classList.contains("is-open");
    bar.classList.toggle("is-open", open);
    if (open) {
      setTimeout(() => document.getElementById("inlineAiInput").focus(), 30);
    }
  }

  function switchSidebarTab(tabId) {
    const sb = document.getElementById("rightSidebar");
    if (sb.classList.contains("is-collapsed")) {
      sb.classList.remove("is-collapsed");
      document.getElementById("sidebarToggleBtn").classList.add("is-active");
      setTimeout(resizeCanvas, 20);
    }
    document.querySelectorAll("#sidebarTabs .seg-btn").forEach((b) => {
      b.classList.toggle("is-active", b.dataset.side === tabId);
    });
    document.querySelectorAll(".sidebar-pane").forEach((p) => {
      p.classList.toggle("is-active", p.id === `side-${tabId}`);
    });
  }

  function openDockTab(dockId) {
    const dock = document.getElementById("bottomDock");
    dock.classList.add("is-expanded");
    document.querySelectorAll(".dock-tab[data-dock]").forEach((t) => {
      t.classList.toggle("is-active", t.dataset.dock === dockId);
    });
    document.querySelectorAll(".dock-pane").forEach((p) => {
      p.classList.toggle("is-active", p.id === `dock-${dockId}`);
    });
    if (dockId === "screener" && document.getElementById("screenerTableBody").children.length <= 1) {
      runScreener("breakout");
    }
    setTimeout(() => {
      resizeCanvas();
      renderEquityCurve();
    }, 200);
  }

  function openSymbolModal(mode = "switch") {
    state.symbolModalMode = mode;
    document.getElementById("symbolModalTitle").textContent =
      mode === "compare" ? "Compare / Overlay Symbol (%)" : "Symbol Search (Stocks, ETFs & Crypto)";
    document.getElementById("symbolModalInput").value = "";
    renderSymbolModalList();
    openModal("symbolModal");
    setTimeout(() => document.getElementById("symbolModalInput").focus(), 35);
  }

  function renderSymbolModalList() {
    const q = (document.getElementById("symbolModalInput").value || "").trim().toUpperCase();
    const list = document.getElementById("symbolModalList");
    list.innerHTML = "";

    const matches = state.watchlist.filter((item) => {
      if (state.symbolModalFilter !== "ALL" && item.asset_class !== state.symbolModalFilter) return false;
      if (q && !item.ticker.includes(q) && !item.name.toUpperCase().includes(q) && !item.symbol_key.includes(q)) return false;
      return true;
    });

    if (q && !matches.some((m) => m.ticker === q || m.symbol_key === q)) {
      const custom = document.createElement("div");
      custom.className = "catalog-row";
      custom.innerHTML = `
        <div>
          <div style="font-weight:600;color:var(--accent-pill);">Load Custom Symbol "${escapeHtml(q)}"</div>
          <div style="font-size:11px;color:var(--text-tertiary);">Fetch live candles via Yahoo Finance / Binance / Coinbase</div>
        </div>
        <span class="symbol-badge">LIVE LOOKUP</span>
      `;
      custom.onclick = () => applySymbolSelection(q);
      list.appendChild(custom);
    }

    for (const item of matches) {
      const row = document.createElement("div");
      row.className = "catalog-row";
      row.innerHTML = `
        <div style="display:flex;align-items:center;gap:9px;">
          <span class="symbol-badge ${item.asset_class.toLowerCase()}">${item.asset_class}</span>
          <div>
            <div style="font-weight:600;font-size:12.5px;">${escapeHtml(item.ticker)} <span style="font-weight:400;color:var(--text-tertiary);">· ${escapeHtml(item.exchange)}</span></div>
            <div style="font-size:11px;color:var(--text-tertiary);">${escapeHtml(item.name)}</div>
          </div>
        </div>
        <div class="mono" style="text-align:right;">
          <div style="font-weight:600;">${formatPrice(item.price)}</div>
          <div class="${item.change_pct >= 0 ? "up-text" : "down-text"}" style="font-size:10.5px;">${item.change_pct >= 0 ? "+" : ""}${item.change_pct.toFixed(2)}%</div>
        </div>
      `;
      row.onclick = () => applySymbolSelection(item.symbol_key);
      list.appendChild(row);
    }
  }

  async function applySymbolSelection(symQuery) {
    closeModal("symbolModal");
    if (state.symbolModalMode === "compare") {
      state.compareSymbol = symQuery;
      document.getElementById("compareBtn").classList.add("is-active");
      await loadChartData(false);
      showToast(`Overlaying ${symQuery} against ${state.ticker}`, "info");
    } else {
      const added = await apiPost("/api/watchlist/add", { query: symQuery });
      if (!state.watchlist.some((w) => w.symbol_key === added.symbol_key)) {
        state.watchlist.unshift(added);
      }
      state.symbol = added.symbol_key;
      await loadChartData(false, true);
    }
  }

  function openAiSettingsModal() {
    document.getElementById("aiProviderSelect").value = state.aiSettings.provider || "offline";
    document.getElementById("aiModelInput").value = state.aiSettings.model || "";
    document.getElementById("aiBaseUrlInput").value = state.aiSettings.base_url || "";
    openModal("aiSettingsModal");
  }

  async function refreshUpdaterModal(triggerCheck = false) {
    const body = document.getElementById("updateModalBody");
    body.innerHTML = `<div style="padding:12px 0;color:var(--text-secondary);">Checking GitHub Releases for signed native installer updates...</div>`;
    try {
      const st = triggerCheck ? await apiPost("/api/updater/check") : await apiGet("/api/updater/status");
      state.updaterStatus = st;
      if (st.status === "available") {
        const mb = st.asset_size_bytes ? ` (${(st.asset_size_bytes / 1_048_576).toFixed(1)} MB)` : "";
        body.innerHTML = `
          <div style="font-size:13px;font-weight:600;color:var(--accent-pill);">New Release Available: ${escapeHtml(st.new_version || "")}</div>
          <div style="font-size:12px;color:var(--text-secondary);">
            Asset: <code class="mono">${escapeHtml(st.asset_name || "GitHub Release")}</code>${mb}<br/>
            Verified against <code>SHA256SUMS.txt</code> before launch.
          </div>
          <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:8px;">
            <button class="tb-btn" id="updNotesBtn">Release Notes</button>
            <button class="tb-btn is-expressive" id="updInstallBtn" style="height:32px;padding:0 14px;">Download & Install</button>
          </div>
        `;
        body.querySelector("#updNotesBtn").onclick = () => apiPost("/api/open-url", { url: st.html_url || "https://github.com/MahanYTT/candel/releases" });
        body.querySelector("#updInstallBtn").onclick = async (ev) => {
          ev.currentTarget.textContent = "Verifying SHA-256 & Installing...";
          ev.currentTarget.disabled = true;
          const res = await apiPost("/api/updater/install");
          state.updaterStatus = res;
          body.innerHTML = `<div style="font-size:12.5px;color:var(--text-primary);">${escapeHtml(res.message || "Installer launched.")}</div>`;
        };
      } else {
        body.innerHTML = `
          <div style="font-size:12.5px;color:var(--text-primary);">${escapeHtml(st.message || `Candel v${st.current_version} is up to date.`)}</div>
          <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:8px;">
            <button class="tb-btn" id="updReleasesBtn">View Releases on GitHub</button>
            <button class="tb-btn is-expressive" data-close-modal="updateModal">Done</button>
          </div>
        `;
        body.querySelector("#updReleasesBtn").onclick = () => apiPost("/api/open-url", { url: "https://github.com/MahanYTT/candel/releases" });
        body.querySelector('[data-close-modal="updateModal"]').onclick = () => closeModal("updateModal");
      }
    } catch (err) {
      body.innerHTML = `<div style="color:var(--tv-down-bright);">Update check error: ${escapeHtml(err.message)}</div>`;
    }
  }

  function openModal(id) {
    document.getElementById(id).classList.add("is-open");
  }
  function closeModal(id) {
    document.getElementById(id).classList.remove("is-open");
  }
  function closeMenus() {
    document.querySelectorAll(".glass-menu.is-open").forEach((m) => m.classList.remove("is-open"));
  }

  // ==========================================================================
  // 14. FORMATTING & GEOMETRY UTILITIES
  // ==========================================================================
  function formatPrice(v) {
    const n = Number(v || 0);
    const abs = Math.abs(n);
    if (abs >= 1000) return n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
    if (abs >= 1) return n.toFixed(2);
    if (abs >= 0.01) return n.toFixed(4);
    return n.toFixed(6);
  }

  function formatCompactVolume(v) {
    const n = Number(v || 0);
    if (n >= 1e9) return `${(n / 1e9).toFixed(2)}B`;
    if (n >= 1e6) return `${(n / 1e6).toFixed(2)}M`;
    if (n >= 1e3) return `${(n / 1e3).toFixed(1)}K`;
    return n.toFixed(0);
  }

  function formatAxisTime(ms, tfSec) {
    const d = new Date(ms);
    if (tfSec >= 86400) {
      return d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
    }
    return d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit", hour12: false });
  }

  function formatFullTimestamp(ms) {
    const d = new Date(ms);
    return (
      d.toLocaleDateString("en-US", { month: "short", day: "2-digit" }) +
      " " +
      d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit", hour12: false })
    );
  }

  function computeBarCountdown(lastOpenMs, tfSec) {
    if (!tfSec || tfSec >= 604800) return "";
    const now = Date.now();
    const closeMs = lastOpenMs + tfSec * 1000;
    let remSec = Math.floor((closeMs - now) / 1000);
    if (remSec < 0) {
      remSec = tfSec - (Math.floor(now / 1000) % tfSec);
    }
    const hrs = Math.floor(remSec / 3600);
    const mins = Math.floor((remSec % 3600) / 60);
    const secs = remSec % 60;
    const pad = (n) => String(n).padStart(2, "0");
    return hrs > 0 ? `${pad(hrs)}:${pad(mins)}:${pad(secs)}` : `${pad(mins)}:${pad(secs)}`;
  }

  function generateNiceTicks(min, max, targetCount) {
    const span = max - min;
    if (span <= 0 || !Number.isFinite(span)) return [min];
    const rawStep = span / Math.max(2, targetCount);
    const mag = Math.pow(10, Math.floor(Math.log10(rawStep)));
    const residual = rawStep / mag;
    let niceStep = mag;
    if (residual > 5) niceStep = 10 * mag;
    else if (residual > 2.5) niceStep = 5 * mag;
    else if (residual > 2) niceStep = 2.5 * mag;
    else if (residual > 1) niceStep = 2 * mag;

    const first = Math.ceil(min / niceStep) * niceStep;
    const ticks = [];
    for (let v = first; v <= max + niceStep * 0.01 && ticks.length < 40; v += niceStep) {
      ticks.push(v);
    }
    return ticks;
  }

  function roundRect(c, x, y, w, h, r) {
    c.beginPath();
    c.moveTo(x + r, y);
    c.arcTo(x + w, y, x + w, y + h, r);
    c.arcTo(x + w, y + h, x, y + h, r);
    c.arcTo(x, y + h, x, y, r);
    c.arcTo(x, y, x + w, y, r);
    c.closePath();
  }

  function drawBadgePill(c, x, y, text, bg, fg) {
    c.save();
    c.font = '600 10.5px "Inter", sans-serif';
    const w = c.measureText(text).width + 12;
    roundRect(c, x, y, w, 19, 5);
    c.fillStyle = bg;
    c.fill();
    c.fillStyle = fg;
    c.textAlign = "left";
    c.textBaseline = "middle";
    c.fillText(text, x + 6, y + 9.5);
    c.restore();
  }

  function distToSegment(px, py, x1, y1, x2, y2) {
    const l2 = (x2 - x1) * (x2 - x1) + (y2 - y1) * (y2 - y1);
    if (l2 === 0) return Math.hypot(px - x1, py - y1);
    let t = ((px - x1) * (x2 - x1) + (py - y1) * (y2 - y1)) / l2;
    t = Math.max(0, Math.min(1, t));
    return Math.hypot(px - (x1 + t * (x2 - x1)), py - (y1 + t * (y2 - y1)));
  }

  function hexWithAlpha(hex, alpha) {
    const clean = String(hex || "#b4c5ff").replace("#", "");
    if (clean.length < 6) return `rgba(180, 197, 255, ${alpha})`;
    const r = parseInt(clean.slice(0, 2), 16);
    const g = parseInt(clean.slice(2, 4), 16);
    const b = parseInt(clean.slice(4, 6), 16);
    return `rgba(${r}, ${g}, ${b}, ${alpha})`;
  }

  function escapeHtml(s) {
    return String(s ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function setStatus(txt) {
    const el = document.getElementById("statusFooterText");
    if (el) el.textContent = txt;
  }

  function showToast(text, kind = "info", onClick = null) {
    const stack = document.getElementById("toastStack");
    const item = document.createElement("div");
    item.className = "toast-item";
    const accent = kind === "error" ? "var(--tv-down-bright)" : kind === "warn" ? "#fbbf24" : "var(--accent-pill)";
    item.innerHTML = `
      <span style="display:inline-flex;align-items:center;gap:8px;">
        <span style="width:7px;height:7px;border-radius:50%;background:${accent};flex-shrink:0;"></span>
        <span>${escapeHtml(text)}</span>
      </span>
    `;
    if (onClick) {
      item.style.cursor = "pointer";
      item.onclick = () => {
        item.remove();
        onClick();
      };
    }
    stack.appendChild(item);
    setTimeout(() => item.remove(), 4200);
  }

  window.addEventListener("DOMContentLoaded", initApp);
})();
