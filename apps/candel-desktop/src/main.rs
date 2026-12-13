#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

mod chart_view;
mod icons;
mod theme;
mod updater;

use candel_ai::{
    build_market_context, deterministic_structure_plan, AiProvider, ChartCopilot, CopilotPlan,
    CopilotRequest, CouncilVerdict, EnvKeyStore, KeyStore, MarketBias, MarketCouncil,
    MarketScanner, ProviderConfig, ScanRule, ScannerHit, StrategyLab, StrategyLabConfig,
    StrategyLabReport,
};
use candel_backtest::{
    BacktestConfig, BacktestEngine, BacktestReport, BarReplaySession, PositionSide,
};
use candel_compute::{
    to_heikin_ashi, BollingerBands, BollingerPoint, Ema, Rsi, Supertrend, SupertrendPoint, Vwap,
    VwapPoint,
};
use candel_core::{
    generate_synthetic_candles, Actor, AnchorPoint, Candle, ChartCommand, ChartState, ChartType,
    CommandBus, CommandEnvelope, DrawingObject, DrawingStyle, DrawingTool, Price, Quantity, Symbol,
    Timeframe,
};
use candel_feed::{
    builtin_watchlist, classify_symbol, parse_user_symbol, AssetClass, BinanceFeed, FeedEvent,
    InstrumentInfo, LoadedSeries, MarketRouter,
};
use candel_render::ChartCamera;
use candel_script::{SandboxLimits, DEFAULT_EMA_CROSS_SCRIPT};
use candel_store::LocalCandleStore;
use chart_view::{
    format_price, render_chart_workspace, ChartOverlayFlags, IndicatorSeries, SymbolHudInfo,
};
use eframe::egui::{self, Color32, RichText, Stroke};
use icons::{icon_button, paint_brand_mark, IconKind};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    time::Duration,
};
use theme::{
    card_frame, dock_frame, font_mono, font_regular, font_semibold, indicator_chip, install_fonts,
    load_app_icon, muted_text, pill_action_button, seg_button, CandelPalette, ThemeMode,
};
use updater::{ReleaseUpdate, UpdateState};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Candel")
            .with_inner_size([1540.0_f32, 940.0_f32])
            .with_min_inner_size([1080.0_f32, 680.0_f32])
            .with_icon(load_app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Candel",
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            Ok(Box::new(CandelApp::new(&cc.egui_ctx)))
        }),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTool {
    Cursor,
    TrendLine,
    HorizontalLine,
    Rectangle,
    FibRetracement,
    LongPosition,
    ShortPosition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkspaceTab {
    Markets,
    Ai,
    Strategy,
    Layers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarketFilter {
    All,
    Stocks,
    Etfs,
    Crypto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopilotBackend {
    LocalOffline,
    Provider(AiProvider),
}

impl CopilotBackend {
    fn short_label(self) -> &'static str {
        match self {
            Self::LocalOffline => "Offline",
            Self::Provider(AiProvider::OpenAi) => "OpenAI",
            Self::Provider(AiProvider::Anthropic) => "Anthropic",
            Self::Provider(AiProvider::Gemini) => "Gemini",
            Self::Provider(AiProvider::OpenRouter) => "Router",
            Self::Provider(AiProvider::Ollama) => "Ollama",
        }
    }
}

struct IndicatorCache {
    ema20: Vec<Option<f64>>,
    ema50: Vec<Option<f64>>,
    bb20: Vec<Option<BollingerPoint>>,
    vwap: Vec<Option<VwapPoint>>,
    supertrend: Vec<Option<SupertrendPoint>>,
    rsi14: Vec<Option<f64>>,
}

impl IndicatorCache {
    fn compute(candles: &[Candle]) -> Self {
        Self {
            ema20: Ema::compute_closes(candles, 20),
            ema50: Ema::compute_closes(candles, 50),
            bb20: BollingerBands::compute_closes(candles, 20, 2.0),
            vwap: Vwap::compute(candles, Some(86_400_000_000_000)),
            supertrend: Supertrend::compute(candles, 10, 3.0),
            rsi14: Rsi::compute_closes(candles, 14),
        }
    }
}

#[derive(Clone)]
struct QuoteSummary {
    last_price: f64,
    change_pct: f64,
    candles_15m: Vec<Candle>,
}

enum AppAsyncEvent {
    ActiveSeriesLoaded {
        request_gen: u64,
        timeframe: Timeframe,
        result: Result<LoadedSeries, String>,
    },
    LiveTick {
        request_gen: u64,
        price: f64,
        qty: f64,
        ts_ns: i64,
    },
    LiveQuoteCandles {
        request_gen: u64,
        candles: Vec<Candle>,
    },
    WatchlistQuote {
        symbol_key: String,
        quote: QuoteSummary,
    },
    AiCopilotDone(Result<CopilotPlan, String>),
    AiCouncilDone(CouncilVerdict),
    UpdateChecked(Result<Option<ReleaseUpdate>, String>),
    UpdateDownloaded {
        version: String,
        result: Result<PathBuf, String>,
    },
}

struct CandelApp {
    theme_mode: ThemeMode,
    palette: CandelPalette,

    // Market & Chart Data
    router: MarketRouter,
    local_store: Option<Arc<LocalCandleStore>>,
    watchlist: Vec<InstrumentInfo>,
    quotes: HashMap<String, QuoteSummary>,
    market_filter: MarketFilter,
    watchlist_search: String,

    raw_candles: Vec<Candle>,
    ha_candles: Vec<Candle>,
    indicators: IndicatorCache,
    camera: ChartCamera,
    auto_y: bool,
    bus: CommandBus,

    source_label: String,
    is_live_source: bool,
    is_loading_series: bool,
    stream_gen: Arc<AtomicU64>,

    // Symbol Search Spotlight Modal (`Ctrl+K`)
    symbol_modal_open: bool,
    symbol_modal_query: String,
    symbol_modal_just_opened: bool,

    // Tools & Overlays
    active_tool: ActiveTool,
    pending_anchor: Option<AnchorPoint>,
    magnet_mode: bool,
    show_ai_layers: bool,
    show_right_panel: bool,
    workspace_tab: WorkspaceTab,
    show_volume: bool,
    show_ema20: bool,
    show_ema50: bool,
    show_bb: bool,
    show_vwap: bool,
    show_supertrend: bool,
    show_rsi: bool,
    status_msg: String,

    // Market Scanner
    scan_rule: ScanRule,
    scan_hits: Vec<ScannerHit>,

    // AI Copilot & Council
    ai_backend: CopilotBackend,
    ai_model: String,
    ai_api_key: String,
    ai_base_url: String,
    ai_prompt: String,
    ai_busy: bool,
    ai_last_plan: Option<CopilotPlan>,
    last_council: Option<CouncilVerdict>,

    // Scripting, Backtesting, Walk-Forward Lab & Bar Replay
    script_source: String,
    last_backtest: Option<BacktestReport>,
    script_error: Option<String>,
    last_lab: Option<StrategyLabReport>,
    replay_active: bool,
    replay_session: BarReplaySession,

    // Native Self-Updater
    update_state: UpdateState,

    // Unified async event channel
    ev_tx: Sender<AppAsyncEvent>,
    ev_rx: Receiver<AppAsyncEvent>,
}

impl CandelApp {
    fn new(ctx: &egui::Context) -> Self {
        let theme_mode = ThemeMode::Dark;
        let palette = CandelPalette::for_mode(theme_mode);
        palette.apply(ctx);

        let watchlist = builtin_watchlist();
        let initial_sym = Symbol::new("NASDAQ", "NVDA");
        let initial_tf = Timeframe::Minutes(15);

        let seed_candles = generate_synthetic_candles(480, 138.50, 900);
        let ha_candles = to_heikin_ashi(&seed_candles);
        let indicators = IndicatorCache::compute(&seed_candles);

        let mut camera = ChartCamera {
            left_bar: (seed_candles.len().saturating_sub(115)) as f64,
            visible_bars: 115.0,
            ..Default::default()
        };
        camera.auto_fit_y(&seed_candles);

        let init_state = ChartState {
            symbol: initial_sym.clone(),
            timeframe: initial_tf,
            chart_type: ChartType::Candles,
            ..Default::default()
        };

        let store_path = std::env::temp_dir().join("candel_desktop_cache");
        let local_store = LocalCandleStore::new(&store_path).ok().map(Arc::new);
        let (ev_tx, ev_rx) = mpsc::channel();
        let stream_gen = Arc::new(AtomicU64::new(0));

        let mut app = Self {
            theme_mode,
            palette,
            router: MarketRouter::new(),
            local_store,
            watchlist,
            quotes: HashMap::new(),
            market_filter: MarketFilter::All,
            watchlist_search: String::new(),
            raw_candles: seed_candles.clone(),
            ha_candles,
            indicators,
            camera,
            auto_y: true,
            bus: CommandBus::new(init_state),
            source_label: "SYNCING...".into(),
            is_live_source: false,
            is_loading_series: true,
            stream_gen,
            symbol_modal_open: false,
            symbol_modal_query: String::new(),
            symbol_modal_just_opened: false,
            active_tool: ActiveTool::Cursor,
            pending_anchor: None,
            magnet_mode: true,
            show_ai_layers: true,
            show_right_panel: true,
            workspace_tab: WorkspaceTab::Markets,
            show_volume: true,
            show_ema20: true,
            show_ema50: false,
            show_bb: true,
            show_vwap: true,
            show_supertrend: false,
            show_rsi: false,
            status_msg: "Connecting live Stocks & Crypto market router...".into(),
            scan_rule: ScanRule::Breakout,
            scan_hits: Vec::new(),
            ai_backend: CopilotBackend::LocalOffline,
            ai_model: AiProvider::OpenAi.default_model().into(),
            ai_api_key: String::new(),
            ai_base_url: String::new(),
            ai_prompt:
                "Mark key liquidity zones, golden-pocket Fib retracement, and a 2.5R trade plan"
                    .into(),
            ai_busy: false,
            ai_last_plan: None,
            last_council: None,
            script_source: DEFAULT_EMA_CROSS_SCRIPT.into(),
            last_backtest: None,
            script_error: None,
            last_lab: None,
            replay_active: false,
            replay_session: BarReplaySession::new(seed_candles, 120, 10_000.0, 4.0),
            update_state: UpdateState::Idle,
            ev_tx,
            ev_rx,
        };

        app.request_market_series(ctx, initial_sym, initial_tf);
        app.spawn_watchlist_hydration(ctx);
        app.spawn_update_check(ctx);
        app
    }

    fn current_instrument_name(&self) -> &str {
        let sym = &self.bus.state().symbol;
        self.watchlist
            .iter()
            .find(|i| i.symbol.ticker.eq_ignore_ascii_case(&sym.ticker))
            .map(|i| i.name)
            .unwrap_or("")
    }

    fn seed_price_for(&self, sym: &Symbol) -> f64 {
        self.watchlist
            .iter()
            .find(|i| i.symbol.ticker.eq_ignore_ascii_case(&sym.ticker))
            .map(|i| i.seed_price)
            .unwrap_or_else(|| {
                if classify_symbol(sym) == AssetClass::Crypto {
                    1_000.0
                } else {
                    150.0
                }
            })
    }

    fn timeframe_seconds(tf: Timeframe) -> u64 {
        match tf {
            Timeframe::Seconds(s) => s as u64,
            Timeframe::Minutes(m) => (m as u64) * 60,
            Timeframe::Hours(h) => (h as u64) * 3600,
            Timeframe::Days(d) => (d as u64) * 86_400,
            Timeframe::Weeks(w) => (w as u64) * 604_800,
            Timeframe::Months(m) => (m as u64) * 2_592_000,
            _ => 900,
        }
    }

    fn rebuild_derived(&mut self, reset_viewport: bool) {
        self.ha_candles = to_heikin_ashi(&self.raw_candles);
        self.indicators = IndicatorCache::compute(&self.raw_candles);

        if reset_viewport {
            let visible = 115.0_f64.min((self.raw_candles.len().max(30)) as f64);
            self.camera.visible_bars = visible;
            self.camera.left_bar = (self.raw_candles.len() as f64 - visible * 0.96).max(0.0);
            self.auto_y = true;
        }
        if self.auto_y {
            let disp = self.displayed_candles().to_vec();
            self.camera.auto_fit_y(&disp);
        }

        // Update quote summary for active symbol
        if self.raw_candles.len() >= 2 {
            let last = self.raw_candles[self.raw_candles.len() - 1].close.to_f64();
            let base_idx = self.raw_candles.len().saturating_sub(24);
            let base = self.raw_candles[base_idx].open.to_f64();
            let pct = if base.abs() > 1e-9 {
                ((last - base) / base) * 100.0
            } else {
                0.0
            };
            let key = self.bus.state().symbol.ticker.to_uppercase();
            let existing_15m = self
                .quotes
                .get(&key)
                .map(|q| q.candles_15m.clone())
                .unwrap_or_default();
            let c15 = if self.bus.state().timeframe == Timeframe::Minutes(15)
                || existing_15m.is_empty()
            {
                self.raw_candles.clone()
            } else {
                existing_15m
            };
            self.quotes.insert(
                key,
                QuoteSummary {
                    last_price: last,
                    change_pct: pct,
                    candles_15m: c15,
                },
            );
        }
    }

    fn select_symbol(&mut self, ctx: &egui::Context, symbol: Symbol) {
        if self.bus.state().symbol != symbol {
            let _ = self.bus.dispatch(CommandEnvelope::new(
                Actor::Human,
                ChartCommand::SetSymbol {
                    symbol: symbol.clone(),
                },
            ));
        }
        // Add custom symbols to watchlist if not already present
        if !self
            .watchlist
            .iter()
            .any(|i| i.symbol.ticker.eq_ignore_ascii_case(&symbol.ticker))
        {
            let class = classify_symbol(&symbol);
            self.watchlist.insert(
                0,
                InstrumentInfo {
                    symbol: symbol.clone(),
                    name: "Custom Instrument",
                    asset_class: class,
                    seed_price: 100.0,
                },
            );
        }
        let tf = self.bus.state().timeframe;
        self.replay_active = false;
        self.pending_anchor = None;
        self.request_market_series(ctx, symbol, tf);
    }

    fn select_timeframe(&mut self, ctx: &egui::Context, tf: Timeframe) {
        if self.bus.state().timeframe != tf {
            let _ = self.bus.dispatch(CommandEnvelope::new(
                Actor::Human,
                ChartCommand::SetTimeframe { timeframe: tf },
            ));
            let sym = self.bus.state().symbol.clone();
            self.replay_active = false;
            self.request_market_series(ctx, sym, tf);
        }
    }

    fn request_market_series(&mut self, ctx: &egui::Context, symbol: Symbol, timeframe: Timeframe) {
        let gen = self.stream_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.is_loading_series = true;
        self.source_label = "LOADING...".into();

        // Instant local disk cache hit if available
        if let Some(store) = &self.local_store {
            if let Ok(cached) = store.load_recent(&symbol, timeframe, 500) {
                if cached.len() >= 40 {
                    self.raw_candles = cached;
                    self.rebuild_derived(true);
                }
            }
        }

        let router = self.router.clone();
        let store_opt = self.local_store.clone();
        let tx = self.ev_tx.clone();
        let repaint = ctx.clone();
        let stream_counter = self.stream_gen.clone();

        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };

            rt.block_on(async move {
                let res = router
                    .fetch_candles(&symbol, timeframe, 650)
                    .await
                    .map_err(|e| e.to_string());

                if let Ok(loaded) = &res {
                    if let Some(st) = &store_opt {
                        let _ = st.upsert(&symbol, timeframe, &loaded.candles);
                    }
                }

                let is_ok = res.is_ok();
                let class = classify_symbol(&symbol);
                let _ = tx.send(AppAsyncEvent::ActiveSeriesLoaded {
                    request_gen: gen,
                    timeframe,
                    result: res,
                });
                repaint.request_repaint();

                if !is_ok || stream_counter.load(Ordering::SeqCst) != gen {
                    return;
                }

                // Live streaming loop while this symbol+timeframe remains active!
                match class {
                    AssetClass::Crypto => {
                        let (btx, mut brx) = tokio::sync::broadcast::channel::<FeedEvent>(256);
                        let ticker = symbol.ticker.replace(['-', '/'], "");
                        let ws_task = tokio::spawn(async move {
                            BinanceFeed::stream_trades(ticker, btx).await;
                        });

                        while stream_counter.load(Ordering::SeqCst) == gen {
                            match tokio::time::timeout(Duration::from_secs(2), brx.recv()).await {
                                Ok(Ok(FeedEvent::Tick { tick, .. })) => {
                                    if stream_counter.load(Ordering::SeqCst) != gen {
                                        break;
                                    }
                                    let _ = tx.send(AppAsyncEvent::LiveTick {
                                        request_gen: gen,
                                        price: tick.price.to_f64(),
                                        qty: tick.quantity.to_f64(),
                                        ts_ns: tick.timestamp_ns,
                                    });
                                    repaint.request_repaint();
                                }
                                Ok(Err(_)) => break,
                                _ => {}
                            }
                        }
                        ws_task.abort();
                    }
                    AssetClass::Stock | AssetClass::Etf => {
                        while stream_counter.load(Ordering::SeqCst) == gen {
                            tokio::time::sleep(Duration::from_secs(12)).await;
                            if stream_counter.load(Ordering::SeqCst) != gen {
                                break;
                            }
                            if let Ok(loaded) = router.fetch_candles(&symbol, timeframe, 650).await
                            {
                                let _ = tx.send(AppAsyncEvent::LiveQuoteCandles {
                                    request_gen: gen,
                                    candles: loaded.candles,
                                });
                                repaint.request_repaint();
                            }
                        }
                    }
                }
            });
        });
    }

    fn spawn_watchlist_hydration(&self, ctx: &egui::Context) {
        let items = self.watchlist.clone();
        let router = self.router.clone();
        let tx = self.ev_tx.clone();
        let repaint = ctx.clone();

        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                for item in items {
                    if let Ok(loaded) = router
                        .fetch_candles(&item.symbol, Timeframe::Minutes(15), 140)
                        .await
                    {
                        if loaded.candles.len() >= 2 {
                            let last = loaded.candles[loaded.candles.len() - 1].close.to_f64();
                            let base_idx = loaded.candles.len().saturating_sub(26);
                            let base = loaded.candles[base_idx].open.to_f64();
                            let pct = if base.abs() > 1e-9 {
                                ((last - base) / base) * 100.0
                            } else {
                                0.0
                            };
                            let _ = tx.send(AppAsyncEvent::WatchlistQuote {
                                symbol_key: item.symbol.ticker.to_uppercase(),
                                quote: QuoteSummary {
                                    last_price: last,
                                    change_pct: pct,
                                    candles_15m: loaded.candles,
                                },
                            });
                            repaint.request_repaint();
                        }
                    }
                }
            });
        });
    }

    fn spawn_update_check(&mut self, ctx: &egui::Context) {
        self.update_state = UpdateState::Checking;
        let tx = self.ev_tx.clone();
        let repaint = ctx.clone();
        let cur = env!("CARGO_PKG_VERSION").to_string();

        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let res = rt.block_on(updater::check_for_updates(&cur));
            let _ = tx.send(AppAsyncEvent::UpdateChecked(res));
            repaint.request_repaint();
        });
    }

    fn trigger_update_download(&mut self, ctx: &egui::Context, upd: ReleaseUpdate) {
        if upd.asset_name.is_empty() {
            let _ = webbrowser::open(&upd.html_url);
            return;
        }
        let version = upd.version.clone();
        self.update_state = UpdateState::Downloading {
            version: version.clone(),
        };
        self.status_msg = format!(
            "Downloading & verifying {} ({})...",
            upd.asset_name, version
        );
        let tx = self.ev_tx.clone();
        let repaint = ctx.clone();

        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let result = rt.block_on(updater::download_and_verify_update(&upd));
            let _ = tx.send(AppAsyncEvent::UpdateDownloaded { version, result });
            repaint.request_repaint();
        });
    }

    fn apply_live_tick(&mut self, price: f64, qty: f64, ts_ns: i64) {
        if self.raw_candles.is_empty() || price <= 0.0 {
            return;
        }
        let tf_ns = (Self::timeframe_seconds(self.bus.state().timeframe) as i64) * 1_000_000_000;
        let bucket_ns = (ts_ns / tf_ns) * tf_ns;
        let p = Price::from_f64(price);

        let last_snap = self.raw_candles.last().copied();
        if let Some(prev) = last_snap {
            if bucket_ns > prev.timestamp_ns && ts_ns > prev.timestamp_ns {
                self.raw_candles.push(Candle {
                    timestamp_ns: bucket_ns,
                    open: prev.close,
                    high: p.max(prev.close),
                    low: p.min(prev.close),
                    close: p,
                    volume: Quantity::from_f64(qty),
                });
            } else if let Some(last) = self.raw_candles.last_mut() {
                if p > last.high {
                    last.high = p;
                }
                if p < last.low {
                    last.low = p;
                }
                last.close = p;
                last.volume = Quantity::from_f64(last.volume.to_f64() + qty);
            }
        }
        self.rebuild_derived(false);
    }

    fn displayed_candles(&self) -> &[Candle] {
        if self.replay_active {
            return self.replay_session.visible_candles();
        }
        match self.bus.state().chart_type {
            ChartType::HeikinAshi => &self.ha_candles,
            _ => &self.raw_candles,
        }
    }

    fn preview_drawing_tool(&self) -> Option<DrawingTool> {
        match self.active_tool {
            ActiveTool::TrendLine => Some(DrawingTool::TrendLine {
                extend_left: false,
                extend_right: false,
            }),
            ActiveTool::Rectangle => Some(DrawingTool::Rectangle),
            ActiveTool::FibRetracement => Some(DrawingTool::FibRetracement {
                levels: vec![0.0, 0.236, 0.382, 0.5, 0.618, 0.786, 1.0],
                extend_right: false,
            }),
            _ => None,
        }
    }

    fn handle_canvas_click(&mut self, anchor: AnchorPoint) {
        match self.active_tool {
            ActiveTool::Cursor => {}
            ActiveTool::HorizontalLine => {
                let obj = DrawingObject::new(
                    "User",
                    Actor::Human,
                    DrawingTool::HorizontalLine,
                    vec![anchor],
                    DrawingStyle {
                        stroke_color: "#F59E0B".into(),
                        label: Some(format_price(anchor.price.to_f64())),
                        ..Default::default()
                    },
                );
                let _ = self.bus.dispatch(CommandEnvelope::new(
                    Actor::Human,
                    ChartCommand::DrawObject { object: obj },
                ));
                self.status_msg =
                    format!("Placed level at {}", format_price(anchor.price.to_f64()));
            }
            ActiveTool::LongPosition | ActiveTool::ShortPosition => {
                let is_long = self.active_tool == ActiveTool::LongPosition;
                let entry = anchor.price.to_f64();
                let risk =
                    ((self.camera.max_price - self.camera.min_price) * 0.08).max(entry * 0.005);
                let (sl, tp) = if is_long {
                    (entry - risk, entry + risk * 2.5)
                } else {
                    (entry + risk, entry - risk * 2.5)
                };
                let tool = if is_long {
                    DrawingTool::LongPosition {
                        entry: Price::from_f64(entry),
                        stop_loss: Price::from_f64(sl),
                        take_profit: Price::from_f64(tp),
                        risk_percent: Some(1.0),
                    }
                } else {
                    DrawingTool::ShortPosition {
                        entry: Price::from_f64(entry),
                        stop_loss: Price::from_f64(sl),
                        take_profit: Price::from_f64(tp),
                        risk_percent: Some(1.0),
                    }
                };
                let start_idx = match self
                    .raw_candles
                    .binary_search_by_key(&anchor.timestamp_ns, |c| c.timestamp_ns)
                {
                    Ok(i) => i,
                    Err(i) => i.min(self.raw_candles.len().saturating_sub(1)),
                };
                let end_idx = (start_idx + 24).min(self.raw_candles.len().saturating_sub(1));
                let end_anchor = AnchorPoint {
                    timestamp_ns: self.raw_candles[end_idx].timestamp_ns,
                    price: anchor.price,
                };
                let obj = DrawingObject::new(
                    "User",
                    Actor::Human,
                    tool,
                    vec![anchor, end_anchor],
                    DrawingStyle::default(),
                );
                let _ = self.bus.dispatch(CommandEnvelope::new(
                    Actor::Human,
                    ChartCommand::DrawObject { object: obj },
                ));
                self.active_tool = ActiveTool::Cursor;
                self.status_msg = if is_long {
                    "Placed 2.5R Long Position".into()
                } else {
                    "Placed 2.5R Short Position".into()
                };
            }
            ActiveTool::TrendLine | ActiveTool::Rectangle | ActiveTool::FibRetracement => {
                if let Some(first) = self.pending_anchor.take() {
                    let (tool, label) = match self.active_tool {
                        ActiveTool::TrendLine => (
                            DrawingTool::TrendLine {
                                extend_left: false,
                                extend_right: false,
                            },
                            "Trendline",
                        ),
                        ActiveTool::Rectangle => (DrawingTool::Rectangle, "Liquidity Zone"),
                        ActiveTool::FibRetracement => (
                            DrawingTool::FibRetracement {
                                levels: vec![0.0, 0.236, 0.382, 0.5, 0.618, 0.786, 1.0],
                                extend_right: false,
                            },
                            "Fib Retracement",
                        ),
                        _ => unreachable!(),
                    };
                    let obj = DrawingObject::new(
                        "User",
                        Actor::Human,
                        tool,
                        vec![first, anchor],
                        DrawingStyle {
                            label: Some(label.into()),
                            ..Default::default()
                        },
                    );
                    let _ = self.bus.dispatch(CommandEnvelope::new(
                        Actor::Human,
                        ChartCommand::DrawObject { object: obj },
                    ));
                    self.active_tool = ActiveTool::Cursor;
                    self.status_msg = format!("Placed {label}");
                } else {
                    self.pending_anchor = Some(anchor);
                    self.status_msg =
                        "Move cursor to preview • click second anchor to confirm".into();
                }
            }
        }
    }

    fn apply_copilot_plan(&mut self, plan: CopilotPlan) {
        let count = plan.envelopes.len();
        for env in &plan.envelopes {
            let _ = self.bus.dispatch(env.clone());
        }
        self.status_msg = format!(
            "AI ({}) drew {count} objects • {:?} ({:.0}%)",
            plan.agent_id,
            plan.bias,
            plan.confidence * 100.0
        );
        self.ai_last_plan = Some(plan);
    }

    fn build_provider_config(&self) -> Option<ProviderConfig> {
        let CopilotBackend::Provider(provider) = self.ai_backend else {
            return None;
        };
        let api_key = if self.ai_api_key.trim().is_empty() {
            EnvKeyStore.get_key(provider)
        } else {
            Some(self.ai_api_key.trim().to_string())
        };
        let mut cfg = ProviderConfig::new(provider, api_key);
        if !self.ai_model.trim().is_empty() {
            cfg.model = self.ai_model.trim().to_string();
        }
        if !self.ai_base_url.trim().is_empty() {
            cfg.base_url = Some(self.ai_base_url.trim().to_string());
        }
        Some(cfg)
    }

    fn trigger_copilot(&mut self, ctx: &egui::Context, force_local: bool) {
        if self.ai_busy || self.raw_candles.is_empty() {
            return;
        }
        let range = self.camera.visible_range(self.raw_candles.len());
        let start = range.start.saturating_sub(120);
        let slice = &self.raw_candles[start..range.end];
        let market_ctx = build_market_context(self.bus.state(), slice, 80, None);
        let prompt = self.ai_prompt.clone();

        if force_local || matches!(self.ai_backend, CopilotBackend::LocalOffline) {
            let plan = deterministic_structure_plan(&market_ctx, &prompt);
            self.apply_copilot_plan(plan);
            return;
        }

        let Some(cfg) = self.build_provider_config() else {
            return;
        };
        let provider_name = cfg.provider.display_name().to_string();
        let req = CopilotRequest {
            prompt,
            context: market_ctx,
            provider_config: cfg,
        };
        let tx = self.ev_tx.clone();
        let repaint = ctx.clone();
        self.ai_busy = true;
        self.status_msg = format!("Running {provider_name} Copilot...");

        std::thread::spawn(move || {
            let result = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt.block_on(async move {
                    ChartCopilot::new()
                        .run(&req)
                        .await
                        .map_err(|e| e.to_string())
                }),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(AppAsyncEvent::AiCopilotDone(result));
            repaint.request_repaint();
        });
    }

    fn trigger_council(&mut self, ctx: &egui::Context) {
        if self.ai_busy || self.raw_candles.is_empty() {
            return;
        }
        let vis = self.displayed_candles();
        let slice = &vis[vis.len().saturating_sub(240)..];
        let mctx = build_market_context(self.bus.state(), slice, 80, None);
        let prompt = self.ai_prompt.clone();

        let Some(cfg) = self.build_provider_config() else {
            let verdict = MarketCouncil::deterministic_council(&mctx, &prompt);
            for env in &verdict.envelopes {
                let _ = self.bus.dispatch(env.clone());
            }
            self.status_msg = verdict.executive_summary.clone();
            self.last_council = Some(verdict);
            return;
        };

        self.ai_busy = true;
        self.status_msg = "Convening 4-Specialist Market Council...".into();
        let tx = self.ev_tx.clone();
        let repaint = ctx.clone();

        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                let verdict = rt.block_on(async move {
                    MarketCouncil::new()
                        .convene(&mctx, &prompt, Some(&cfg))
                        .await
                });
                let _ = tx.send(AppAsyncEvent::AiCouncilDone(verdict));
                repaint.request_repaint();
            }
        });
    }

    fn run_market_scanner(&mut self) {
        let mut universe = Vec::new();
        for item in &self.watchlist {
            let key = item.symbol.ticker.to_uppercase();
            if let Some(q) = self.quotes.get(&key) {
                if q.candles_15m.len() >= 35 {
                    universe.push((
                        item.symbol.clone(),
                        Timeframe::Minutes(15),
                        q.candles_15m.clone(),
                    ));
                }
            }
        }
        if universe.is_empty() && self.raw_candles.len() >= 35 {
            universe.push((
                self.bus.state().symbol.clone(),
                self.bus.state().timeframe,
                self.raw_candles.clone(),
            ));
        }
        self.scan_hits = MarketScanner::scan(&universe, self.scan_rule);
        self.status_msg = format!(
            "Scanner ({:?}): {} setups found across {} live instruments",
            self.scan_rule,
            self.scan_hits.len(),
            universe.len()
        );
    }

    fn drain_async_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.ev_rx.try_recv() {
            match ev {
                AppAsyncEvent::ActiveSeriesLoaded {
                    request_gen,
                    timeframe,
                    result,
                } => {
                    if request_gen != self.stream_gen.load(Ordering::SeqCst) {
                        continue;
                    }
                    self.is_loading_series = false;
                    match result {
                        Ok(loaded) => {
                            let bar_count = loaded.candles.len();
                            self.raw_candles = loaded.candles;
                            self.source_label = loaded.source_label;
                            self.is_live_source = loaded.is_live_source;
                            self.replay_session = BarReplaySession::new(
                                self.raw_candles.clone(),
                                (bar_count / 2).max(30),
                                10_000.0,
                                4.0,
                            );
                            self.rebuild_derived(true);
                            self.status_msg = format!(
                                "Live {} ({}) • {} bars loaded via {}",
                                self.bus.state().symbol,
                                timeframe.label(),
                                bar_count,
                                self.source_label
                            );
                        }
                        Err(err) => {
                            let sym = self.bus.state().symbol.clone();
                            let seed = self.seed_price_for(&sym);
                            let step = Self::timeframe_seconds(timeframe);
                            self.raw_candles = generate_synthetic_candles(480, seed, step as i64);
                            self.source_label = "OFFLINE · SIM".into();
                            self.is_live_source = false;
                            self.rebuild_derived(true);
                            self.status_msg =
                                format!("Offline mode for {sym} ({err}) — showing simulated feed");
                        }
                    }
                }
                AppAsyncEvent::LiveTick {
                    request_gen,
                    price,
                    qty,
                    ts_ns,
                } => {
                    if request_gen == self.stream_gen.load(Ordering::SeqCst) && !self.replay_active
                    {
                        self.apply_live_tick(price, qty, ts_ns);
                    }
                }
                AppAsyncEvent::LiveQuoteCandles {
                    request_gen,
                    candles,
                } => {
                    if request_gen == self.stream_gen.load(Ordering::SeqCst)
                        && !self.replay_active
                        && !candles.is_empty()
                    {
                        self.raw_candles = candles;
                        self.rebuild_derived(false);
                    }
                }
                AppAsyncEvent::WatchlistQuote { symbol_key, quote } => {
                    self.quotes.insert(symbol_key, quote);
                }
                AppAsyncEvent::AiCopilotDone(res) => {
                    self.ai_busy = false;
                    match res {
                        Ok(plan) => self.apply_copilot_plan(plan),
                        Err(e) => self.status_msg = format!("AI Copilot error: {e}"),
                    }
                }
                AppAsyncEvent::AiCouncilDone(verdict) => {
                    self.ai_busy = false;
                    for env in &verdict.envelopes {
                        let _ = self.bus.dispatch(env.clone());
                    }
                    self.status_msg = verdict.executive_summary.clone();
                    self.last_council = Some(verdict);
                }
                AppAsyncEvent::UpdateChecked(res) => match res {
                    Ok(Some(upd)) => {
                        self.status_msg = format!(
                            "Candel {} is available — click Update in the top bar to install",
                            upd.version
                        );
                        self.update_state = UpdateState::Available(upd);
                    }
                    Ok(None) => {
                        self.update_state =
                            UpdateState::UpToDate(format!("v{}", env!("CARGO_PKG_VERSION")));
                    }
                    Err(e) => {
                        self.update_state = UpdateState::Error(e);
                    }
                },
                AppAsyncEvent::UpdateDownloaded { version, result } => match result {
                    Ok(path) => match updater::apply_downloaded_installer(&path) {
                        Ok(should_quit) => {
                            self.update_state = UpdateState::ReadyToRestart {
                                version: version.clone(),
                                installer_path: path,
                            };
                            self.status_msg =
                                format!("Verified SHA-256 & launched Candel {version} installer");
                            if should_quit {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        Err(e) => {
                            self.status_msg = format!("Updater launch error: {e}");
                            self.update_state = UpdateState::Error(e);
                        }
                    },
                    Err(e) => {
                        self.status_msg = format!("Update verification/download error: {e}");
                        self.update_state = UpdateState::Error(e);
                    }
                },
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();

        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.symbol_modal_open = !self.symbol_modal_open;
            if self.symbol_modal_open {
                self.symbol_modal_query.clear();
                self.symbol_modal_just_opened = true;
            }
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.symbol_modal_open {
                self.symbol_modal_open = false;
            } else {
                self.active_tool = ActiveTool::Cursor;
                self.pending_anchor = None;
            }
        }

        if !wants_kb {
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
                let _ = self.bus.undo();
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Y)) {
                let _ = self.bus.redo();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Slash)) {
                self.symbol_modal_open = true;
                self.symbol_modal_query.clear();
                self.symbol_modal_just_opened = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::T)) {
                self.active_tool = ActiveTool::TrendLine;
                self.pending_anchor = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::H)) {
                self.active_tool = ActiveTool::HorizontalLine;
                self.pending_anchor = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::R)) {
                self.active_tool = ActiveTool::Rectangle;
                self.pending_anchor = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                self.active_tool = ActiveTool::FibRetracement;
                self.pending_anchor = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::L)) {
                self.active_tool = ActiveTool::LongPosition;
                self.pending_anchor = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::S)) {
                self.active_tool = ActiveTool::ShortPosition;
                self.pending_anchor = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::M)) {
                self.magnet_mode = !self.magnet_mode;
            }
        }
    }

    fn render_top_header(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        egui::TopBottomPanel::top("candel_top_header")
            .exact_height(48.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .inner_margin(egui::Margin::symmetric(12.0_f32, 8.0_f32)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    // 1. Sculptural Candel Brand Mark + Wordmark
                    let (logo_rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 20.0), egui::Sense::hover());
                    paint_brand_mark(ui.painter(), logo_rect, pal.ink_primary, pal.indigo_bright);
                    ui.label(
                        RichText::new("Candel")
                            .font(font_semibold(15.5))
                            .color(pal.ink_primary),
                    );
                    ui.add_space(6.0);

                    // 2. Active Symbol Spotlight Trigger Pill (`Ctrl+K`)
                    let sym = self.bus.state().symbol.clone();
                    let class = classify_symbol(&sym);
                    let last_close = self
                        .raw_candles
                        .last()
                        .map(|c| c.close.to_f64())
                        .unwrap_or(0.0);
                    let pct = self
                        .quotes
                        .get(&sym.ticker.to_uppercase())
                        .map(|q| q.change_pct)
                        .unwrap_or(0.0);

                    dock_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let sym_btn = seg_button(
                                ui,
                                &pal,
                                &format!("{}  ·  {}", sym.ticker, class.badge()),
                                true,
                                false,
                            );
                            if sym_btn
                                .on_hover_text("Search Stocks, ETFs & Crypto (Ctrl+K or /)")
                                .clicked()
                            {
                                self.symbol_modal_open = true;
                                self.symbol_modal_query.clear();
                                self.symbol_modal_just_opened = true;
                            }

                            ui.label(
                                RichText::new(format_price(last_close))
                                    .font(font_mono(12.0))
                                    .color(pal.ink_primary),
                            );
                            let chg_col = if pct >= 0.0 { pal.bull } else { pal.bear };
                            ui.label(
                                RichText::new(format!("{pct:+.2}% "))
                                    .font(font_mono(11.0))
                                    .color(chg_col),
                            );
                        });
                    });

                    ui.add_space(4.0);

                    // 3. Timeframe Segmented Dock
                    let active_tf = self.bus.state().timeframe;
                    let mut next_tf = None;
                    dock_frame(&pal).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (tf, lbl) in [
                            (Timeframe::Minutes(1), "1m"),
                            (Timeframe::Minutes(5), "5m"),
                            (Timeframe::Minutes(15), "15m"),
                            (Timeframe::Hours(1), "1H"),
                            (Timeframe::Hours(4), "4H"),
                            (Timeframe::Days(1), "1D"),
                            (Timeframe::Weeks(1), "1W"),
                        ] {
                            if seg_button(ui, &pal, lbl, active_tf == tf, true).clicked() {
                                next_tf = Some(tf);
                            }
                        }
                    });
                    if let Some(tf) = next_tf {
                        self.select_timeframe(ctx, tf);
                    }

                    ui.add_space(4.0);

                    // 4. Chart Type Segmented Dock
                    let cur_ct = self.bus.state().chart_type;
                    let mut next_ct = None;
                    dock_frame(&pal).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (ct, lbl) in [
                            (ChartType::Candles, "Candles"),
                            (ChartType::HollowCandles, "Hollow"),
                            (ChartType::HeikinAshi, "Heikin"),
                            (ChartType::Area, "Area"),
                            (ChartType::Line, "Line"),
                        ] {
                            if seg_button(ui, &pal, lbl, cur_ct == ct, false).clicked() {
                                next_ct = Some(ct);
                            }
                        }
                    });
                    if let Some(ct) = next_ct {
                        let _ = self.bus.dispatch(CommandEnvelope::new(
                            Actor::Human,
                            ChartCommand::SetChartType { chart_type: ct },
                        ));
                    }



                    // Right-aligned controls
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            &pal,
                            IconKind::Sidebar,
                            self.show_right_panel,
                            "Toggle Workspace Panel",
                            30.0,
                        )
                        .clicked()
                        {
                            self.show_right_panel = !self.show_right_panel;
                        }

                        let theme_icon = match self.theme_mode {
                            ThemeMode::Dark => IconKind::Sun,
                            ThemeMode::Light => IconKind::Moon,
                        };
                        if icon_button(
                            ui,
                            &pal,
                            theme_icon,
                            false,
                            "Switch Dark / Light Theme",
                            30.0,
                        )
                        .clicked()
                        {
                            self.theme_mode = match self.theme_mode {
                                ThemeMode::Dark => ThemeMode::Light,
                                ThemeMode::Light => ThemeMode::Dark,
                            };
                            self.palette = CandelPalette::for_mode(self.theme_mode);
                            self.palette.apply(ctx);
                        }

                        // Native Auto-Updater Pill
                        match self.update_state.clone() {
                            UpdateState::Available(upd) => {
                                let mb = (upd.asset_size_bytes as f64) / (1024.0 * 1024.0);
                                let tip = format!(
                                    "Download {} ({:.1} MB), verify SHA-256 & launch native installer",
                                    upd.asset_name, mb
                                );
                                let lbl = format!("Update {}", upd.version);
                                if icon_button(ui, &pal, IconKind::Download, true, &tip, 30.0)
                                    .clicked()
                                    || pill_action_button(ui, &pal, &lbl, true, true)
                                        .on_hover_text(&tip)
                                        .clicked()
                                {
                                    self.trigger_update_download(ctx, upd);
                                }
                            }
                            UpdateState::Downloading { version } => {
                                pill_action_button(
                                    ui,
                                    &pal,
                                    &format!("Updating {version}..."),
                                    false,
                                    false,
                                );
                            }
                            UpdateState::ReadyToRestart {
                                version,
                                installer_path,
                            } => {
                                if pill_action_button(
                                    ui,
                                    &pal,
                                    &format!("Run {version} Setup"),
                                    true,
                                    true,
                                )
                                .clicked()
                                {
                                    let _ = updater::apply_downloaded_installer(&installer_path);
                                }
                            }
                            other => {
                                let tip = match other {
                                    UpdateState::UpToDate(v) => format!("Up to date ({v}) — click to re-check"),
                                    UpdateState::Error(e) => format!("Update check note: {e} — click to retry"),
                                    UpdateState::Checking => "Checking GitHub Releases...".into(),
                                    _ => "Click to check GitHub Releases for updates".into(),
                                };
                                let ver_lbl = format!("v{}", env!("CARGO_PKG_VERSION"));
                                if pill_action_button(ui, &pal, &ver_lbl, false, true)
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    self.spawn_update_check(ctx);
                                }
                            }
                        }

                        if icon_button(ui, &pal, IconKind::Redo, false, "Redo (Ctrl+Y)", 30.0)
                            .clicked()
                        {
                            let _ = self.bus.redo();
                        }
                        if icon_button(ui, &pal, IconKind::Undo, false, "Undo (Ctrl+Z)", 30.0)
                            .clicked()
                        {
                            let _ = self.bus.undo();
                        }

                        if pill_action_button(ui, &pal, "AI Structure", true, !self.ai_busy)
                            .on_hover_text("Draw instant market structure, liquidity & 2.5R setup")
                            .clicked()
                        {
                            self.trigger_copilot(ctx, true);
                        }
                    });
                });

                // Subtle bottom hairline border
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(r.left() - 12.0, r.bottom() + 8.0),
                        egui::pos2(r.right() + 12.0, r.bottom() + 8.0),
                    ],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
            });
    }

    fn render_left_icon_rail(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        egui::SidePanel::left("candel_icon_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::symmetric(7.0_f32, 10.0_f32)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;

                    if icon_button(
                        ui,
                        &pal,
                        IconKind::Search,
                        self.symbol_modal_open,
                        "Symbol Search — Stocks & Crypto (Ctrl+K)",
                        34.0,
                    )
                    .clicked()
                    {
                        self.symbol_modal_open = !self.symbol_modal_open;
                        if self.symbol_modal_open {
                            self.symbol_modal_just_opened = true;
                        }
                    }

                    ui.add_space(4.0);

                    let tools = [
                        (ActiveTool::Cursor, IconKind::Crosshair, "Crosshair (Esc)"),
                        (ActiveTool::TrendLine, IconKind::TrendLine, "Trendline (T)"),
                        (
                            ActiveTool::HorizontalLine,
                            IconKind::HorizontalLine,
                            "Horizontal Level (H)",
                        ),
                        (
                            ActiveTool::Rectangle,
                            IconKind::ZoneBox,
                            "Supply / Demand Zone (R)",
                        ),
                        (
                            ActiveTool::FibRetracement,
                            IconKind::Fibonacci,
                            "Fibonacci Retracement (F)",
                        ),
                        (
                            ActiveTool::LongPosition,
                            IconKind::LongRr,
                            "Long Position 2.5R (L)",
                        ),
                        (
                            ActiveTool::ShortPosition,
                            IconKind::ShortRr,
                            "Short Position 2.5R (S)",
                        ),
                    ];
                    for (tool, icon, tip) in tools {
                        if icon_button(ui, &pal, icon, self.active_tool == tool, tip, 34.0)
                            .clicked()
                        {
                            self.active_tool = tool;
                            self.pending_anchor = None;
                        }
                    }

                    ui.add_space(6.0);
                    let sep_w = 22.0;
                    let (sr, _) =
                        ui.allocate_exact_size(egui::vec2(sep_w, 2.0), egui::Sense::hover());
                    ui.painter().line_segment(
                        [
                            egui::pos2(sr.left(), sr.center().y),
                            egui::pos2(sr.right(), sr.center().y),
                        ],
                        Stroke::new(1.0_f32, pal.border_subtle),
                    );
                    ui.add_space(6.0);

                    if icon_button(
                        ui,
                        &pal,
                        IconKind::Magnet,
                        self.magnet_mode,
                        "OHLC Magnet Snap (M)",
                        34.0,
                    )
                    .clicked()
                    {
                        self.magnet_mode = !self.magnet_mode;
                    }

                    if icon_button(
                        ui,
                        &pal,
                        IconKind::SparklesAi,
                        self.show_ai_layers,
                        "Toggle AI Drawing Layers",
                        34.0,
                    )
                    .clicked()
                    {
                        self.show_ai_layers = !self.show_ai_layers;
                    }

                    if icon_button(ui, &pal, IconKind::Trash, false, "Clear All Drawings", 34.0)
                        .clicked()
                    {
                        let ids: Vec<_> = self.bus.state().drawings.keys().copied().collect();
                        for id in ids {
                            let _ = self.bus.dispatch(CommandEnvelope::new(
                                Actor::Human,
                                ChartCommand::DeleteObject { id },
                            ));
                        }
                        self.status_msg = "Cleared chart drawings".into();
                    }
                });
            });
    }

    fn render_right_workspace(&mut self, ctx: &egui::Context) {
        if !self.show_right_panel {
            return;
        }
        let pal = self.palette;
        egui::SidePanel::right("candel_right_workspace")
            .exact_width(344.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::same(12.0_f32)),
            )
            .show(ctx, |ui| {
                // 4-tab squircle dock
                dock_frame(&pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if seg_button(
                            ui,
                            &pal,
                            "Markets",
                            self.workspace_tab == WorkspaceTab::Markets,
                            false,
                        )
                        .clicked()
                        {
                            self.workspace_tab = WorkspaceTab::Markets;
                        }
                        if seg_button(
                            ui,
                            &pal,
                            "AI Council",
                            self.workspace_tab == WorkspaceTab::Ai,
                            false,
                        )
                        .clicked()
                        {
                            self.workspace_tab = WorkspaceTab::Ai;
                        }
                        if seg_button(
                            ui,
                            &pal,
                            "Strategy",
                            self.workspace_tab == WorkspaceTab::Strategy,
                            false,
                        )
                        .clicked()
                        {
                            self.workspace_tab = WorkspaceTab::Strategy;
                        }
                        let obj_cnt = self.bus.state().drawings.len();
                        let layers_lbl = if obj_cnt > 0 {
                            format!("Layers ({obj_cnt})")
                        } else {
                            "Layers".into()
                        };
                        if seg_button(
                            ui,
                            &pal,
                            &layers_lbl,
                            self.workspace_tab == WorkspaceTab::Layers,
                            false,
                        )
                        .clicked()
                        {
                            self.workspace_tab = WorkspaceTab::Layers;
                        }
                    });
                });

                ui.add_space(8.0);

                match self.workspace_tab {
                    WorkspaceTab::Markets => self.render_markets_tab(ctx, ui),
                    WorkspaceTab::Ai => self.render_ai_tab(ctx, ui),
                    WorkspaceTab::Strategy => self.render_strategy_tab(ui),
                    WorkspaceTab::Layers => self.render_layers_tab(ui),
                }
            });
    }

    fn render_markets_tab(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let pal = self.palette;
        dock_frame(&pal).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (flt, lbl) in [
                    (MarketFilter::All, "All"),
                    (MarketFilter::Stocks, "Stocks"),
                    (MarketFilter::Etfs, "ETFs"),
                    (MarketFilter::Crypto, "Crypto"),
                ] {
                    if seg_button(ui, &pal, lbl, self.market_filter == flt, false).clicked() {
                        self.market_filter = flt;
                    }
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.watchlist_search)
                    .margin(egui::Margin::symmetric(8.0_f32, 6.0_f32))
                    .hint_text("Filter or type ticker (ASML, SPY)...")
                    .desired_width(ui.available_width() - 56.0),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (pill_action_button(
                ui,
                &pal,
                "Go",
                false,
                !self.watchlist_search.trim().is_empty(),
            )
            .clicked()
                || enter)
                && !self.watchlist_search.trim().is_empty()
            {
                if let Some(sym) = parse_user_symbol(&self.watchlist_search) {
                    self.watchlist_search.clear();
                    self.select_symbol(ctx, sym);
                }
            }
        });

        ui.add_space(4.0);
        let q_up = self.watchlist_search.trim().to_uppercase();
        let active_ticker = self.bus.state().symbol.ticker.clone();
        let mut clicked_symbol: Option<Symbol> = None;

        egui::ScrollArea::vertical()
            .id_salt("watchlist_scroll")
            .max_height(ui.available_height() - 185.0)
            .show(ui, |ui| {
                for item in &self.watchlist {
                    let pass_filter = match self.market_filter {
                        MarketFilter::All => true,
                        MarketFilter::Stocks => item.asset_class == AssetClass::Stock,
                        MarketFilter::Etfs => item.asset_class == AssetClass::Etf,
                        MarketFilter::Crypto => item.asset_class == AssetClass::Crypto,
                    };
                    if !pass_filter {
                        continue;
                    }
                    if !q_up.is_empty()
                        && !item.symbol.ticker.to_uppercase().contains(&q_up)
                        && !item.name.to_uppercase().contains(&q_up)
                    {
                        continue;
                    }

                    let is_active = item.symbol.ticker.eq_ignore_ascii_case(&active_ticker);
                    let quote = self.quotes.get(&item.symbol.ticker.to_uppercase());
                    let price_val = quote.map(|q| q.last_price).unwrap_or(item.seed_price);
                    let pct_val = quote.map(|q| q.change_pct).unwrap_or(0.0);

                    let row_h = 44.0;
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), row_h),
                        egui::Sense::click(),
                    );
                    if resp.clicked() {
                        clicked_symbol = Some(item.symbol.clone());
                    }

                    if ui.is_rect_visible(rect) {
                        let fill = if is_active {
                            pal.indigo_soft
                        } else if resp.hovered() {
                            pal.bg_hover
                        } else {
                            pal.bg_card
                        };
                        let border = if is_active {
                            pal.indigo_bright
                        } else {
                            pal.border_subtle
                        };
                        ui.painter().rect_filled(rect, 8.0, fill);
                        ui.painter()
                            .rect_stroke(rect, 8.0, Stroke::new(1.0_f32, border));

                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.top() + 7.0),
                            egui::Align2::LEFT_TOP,
                            &item.symbol.ticker,
                            font_semibold(12.5),
                            pal.ink_primary,
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.bottom() - 7.0),
                            egui::Align2::LEFT_BOTTOM,
                            format!("{} · {}", item.asset_class.badge(), item.name),
                            font_regular(10.5),
                            if is_active {
                                pal.ink_primary
                            } else {
                                pal.ink_muted
                            },
                        );

                        ui.painter().text(
                            egui::pos2(rect.right() - 10.0, rect.top() + 7.0),
                            egui::Align2::RIGHT_TOP,
                            format_price(price_val),
                            font_mono(12.0),
                            pal.ink_primary,
                        );
                        let p_col = if quote.is_none() {
                            pal.ink_muted
                        } else if pct_val >= 0.0 {
                            pal.bull
                        } else {
                            pal.bear
                        };
                        let p_txt = if quote.is_some() {
                            format!("{pct_val:+.2}%")
                        } else {
                            "...".into()
                        };
                        ui.painter().text(
                            egui::pos2(rect.right() - 10.0, rect.bottom() - 7.0),
                            egui::Align2::RIGHT_BOTTOM,
                            p_txt,
                            font_mono(10.5),
                            p_col,
                        );
                    }
                    ui.add_space(4.0);
                }
            });

        // Market Scanner Card at bottom of Markets tab
        ui.add_space(6.0);
        card_frame(&pal).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Market Scanner")
                        .font(font_semibold(12.5))
                        .color(pal.ink_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_action_button(ui, &pal, "Scan Live", true, true).clicked() {
                        self.run_market_scanner();
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                for (rule, lbl) in [
                    (ScanRule::Breakout, "Breakout"),
                    (ScanRule::SqueezeExpansion, "Squeeze"),
                    (ScanRule::TrendPullback, "Pullback"),
                    (ScanRule::OversoldReversal, "Oversold"),
                    (ScanRule::HighMomentum, "Momentum"),
                ] {
                    if seg_button(ui, &pal, lbl, self.scan_rule == rule, false).clicked() {
                        self.scan_rule = rule;
                        self.run_market_scanner();
                    }
                }
            });
            if !self.scan_hits.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("scanner_hits_scroll")
                    .max_height(82.0)
                    .show(ui, |ui| {
                        for hit in self.scan_hits.clone() {
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(format!("{} — {}", hit.symbol, hit.reason))
                                        .font(font_regular(11.0)),
                                )
                                .clicked()
                            {
                                if let Some(sym) = parse_user_symbol(&hit.symbol) {
                                    clicked_symbol = Some(sym);
                                }
                            }
                        }
                    });
            } else {
                ui.label(muted_text(
                    &pal,
                    "Scan Stocks & Crypto for live technical setups.",
                    11.0,
                ));
            }
        });

        if let Some(sym) = clicked_symbol {
            self.select_symbol(ctx, sym);
        }
    }

    fn render_ai_tab(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let pal = self.palette;
        egui::ScrollArea::vertical()
            .id_salt("ai_tab_scroll")
            .show(ui, |ui| {
                card_frame(&pal).show(ui, |ui| {
                    ui.label(
                        RichText::new("Engine (BYOK or Offline)")
                            .font(font_semibold(12.0))
                            .color(pal.ink_primary),
                    );
                    ui.add_space(3.0);
                    let prev = self.ai_backend;
                    ui.horizontal_wrapped(|ui| {
                        for backend in [
                            CopilotBackend::LocalOffline,
                            CopilotBackend::Provider(AiProvider::OpenAi),
                            CopilotBackend::Provider(AiProvider::Anthropic),
                            CopilotBackend::Provider(AiProvider::Gemini),
                            CopilotBackend::Provider(AiProvider::Ollama),
                        ] {
                            if seg_button(
                                ui,
                                &pal,
                                backend.short_label(),
                                self.ai_backend == backend,
                                false,
                            )
                            .clicked()
                            {
                                self.ai_backend = backend;
                            }
                        }
                    });
                    if prev != self.ai_backend {
                        if let CopilotBackend::Provider(p) = self.ai_backend {
                            self.ai_model = p.default_model().into();
                        }
                    }

                    if let CopilotBackend::Provider(p) = self.ai_backend {
                        ui.add_space(6.0);
                        ui.label(muted_text(&pal, "Model", 11.0));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ai_model)
                                .desired_width(f32::INFINITY),
                        );
                        if p.requires_api_key() {
                            ui.label(muted_text(&pal, "API Key (stored locally in session)", 11.0));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai_api_key)
                                    .password(true)
                                    .hint_text("sk-... or leave empty for env var")
                                    .desired_width(f32::INFINITY),
                            );
                        } else {
                            ui.label(muted_text(&pal, "Ollama Endpoint", 11.0));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai_base_url)
                                    .hint_text("http://127.0.0.1:11434")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                    }
                });

                ui.add_space(6.0);

                card_frame(&pal).show(ui, |ui| {
                    ui.label(
                        RichText::new("Chart Directive")
                            .font(font_semibold(12.0))
                            .color(pal.ink_primary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (chip, full) in [
                            (
                                "Liquidity & Fibs",
                                "Mark swing high/low Fib retracement and liquidity demand/supply zones",
                            ),
                            (
                                "2.5R Setup",
                                "Build an ATR-calibrated 2.5R trade plan with invalidation level",
                            ),
                            (
                                "Key S/R",
                                "Plot major institutional horizontal support and resistance levels",
                            ),
                        ] {
                            if seg_button(ui, &pal, chip, false, false).clicked() {
                                self.ai_prompt = full.into();
                            }
                        }
                    });
                    ui.add(
                        egui::TextEdit::multiline(&mut self.ai_prompt)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let lbl = if self.ai_busy {
                            "Running..."
                        } else {
                            "Run Copilot"
                        };
                        if pill_action_button(ui, &pal, lbl, true, !self.ai_busy).clicked() {
                            self.trigger_copilot(ctx, false);
                        }
                        if pill_action_button(ui, &pal, "Convene Council", false, !self.ai_busy)
                            .clicked()
                        {
                            self.trigger_council(ctx);
                        }
                        if pill_action_button(ui, &pal, "Clear AI", false, true).clicked() {
                            for layer in ["AI: Structure", "AI: Liquidity", "AI: Scenarios"] {
                                let _ = self.bus.dispatch(CommandEnvelope::new(
                                    Actor::Human,
                                    ChartCommand::DeleteLayer {
                                        layer_id: layer.into(),
                                    },
                                ));
                            }
                        }
                    });
                });

                if let Some(plan) = &self.ai_last_plan {
                    ui.add_space(6.0);
                    card_frame(&pal).show(ui, |ui| {
                        let (btxt, bcol) = match plan.bias {
                            MarketBias::Bullish => ("BULLISH", pal.bull),
                            MarketBias::Bearish => ("BEARISH", pal.bear),
                            MarketBias::Neutral => ("NEUTRAL", pal.ink_secondary),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(btxt).font(font_semibold(12.0)).color(bcol));
                            ui.label(muted_text(
                                &pal,
                                format!(
                                    "• {:.0}% confidence • {} objects drawn",
                                    plan.confidence * 100.0,
                                    plan.envelopes.len()
                                ),
                                11.0,
                            ));
                        });
                        ui.label(
                            RichText::new(&plan.summary)
                                .font(font_regular(12.0))
                                .color(pal.ink_secondary),
                        );
                    });
                }

                if let Some(verdict) = &self.last_council {
                    ui.add_space(6.0);
                    card_frame(&pal).show(ui, |ui| {
                        ui.label(
                            RichText::new("4-Specialist Market Council")
                                .font(font_semibold(12.5))
                                .color(pal.ink_primary),
                        );
                        ui.label(
                            RichText::new(&verdict.executive_summary)
                                .font(font_regular(11.5))
                                .color(pal.ink_secondary),
                        );
                        ui.add_space(4.0);
                        for sp in &verdict.specialists {
                            let col = match sp.bias {
                                MarketBias::Bullish => pal.bull,
                                MarketBias::Bearish => pal.bear,
                                MarketBias::Neutral => pal.ink_muted,
                            };
                            egui::Frame::none()
                                .fill(pal.bg_dock)
                                .rounding(egui::Rounding::same(7.0_f32))
                                .inner_margin(egui::Margin::same(8.0_f32))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&sp.title)
                                                .font(font_semibold(11.5))
                                                .color(pal.ink_primary),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{:?} {:.0}%",
                                                        sp.bias,
                                                        sp.confidence * 100.0
                                                    ))
                                                    .font(font_mono(10.5))
                                                    .color(col),
                                                );
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(&sp.thesis)
                                            .font(font_regular(11.0))
                                            .color(pal.ink_secondary),
                                    );
                                });
                            ui.add_space(4.0);
                        }
                    });
                }
            });
    }

    fn render_strategy_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette;
        egui::ScrollArea::vertical()
            .id_salt("strategy_tab_scroll")
            .show(ui, |ui| {
                card_frame(&pal).show(ui, |ui| {
                    ui.label(
                        RichText::new("Candel Script (Fuel-Metered Sandbox)")
                            .font(font_semibold(12.0))
                            .color(pal.ink_primary),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut self.script_source)
                            .code_editor()
                            .desired_rows(8)
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if pill_action_button(ui, &pal, "Run Backtest", true, true).clicked() {
                            let len = self.raw_candles.len();
                            let slice = &self.raw_candles[len.saturating_sub(500)..];
                            match BacktestEngine::run_script(
                                slice,
                                &self.script_source,
                                SandboxLimits::default(),
                                &BacktestConfig::default(),
                            ) {
                                Ok(rep) => {
                                    self.status_msg = format!(
                                        "Backtest on {}: {:+.2}% ({} trades, Sharpe {:.2})",
                                        self.bus.state().symbol.ticker,
                                        rep.metrics.total_return_pct,
                                        rep.metrics.total_trades,
                                        rep.metrics.sharpe_ratio
                                    );
                                    self.script_error = None;
                                    self.last_backtest = Some(rep);
                                }
                                Err(e) => self.script_error = Some(e.to_string()),
                            }
                        }
                        if pill_action_button(ui, &pal, "Auto-Evolve (70/30)", false, true)
                            .clicked()
                        {
                            let len = self.raw_candles.len();
                            let slice = &self.raw_candles[len.saturating_sub(600)..];
                            let lab = StrategyLab::evolve(slice, &StrategyLabConfig::default());
                            if let Some(w) = &lab.winner {
                                self.script_source = w.source.clone();
                                if let Ok(rep) = BacktestEngine::run_script(
                                    slice,
                                    &self.script_source,
                                    SandboxLimits::default(),
                                    &BacktestConfig::default(),
                                ) {
                                    self.last_backtest = Some(rep);
                                }
                                self.status_msg = format!(
                                    "Evolved winner: {} (OOS {:+.2}%, Sharpe {:.2})",
                                    w.name,
                                    w.out_of_sample.total_return_pct,
                                    w.out_of_sample.sharpe_ratio
                                );
                            }
                            self.last_lab = Some(lab);
                        }
                    });
                    if let Some(err) = &self.script_error {
                        ui.colored_label(pal.bear, err);
                    }
                    if let Some(lab) = &self.last_lab {
                        if let Some(w) = &lab.winner {
                            ui.label(
                                RichText::new(format!(
                                    "Walk-Forward Winner: {} • OOS {:+.2}% • WF {:.2}",
                                    w.name, w.out_of_sample.total_return_pct, w.walk_forward_ratio
                                ))
                                .font(font_mono(10.5))
                                .color(if w.passed_walk_forward {
                                    pal.bull
                                } else {
                                    pal.amber
                                }),
                            );
                        }
                    }
                });

                if let Some(report) = &self.last_backtest {
                    let m = &report.metrics;
                    let mc = &report.monte_carlo;
                    ui.add_space(6.0);
                    card_frame(&pal).show(ui, |ui| {
                        ui.label(
                            RichText::new("Deterministic Tear Sheet (500 Monte Carlo)")
                                .font(font_semibold(12.0))
                                .color(pal.ink_primary),
                        );
                        ui.columns(2, |cols| {
                            let ret_col = if m.total_return_pct >= 0.0 {
                                pal.bull
                            } else {
                                pal.bear
                            };
                            cols[0].label(muted_text(&pal, "Net Return", 10.5));
                            cols[0].label(
                                RichText::new(format!("{:+.2}%", m.total_return_pct))
                                    .font(font_mono(14.0))
                                    .color(ret_col),
                            );
                            cols[0].add_space(4.0);
                            cols[0].label(muted_text(&pal, "Win Rate / Trades", 10.5));
                            cols[0].label(
                                RichText::new(format!(
                                    "{:.1}% ({})",
                                    m.win_rate_pct, m.total_trades
                                ))
                                .font(font_mono(12.5))
                                .color(pal.ink_primary),
                            );

                            cols[1].label(muted_text(&pal, "Sharpe / Sortino", 10.5));
                            cols[1].label(
                                RichText::new(format!(
                                    "{:.2} / {:.2}",
                                    m.sharpe_ratio, m.sortino_ratio
                                ))
                                .font(font_mono(14.0))
                                .color(pal.ink_primary),
                            );
                            cols[1].add_space(4.0);
                            cols[1].label(muted_text(&pal, "Max Drawdown", 10.5));
                            cols[1].label(
                                RichText::new(format!("-{:.2}%", m.max_drawdown_pct.abs()))
                                    .font(font_mono(12.5))
                                    .color(pal.bear),
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "MC P5 / P50 / P95:  ${:.0}  /  ${:.0}  /  ${:.0}",
                                mc.p5_final_equity, mc.p50_final_equity, mc.p95_final_equity
                            ))
                            .font(font_mono(10.5))
                            .color(pal.ink_secondary),
                        );
                    });
                }

                ui.add_space(6.0);
                card_frame(&pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Zero-Lookahead Bar Replay")
                                .font(font_semibold(12.0))
                                .color(pal.ink_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if indicator_chip(
                                ui,
                                &pal,
                                if self.replay_active {
                                    "Live Replay"
                                } else {
                                    "Off"
                                },
                                &mut self.replay_active,
                                pal.indigo_bright,
                            ) && self.replay_active
                            {
                                let vis = self.replay_session.visible_candles();
                                self.camera.left_bar = vis.len().saturating_sub(80) as f64;
                                self.camera.visible_bars = 80.0;
                                self.camera.auto_fit_y(vis);
                            }
                        });
                    });

                    let snap = self.replay_session.snapshot();
                    ui.label(
                        RichText::new(format!(
                            "Bar {}/{}  •  Equity ${:.2} ({:+.2})",
                            snap.cursor + 1,
                            snap.total_bars,
                            snap.equity,
                            snap.unrealized_pnl
                        ))
                        .font(font_mono(11.0))
                        .color(pal.ink_secondary),
                    );
                    ui.horizontal(|ui| {
                        if pill_action_button(ui, &pal, "+1 Bar", false, true).clicked() {
                            self.replay_session.step_forward(1);
                            if self.replay_active {
                                let vis = self.replay_session.visible_candles();
                                self.camera.left_bar = vis.len().saturating_sub(80) as f64;
                                self.camera.auto_fit_y(vis);
                            }
                        }
                        if pill_action_button(ui, &pal, "+5 Bars", false, true).clicked() {
                            self.replay_session.step_forward(5);
                            if self.replay_active {
                                let vis = self.replay_session.visible_candles();
                                self.camera.left_bar = vis.len().saturating_sub(80) as f64;
                                self.camera.auto_fit_y(vis);
                            }
                        }
                        if pill_action_button(ui, &pal, "Reset", false, true).clicked() {
                            self.replay_session.reset(120);
                        }
                    });
                    ui.horizontal(|ui| {
                        if pill_action_button(ui, &pal, "Buy Long", false, true).clicked() {
                            self.replay_session.open_market(PositionSide::Long, 0.5);
                        }
                        if pill_action_button(ui, &pal, "Sell Short", false, true).clicked() {
                            self.replay_session.open_market(PositionSide::Short, 0.5);
                        }
                        if pill_action_button(ui, &pal, "Flatten", false, true).clicked() {
                            self.replay_session.close_position();
                        }
                    });
                });
            });
    }

    fn render_layers_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette;
        let objects: Vec<DrawingObject> = self.bus.state().drawings.values().cloned().collect();
        if objects.is_empty() {
            card_frame(&pal).show(ui, |ui| {
                ui.label(muted_text(
                    &pal,
                    "No chart objects yet. Use the left icon rail or click AI Structure to plot levels.",
                    12.0,
                ));
            });
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("layers_scroll")
            .show(ui, |ui| {
                for obj in objects {
                    let is_ai = matches!(obj.author, Actor::Ai { .. });
                    let badge_col = if is_ai { pal.indigo_bright } else { pal.amber };
                    let badge_txt = if is_ai { "AI" } else { "USER" };
                    let title = obj
                        .style
                        .label
                        .clone()
                        .unwrap_or_else(|| format!("{:?}", obj.tool));

                    card_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(badge_txt)
                                    .font(font_mono(10.5))
                                    .color(badge_col),
                            );
                            ui.label(
                                RichText::new(title)
                                    .font(font_semibold(12.0))
                                    .color(pal.ink_primary),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(muted_text(&pal, format!("Layer: {}", obj.layer_id), 10.5));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if pill_action_button(ui, &pal, "Delete", false, true).clicked()
                                    {
                                        let _ = self.bus.dispatch(CommandEnvelope::new(
                                            Actor::Human,
                                            ChartCommand::DeleteObject { id: obj.id },
                                        ));
                                    }
                                    if is_ai
                                        && pill_action_button(ui, &pal, "Keep", false, true)
                                            .clicked()
                                    {
                                        let _ = self.bus.dispatch(CommandEnvelope::new(
                                            Actor::Human,
                                            ChartCommand::PromoteAiObjectToHuman { id: obj.id },
                                        ));
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(4.0);
                }
            });
    }

    fn render_symbol_spotlight_modal(&mut self, ctx: &egui::Context) {
        if !self.symbol_modal_open {
            return;
        }
        let pal = self.palette;
        let mut chosen: Option<Symbol> = None;
        let mut close_modal = false;

        egui::Window::new("Symbol Spotlight")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 74.0))
            .fixed_size(egui::vec2(480.0, 390.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .stroke(Stroke::new(1.0_f32, pal.border_strong))
                    .rounding(egui::Rounding::same(14.0_f32))
                    .inner_margin(egui::Margin::same(14.0_f32))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0_f32, 16.0_f32),
                        blur: 40.0_f32,
                        spread: 0.0_f32,
                        color: Color32::from_black_alpha(140),
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Search Stocks, ETFs & Crypto")
                            .font(font_semibold(13.5))
                            .color(pal.ink_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if seg_button(ui, &pal, "Esc", false, true).clicked() {
                            close_modal = true;
                        }
                    });
                });
                ui.add_space(6.0);

                let input_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.symbol_modal_query)
                        .margin(egui::Margin::symmetric(10.0_f32, 8.0_f32))
                        .hint_text("Type NVDA, AAPL, TSLA, SPY, ASML, BTCUSDT, SOLUSDT...")
                        .desired_width(f32::INFINITY),
                );
                if self.symbol_modal_just_opened {
                    input_resp.request_focus();
                    self.symbol_modal_just_opened = false;
                }

                let q = self.symbol_modal_query.trim().to_uppercase();
                let pressed_enter = ui.input(|i| i.key_pressed(egui::Key::Enter));

                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt("spotlight_results")
                    .max_height(295.0)
                    .show(ui, |ui| {
                        let mut first_match: Option<Symbol> = None;
                        for item in &self.watchlist {
                            if !q.is_empty()
                                && !item.symbol.ticker.to_uppercase().contains(&q)
                                && !item.name.to_uppercase().contains(&q)
                            {
                                continue;
                            }
                            if first_match.is_none() {
                                first_match = Some(item.symbol.clone());
                            }
                            let quote = self.quotes.get(&item.symbol.ticker.to_uppercase());
                            let price = quote.map(|s| s.last_price).unwrap_or(item.seed_price);

                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 38.0),
                                egui::Sense::click(),
                            );
                            if resp.clicked() {
                                chosen = Some(item.symbol.clone());
                            }
                            if ui.is_rect_visible(r) {
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, 7.0, pal.bg_hover);
                                }
                                ui.painter().text(
                                    egui::pos2(r.left() + 8.0, r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format!("{}  ·  {}", item.symbol.ticker, item.name),
                                    font_semibold(12.5),
                                    pal.ink_primary,
                                );
                                ui.painter().text(
                                    egui::pos2(r.right() - 8.0, r.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    format!(
                                        "{}   {}",
                                        item.asset_class.badge(),
                                        format_price(price)
                                    ),
                                    font_mono(11.0),
                                    pal.ink_secondary,
                                );
                            }
                        }

                        // Direct custom ticker launch option (e.g. ASML, SAP.DE, NFLX, PEPEUSDT)
                        if !q.is_empty() {
                            if let Some(custom_sym) = parse_user_symbol(&q) {
                                if first_match.is_none() {
                                    first_match = Some(custom_sym.clone());
                                }
                                ui.add_space(4.0);
                                if pill_action_button(
                                    ui,
                                    &pal,
                                    &format!("Open live chart for {custom_sym}"),
                                    true,
                                    true,
                                )
                                .clicked()
                                {
                                    chosen = Some(custom_sym);
                                }
                            }
                        }

                        if pressed_enter {
                            chosen = first_match.or_else(|| parse_user_symbol(&q));
                        }
                    });
            });

        if close_modal {
            self.symbol_modal_open = false;
        }
        if let Some(sym) = chosen {
            self.symbol_modal_open = false;
            self.select_symbol(ctx, sym);
        }
    }

    fn render_status_footer(&self, ctx: &egui::Context) {
        let pal = self.palette;
        egui::TopBottomPanel::bottom("candel_footer")
            .exact_height(24.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::symmetric(12.0_f32, 3.0_f32)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let dot_col = if self.is_live_source {
                        pal.bull
                    } else {
                        pal.amber
                    };
                    let (dr, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dr.center(), 3.0, dot_col);
                    ui.label(muted_text(&pal, &self.status_msg, 11.0));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(muted_text(
                            &pal,
                            format!(
                                "Candel v{} (candel.app) • Copyright (C) 2026 MahanYTT • AGPL-3.0",
                                env!("CARGO_PKG_VERSION")
                            ),
                            10.5,
                        ));
                    });
                });
            });
    }
}

