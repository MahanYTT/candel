/* Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
 * Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.
 */

(() => {
  const SYMBOLS = {
    "BTC/USDT": { base: 96420, vol: 360, dec: 2, chg: +2.84 },
    "ETH/USDT": { base: 3482, vol: 22, dec: 2, chg: +1.92 },
    "NVDA": { base: 148.6, vol: 1.35, dec: 2, chg: +3.18 },
    "EUR/USD": { base: 1.0842, vol: 0.002, dec: 4, chg: -0.24 },
  };

  const state = {
    symbol: "BTC/USDT",
    tf: "15m",
    layers: { ema: true, liquidity: true, fib: true, rr: true },
    bars: [],
    mouseX: -1,
    mouseY: -1,
    hoverIdx: -1,
  };

  function genBars(sym) {
    const cfg = SYMBOLS[sym];
    let s = sym.split("").reduce((a, c) => a * 31 + c.charCodeAt(0), 7919) >>> 0;
    const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) % 10000) / 10000;
    let p = cfg.base * 0.976;
    const out = [];
    for (let i = 0; i < 96; i++) {
      const bias = i > 62 ? 0.45 : i > 34 ? 0.515 : 0.48;
      const d = (rnd() - bias) * cfg.vol;
      const o = p;
      const c = Math.max(cfg.base * 0.5, o + d);
      const hi = Math.max(o, c) + rnd() * cfg.vol * 0.4;
      const lo = Math.min(o, c) - rnd() * cfg.vol * 0.4;
      const v = 140 + rnd() * 520 + Math.abs(d / cfg.vol) * 380;
      out.push({ o, hi, lo, c, v });
      p = c;
    }
    return out;
  }

  function ema(bars, len) {
    const k = 2 / (len + 1);
    let prev = bars[0].c;
    return bars.map((b, i) => (prev = i === 0 ? b.c : b.c * k + prev * (1 - k)));
  }

  const canvas = document.getElementById("chart-canvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");

  const priceEl = document.getElementById("hud-price");
  const chgEl = document.getElementById("hud-chg");
  const ohlcEl = document.getElementById("ohlc-line");

  function fmt(v) {
    const d = SYMBOLS[state.symbol].dec;
    return v.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
  }

  function updateHud(bar) {
    const cfg = SYMBOLS[state.symbol];
    const last = state.bars[state.bars.length - 1];
    const b = bar || last;
    if (priceEl) priceEl.textContent = fmt(last.c);
    if (chgEl) {
      chgEl.textContent = `${cfg.chg >= 0 ? "+" : ""}${cfg.chg.toFixed(2)}%`;
      chgEl.className = `hud-chg ${cfg.chg >= 0 ? "up" : "down"}`;
    }
    if (ohlcEl && b) {
      ohlcEl.innerHTML =
        `<span>O <strong>${fmt(b.o)}</strong></span>` +
        `<span>H <strong>${fmt(b.hi)}</strong></span>` +
        `<span>L <strong>${fmt(b.lo)}</strong></span>` +
        `<span>C <strong>${fmt(b.c)}</strong></span>`;
    }
  }

  function draw() {
    const dpr = window.devicePixelRatio || 1;
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (!w || !h) return;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const padR = 76;
    const padT = 18;
    const padB = 26;
    const cw = w - padR;
    const ch = h - padT - padB;

    ctx.fillStyle = "#0c0f14";
    ctx.fillRect(0, 0, w, h);

    const bars = state.bars;
    const n = bars.length;
    let minP = Infinity, maxP = -Infinity, maxV = 1;
    for (const b of bars) {
      if (b.lo < minP) minP = b.lo;
      if (b.hi > maxP) maxP = b.hi;
      if (b.v > maxV) maxV = b.v;
    }
    const pad = (maxP - minP) * 0.14;
    minP -= pad;
    maxP += pad;

    const toY = (v) => padT + ((maxP - v) / (maxP - minP)) * ch;
    const step = (cw - 20) / n;
    const toX = (i) => 10 + (i + 0.5) * step;

    // Horizontal grid + price scale
    ctx.strokeStyle = "rgba(255,255,255,0.045)";
    ctx.lineWidth = 1;
    ctx.font = '11px "JetBrains Mono", monospace';
    ctx.fillStyle = "#647085";
    for (let g = 0; g <= 5; g++) {
      const y = padT + (ch / 5) * g;
      const val = maxP - ((maxP - minP) / 5) * g;
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(cw, y);
      ctx.stroke();
      ctx.fillText(fmt(val), cw + 8, y + 4);
    }

    // Right price axis hairline
    ctx.strokeStyle = "rgba(255,255,255,0.07)";
    ctx.beginPath();
    ctx.moveTo(cw, 0);
    ctx.lineTo(cw, h);
    ctx.stroke();

    // Volume bars
    const vhMax = ch * 0.16;
    for (let i = 0; i < n; i++) {
      const b = bars[i];
      const vh = (b.v / maxV) * vhMax;
      ctx.fillStyle = b.c >= b.o ? "rgba(34,197,94,0.14)" : "rgba(239,68,68,0.14)";
      ctx.fillRect(toX(i) - step * 0.32, padT + ch - vh, step * 0.64, vh);
    }

    // AI Liquidity zone
    if (state.layers.liquidity) {
      const y1 = toY(minP + (maxP - minP) * 0.34);
      const y2 = toY(minP + (maxP - minP) * 0.23);
      ctx.fillStyle = "rgba(59,130,246,0.09)";
      ctx.fillRect(10, y1, cw - 20, y2 - y1);
      ctx.strokeStyle = "rgba(96,165,250,0.45)";
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(10, y1);
      ctx.lineTo(cw - 10, y1);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = "#93c5fd";
      ctx.font = '10px "JetBrains Mono", monospace';
      ctx.fillText("AI: Liquidity", 16, y1 - 5);
    }

    // AI Fib levels
    if (state.layers.fib) {
      const lo = minP + (maxP - minP) * 0.25;
      const hi = minP + (maxP - minP) * 0.82;
      ctx.font = '10px "JetBrains Mono", monospace';
      for (const lv of [0.382, 0.5, 0.618]) {
        const y = toY(hi - (hi - lo) * lv);
        ctx.strokeStyle = lv === 0.618 ? "rgba(255,255,255,0.28)" : "rgba(255,255,255,0.12)";
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(toX(44), y);
        ctx.lineTo(cw - 10, y);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = "#8b95a7";
        ctx.fillText(`${lv}`, toX(44) + 4, y - 4);
      }
    }

    // AI 2.5R Long position box
    if (state.layers.rr) {
      const last = bars[n - 1];
      const entry = last.c;
      const risk = (maxP - minP) * 0.1;
      const x0 = toX(n - 13);
      const bw = Math.max(48, cw - x0 - 10);
      const yTp = toY(entry + risk * 2.1);
      const yEn = toY(entry);
      const ySl = toY(entry - risk);

      ctx.fillStyle = "rgba(34,197,94,0.11)";
      ctx.fillRect(x0, yTp, bw, yEn - yTp);
      ctx.strokeStyle = "rgba(34,197,94,0.5)";
      ctx.strokeRect(x0, yTp, bw, yEn - yTp);

      ctx.fillStyle = "rgba(239,68,68,0.11)";
      ctx.fillRect(x0, yEn, bw, ySl - yEn);
      ctx.strokeStyle = "rgba(239,68,68,0.5)";
      ctx.strokeRect(x0, yEn, bw, ySl - yEn);

      ctx.font = '10px "JetBrains Mono", monospace';
      ctx.fillStyle = "#4ade80";
      ctx.fillText("TP 2.5R", x0 + 6, yTp + 12);
      ctx.fillStyle = "#f87171";
      ctx.fillText("SL", x0 + 6, ySl - 5);
    }

    // EMA 14 / 34
    if (state.layers.ema) {
      const drawCurve = (vals, col) => {
        ctx.strokeStyle = col;
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        vals.forEach((v, i) => (i === 0 ? ctx.moveTo(toX(i), toY(v)) : ctx.lineTo(toX(i), toY(v))));
        ctx.stroke();
      };
      drawCurve(ema(bars, 14), "rgba(255,255,255,0.65)");
      drawCurve(ema(bars, 34), "rgba(245,158,11,0.7)");
    }

    // Candlesticks
    ctx.lineWidth = 1.15;
    for (let i = 0; i < n; i++) {
      const b = bars[i];
      const x = toX(i);
      const col = b.c >= b.o ? "#22c55e" : "#ef4444";
      ctx.strokeStyle = col;
      ctx.fillStyle = col;
      ctx.beginPath();
      ctx.moveTo(x, toY(b.hi));
      ctx.lineTo(x, toY(b.lo));
      ctx.stroke();
      const y1 = toY(Math.max(b.o, b.c));
      const y2 = toY(Math.min(b.o, b.c));
      const bw = Math.max(2, step * 0.62);
      ctx.fillRect(x - bw / 2, y1, bw, Math.max(1.4, y2 - y1));
    }

    // VPVR right-aligned volume profile preview
    for (let bIdx = 0; bIdx < 18; bIdx++) {
      const py = padT + (ch / 18) * bIdx;
      const distMid = Math.abs(bIdx - 8.5) / 9;
      const bw = Math.max(8, (1 - distMid * 0.78) * 68);
      ctx.fillStyle = bIdx === 8 ? "rgba(245,158,11,0.34)" : "rgba(20,184,151,0.16)";
      ctx.fillRect(cw - bw, py + 1, bw, Math.max(2, ch / 18 - 2));
    }

    // Last price line & pill
    const last = bars[n - 1];
    const ly = toY(last.c);
    ctx.strokeStyle = "rgba(34,197,94,0.45)";
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(0, ly);
    ctx.lineTo(cw, ly);
    ctx.stroke();
    ctx.setLineDash([]);

    ctx.fillStyle = "#22c55e";
    ctx.fillRect(cw + 2, ly - 9, padR - 4, 18);
    ctx.fillStyle = "#04120a";
    ctx.font = '600 10px "JetBrains Mono", monospace';
    ctx.fillText(fmt(last.c), cw + 7, ly + 3.5);

    // Crosshair + hover price pill
    if (state.mouseX > 0 && state.mouseX < cw && state.mouseY > padT && state.mouseY < padT + ch) {
      ctx.strokeStyle = "rgba(255,255,255,0.22)";
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(state.mouseX, padT);
      ctx.lineTo(state.mouseX, padT + ch);
      ctx.moveTo(0, state.mouseY);
      ctx.lineTo(cw, state.mouseY);
      ctx.stroke();
      ctx.setLineDash([]);

      const hoverPrice = maxP - ((state.mouseY - padT) / ch) * (maxP - minP);
      ctx.fillStyle = "#272e3f";
      ctx.fillRect(cw + 2, state.mouseY - 9, padR - 4, 18);
      ctx.fillStyle = "#f9fafb";
      ctx.fillText(fmt(hoverPrice), cw + 7, state.mouseY + 3.5);
    }
  }

  function loadSym(sym) {
    state.symbol = sym;
    state.bars = genBars(sym);
    updateHud();
    draw();
  }

  // Live subtle tick
  setInterval(() => {
    if (!state.bars.length) return;
    const cfg = SYMBOLS[state.symbol];
    const last = state.bars[state.bars.length - 1];
    last.c = Math.max(cfg.base * 0.5, last.c + (Math.random() - 0.485) * cfg.vol * 0.12);
    last.hi = Math.max(last.hi, last.c);
    last.lo = Math.min(last.lo, last.c);
    if (state.hoverIdx < 0) updateHud(last);
    draw();
  }, 1100);

  canvas.addEventListener("mousemove", (e) => {
    const r = canvas.getBoundingClientRect();
    state.mouseX = e.clientX - r.left;
    state.mouseY = e.clientY - r.top;
    const cw = r.width - 76;
    const idx = Math.floor(((state.mouseX - 10) / (cw - 20)) * state.bars.length);
    if (idx >= 0 && idx < state.bars.length) {
      state.hoverIdx = idx;
      updateHud(state.bars[idx]);
    }
    draw();
  });

  canvas.addEventListener("mouseleave", () => {
    state.mouseX = -1;
    state.mouseY = -1;
    state.hoverIdx = -1;
    updateHud();
    draw();
  });

  document.querySelectorAll("[data-sym]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-sym]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      loadSym(btn.dataset.sym);
    });
  });

  document.querySelectorAll("[data-tf]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-tf]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.tf = btn.dataset.tf;
      draw();
    });
  });

  function syncLayers() {
    document.querySelectorAll("[data-layer]").forEach((el) => {
      el.classList.toggle("on", !!state.layers[el.dataset.layer]);
    });
    document.querySelectorAll("[data-switch]").forEach((el) => {
      el.classList.toggle("on", !!state.layers[el.dataset.switch]);
    });
    draw();
  }

  document.querySelectorAll("[data-layer]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.layers[btn.dataset.layer] = !state.layers[btn.dataset.layer];
      syncLayers();
    });
  });

  document.querySelectorAll("[data-switch]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.layers[btn.dataset.switch] = !state.layers[btn.dataset.switch];
      syncLayers();
    });
  });

  document.querySelectorAll(".tool-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".tool-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
    });
  });

  // Micro-UI 1: AI Provider Switcher
  const PROVIDERS = {
    openai: { model: "gpt-4o", mode: "BYOK · Dual-Modal", latency: "420 ms" },
    anthropic: { model: "claude-3-7-sonnet", mode: "BYOK · Dual-Modal", latency: "480 ms" },
    gemini: { model: "gemini-2.5-flash", mode: "BYOK · Dual-Modal", latency: "310 ms" },
    ollama: { model: "qwen2.5:14b", mode: "Local · Zero Cloud", latency: "190 ms" },
    offline: { model: "deterministic-v1", mode: "Zero Cost · Built-in", latency: "1.2 ms" },
  };
  document.querySelectorAll("[data-prov]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-prov]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      const info = PROVIDERS[btn.dataset.prov];
      document.getElementById("prov-model").textContent = info.model;
      document.getElementById("prov-mode").textContent = info.mode;
      document.getElementById("prov-lat").textContent = info.latency;
    });
  });

  // Micro-UI 2: Live Symbol & Tool Search
  const ITEMS = [
    { kind: "crypto", name: "BTC / USDT", meta: "Binance" },
    { kind: "stock", name: "NVDA", meta: "NASDAQ" },
    { kind: "forex", name: "EUR / USD", meta: "FX" },
    { kind: "tool", name: "Fib Retracement", meta: "AI + Human" },
    { kind: "script", name: "EMA 9/21 Cross", meta: "Backtest" },
  ];
  const searchInput = document.getElementById("demo-search");
  const searchList = document.getElementById("demo-results");
  function renderSearch(q = "") {
    if (!searchList) return;
    const f = q.trim().toLowerCase();
    const matched = ITEMS.filter(
      (it) => !f || it.name.toLowerCase().includes(f) || it.kind.includes(f) || it.meta.toLowerCase().includes(f)
    ).slice(0, 4);
    searchList.innerHTML = matched
      .map(
        (it) =>
          `<div class="search-row"><span><span class="search-kind">${it.kind}</span> &nbsp;${it.name}</span><span class="search-kind">${it.meta}</span></div>`
      )
      .join("");
  }
  if (searchInput) {
    searchInput.addEventListener("input", () => renderSearch(searchInput.value));
    renderSearch();
  }

  // Micro-UI 3: Backtest Re-run micro-interaction
  const rerunBtn = document.getElementById("rerun-bt");
  const btSummary = document.getElementById("bt-summary");
  const BT_RUNS = [
    "Sharpe 1.94 · Win 64.3% · Max DD 4.1% · 500 MC",
    "Sharpe 2.12 · Win 67.1% · Max DD 3.6% · 500 MC",
    "Sharpe 1.81 · Win 61.8% · Max DD 4.8% · 500 MC",
  ];
  let btIdx = 0;
  if (rerunBtn && btSummary) {
    rerunBtn.addEventListener("click", () => {
      btIdx = (btIdx + 1) % BT_RUNS.length;
      btSummary.textContent = BT_RUNS[btIdx];
    });
  }

  // Install snippet switcher + copy
  const SNIPPETS = {
    desktop: "git clone https://github.com/MahanYTT/candel.git\ncd candel\ncargo run --release -p candel-desktop",
    daemon: "git clone https://github.com/MahanYTT/candel.git\ncd candel\ncargo run --release -p candel-daemon",
    test: "cargo fmt --all -- --check\ncargo clippy --workspace --all-targets -- -D warnings\ncargo test --workspace",
  };
  let activeTab = "desktop";
  const codeEl = document.getElementById("install-cmd");
  document.querySelectorAll("[data-cmd]").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("[data-cmd]").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      activeTab = btn.dataset.cmd;
      if (codeEl) codeEl.textContent = SNIPPETS[activeTab];
    });
  });

  const copyBtn = document.getElementById("copy-cmd");
  if (copyBtn) {
    copyBtn.addEventListener("click", () => {
      navigator.clipboard?.writeText(SNIPPETS[activeTab]).then(() => {
        copyBtn.textContent = "Copied";
        setTimeout(() => (copyBtn.textContent = "Copy"), 1500);
      });
    });
  }


  // Sliding hover pill on Liner-style nav island
  const navLinks = document.querySelectorAll(".hb-link");
  const pill = document.getElementById("hb-pill");
  if (pill && navLinks.length) {
    const movePill = (el) => {
      pill.style.width = `${el.offsetWidth}px`;
      pill.style.transform = `translateX(${el.offsetLeft}px)`;
    };
    navLinks.forEach((link) => {
      link.addEventListener("mouseenter", () => movePill(link));
      link.addEventListener("focus", () => movePill(link));
    });
  }

  // Light / Dark theme toggle
  const setTheme = (mode) => {
    if (mode === "dark") document.documentElement.setAttribute("data-theme", "dark");
    else document.documentElement.removeAttribute("data-theme");
    document.querySelectorAll("[data-theme-set]").forEach((b) => {
      b.setAttribute("aria-pressed", String(b.dataset.themeSet === mode));
    });
    try { localStorage.setItem("candel-theme", mode); } catch (_) {}
  };
  document.querySelectorAll("[data-theme-set]").forEach((btn) => {
    btn.addEventListener("click", () => setTheme(btn.dataset.themeSet));
  });
  try {
    const saved = localStorage.getItem("candel-theme");
    if (saved === "dark" || saved === "light") setTheme(saved);
  } catch (_) {}


  // Cursor-origin radial fill on buttons
  document.querySelectorAll(".btn, .hb-cta").forEach((b) => {
    const setXY = (e) => {
      const r = b.getBoundingClientRect();
      b.style.setProperty("--x", `${e.clientX - r.left}px`);
      b.style.setProperty("--y", `${e.clientY - r.top}px`);
    };
    b.addEventListener("mouseenter", setXY);
    b.addEventListener("mousemove", setXY);
  });


  // Smooth FAQ accordion toggle
  document.querySelectorAll(".faq-trigger").forEach((btn) => {
    btn.addEventListener("click", () => {
      const item = btn.closest(".faq-item");
      const open = item.classList.toggle("is-open");
      btn.setAttribute("aria-expanded", String(open));
    });
  });


  // Smart OS detection for native installer downloads (.exe / .dmg / .AppImage)
  (() => {
    const ua = (navigator.userAgent || "").toLowerCase();
    const plat = (navigator.platform || "").toLowerCase();
    const base = "https://github.com/MahanYTT/candel/releases/latest/download";
    let url = `${base}/Candel-Setup-windows-x86_64.exe`;
    let label = "Download for Windows";
    if (ua.includes("mac") || plat.includes("mac")) {
      url = `${base}/Candel-macos-aarch64.dmg`;
      label = "Download for macOS";
    } else if (ua.includes("linux") && !ua.includes("android")) {
      url = `${base}/Candel-linux-x86_64.AppImage`;
      label = "Download for Linux";
    }
    document.querySelectorAll("[data-smart-dl]").forEach((el) => {
      el.setAttribute("href", url);
      if (el.id === "hero-dl-btn" || el.id === "closing-dl-btn") {
        el.textContent = label;
      }
    });
  })();

  window.addEventListener("resize", draw);
  loadSym("BTC/USDT");
})();
