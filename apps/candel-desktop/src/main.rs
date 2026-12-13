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
    format_price, paint_sparkline, render_chart_workspace, ChartOverlayFlags, IndicatorSeries,
    SymbolHudInfo,
};
use eframe::egui::{self, pos2, Color32, Pos2, Rect, ResizeDirection, RichText, Stroke};
use icons::{
    header_icon_button, paint_precision_icon, tool_rail_button, window_control_button, IconKind,
    WinBtnKind,
};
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
    compact_button, configure_rendering_and_fonts, font_mono, font_regular, font_semibold,
    ghost_tab_pill, load_app_icon, muted_text, snap_px, surface_card, underline_panel_tab,
    v_divider, BrandTextures, CandelPalette, ThemeMode,
};
use updater::{ReleaseUpdate, UpdateState};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        multisampling: 4,
        viewport: egui::ViewportBuilder::default()
            .with_title("Candel")
            .with_decorations(false)
            .with_inner_size([1480.0_f32, 900.0_f32])
            .with_min_inner_size([1024.0_f32, 640.0_f32])
            .with_icon(load_app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Candel",
        options,
        Box::new(|cc| {
            configure_rendering_and_fonts(&cc.egui_ctx);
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
    Watchlist,
    Copilot,
    Strategy,
    Objects,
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

fn scan_rule_label(rule: ScanRule) -> &'static str {
    match rule {
        ScanRule::Breakout => "60-Bar Breakout",
        ScanRule::SqueezeExpansion => "Bollinger Squeeze",
        ScanRule::TrendPullback => "EMA 20 Pullback",
        ScanRule::OversoldReversal => "Oversold RSI",
        ScanRule::HighMomentum => "High Momentum",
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
            vwap: Vwap::compute_daily_session(candles),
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
    brand_textures: BrandTextures,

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

    symbol_modal_open: bool,
    symbol_modal_query: String,
    symbol_modal_just_opened: bool,
    indicators_popover_open: bool,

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

    scan_rule: ScanRule,
    scan_hits: Vec<ScannerHit>,

    ai_backend: CopilotBackend,
    ai_model: String,
    ai_api_key: String,
    ai_base_url: String,
    ai_prompt: String,
    ai_busy: bool,
    ai_last_plan: Option<CopilotPlan>,
    last_council: Option<CouncilVerdict>,

    script_source: String,
    last_backtest: Option<BacktestReport>,
    script_error: Option<String>,
    last_lab: Option<StrategyLabReport>,
    replay_active: bool,
    replay_session: BarReplaySession,

    update_state: UpdateState,

    ev_tx: Sender<AppAsyncEvent>,
    ev_rx: Receiver<AppAsyncEvent>,
}

impl CandelApp {
    fn new(ctx: &egui::Context) -> Self {
        let theme_mode = ThemeMode::Dark;
        let palette = CandelPalette::for_mode(theme_mode);
        palette.apply(ctx);
        let brand_textures = BrandTextures::load(ctx);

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
            brand_textures,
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
            indicators_popover_open: false,
            active_tool: ActiveTool::Cursor,
            pending_anchor: None,
            magnet_mode: true,
            show_ai_layers: true,
            show_right_panel: true,
            workspace_tab: WorkspaceTab::Watchlist,
            show_volume: true,
            show_ema20: true,
            show_ema50: false,
            show_bb: false,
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

    fn active_indicator_count(&self) -> usize {
        [
            self.show_volume,
            self.show_ema20,
            self.show_ema50,
            self.show_vwap,
            self.show_bb,
            self.show_supertrend,
            self.show_rsi,
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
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
                    name: "Custom",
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
        self.source_label = "LOADING".into();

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
            "Scanner ({}): {} setups found across {} instruments",
            scan_rule_label(self.scan_rule),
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
                                "Live {} ({}) • {} bars via {}",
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
                                format!("Offline mode for {sym} ({err}) — simulated feed");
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
                            "Candel {} is ready — click Update in the titlebar to install",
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
                                format!("Verified SHA-256 & launched Candel {version} setup");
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
                        self.status_msg = format!("Update verification error: {e}");
                        self.update_state = UpdateState::Error(e);
                    }
                },
            }
        }
    }

    fn handle_frameless_resize(&self, ctx: &egui::Context) {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_max {
            return;
        }
        let screen = ctx.screen_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };

        let edge = 5.0_f32;
        let corner = 10.0_f32;
        let left = pos.x <= screen.left() + edge;
        let right = pos.x >= screen.right() - edge;
        let top = pos.y <= screen.top() + edge;
        let bottom = pos.y >= screen.bottom() - edge;

        let c_left = pos.x <= screen.left() + corner;
        let c_right = pos.x >= screen.right() - corner;
        let c_top = pos.y <= screen.top() + corner;
        let c_bottom = pos.y >= screen.bottom() - corner;

        let dir = if (top && c_left) || (left && c_top) {
            Some((ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe))
        } else if (top && c_right) || (right && c_top) {
            Some((ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw))
        } else if (bottom && c_left) || (left && c_bottom) {
            Some((ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw))
        } else if (bottom && c_right) || (right && c_bottom) {
            Some((ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe))
        } else if left {
            Some((ResizeDirection::West, egui::CursorIcon::ResizeHorizontal))
        } else if right {
            Some((ResizeDirection::East, egui::CursorIcon::ResizeHorizontal))
        } else if top {
            Some((ResizeDirection::North, egui::CursorIcon::ResizeVertical))
        } else if bottom {
            Some((ResizeDirection::South, egui::CursorIcon::ResizeVertical))
        } else {
            None
        };

        if let Some((resize_dir, cursor)) = dir {
            ctx.set_cursor_icon(cursor);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(resize_dir));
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
            } else if self.indicators_popover_open {
                self.indicators_popover_open = false;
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

    fn render_custom_titlebar(&mut self, ctx: &egui::Context) -> Option<Pos2> {
        let pal = self.palette;
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut indicators_anchor: Option<Pos2> = None;

        egui::TopBottomPanel::top("candel_frameless_titlebar")
            .exact_height(38.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .inner_margin(egui::Margin {
                        left: 11.0,
                        right: 0.0,
                        top: 0.0,
                        bottom: 0.0,
                    }),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                // Background drag-to-move & double-click-to-maximize sense placed BEFORE child widgets
                let drag_resp = ui.interact(
                    bar_rect,
                    ui.id().with("frameless_title_drag"),
                    egui::Sense::click_and_drag(),
                );

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;

                    // 1. HiDPI 8x-Supersampled Anti-Aliased Brand Mark + Wordmark
                    let tex = self.brand_textures.for_mode(self.theme_mode);
                    ui.add(egui::Image::new((tex.id(), egui::vec2(20.0, 15.7))));
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new("Candel")
                            .font(font_semibold(13.0))
                            .color(pal.ink_primary),
                    );
                    ui.add_space(4.0);
                    v_divider(ui, &pal);

                    // 2. Clean Borderless Symbol Trigger (`Ctrl+K`)
                    let sym = self.bus.state().symbol.clone();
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

                    let sym_txt = format!("{}   {}", sym.ticker, format_price(last_close));
                    let g_sym = ui.painter().layout_no_wrap(
                        sym_txt.clone(),
                        font_semibold(12.0),
                        pal.ink_primary,
                    );
                    let pct_txt = format!("{pct:+.2}%");
                    let pct_col = if pct >= 0.0 { pal.bull } else { pal.bear };
                    let g_pct =
                        ui.painter()
                            .layout_no_wrap(pct_txt.clone(), font_mono(10.5), pct_col);

                    let trig_w = 22.0 + g_sym.size().x + 8.0 + g_pct.size().x + 10.0;
                    let (trect, tresp) =
                        ui.allocate_exact_size(egui::vec2(trig_w, 25.0), egui::Sense::click());
                    if tresp.hovered() || self.symbol_modal_open {
                        ui.painter().rect_filled(trect, 5.0, pal.bg_hover);
                    }
                    let s_icon_r = Rect::from_center_size(
                        pos2(trect.left() + 11.0, trect.center().y),
                        egui::vec2(11.5, 11.5),
                    );
                    paint_precision_icon(
                        ui.painter(),
                        s_icon_r,
                        IconKind::Search,
                        pal.ink_muted,
                        &pal,
                        ctx.pixels_per_point(),
                    );
                    ui.painter().text(
                        pos2(trect.left() + 21.0, trect.center().y),
                        egui::Align2::LEFT_CENTER,
                        sym_txt,
                        font_semibold(12.0),
                        pal.ink_primary,
                    );
                    ui.painter().text(
                        pos2(trect.right() - 7.0, trect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        pct_txt,
                        font_mono(10.5),
                        pct_col,
                    );
                    if tresp
                        .on_hover_text("Symbol Search — Stocks, ETFs & Crypto (Ctrl+K)")
                        .clicked()
                    {
                        self.symbol_modal_open = !self.symbol_modal_open;
                        if self.symbol_modal_open {
                            self.symbol_modal_query.clear();
                            self.symbol_modal_just_opened = true;
                        }
                    }

                    v_divider(ui, &pal);

                    // 3. Minimal Ghost Timeframe Strip
                    let active_tf = self.bus.state().timeframe;
                    let mut next_tf = None;
                    for (tf, lbl) in [
                        (Timeframe::Minutes(1), "1m"),
                        (Timeframe::Minutes(5), "5m"),
                        (Timeframe::Minutes(15), "15m"),
                        (Timeframe::Hours(1), "1H"),
                        (Timeframe::Hours(4), "4H"),
                        (Timeframe::Days(1), "1D"),
                        (Timeframe::Weeks(1), "1W"),
                    ] {
                        if ghost_tab_pill(ui, &pal, lbl, active_tf == tf, true).clicked() {
                            next_tf = Some(tf);
                        }
                    }
                    if let Some(tf) = next_tf {
                        self.select_timeframe(ctx, tf);
                    }

                    v_divider(ui, &pal);

                    // 4. Minimal Ghost Chart Style Strip
                    let cur_ct = self.bus.state().chart_type;
                    let mut next_ct = None;
                    for (ct, lbl) in [
                        (ChartType::Candles, "Candles"),
                        (ChartType::HollowCandles, "Hollow"),
                        (ChartType::HeikinAshi, "Heikin"),
                        (ChartType::Area, "Area"),
                        (ChartType::Line, "Line"),
                    ] {
                        if ghost_tab_pill(ui, &pal, lbl, cur_ct == ct, false).clicked() {
                            next_ct = Some(ct);
                        }
                    }
                    if let Some(ct) = next_ct {
                        let _ = self.bus.dispatch(CommandEnvelope::new(
                            Actor::Human,
                            ChartCommand::SetChartType { chart_type: ct },
                        ));
                    }

                    v_divider(ui, &pal);

                    // 5. Clean TradingView-style `Indicators` Popover Trigger with Sliders icon
                    if header_icon_button(
                        ui,
                        &pal,
                        IconKind::IndicatorsSliders,
                        self.indicators_popover_open,
                        "Indicators & Overlays",
                    )
                    .clicked()
                    {
                        self.indicators_popover_open = !self.indicators_popover_open;
                    }
                    let ind_lbl = format!("Indicators ({})", self.active_indicator_count());
                    let ind_resp =
                        ghost_tab_pill(ui, &pal, &ind_lbl, self.indicators_popover_open, false);
                    indicators_anchor = Some(pos2(ind_resp.rect.left(), bar_rect.bottom() + 4.0));
                    if ind_resp
                        .on_hover_text("Toggle chart overlays & oscillators")
                        .clicked()
                    {
                        self.indicators_popover_open = !self.indicators_popover_open;
                    }

                    // 6. Flush Right Window Controls + App Actions
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;

                        if window_control_button(ui, &pal, WinBtnKind::Close).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        let max_icon = if is_maximized {
                            WinBtnKind::Restore
                        } else {
                            WinBtnKind::Maximize
                        };
                        if window_control_button(ui, &pal, max_icon).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                        }
                        if window_control_button(ui, &pal, WinBtnKind::Minimize).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }

                        ui.add_space(4.0);
                        ui.spacing_mut().item_spacing.x = 4.0;
                        v_divider(ui, &pal);

                        if header_icon_button(
                            ui,
                            &pal,
                            IconKind::Sidebar,
                            self.show_right_panel,
                            "Toggle Right Panel",
                        )
                        .clicked()
                        {
                            self.show_right_panel = !self.show_right_panel;
                        }

                        let theme_icon = match self.theme_mode {
                            ThemeMode::Dark => IconKind::Sun,
                            ThemeMode::Light => IconKind::Moon,
                        };
                        if header_icon_button(
                            ui,
                            &pal,
                            theme_icon,
                            false,
                            "Switch Dark / Light Theme",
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

                        // Native Auto-Updater Badge
                        match self.update_state.clone() {
                            UpdateState::Available(upd) => {
                                let mb = (upd.asset_size_bytes as f64) / (1024.0 * 1024.0);
                                let tip = format!(
                                    "Download {} ({:.1} MB), verify SHA-256 & install",
                                    upd.asset_name, mb
                                );
                                let lbl = format!("Update {}", upd.version);
                                if header_icon_button(ui, &pal, IconKind::Download, true, &tip)
                                    .clicked()
                                    || compact_button(ui, &pal, &lbl, true, true)
                                        .on_hover_text(&tip)
                                        .clicked()
                                {
                                    self.trigger_update_download(ctx, upd);
                                }
                            }
                            UpdateState::Downloading { version } => {
                                compact_button(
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
                                if compact_button(
                                    ui,
                                    &pal,
                                    &format!("Install {version}"),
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
                                    UpdateState::UpToDate(v) => {
                                        format!("Up to date ({v}) — click to check updates")
                                    }
                                    UpdateState::Error(e) => {
                                        format!("Updater note: {e} — click to retry")
                                    }
                                    UpdateState::Checking => "Checking GitHub Releases...".into(),
                                    _ => "Check for updates".into(),
                                };
                                let ver_lbl = format!("v{}", env!("CARGO_PKG_VERSION"));
                                if ghost_tab_pill(ui, &pal, &ver_lbl, false, true)
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    self.spawn_update_check(ctx);
                                }
                            }
                        }

                        if header_icon_button(ui, &pal, IconKind::Redo, false, "Redo (Ctrl+Y)")
                            .clicked()
                        {
                            let _ = self.bus.redo();
                        }
                        if header_icon_button(ui, &pal, IconKind::Undo, false, "Undo (Ctrl+Z)")
                            .clicked()
                        {
                            let _ = self.bus.undo();
                        }

                        if compact_button(ui, &pal, "AI Structure", true, !self.ai_busy)
                            .on_hover_text("Plot market structure, liquidity zones & 2.5R setup")
                            .clicked()
                        {
                            self.trigger_copilot(ctx, true);
                        }
                    });
                });

                if drag_resp.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                let by = snap_px(bar_rect.bottom(), ctx.pixels_per_point());
                ui.painter().line_segment(
                    [pos2(bar_rect.left() - 12.0, by), pos2(bar_rect.right(), by)],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
            });

        indicators_anchor
    }

    fn render_indicators_popover(&mut self, ctx: &egui::Context, anchor: Option<Pos2>) {
        if !self.indicators_popover_open {
            return;
        }
        let pal = self.palette;
        let pos = anchor.unwrap_or(pos2(420.0, 42.0));

        egui::Window::new("IndicatorsPopover")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .fixed_size(egui::vec2(216.0, 224.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .stroke(Stroke::new(1.0_f32, pal.border_strong))
                    .rounding(egui::Rounding::same(9.0_f32))
                    .inner_margin(egui::Margin::same(10.0_f32))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0_f32, 10.0_f32),
                        blur: 24.0_f32,
                        spread: 0.0_f32,
                        color: Color32::from_black_alpha(120),
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Indicators & Overlays")
                            .font(font_semibold(11.5))
                            .color(pal.ink_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_tab_pill(ui, &pal, "Done", false, false).clicked() {
                            self.indicators_popover_open = false;
                        }
                    });
                });
                ui.add_space(4.0);

                let items: [(&str, Color32, bool, usize); 7] = [
                    ("Volume Histogram", pal.bull, self.show_volume, 0),
                    ("EMA 20", pal.amber, self.show_ema20, 1),
                    (
                        "EMA 50",
                        Color32::from_rgb(249, 115, 22),
                        self.show_ema50,
                        2,
                    ),
                    ("Session VWAP (Daily)", pal.cyan, self.show_vwap, 3),
                    (
                        "Bollinger Bands (20, 2)",
                        pal.indigo_bright,
                        self.show_bb,
                        4,
                    ),
                    ("Supertrend (10, 3)", pal.bull, self.show_supertrend, 5),
                    ("RSI Oscillator (14)", pal.indigo_bright, self.show_rsi, 6),
                ];

                for (name, dot_col, enabled, slot) in items {
                    let (r, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 24.0),
                        egui::Sense::click(),
                    );
                    if resp.clicked() {
                        match slot {
                            0 => self.show_volume = !self.show_volume,
                            1 => self.show_ema20 = !self.show_ema20,
                            2 => self.show_ema50 = !self.show_ema50,
                            3 => self.show_vwap = !self.show_vwap,
                            4 => self.show_bb = !self.show_bb,
                            5 => self.show_supertrend = !self.show_supertrend,
                            _ => self.show_rsi = !self.show_rsi,
                        }
                    }
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 5.0, pal.bg_hover);
                    }
                    ui.painter().circle_filled(
                        pos2(r.left() + 8.0, r.center().y),
                        3.0,
                        if enabled { dot_col } else { pal.ink_muted },
                    );
                    ui.painter().text(
                        pos2(r.left() + 18.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        name,
                        if enabled {
                            font_semibold(11.5)
                        } else {
                            font_regular(11.5)
                        },
                        if enabled {
                            pal.ink_primary
                        } else {
                            pal.ink_secondary
                        },
                    );
                    if enabled {
                        ui.painter().text(
                            pos2(r.right() - 8.0, r.center().y),
                            egui::Align2::RIGHT_CENTER,
                            "ON",
                            font_mono(9.5),
                            pal.indigo_bright,
                        );
                    }
                }
            });
    }

    fn render_left_icon_rail(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        egui::SidePanel::left("candel_precision_rail")
            .exact_width(40.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .inner_margin(egui::Margin::symmetric(5.0_f32, 8.0_f32)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;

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
                        if tool_rail_button(ui, &pal, icon, self.active_tool == tool, tip).clicked()
                        {
                            self.active_tool = tool;
                            self.pending_anchor = None;
                        }
                    }

                    ui.add_space(4.0);
                    let (sr, _) =
                        ui.allocate_exact_size(egui::vec2(18.0, 2.0), egui::Sense::hover());
                    let sy = snap_px(sr.center().y, ctx.pixels_per_point());
                    ui.painter().line_segment(
                        [pos2(sr.left(), sy), pos2(sr.right(), sy)],
                        Stroke::new(1.0_f32, pal.border_subtle),
                    );
                    ui.add_space(4.0);

                    if tool_rail_button(
                        ui,
                        &pal,
                        IconKind::Magnet,
                        self.magnet_mode,
                        "OHLC Magnet Snap (M)",
                    )
                    .clicked()
                    {
                        self.magnet_mode = !self.magnet_mode;
                    }

                    if tool_rail_button(
                        ui,
                        &pal,
                        IconKind::SparklesAi,
                        self.show_ai_layers,
                        "Toggle AI Layers",
                    )
                    .clicked()
                    {
                        self.show_ai_layers = !self.show_ai_layers;
                    }

                    if tool_rail_button(ui, &pal, IconKind::Trash, false, "Clear All Drawings")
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

                let r = ui.max_rect();
                let rx = snap_px(r.right() + 5.0, ctx.pixels_per_point());
                ui.painter().line_segment(
                    [pos2(rx, r.top() - 8.0), pos2(rx, r.bottom() + 8.0)],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
            });
    }

    fn render_right_workspace(&mut self, ctx: &egui::Context) {
        if !self.show_right_panel {
            return;
        }
        let pal = self.palette;
        egui::SidePanel::right("candel_right_panel")
            .default_width(292.0)
            .width_range(260.0..=420.0)
            .resizable(true)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .inner_margin(egui::Margin::symmetric(10.0_f32, 6.0_f32)),
            )
            .show(ctx, |ui| {
                // Clean flush underline tab strip (Linear / TradingView style)
                let avail_w = ui.available_width();
                let tab_w = (avail_w / 4.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if underline_panel_tab(
                        ui,
                        &pal,
                        "Watchlist",
                        self.workspace_tab == WorkspaceTab::Watchlist,
                        tab_w,
                    )
                    .clicked()
                    {
                        self.workspace_tab = WorkspaceTab::Watchlist;
                    }
                    if underline_panel_tab(
                        ui,
                        &pal,
                        "Copilot",
                        self.workspace_tab == WorkspaceTab::Copilot,
                        tab_w,
                    )
                    .clicked()
                    {
                        self.workspace_tab = WorkspaceTab::Copilot;
                    }
                    if underline_panel_tab(
                        ui,
                        &pal,
                        "Strategy",
                        self.workspace_tab == WorkspaceTab::Strategy,
                        tab_w,
                    )
                    .clicked()
                    {
                        self.workspace_tab = WorkspaceTab::Strategy;
                    }
                    let cnt = self.bus.state().drawings.len();
                    let obj_lbl = if cnt > 0 {
                        format!("Objects ({cnt})")
                    } else {
                        "Objects".into()
                    };
                    if underline_panel_tab(
                        ui,
                        &pal,
                        &obj_lbl,
                        self.workspace_tab == WorkspaceTab::Objects,
                        avail_w - tab_w * 3.0,
                    )
                    .clicked()
                    {
                        self.workspace_tab = WorkspaceTab::Objects;
                    }
                });

                let sep_y = snap_px(ui.cursor().top(), ctx.pixels_per_point());
                let pr = ui.max_rect();
                ui.painter().line_segment(
                    [
                        pos2(pr.left() - 10.0, sep_y),
                        pos2(pr.right() + 10.0, sep_y),
                    ],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
                ui.add_space(8.0);

                match self.workspace_tab {
                    WorkspaceTab::Watchlist => self.render_watchlist_tab(ctx, ui),
                    WorkspaceTab::Copilot => self.render_copilot_tab(ctx, ui),
                    WorkspaceTab::Strategy => self.render_strategy_tab(ui),
                    WorkspaceTab::Objects => self.render_objects_tab(ui),
                }

                let lx = snap_px(pr.left() - 10.0, ctx.pixels_per_point());
                ui.painter().line_segment(
                    [pos2(lx, pr.top() - 6.0), pos2(lx, pr.bottom() + 6.0)],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );
            });
    }

    fn render_watchlist_tab(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let pal = self.palette;
        let ppp = ctx.pixels_per_point();

        // Compact search bar + category filter pills
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.watchlist_search)
                    .margin(egui::Margin::symmetric(8.0_f32, 5.0_f32))
                    .hint_text("Filter or open ticker (ASML, SPY)...")
                    .desired_width(ui.available_width() - 44.0),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (compact_button(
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

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (flt, lbl) in [
                (MarketFilter::All, "All"),
                (MarketFilter::Stocks, "Stocks"),
                (MarketFilter::Etfs, "ETFs"),
                (MarketFilter::Crypto, "Crypto"),
            ] {
                if ghost_tab_pill(ui, &pal, lbl, self.market_filter == flt, false).clicked() {
                    self.market_filter = flt;
                }
            }
        });

        // Subtle table column header
        let (hdr_r, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), egui::Sense::hover());
        ui.painter().text(
            pos2(hdr_r.left() + 6.0, hdr_r.center().y),
            egui::Align2::LEFT_CENTER,
            "SYMBOL",
            font_mono(9.5),
            pal.ink_muted,
        );
        ui.painter().text(
            pos2(hdr_r.center().x + 8.0, hdr_r.center().y),
            egui::Align2::CENTER_CENTER,
            "24B TREND",
            font_mono(9.5),
            pal.ink_muted,
        );
        ui.painter().text(
            pos2(hdr_r.right() - 6.0, hdr_r.center().y),
            egui::Align2::RIGHT_CENTER,
            "LAST / CHG",
            font_mono(9.5),
            pal.ink_muted,
        );

        let q_up = self.watchlist_search.trim().to_uppercase();
        let active_ticker = self.bus.state().symbol.ticker.clone();
        let mut clicked_symbol: Option<Symbol> = None;
        let scanner_footer_h = if self.scan_hits.is_empty() {
            66.0
        } else {
            128.0
        };

        egui::ScrollArea::vertical()
            .id_salt("dense_watchlist_scroll")
            .max_height((ui.available_height() - scanner_footer_h).max(120.0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for item in &self.watchlist {
                    let pass = match self.market_filter {
                        MarketFilter::All => true,
                        MarketFilter::Stocks => item.asset_class == AssetClass::Stock,
                        MarketFilter::Etfs => item.asset_class == AssetClass::Etf,
                        MarketFilter::Crypto => item.asset_class == AssetClass::Crypto,
                    };
                    if !pass {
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

                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 34.0),
                        egui::Sense::click(),
                    );
                    if resp.clicked() {
                        clicked_symbol = Some(item.symbol.clone());
                    }

                    if ui.is_rect_visible(rect) {
                        if is_active {
                            ui.painter().rect_filled(rect, 4.0, pal.bg_surface);
                            let accent_bar = Rect::from_min_max(
                                pos2(rect.left(), rect.top() + 5.0),
                                pos2(rect.left() + 2.0, rect.bottom() - 5.0),
                            );
                            ui.painter().rect_filled(accent_bar, 1.0, pal.indigo_bright);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, pal.bg_hover);
                        }

                        // Ticker + concise name
                        ui.painter().text(
                            pos2(rect.left() + 8.0, rect.top() + 5.0),
                            egui::Align2::LEFT_TOP,
                            &item.symbol.ticker,
                            font_semibold(11.5),
                            pal.ink_primary,
                        );
                        let short_name: std::borrow::Cow<'_, str> = if item.name.len() > 19 {
                            format!("{}…", &item.name[..18]).into()
                        } else {
                            item.name.into()
                        };
                        ui.painter().text(
                            pos2(rect.left() + 8.0, rect.bottom() - 4.5),
                            egui::Align2::LEFT_BOTTOM,
                            short_name,
                            font_regular(10.0),
                            pal.ink_muted,
                        );

                        // Smooth 4x-MSAA Mini Sparkline in center
                        let p_col = if quote.is_none() {
                            pal.ink_muted
                        } else if pct_val >= 0.0 {
                            pal.bull
                        } else {
                            pal.bear
                        };
                        if let Some(q) = quote {
                            let spark_r = Rect::from_center_size(
                                pos2(rect.center().x + 10.0, rect.center().y),
                                egui::vec2(46.0, 14.0),
                            );
                            paint_sparkline(ui.painter(), spark_r, &q.candles_15m, p_col);
                        }

                        // Price + Change %
                        ui.painter().text(
                            pos2(rect.right() - 8.0, rect.top() + 5.0),
                            egui::Align2::RIGHT_TOP,
                            format_price(price_val),
                            font_mono(11.0),
                            pal.ink_primary,
                        );
                        let p_txt = if quote.is_some() {
                            format!("{pct_val:+.2}%")
                        } else {
                            "—".into()
                        };
                        ui.painter().text(
                            pos2(rect.right() - 8.0, rect.bottom() - 4.5),
                            egui::Align2::RIGHT_BOTTOM,
                            p_txt,
                            font_mono(10.0),
                            p_col,
                        );

                        let by = snap_px(rect.bottom(), ppp);
                        ui.painter().line_segment(
                            [pos2(rect.left() + 6.0, by), pos2(rect.right() - 6.0, by)],
                            Stroke::new(1.0_f32, pal.border_subtle),
                        );
                    }
                }
            });

        // Compact Single-Row Market Scanner Footer (zero awkward text wrapping!)
        ui.add_space(6.0);
        surface_card(&pal).show(ui, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("compact_scanner_rule")
                    .width((ui.available_width() - 62.0).max(110.0))
                    .selected_text(scan_rule_label(self.scan_rule))
                    .show_ui(ui, |ui| {
                        for r in [
                            ScanRule::Breakout,
                            ScanRule::SqueezeExpansion,
                            ScanRule::TrendPullback,
                            ScanRule::OversoldReversal,
                            ScanRule::HighMomentum,
                        ] {
                            ui.selectable_value(&mut self.scan_rule, r, scan_rule_label(r));
                        }
                    });
                if compact_button(ui, &pal, "Scan", true, true).clicked() {
                    self.run_market_scanner();
                }
            });

            if !self.scan_hits.is_empty() {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("scanner_hits_compact")
                    .max_height(56.0)
                    .show(ui, |ui| {
                        for hit in self.scan_hits.clone() {
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(format!("{} · {}", hit.symbol, hit.reason))
                                        .font(font_regular(10.5)),
                                )
                                .clicked()
                            {
                                if let Some(sym) = parse_user_symbol(&hit.symbol) {
                                    clicked_symbol = Some(sym);
                                }
                            }
                        }
                    });
            }
        });

        if let Some(sym) = clicked_symbol {
            self.select_symbol(ctx, sym);
        }
    }

    fn render_copilot_tab(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let pal = self.palette;
        egui::ScrollArea::vertical()
            .id_salt("copilot_tab_scroll")
            .show(ui, |ui| {
                surface_card(&pal).show(ui, |ui| {
                    ui.label(
                        RichText::new("Model Provider")
                            .font(font_semibold(11.5))
                            .color(pal.ink_primary),
                    );
                    let prev = self.ai_backend;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for backend in [
                            CopilotBackend::LocalOffline,
                            CopilotBackend::Provider(AiProvider::OpenAi),
                            CopilotBackend::Provider(AiProvider::Anthropic),
                            CopilotBackend::Provider(AiProvider::Gemini),
                            CopilotBackend::Provider(AiProvider::Ollama),
                        ] {
                            if ghost_tab_pill(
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
                        ui.add_space(4.0);
                        ui.label(muted_text(&pal, "Model", 10.5));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ai_model)
                                .desired_width(f32::INFINITY),
                        );
                        if p.requires_api_key() {
                            ui.label(muted_text(&pal, "API Key (local session)", 10.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai_api_key)
                                    .password(true)
                                    .hint_text("sk-... or env var")
                                    .desired_width(f32::INFINITY),
                            );
                        } else {
                            ui.label(muted_text(&pal, "Ollama URL", 10.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ai_base_url)
                                    .hint_text("http://127.0.0.1:11434")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                    }
                });

                ui.add_space(6.0);

                surface_card(&pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (chip, full) in [
                            (
                                "Fibs & Zones",
                                "Mark swing Fib retracement and institutional demand/supply zones",
                            ),
                            (
                                "2.5R Plan",
                                "Build an ATR-calibrated 2.5R trade plan with invalidation level",
                            ),
                            (
                                "S/R Levels",
                                "Plot key horizontal support and resistance levels",
                            ),
                        ] {
                            if ghost_tab_pill(ui, &pal, chip, false, false).clicked() {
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
                        let lbl = if self.ai_busy { "Running..." } else { "Run" };
                        if compact_button(ui, &pal, lbl, true, !self.ai_busy).clicked() {
                            self.trigger_copilot(ctx, false);
                        }
                        if compact_button(ui, &pal, "4-Agent Council", false, !self.ai_busy)
                            .clicked()
                        {
                            self.trigger_council(ctx);
                        }
                        if compact_button(ui, &pal, "Clear", false, true).clicked() {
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
                    surface_card(&pal).show(ui, |ui| {
                        let (btxt, bcol) = match plan.bias {
                            MarketBias::Bullish => ("BULLISH", pal.bull),
                            MarketBias::Bearish => ("BEARISH", pal.bear),
                            MarketBias::Neutral => ("NEUTRAL", pal.ink_secondary),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(btxt).font(font_semibold(11.5)).color(bcol));
                            ui.label(muted_text(
                                &pal,
                                format!(
                                    "• {:.0}% conf • {} drawings",
                                    plan.confidence * 100.0,
                                    plan.envelopes.len()
                                ),
                                10.5,
                            ));
                        });
                        ui.label(
                            RichText::new(&plan.summary)
                                .font(font_regular(11.5))
                                .color(pal.ink_secondary),
                        );
                    });
                }

                if let Some(verdict) = &self.last_council {
                    ui.add_space(6.0);
                    surface_card(&pal).show(ui, |ui| {
                        ui.label(
                            RichText::new("Market Council Consensus")
                                .font(font_semibold(11.5))
                                .color(pal.ink_primary),
                        );
                        ui.label(
                            RichText::new(&verdict.executive_summary)
                                .font(font_regular(11.0))
                                .color(pal.ink_secondary),
                        );
                        ui.add_space(4.0);
                        for sp in &verdict.specialists {
                            let col = match sp.bias {
                                MarketBias::Bullish => pal.bull,
                                MarketBias::Bearish => pal.bear,
                                MarketBias::Neutral => pal.ink_muted,
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&sp.title)
                                        .font(font_semibold(11.0))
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
                                            .font(font_mono(10.0))
                                            .color(col),
                                        );
                                    },
                                );
                            });
                            ui.label(muted_text(&pal, &sp.thesis, 10.5));
                            ui.add_space(3.0);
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
                surface_card(&pal).show(ui, |ui| {
                    ui.label(
                        RichText::new("Candel Script")
                            .font(font_semibold(11.5))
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
                        if compact_button(ui, &pal, "Backtest", true, true).clicked() {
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
                                        "Backtest {}: {:+.2}% ({} trades, Sharpe {:.2})",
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
                        if compact_button(ui, &pal, "Evolve (70/30 WF)", false, true).clicked() {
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
                                    "Winner: {} (OOS {:+.2}%, Sharpe {:.2})",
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
                                    "{} • OOS {:+.2}% • WF {:.2}",
                                    w.name, w.out_of_sample.total_return_pct, w.walk_forward_ratio
                                ))
                                .font(font_mono(10.0))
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
                    surface_card(&pal).show(ui, |ui| {
                        ui.label(
                            RichText::new("Tear Sheet (500 Monte Carlo)")
                                .font(font_semibold(11.5))
                                .color(pal.ink_primary),
                        );
                        ui.columns(2, |cols| {
                            let ret_col = if m.total_return_pct >= 0.0 {
                                pal.bull
                            } else {
                                pal.bear
                            };
                            cols[0].label(muted_text(&pal, "Net Return", 10.0));
                            cols[0].label(
                                RichText::new(format!("{:+.2}%", m.total_return_pct))
                                    .font(font_mono(13.0))
                                    .color(ret_col),
                            );
                            cols[0].label(muted_text(&pal, "Win Rate", 10.0));
                            cols[0].label(
                                RichText::new(format!(
                                    "{:.1}% ({})",
                                    m.win_rate_pct, m.total_trades
                                ))
                                .font(font_mono(11.5))
                                .color(pal.ink_primary),
                            );

                            cols[1].label(muted_text(&pal, "Sharpe / Sortino", 10.0));
                            cols[1].label(
                                RichText::new(format!(
                                    "{:.2} / {:.2}",
                                    m.sharpe_ratio, m.sortino_ratio
                                ))
                                .font(font_mono(13.0))
                                .color(pal.ink_primary),
                            );
                            cols[1].label(muted_text(&pal, "Max Drawdown", 10.0));
                            cols[1].label(
                                RichText::new(format!("-{:.2}%", m.max_drawdown_pct.abs()))
                                    .font(font_mono(11.5))
                                    .color(pal.bear),
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "MC P5/50/95: ${:.0} / ${:.0} / ${:.0}",
                                mc.p5_final_equity, mc.p50_final_equity, mc.p95_final_equity
                            ))
                            .font(font_mono(10.0))
                            .color(pal.ink_secondary),
                        );
                    });
                }

                ui.add_space(6.0);
                surface_card(&pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Bar Replay")
                                .font(font_semibold(11.5))
                                .color(pal.ink_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lbl = if self.replay_active {
                                "Active"
                            } else {
                                "Enable"
                            };
                            if compact_button(ui, &pal, lbl, self.replay_active, true).clicked() {
                                self.replay_active = !self.replay_active;
                                if self.replay_active {
                                    let vis = self.replay_session.visible_candles();
                                    self.camera.left_bar = vis.len().saturating_sub(80) as f64;
                                    self.camera.visible_bars = 80.0;
                                    self.camera.auto_fit_y(vis);
                                }
                            }
                        });
                    });

                    let snap = self.replay_session.snapshot();
                    ui.label(
                        RichText::new(format!(
                            "Bar {}/{} • Eq ${:.2} ({:+.2})",
                            snap.cursor + 1,
                            snap.total_bars,
                            snap.equity,
                            snap.unrealized_pnl
                        ))
                        .font(font_mono(10.5))
                        .color(pal.ink_secondary),
                    );
                    ui.horizontal(|ui| {
                        if compact_button(ui, &pal, "+1", false, true).clicked() {
                            self.replay_session.step_forward(1);
                            if self.replay_active {
                                let vis = self.replay_session.visible_candles();
                                self.camera.left_bar = vis.len().saturating_sub(80) as f64;
                                self.camera.auto_fit_y(vis);
                            }
                        }
                        if compact_button(ui, &pal, "+5", false, true).clicked() {
                            self.replay_session.step_forward(5);
                            if self.replay_active {
                                let vis = self.replay_session.visible_candles();
                                self.camera.left_bar = vis.len().saturating_sub(80) as f64;
                                self.camera.auto_fit_y(vis);
                            }
                        }
                        if compact_button(ui, &pal, "Reset", false, true).clicked() {
                            self.replay_session.reset(120);
                        }
                    });
                    ui.horizontal(|ui| {
                        if compact_button(ui, &pal, "Long", false, true).clicked() {
                            self.replay_session.open_market(PositionSide::Long, 0.5);
                        }
                        if compact_button(ui, &pal, "Short", false, true).clicked() {
                            self.replay_session.open_market(PositionSide::Short, 0.5);
                        }
                        if compact_button(ui, &pal, "Flat", false, true).clicked() {
                            self.replay_session.close_position();
                        }
                    });
                });
            });
    }

    fn render_objects_tab(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette;
        let objects: Vec<DrawingObject> = self.bus.state().drawings.values().cloned().collect();
        if objects.is_empty() {
            surface_card(&pal).show(ui, |ui| {
                ui.label(muted_text(
                    &pal,
                    "No chart objects yet. Select a tool on the left rail or click AI Structure.",
                    11.5,
                ));
            });
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("objects_scroll")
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

                    surface_card(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(badge_txt)
                                    .font(font_mono(10.0))
                                    .color(badge_col),
                            );
                            ui.label(
                                RichText::new(title)
                                    .font(font_semibold(11.5))
                                    .color(pal.ink_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if compact_button(ui, &pal, "Del", false, true).clicked() {
                                        let _ = self.bus.dispatch(CommandEnvelope::new(
                                            Actor::Human,
                                            ChartCommand::DeleteObject { id: obj.id },
                                        ));
                                    }
                                    if is_ai
                                        && compact_button(ui, &pal, "Keep", false, true).clicked()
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

        egui::Window::new("SymbolSpotlight")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 62.0))
            .fixed_size(egui::vec2(460.0, 360.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .stroke(Stroke::new(1.0_f32, pal.border_strong))
                    .rounding(egui::Rounding::same(11.0_f32))
                    .inner_margin(egui::Margin::same(12.0_f32))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0_f32, 16.0_f32),
                        blur: 36.0_f32,
                        spread: 0.0_f32,
                        color: Color32::from_black_alpha(140),
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Symbol Search")
                            .font(font_semibold(12.5))
                            .color(pal.ink_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_tab_pill(ui, &pal, "Esc", false, true).clicked() {
                            close_modal = true;
                        }
                    });
                });
                ui.add_space(4.0);

                let input_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.symbol_modal_query)
                        .margin(egui::Margin::symmetric(9.0_f32, 7.0_f32))
                        .hint_text("Search NVDA, AAPL, TSLA, SPY, ASML, BTCUSDT, SOLUSDT...")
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
                    .max_height(275.0)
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
                                egui::vec2(ui.available_width(), 32.0),
                                egui::Sense::click(),
                            );
                            if resp.clicked() {
                                chosen = Some(item.symbol.clone());
                            }
                            if ui.is_rect_visible(r) {
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, 5.0, pal.bg_hover);
                                }
                                ui.painter().text(
                                    pos2(r.left() + 8.0, r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format!("{}  ·  {}", item.symbol.ticker, item.name),
                                    font_semibold(11.5),
                                    pal.ink_primary,
                                );
                                ui.painter().text(
                                    pos2(r.right() - 8.0, r.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    format!(
                                        "{}   {}",
                                        item.asset_class.badge(),
                                        format_price(price)
                                    ),
                                    font_mono(10.5),
                                    pal.ink_secondary,
                                );
                            }
                        }

                        if !q.is_empty() {
                            if let Some(custom_sym) = parse_user_symbol(&q) {
                                if first_match.is_none() {
                                    first_match = Some(custom_sym.clone());
                                }
                                ui.add_space(4.0);
                                if compact_button(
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
        egui::TopBottomPanel::bottom("candel_slim_footer")
            .exact_height(22.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_chrome)
                    .inner_margin(egui::Margin::symmetric(10.0_f32, 2.0_f32)),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let ty = snap_px(r.top() - 2.0, ctx.pixels_per_point());
                ui.painter().line_segment(
                    [pos2(r.left() - 10.0, ty), pos2(r.right() + 10.0, ty)],
                    Stroke::new(1.0_f32, pal.border_subtle),
                );

                ui.horizontal_centered(|ui| {
                    let dot_col = if self.is_live_source {
                        pal.bull
                    } else {
                        pal.amber
                    };
                    let (dr, _) =
                        ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().circle_filled(dr.center(), 2.6, dot_col);
                    ui.label(muted_text(&pal, &self.status_msg, 10.5));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(muted_text(
                            &pal,
                            format!(
                                "Candel v{} (candel.app) • © 2026 MahanYTT • AGPL-3.0",
                                env!("CARGO_PKG_VERSION")
                            ),
                            10.0,
                        ));
                    });
                });
            });
    }

    fn paint_frameless_window_border(&self, ctx: &egui::Context) {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_max {
            return;
        }
        let sr = ctx.screen_rect();
        let fg = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("frameless_window_seal"),
        ));
        fg.rect_stroke(
            sr.shrink(0.5),
            0.0,
            Stroke::new(1.0_f32, self.palette.border_window),
        );
    }
}

impl eframe::App for CandelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_async_events(ctx);
        self.handle_frameless_resize(ctx);
        self.handle_shortcuts(ctx);

        let ind_anchor = self.render_custom_titlebar(ctx);
        self.render_status_footer(ctx);
        self.render_left_icon_rail(ctx);
        self.render_right_workspace(ctx);

        let pal = self.palette;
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

        self.render_indicators_popover(ctx, ind_anchor);
        self.render_symbol_spotlight_modal(ctx);
        self.paint_frameless_window_border(ctx);
    }
}