impl eframe::App for CandelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_async_events(ctx);
        self.handle_shortcuts(ctx);

        self.render_top_header(ctx);
        self.render_status_footer(ctx);
        self.render_left_icon_rail(ctx);
        self.render_right_workspace(ctx);

        let pal = self.palette;
        egui::TopBottomPanel::top("candel_chart_subbar")
            .exact_height(36.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(egui::Margin::symmetric(14.0_f32, 5.0_f32)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let dot_col = if self.is_loading_series {
                        pal.amber
                    } else if self.is_live_source {
                        pal.bull
                    } else {
                        pal.ink_muted
                    };
                    let (dr, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dr.center(), 3.4, dot_col);
                    let comp_name = self.current_instrument_name();
                    let sub_title = if comp_name.is_empty() {
                        format!(
                            "{}  ·  {}  ·  {}",
                            self.bus.state().symbol.ticker,
                            self.bus.state().timeframe.label(),
                            self.source_label
                        )
                    } else {
                        format!(
                            "{}  ·  {}  ·  {}  ·  {}",
                            self.bus.state().symbol.ticker,
                            comp_name,
                            self.bus.state().timeframe.label(),
                            self.source_label
                        )
                    };
                    ui.label(
                        RichText::new(sub_title)
                            .font(font_semibold(12.5))
                            .color(pal.ink_primary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        indicator_chip(ui, &pal, "RSI 14", &mut self.show_rsi, pal.indigo_bright);
                        indicator_chip(ui, &pal, "Supertrend", &mut self.show_supertrend, pal.bull);
                        indicator_chip(ui, &pal, "BB 20", &mut self.show_bb, pal.indigo_bright);
                        indicator_chip(ui, &pal, "VWAP", &mut self.show_vwap, pal.cyan);
                        indicator_chip(
                            ui,
                            &pal,
                            "EMA 50",
                            &mut self.show_ema50,
                            Color32::from_rgb(249, 115, 22),
                        );
                        indicator_chip(ui, &pal, "EMA 20", &mut self.show_ema20, pal.amber);
                        indicator_chip(ui, &pal, "Vol", &mut self.show_volume, pal.bull);
                    });
                });
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(r.left() - 14.0, r.bottom() + 5.0),
                        egui::pos2(r.right() + 14.0, r.bottom() + 5.0),
                    ],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas))
            .show(ctx, |ui| {
                let ticker = self.bus.state().symbol.ticker.clone();
                let name = self.current_instrument_name().to_string();
                let tf = self.bus.state().timeframe;
                let chart_type = self.bus.state().chart_type;
                let src_lbl = self.source_label.clone();
                let is_live = self.is_live_source;
                let is_loading = self.is_loading_series;
                let allow_pan = self.active_tool == ActiveTool::Cursor;
                let pending = self.pending_anchor;
                let preview = self.preview_drawing_tool();

                let hud = SymbolHudInfo {
                    ticker: &ticker,
                    name: &name,
                    timeframe: tf,
                    source_label: &src_lbl,
                    is_live,
                    is_loading,
                };
                let flags = ChartOverlayFlags {
                    show_volume: self.show_volume,
                    show_ema20: self.show_ema20,
                    show_ema50: self.show_ema50,
                    show_bb: self.show_bb,
                    show_vwap: self.show_vwap,
                    show_supertrend: self.show_supertrend,
                    show_rsi: self.show_rsi,
                    show_ai_layers: self.show_ai_layers,
                    magnet_mode: self.magnet_mode,
                };

                let clicked_anchor = {
                    let disp: Vec<Candle> = self.displayed_candles().to_vec();
                    let drawings: Vec<&DrawingObject> =
                        self.bus.state().drawings.values().collect();
                    let ind = IndicatorSeries {
                        ema20: &self.indicators.ema20,
                        ema50: &self.indicators.ema50,
                        bb20: &self.indicators.bb20,
                        vwap: &self.indicators.vwap,
                        supertrend: &self.indicators.supertrend,
                        rsi14: &self.indicators.rsi14,
                    };

                    render_chart_workspace(
                        ui,
                        &pal,
                        &hud,
                        &disp,
                        &self.raw_candles,
                        chart_type,
                        &mut self.camera,
                        &mut self.auto_y,
                        &ind,
                        &flags,
                        &drawings,
                        pending,
                        preview,
                        allow_pan,
                    )
                };

                if let Some(anchor) = clicked_anchor {
                    self.handle_canvas_click(anchor);
                }
            });

        self.render_symbol_spotlight_modal(ctx);
    }
}
