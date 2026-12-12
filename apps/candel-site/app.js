/* Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
 * Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.
 */

(() => {
  const SYMBOLS = {
    "BTC/USDT": { base: 96420, vol: 380, dec: 2, chg: +2.84 },
    "ETH/USDT": { base: 3482, vol: 24, dec: 2, chg: +1.92 },
    "NVDA": { base: 148.6, vol: 1.4, dec: 2, chg: +3.18 },
    "EUR/USD": { base: 1.0842, vol: 0.0022, dec: 4, chg: -0.24 },
  };

  const state = {
    symbol: "BTC/USDT",
    timeframe: "15m",
    layers: {
      ema: true,
      liquidity: true,
      fib: true,
      rr: true,
    },
    bars: [],
    hoverIdx: -1,
    mouseX: -1,
    mouseY: -1,
  };

  function generateBars(symbolKey) {
    const cfg = SYMBOLS[symbolKey];
    let seed = symbolKey.split("").reduce((a, c) => a * 31 + c.charCodeAt(0), 7919) >>> 0;
    const rand = () => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return (seed % 10000) / 10000;
    };

    const count = 84;
    let p = cfg.base * 0.975;
    const bars = [];
    for (let i = 0; i < count; i++) {
      const drift = i > 52 ? 0.45 : i > 30 ? 0.52 : 0.48;
      const delta = (rand() - drift) * cfg.vol;
      const o = p;
      const c = Math.max(cfg.base * 0.5, o + delta);
      const hi = Math.max(o, c) + rand() * cfg.vol * 0.42;
      const lo = Math.min(o, c) - rand() * cfg.vol * 0.42;
      const v = 120 + rand() * 580 + Math.abs(delta / cfg.vol) * 420;
      bars.push({ o, hi, lo, c, v });
      p = c;
    }
    return bars;
  }

  function calcEma(bars, period) {
    const k = 2 / (period + 1);
    const out = [];
    let prev = bars[0].c;
    for (let i = 0; i < bars.length; i++) {
      prev = i === 0 ? bars[i].c : bars[i].c * k + prev * (1 - k);
      out.push(prev);
    }
    return out;
  }

  const canvas = document.getElementById("terminal-canvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");

  const priceEl = document.getElementById("hud-price");
  const chgEl = document.getElementById("hud-chg");
  const ohlcEl = document.getElementById("ohlc-readout");
  const biasValEl = document.getElementById("bias-val");
  const biasTextEl = document.getElementById("bias-text");
  const cmdLogEl = document.getElementById("cmd-log");

  function fmt(val) {
    const dec = SYMBOLS[state.symbol].dec;
    return val.toLocaleString("en-US", {
      minimumFractionDigits: dec,
      maximumFractionDigits: dec,
    });
  }

  function updateHud(bar) {
    const cfg = SYMBOLS[state.symbol];
    const last = state.bars[state.bars.length - 1];
    const ref = bar || last;
    if (priceEl) priceEl.textContent = fmt(last.c);
    if (chgEl) {
      const sign = cfg.chg >= 0 ? "+" : "";
      chgEl.textContent = `${sign}${cfg.chg.toFixed(2)}%`;
      chgEl.className = `live-chg ${cfg.chg >= 0 ? "up" : "down"}`;
    }
    if (ohlcEl && ref) {
      ohlcEl.innerHTML =
        `<span>O <strong>${fmt(ref.o)}</strong></span>` +
        `<span>H <strong>${fmt(ref.hi)}</strong></span>` +
        `<span>L <strong>${fmt(ref.lo)}</strong></span>` +
        `<span>C <strong>${fmt(ref.c)}</strong></span>`;
    }
  }

  function render() {
    const dpr = window.devicePixelRatio || 1;
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (!w || !h) return;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const padR = 72;
    const padT = 18;
    const padB = 26;
    const chartW = w - padR;
    const chartH = h - padT - padB;

    // Background
    ctx.fillStyle = "#070a10";
    ctx.fillRect(0, 0, w, h);

    const bars = state.bars;
    const n = bars.length;
    let minP = Infinity;
    let maxP = -Infinity;
    let maxV = 1;
    for (const b of bars) {
      if (b.lo < minP) minP = b.lo;
      if (b.hi > maxP) maxP = b.hi;
      if (b.v > maxV) maxV = b.v;
    }
    const padRange = (maxP - minP) * 0.14;
    minP -= padRange;
    maxP += padRange;

    const toY = (v) => padT + ((maxP - v) / (maxP - minP)) * chartH;
    const toX = (i) => 12 + (i + 0.5) * ((chartW - 24) / n);
    const step = (chartW - 24) / n;

    // Grid lines + right axis labels
    ctx.strokeStyle = "rgba(255, 255, 255, 0.045)";
    ctx.lineWidth = 1;
    ctx.font = '11px "JetBrains Mono", monospace';
    ctx.fillStyle = "#647085";
    for (let g = 0; g <= 5; g++) {
      const y = padT + (chartH / 5) * g;
      const val = maxP - ((maxP - minP) / 5) * g;
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(chartW, y);
      ctx.stroke();
      ctx.fillText(fmt(val), chartW + 8, y + 4);
    }

    // Volume histogram
    const volH = chartH * 0.18;
    for (let i = 0; i < n; i++) {
      const b = bars[i];
      const vh = (b.v / maxV) * volH;
      const x = toX(i);
      ctx.fillStyle = b.c >= b.o ? "rgba(16, 185, 129, 0.16)" : "rgba(244, 63, 94, 0.16)";
      ctx.fillRect(x - step * 0.34, padT + chartH - vh, step * 0.68, vh);
    }

    // AI Layer: Liquidity / Demand Zone
    if (state.layers.liquidity) {
      const zHi = minP + (maxP - minP) * 0.34;
      const zLo = minP + (maxP - minP) * 0.23;
      const yTop = toY(zHi);
      const yBot = toY(zLo);
      ctx.fillStyle = "rgba(6, 182, 212, 0.09)";
      ctx.fillRect(12, yTop, chartW - 24, yBot - yTop);
      ctx.strokeStyle = "rgba(6, 182, 212, 0.55)";
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(12, yTop);
      ctx.lineTo(chartW - 12, yTop);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = "#67e8f9";
      ctx.font = '10px "JetBrains Mono", monospace';
      ctx.fillText("AI: LIQUIDITY & DEMAND POOL", 18, yTop - 6);
    }

    // AI Layer: Swing Fibonacci Retracement
    if (state.layers.fib) {
      const swingLo = minP + (maxP - minP) * 0.25;
      const swingHi = minP + (maxP - minP) * 0.82;
      const levels = [0.382, 0.5, 0.618];
      ctx.font = '10px "JetBrains Mono", monospace';
      for (const lv of levels) {
        const val = swingHi - (swingHi - swingLo) * lv;
        const y = toY(val);
        ctx.strokeStyle = lv === 0.618 ? "rgba(99, 102, 241, 0.55)" : "rgba(148, 163, 184, 0.22)";
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(toX(38), y);
        ctx.lineTo(chartW - 12, y);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = lv === 0.618 ? "#a5b4fc" : "#647085";
        ctx.fillText(`Fib ${lv}`, toX(38) + 4, y - 4);
      }
    }

    // AI Layer: 2.5R Long Position Box
    if (state.layers.rr) {
      const last = bars[n - 1];
      const entry = last.c;
      const risk = (maxP - minP) * 0.11;
      const stop = entry - risk;
      const target = entry + risk * 2.1;
      const x0 = toX(n - 12);
      const bw = Math.max(48, chartW - x0 - 12);

      // Target zone
      ctx.fillStyle = "rgba(16, 185, 129, 0.12)";
      ctx.fillRect(x0, toY(target), bw, toY(entry) - toY(target));
      ctx.strokeStyle = "rgba(16, 185, 129, 0.6)";
      ctx.strokeRect(x0, toY(target), bw, toY(entry) - toY(target));

      // Stop zone
      ctx.fillStyle = "rgba(244, 63, 94, 0.12)";
      ctx.fillRect(x0, toY(entry), bw, toY(stop) - toY(entry));
      ctx.strokeStyle = "rgba(244, 63, 94, 0.6)";
      ctx.strokeRect(x0, toY(entry), bw, toY(stop) - toY(entry));

      ctx.font = '10px "JetBrains Mono", monospace';
      ctx.fillStyle = "#34d399";
      ctx.fillText("TP 2.5R", x0 + 6, toY(target) + 13);
      ctx.fillStyle = "#fb7185";
      ctx.fillText("SL", x0 + 6, toY(stop) - 5);
    }

    // EMA 20 / 50 Ribbons
    if (state.layers.ema) {
      const ema20 = calcEma(bars, 14);
      const ema50 = calcEma(bars, 34);
      const drawLine = (series, color) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        series.forEach((v, i) => {
          const x = toX(i);
          const y = toY(v);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        });
        ctx.stroke();
      };
      drawLine(ema20, "rgba(6, 182, 212, 0.85)");
      drawLine(ema50, "rgba(245, 158, 11, 0.7)");
    }

    // Candlesticks
    ctx.lineWidth = 1.2;
    for (let i = 0; i < n; i++) {
      const b = bars[i];
      const x = toX(i);
      const bull = b.c >= b.o;
      const color = bull ? "#10b981" : "#f43f5e";
      ctx.strokeStyle = color;
      ctx.fillStyle = color;

      ctx.beginPath();
      ctx.moveTo(x, toY(b.hi));
      ctx.lineTo(x, toY(b.lo));
      ctx.stroke();

      const yTop = toY(Math.max(b.o, b.c));
      const yBot = toY(Math.min(b.o, b.c));
      const bodyW = Math.max(2, step * 0.64);
      ctx.fillRect(x - bodyW / 2, yTop, bodyW, Math.max(1.5, yBot - yTop));
    }

    // Current price pill
    const last = bars[n - 1];
    const lastY = toY(last.c);
    ctx.strokeStyle = "rgba(16, 185, 129, 0.45)";
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(0, lastY);
    ctx.lineTo(chartW, lastY);
    ctx.stroke();
    ctx.setLineDash([]);

    ctx.fillStyle = "#10b981";
    ctx.fillRect(chartW + 2, lastY - 9, padR - 4, 18);
    ctx.fillStyle = "#04120c";
    ctx.font = '600 10px "JetBrains Mono", monospace';
    ctx.fillText(fmt(last.c), chartW + 7, lastY + 3.5);

    // Interactive Crosshair
    if (state.mouseX > 0 && state.mouseX < chartW && state.mouseY > padT && state.mouseY < padT + chartH) {
      ctx.strokeStyle = "rgba(255, 255, 255, 0.22)";
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(state.mouseX, padT);
      ctx.lineTo(state.mouseX, padT + chartH);
      ctx.moveTo(0, state.mouseY);
      ctx.lineTo(chartW, state.mouseY);
      ctx.stroke();
      ctx.setLineDash([]);
    }
  }

  function loadSymbol(sym) {
    state.symbol = sym;
    state.bars = generateBars(sym);
    updateHud();
    render();
  }

  // Subtle live tick animation on last candle
  setInterval(() => {
    if (!state.bars.length) return;
    const cfg = SYMBOLS[state.symbol];
    const last = state.bars[state.bars.length - 1];
    const jitter = (Math.random() - 0.485) * cfg.vol * 0.14;
    last.c = Math.max(cfg.base * 0.5, last.c + jitter);
    last.hi = Math.max(last.hi, last.c);
    last.lo = Math.min(last.lo, last.c);
    if (state.hoverIdx < 0) updateHud(last);
    render();
  }, 1100);

  // Mouse crosshair
  canvas.addEventListener("mousemove", (e) => {
    const rect = canvas.getBoundingClientRect();
    state.mouseX = e.clientX - rect.left;
    state.mouseY = e.clientY - rect.top;
    const chartW = rect.width - 72;
    const idx = Math.floor(((state.mouseX - 12) / (chartW - 24)) * state.bars.length);
    if (idx >= 0 && idx < state.bars.length) {
      state.hoverIdx = idx;
      updateHud(state.bars[idx]);
    }
    render();
  });

  canvas.addEventListener("mouseleave", () => {
    state.mouseX = -1;
    state.mouseY = -1;
    state.hoverIdx = -1;
    updateHud();
    render();
  });

  // Symbol switchers
  document.querySelectorAll("[data-symbol]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-symbol]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      loadSymbol(btn.dataset.symbol);
    });
  });

  // Timeframe switchers
  document.querySelectorAll("[data-tf]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-tf]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.timeframe = btn.dataset.tf;
      render();
    });
  });

  // Layer toggles
  document.querySelectorAll("[data-layer]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const key = btn.dataset.layer;
      state.layers[key] = !state.layers[key];
      btn.classList.toggle("on", state.layers[key]);
      render();
    });
  });

  // Interactive AI Copilot prompt presets
  const PRESETS = {
    liquidity: {
      bias: "BULLISH • 82%",
      color: "#10b981",
      text: "Price reclaimed the 15m EMA ribbon above key demand. Mapped liquidity pool and 0.618 swing retracement.",
      layers: { ema: true, liquidity: true, fib: true, rr: false },
      cmds: [
        ["DrawZone", "AI: Liquidity"],
        ["DrawFibRetracement", "AI: Structure"],
        ["SetIndicator", "EMA 14 / 34"],
      ],
    },
    setup: {
      bias: "LONG 2.5R • 78%",
      color: "#06b6d4",
      text: "ATR-calibrated 2.5R long scenario plotted on AI: Scenarios layer with invalidation below swing low.",
      layers: { ema: true, liquidity: true, fib: false, rr: true },
      cmds: [
        ["DrawLongPosition", "AI: Scenarios"],
        ["DrawZone", "AI: Liquidity"],
        ["SetAlert", "Entry Trigger"],
      ],
    },
    backtest: {
      bias: "SHARPE 1.94 • +18.4%",
      color: "#a5b4fc",
      text: "Deterministic replay across 84 bars (2 bps fee + 3 bps slippage): 64.3% win rate, 4.1% max drawdown.",
      layers: { ema: true, liquidity: false, fib: true, rr: true },
      cmds: [
        ["RunScript", "ema_cross.candel"],
        ["RunBacktest", "500 MC runs"],
        ["PlotSignals", "AI: Strategy"],
      ],
    },
  };

  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = PRESETS[btn.dataset.preset];
      if (!p) return;
      Object.assign(state.layers, p.layers);
      document.querySelectorAll("[data-layer]").forEach((chip) => {
        chip.classList.toggle("on", !!state.layers[chip.dataset.layer]);
      });
      if (biasValEl) {
        biasValEl.textContent = p.bias;
        biasValEl.style.color = p.color;
      }
      if (biasTextEl) biasTextEl.textContent = p.text;
      if (cmdLogEl) {
        cmdLogEl.innerHTML =
          '<div class="cmd-log-title">Executed ChartCommands</div>' +
          p.cmds
            .map(
              ([cmd, layer]) =>
                `<div class="cmd-item"><span><span class="tag">${cmd}</span> · ${layer}</span><span class="ok">OK</span></div>`
            )
            .join("");
      }
      render();
    });
  });

  // Quick-start tabs + copy
  const INSTALL_SNIPPETS = {
    desktop: `git clone https://github.com/MahanYTT/candel.git\ncd candel\ncargo run --release -p candel-desktop`,
    daemon: `git clone https://github.com/MahanYTT/candel.git\ncd candel\ncargo run --release -p candel-daemon`,
    test: `cargo fmt --all -- --check\ncargo clippy --workspace --all-targets -- -D warnings\ncargo test --workspace`,
  };
  const installCodeEl = document.getElementById("install-code");
  let activeInstall = "desktop";

  document.querySelectorAll("[data-install]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-install]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      activeInstall = btn.dataset.install;
      if (installCodeEl) installCodeEl.textContent = INSTALL_SNIPPETS[activeInstall];
    });
  });

  const copyBtn = document.getElementById("copy-install");
  if (copyBtn) {
    copyBtn.addEventListener("click", () => {
      navigator.clipboard?.writeText(INSTALL_SNIPPETS[activeInstall]).then(() => {
        copyBtn.textContent = "Copied";
        setTimeout(() => (copyBtn.textContent = "Copy"), 1600);
      });
    });
  }

  window.addEventListener("resize", render);
  loadSymbol("BTC/USDT");
})();
