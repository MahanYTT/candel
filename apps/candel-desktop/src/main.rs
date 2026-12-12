// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_ai::{
    build_market_context, deterministic_structure_plan, AiProvider, ChartCopilot, CopilotPlan,
    CopilotRequest, CouncilVerdict, EnvKeyStore, KeyStore, MarketBias, MarketCouncil,
    ProviderConfig, StrategyLab, StrategyLabConfig, StrategyLabReport,
};
use candel_backtest::{
    BacktestConfig, BacktestEngine, BacktestReport, BarReplaySession, PositionSide,
};
use candel_compute::{
    compute_fib_levels, compute_risk_reward, to_heikin_ashi, BollingerBands, BollingerPoint, Ema,
    Rsi, Supertrend, SupertrendPoint, Vwap, VwapPoint,
};
use candel_core::{
    generate_synthetic_candles, Actor, AnchorPoint, Candle, ChartCommand, ChartState, ChartType,
    CommandBus, CommandEnvelope, DrawingObject, DrawingStyle, DrawingTool, Price,
};
use candel_render::ChartCamera;
use candel_script::{SandboxLimits, DEFAULT_EMA_CROSS_SCRIPT};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Candel — candel.app (v0.6 AI Council & Strategy Lab)")
            .with_inner_size([1520.0_f32, 940.0_f32]),
        ..Default::default()
    };
    eframe::run_native(
        "Candel",
        options,
        Box::new(|_cc| Ok(Box::new(CandelApp::new()))),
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
enum RightPanelTab {
    AiCopilot,
    Strategy,
    ObjectTree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopilotBackend {
    LocalOffline,
    Provider(AiProvider),
}

impl CopilotBackend {
    fn label(self) -> &'static str {
        match self {
            Self::LocalOffline => "Local (Offline Engine)",
            Self::Provider(p) => p.display_name(),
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
            vwap: Vwap::compute(candles, None),
            supertrend: Supertrend::compute(candles, 10, 3.0),
            rsi14: Rsi::compute_closes(candles, 14),
        }
    }
}

struct CandelApp {
    raw_candles: Vec<Candle>,
    ha_candles: Vec<Candle>,
    indicators: IndicatorCache,
    camera: ChartCamera,
    bus: CommandBus,
    active_tool: ActiveTool,
    pending_anchor: Option<AnchorPoint>,
    magnet_mode: bool,
    show_ai_layers: bool,
    show_right_panel: bool,
    right_tab: RightPanelTab,
    show_ema20: bool,
    show_ema50: bool,
    show_bb: bool,
    show_vwap: bool,
    show_supertrend: bool,
    show_rsi: bool,
    status_msg: String,

    // v0.4 AI Copilot state
    ai_backend: CopilotBackend,
    ai_model: String,
    ai_api_key: String,
    ai_base_url: String,
    ai_prompt: String,
    ai_busy: bool,
    ai_last_plan: Option<CopilotPlan>,
    ai_tx: Sender<Result<CopilotPlan, String>>,
    ai_rx: Receiver<Result<CopilotPlan, String>>,

    // v0.5 Scripting, Backtesting & Bar Replay state
    script_source: String,
    last_backtest: Option<BacktestReport>,
    script_error: Option<String>,
    replay_active: bool,
    replay_session: BarReplaySession,
    last_council: Option<CouncilVerdict>,
    last_lab: Option<StrategyLabReport>,
}

impl CandelApp {
    fn new() -> Self {
        let raw_candles = generate_synthetic_candles(100_000, 95_000.0, 60);
        let ha_candles = to_heikin_ashi(&raw_candles);
        let indicators = IndicatorCache::compute(&raw_candles);

        let mut camera = ChartCamera {
            left_bar: (raw_candles.len().saturating_sub(140)) as f64,
            visible_bars: 140.0,
            ..Default::default()
        };
        camera.auto_fit_y(&raw_candles);

        let (ai_tx, ai_rx) = mpsc::channel();

        Self {
            raw_candles,
            ha_candles,
            indicators,
            camera,
            bus: CommandBus::new(ChartState::default()),
            active_tool: ActiveTool::Cursor,
            pending_anchor: None,
            magnet_mode: true,
            show_ai_layers: true,
            show_right_panel: true,
            right_tab: RightPanelTab::AiCopilot,
            show_ema20: true,
            show_ema50: false,
            show_bb: false,
            show_vwap: true,
            show_supertrend: false,
            show_rsi: true,
            status_msg:
                "v0.4 AI Core Ready — 100k candles | BYOK Copilot + 100% Human-AI drawing parity"
                    .into(),
            ai_backend: CopilotBackend::LocalOffline,
            ai_model: AiProvider::OpenAi.default_model().into(),
            ai_api_key: String::new(),
            ai_base_url: String::new(),
            ai_prompt: "Mark key liquidity levels, swing Fib retracement, and a 2.5R trade plan"
                .into(),
            ai_busy: false,
            ai_last_plan: None,
            ai_tx,
            ai_rx,
            script_source: DEFAULT_EMA_CROSS_SCRIPT.into(),
            last_backtest: None,
            script_error: None,
            replay_active: false,
            replay_session: BarReplaySession::new(
                generate_synthetic_candles(400, 95_000.0, 60),
                120,
                10_000.0,
                4.0,
            ),
            last_council: None,
            last_lab: None,
        }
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

    fn timestamp_to_bar_index(&self, ts_ns: i64) -> f64 {
        match self
            .raw_candles
            .binary_search_by_key(&ts_ns, |c| c.timestamp_ns)
        {
            Ok(idx) => idx as f64,
            Err(idx) => idx.min(self.raw_candles.len().saturating_sub(1)) as f64,
        }
    }

    fn screen_to_anchor(&self, pos: egui::Pos2, rect: egui::Rect) -> AnchorPoint {
        let bar_f = self.camera.left_bar
            + ((pos.x - rect.left()) as f64 / (rect.width().max(1.0_f32) as f64))
                * self.camera.visible_bars;
        let idx = (bar_f.round() as isize)
            .clamp(0, (self.raw_candles.len().saturating_sub(1)) as isize)
            as usize;
        let candle = self.raw_candles[idx];

        let t = ((rect.bottom() - pos.y) / rect.height().max(1.0_f32)) as f64;
        let raw_price = self.camera.min_price + t * (self.camera.max_price - self.camera.min_price);

        let snapped_price = if self.magnet_mode {
            let candidates = [candle.open, candle.high, candle.low, candle.close];
            candidates
                .into_iter()
                .min_by(|a, b| {
                    let da = (a.to_f64() - raw_price).abs();
                    let db = (b.to_f64() - raw_price).abs();
                    da.total_cmp(&db)
                })
                .unwrap_or_else(|| Price::from_f64(raw_price))
        } else {
            Price::from_f64(raw_price)
        };

        AnchorPoint {
            timestamp_ns: candle.timestamp_ns,
            price: snapped_price,
        }
    }

    fn handle_canvas_click(&mut self, anchor: AnchorPoint) {
        match self.active_tool {
            ActiveTool::Cursor => {}
            ActiveTool::HorizontalLine => {
                let obj = DrawingObject::new(
                    "Human",
                    Actor::Human,
                    DrawingTool::HorizontalLine,
                    vec![anchor],
                    DrawingStyle {
                        stroke_color: "#F59E0B".into(),
                        label: Some(format!("H-Line {:.2}", anchor.price.to_f64())),
                        ..Default::default()
                    },
                );
                let _ = self.bus.dispatch(CommandEnvelope::new(
                    Actor::Human,
                    ChartCommand::DrawObject { object: obj },
                ));
                self.status_msg = "Placed Horizontal Line".into();
            }
            ActiveTool::LongPosition | ActiveTool::ShortPosition => {
                let is_long = self.active_tool == ActiveTool::LongPosition;
                let entry = anchor.price.to_f64();
                let risk = (self.camera.max_price - self.camera.min_price) * 0.08;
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
                        risk_percent: Some(1.0_f32),
                    }
                } else {
                    DrawingTool::ShortPosition {
                        entry: Price::from_f64(entry),
                        stop_loss: Price::from_f64(sl),
                        take_profit: Price::from_f64(tp),
                        risk_percent: Some(1.0_f32),
                    }
                };
                let end_idx = (self.timestamp_to_bar_index(anchor.timestamp_ns) as usize + 24)
                    .min(self.raw_candles.len().saturating_sub(1));
                let end_anchor = AnchorPoint {
                    timestamp_ns: self.raw_candles[end_idx].timestamp_ns,
                    price: anchor.price,
                };
                let obj = DrawingObject::new(
                    "Human",
                    Actor::Human,
                    tool,
                    vec![anchor, end_anchor],
                    DrawingStyle::default(),
                );
                let _ = self.bus.dispatch(CommandEnvelope::new(
                    Actor::Human,
                    ChartCommand::DrawObject { object: obj },
                ));
                self.status_msg = if is_long {
                    "Placed Long Position R:R tool".into()
                } else {
                    "Placed Short Position R:R tool".into()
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
                            "Trend Line",
                        ),
                        ActiveTool::Rectangle => (DrawingTool::Rectangle, "Demand/Supply Zone"),
                        ActiveTool::FibRetracement => (
                            DrawingTool::FibRetracement {
                                levels: vec![
                                    0.0_f32, 0.236_f32, 0.382_f32, 0.5_f32, 0.618_f32, 0.786_f32,
                                    1.0_f32,
                                ],
                                extend_right: false,
                            },
                            "Fib Retracement",
                        ),
                        _ => unreachable!(),
                    };
                    let obj = DrawingObject::new(
                        "Human",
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
                    self.status_msg = format!("Placed {label}");
                } else {
                    self.pending_anchor = Some(anchor);
                    self.status_msg = "Click second anchor point to complete drawing".into();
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
            "AI ({}) dispatched {count} ChartCommands — bias: {:?}",
            plan.agent_id, plan.bias
        );
        self.ai_last_plan = Some(plan);
    }

    fn trigger_copilot(&mut self, ctx: &egui::Context, force_local: bool) {
        if self.ai_busy {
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

        let CopilotBackend::Provider(provider) = self.ai_backend else {
            return;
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

        let req = CopilotRequest {
            prompt,
            context: market_ctx,
            provider_config: cfg,
        };
        let tx = self.ai_tx.clone();
        let repaint_ctx = ctx.clone();
        self.ai_busy = true;
        self.status_msg = format!("Running {} copilot...", provider.display_name());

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
                Err(e) => Err(format!("async runtime error: {e}")),
            };
            let _ = tx.send(result);
            repaint_ctx.request_repaint();
        });
    }
}

impl eframe::App for CandelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poll async BYOK AI Copilot responses without blocking the UI thread
        while let Ok(res) = self.ai_rx.try_recv() {
            self.ai_busy = false;
            match res {
                Ok(plan) => self.apply_copilot_plan(plan),
                Err(err) => {
                    self.status_msg = format!("AI Copilot error: {err}");
                }
            }
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.active_tool = ActiveTool::Cursor;
            self.pending_anchor = None;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
            let _ = self.bus.undo();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Y)) {
            let _ = self.bus.redo();
        }

        // Top toolbar
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "CANDEL  |  {}  |  {}",
                    self.bus.state().symbol,
                    self.bus.state().timeframe.label()
                ));
                ui.separator();

                let mut ct = self.bus.state().chart_type;
                egui::ComboBox::from_id_salt("chart_type")
                    .selected_text(format!("{ct:?}"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut ct, ChartType::Candles, "Candles");
                        ui.selectable_value(&mut ct, ChartType::HollowCandles, "Hollow Candles");
                        ui.selectable_value(&mut ct, ChartType::HeikinAshi, "Heikin Ashi");
                        ui.selectable_value(&mut ct, ChartType::Line, "Line");
                        ui.selectable_value(&mut ct, ChartType::Area, "Area");
                    });
                if ct != self.bus.state().chart_type {
                    let _ = self.bus.dispatch(CommandEnvelope::new(
                        Actor::Human,
                        ChartCommand::SetChartType { chart_type: ct },
                    ));
                }

                ui.separator();
                ui.checkbox(&mut self.show_ema20, "EMA20");
                ui.checkbox(&mut self.show_ema50, "EMA50");
                ui.checkbox(&mut self.show_bb, "BB");
                ui.checkbox(&mut self.show_vwap, "VWAP");
                ui.checkbox(&mut self.show_supertrend, "Supertrend");
                ui.checkbox(&mut self.show_rsi, "RSI");

                ui.separator();
                if ui.button("AI: Auto-Structure").clicked() {
                    self.trigger_copilot(ctx, true);
                }
                if ui.button("Undo").clicked() {
                    let _ = self.bus.undo();
                }
                if ui.button("Redo").clicked() {
                    let _ = self.bus.redo();
                }
                ui.checkbox(&mut self.show_ai_layers, "AI Layers");
                ui.checkbox(&mut self.show_right_panel, "Sidebar");
            });
        });

        // Left drawing toolbar
        egui::SidePanel::left("drawing_rail")
            .exact_width(116.0_f32)
            .show(ctx, |ui| {
                ui.heading("Tools");
                ui.separator();
                let tools = [
                    (ActiveTool::Cursor, "Cursor (Esc)"),
                    (ActiveTool::TrendLine, "Trend Line"),
                    (ActiveTool::HorizontalLine, "Horiz. Line"),
                    (ActiveTool::Rectangle, "Zone Box"),
                    (ActiveTool::FibRetracement, "Fib Retrace"),
                    (ActiveTool::LongPosition, "Long R:R"),
                    (ActiveTool::ShortPosition, "Short R:R"),
                ];
                for (tool, label) in tools {
                    if ui
                        .selectable_label(self.active_tool == tool, label)
                        .clicked()
                    {
                        self.active_tool = tool;
                        self.pending_anchor = None;
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.magnet_mode, "Magnet");
            });

        // Right Sidebar: AI Copilot (v0.4) & Object Tree
        if self.show_right_panel {
            egui::SidePanel::right("right_sidebar")
                .exact_width(290.0_f32)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut self.right_tab,
                            RightPanelTab::AiCopilot,
                            "AI Copilot",
                        );
                        ui.selectable_value(
                            &mut self.right_tab,
                            RightPanelTab::Strategy,
                            "Strategy",
                        );
                        ui.selectable_value(
                            &mut self.right_tab,
                            RightPanelTab::ObjectTree,
                            format!("Objects ({})", self.bus.state().drawings.len()),
                        );
                    });
                    ui.separator();

                    match self.right_tab {
                        RightPanelTab::AiCopilot => {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                ui.label("Provider (BYOK):");
                                let prev_backend = self.ai_backend;
                                egui::ComboBox::from_id_salt("ai_provider")
                                    .selected_text(self.ai_backend.label())
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut self.ai_backend,
                                            CopilotBackend::LocalOffline,
                                            CopilotBackend::LocalOffline.label(),
                                        );
                                        for &p in AiProvider::ALL {
                                            ui.selectable_value(
                                                &mut self.ai_backend,
                                                CopilotBackend::Provider(p),
                                                p.display_name(),
                                            );
                                        }
                                    });
                                if prev_backend != self.ai_backend {
                                    if let CopilotBackend::Provider(p) = self.ai_backend {
                                        self.ai_model = p.default_model().into();
                                    }
                                }

                                if let CopilotBackend::Provider(p) = self.ai_backend {
                                    ui.add_space(4.0_f32);
                                    ui.label("Model:");
                                    ui.text_edit_singleline(&mut self.ai_model);
                                    if p.requires_api_key() {
                                        ui.label("API Key (or env var):");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.ai_api_key)
                                                .password(true)
                                                .hint_text("sk-... / leave blank for env"),
                                        );
                                    } else {
                                        ui.label("Ollama URL (optional):");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.ai_base_url)
                                                .hint_text("http://127.0.0.1:11434"),
                                        );
                                    }
                                }

                                ui.add_space(6.0_f32);
                                ui.label("Prompt:");
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.ai_prompt)
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY),
                                );

                                ui.add_space(6.0_f32);
                                ui.horizontal(|ui| {
                                    let run_btn = ui.add_enabled(
                                        !self.ai_busy,
                                        egui::Button::new(if self.ai_busy {
                                            "Analyzing..."
                                        } else {
                                            "Run Copilot"
                                        }),
                                    );
                                    if run_btn.clicked() {
                                        self.trigger_copilot(ctx, false);
                                    }
                                    if ui.button("Clear AI").clicked() {
                                        for layer in
                                            ["AI: Structure", "AI: Liquidity", "AI: Scenarios"]
                                        {
                                            let _ = self.bus.dispatch(CommandEnvelope::new(
                                                Actor::Human,
                                                ChartCommand::DeleteLayer {
                                                    layer_id: layer.into(),
                                                },
                                            ));
                                        }
                                        self.status_msg = "Cleared AI layers".into();
                                    }
                                    if ui.button("Council").clicked() {
                                        let vis = self.displayed_candles();
                                        let slice = &vis[vis.len().saturating_sub(240)..];
                                        let mctx = build_market_context(
                                            self.bus.state(),
                                            slice,
                                            80,
                                            None,
                                        );
                                        let verdict = MarketCouncil::deterministic_council(
                                            &mctx,
                                            &self.ai_prompt,
                                        );
                                        for env in &verdict.envelopes {
                                            let _ = self.bus.dispatch(env.clone());
                                        }
                                        self.status_msg = verdict.executive_summary.clone();
                                        self.last_council = Some(verdict);
                                    }
                                });
                                if let Some(verdict) = &self.last_council {
                                    ui.separator();
                                    ui.strong("Market Council (4 Specialists)");
                                    ui.small(&verdict.executive_summary);
                                    for sp in &verdict.specialists {
                                        ui.small(format!(
                                            "• {} [{:?} {:.0}%]: {}",
                                            sp.title,
                                            sp.bias,
                                            sp.confidence * 100.0_f32,
                                            sp.thesis
                                        ));
                                    }
                                }

                                if let Some(plan) = &self.ai_last_plan {
                                    ui.separator();
                                    let (bias_txt, bias_col) = match plan.bias {
                                        MarketBias::Bullish => {
                                            ("BULLISH", egui::Color32::from_rgb(34, 197, 94))
                                        }
                                        MarketBias::Bearish => {
                                            ("BEARISH", egui::Color32::from_rgb(239, 68, 68))
                                        }
                                        MarketBias::Neutral => {
                                            ("NEUTRAL", egui::Color32::from_rgb(148, 163, 184))
                                        }
                                    };
                                    ui.horizontal(|ui| {
                                        ui.colored_label(bias_col, bias_txt);
                                        ui.small(format!(
                                            "conf {:.0}% • {} cmds",
                                            plan.confidence * 100.0_f32,
                                            plan.envelopes.len()
                                        ));
                                    });
                                    ui.label(&plan.summary);
                                }
                            });
                        }
                        RightPanelTab::Strategy => {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                ui.strong("Candel Script & Backtester");
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.script_source)
                                        .code_editor()
                                        .desired_rows(9)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(6.0_f32);
                                if ui.button("Run Deterministic Backtest (500 MC)").clicked() {
                                    let len = self.raw_candles.len();
                                    let slice = &self.raw_candles[len.saturating_sub(500)..];
                                    match BacktestEngine::run_script(
                                        slice,
                                        &self.script_source,
                                        SandboxLimits::default(),
                                        &BacktestConfig::default(),
                                    ) {
                                        Ok(report) => {
                                            self.status_msg = format!(
                                                "Backtest complete: {:.2}% return ({} trades, Sharpe {:.2})",
                                                report.metrics.total_return_pct,
                                                report.metrics.total_trades,
                                                report.metrics.sharpe_ratio
                                            );
                                            self.script_error = None;
                                            self.last_backtest = Some(report);
                                        }
                                        Err(e) => {
                                            self.script_error = Some(e.to_string());
                                        }
                                    }
                                }
                                if ui.button("Auto-Evolve Strategy (70/30 Walk-Forward)").clicked() {
                                    let len = self.raw_candles.len();
                                    let slice = &self.raw_candles[len.saturating_sub(600)..];
                                    let lab = StrategyLab::evolve(slice, &StrategyLabConfig::default());
                                    if let Some(w) = &lab.winner {
                                        self.script_source = w.source.clone();
                                        self.status_msg = format!(
                                            "Strategy Lab winner: {} (OOS Sharpe {:.2}, Return {:+.2}%)",
                                            w.name, w.out_of_sample.sharpe_ratio, w.out_of_sample.total_return_pct
                                        );
                                    }
                                    self.last_lab = Some(lab);
                                }
                                if let Some(lab) = &self.last_lab {
                                    if let Some(w) = &lab.winner {
                                        ui.small(format!(
                                            "Winner: {} | OOS {:+.2}% | WF Ratio {:.2} ({})",
                                            w.name,
                                            w.out_of_sample.total_return_pct,
                                            w.walk_forward_ratio,
                                            if w.passed_walk_forward { "PASS" } else { "WARN" }
                                        ));
                                    }
                                }
                                if let Some(err) = &self.script_error {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(244, 63, 94),
                                        err,
                                    );
                                }
                                if let Some(report) = &self.last_backtest {
                                    let m = &report.metrics;
                                    let mc = &report.monte_carlo;
                                    ui.separator();
                                    ui.strong("Tear Sheet");
                                    ui.monospace(format!(
                                        "Return:   {:+.2}% (${:+.2})",
                                        m.total_return_pct, m.net_profit
                                    ));
                                    ui.monospace(format!(
                                        "Sharpe:   {:.2} | Sortino: {:.2}",
                                        m.sharpe_ratio, m.sortino_ratio
                                    ));
                                    ui.monospace(format!(
                                        "Max DD:   {:.2}% | PF: {:.2}",
                                        m.max_drawdown_pct, m.profit_factor
                                    ));
                                    ui.monospace(format!(
                                        "Trades:   {} | Win Rate: {:.1}%",
                                        m.total_trades, m.win_rate_pct
                                    ));
                                    ui.monospace(format!(
                                        "MC P5/50/95: ${:.0} / ${:.0} / ${:.0}",
                                        mc.p5_final_equity,
                                        mc.p50_final_equity,
                                        mc.p95_final_equity
                                    ));
                                }

                                ui.separator();
                                ui.strong("Bar Replay (Zero-Lookahead)");
                                if ui.checkbox(&mut self.replay_active, "Enable Bar Replay").changed()
                                    && self.replay_active
                                {
                                    let visible = self.replay_session.visible_candles();
                                    self.camera.left_bar =
                                        visible.len().saturating_sub(80) as f64;
                                    self.camera.visible_bars = 80.0;
                                    self.camera.auto_fit_y(visible);
                                }
                                let snap = self.replay_session.snapshot();
                                ui.monospace(format!(
                                    "Bar {}/{} | Eq ${:.2} (uPnL {:+.2})",
                                    snap.cursor + 1,
                                    snap.total_bars,
                                    snap.equity,
                                    snap.unrealized_pnl
                                ));
                                ui.horizontal(|ui| {
                                    if ui.button("Step +1").clicked() {
                                        self.replay_session.step_forward(1);
                                        if self.replay_active {
                                            let vis = self.replay_session.visible_candles();
                                            self.camera.left_bar =
                                                vis.len().saturating_sub(80) as f64;
                                            self.camera.auto_fit_y(vis);
                                        }
                                    }
                                    if ui.button("Step +5").clicked() {
                                        self.replay_session.step_forward(5);
                                        if self.replay_active {
                                            let vis = self.replay_session.visible_candles();
                                            self.camera.left_bar =
                                                vis.len().saturating_sub(80) as f64;
                                            self.camera.auto_fit_y(vis);
                                        }
                                    }
                                    if ui.button("Reset").clicked() {
                                        self.replay_session.reset(120);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if ui.button("Long").clicked() {
                                        self.replay_session.open_market(PositionSide::Long, 0.5);
                                    }
                                    if ui.button("Short").clicked() {
                                        self.replay_session.open_market(PositionSide::Short, 0.5);
                                    }
                                    if ui.button("Close").clicked() {
                                        self.replay_session.close_position();
                                    }
                                });
                            });
                        }
                        RightPanelTab::ObjectTree => {
                            let objects: Vec<DrawingObject> =
                                self.bus.state().drawings.values().cloned().collect();
                            if objects.is_empty() {
                                ui.label("No drawings yet. Pick a tool or run AI Copilot to draw.");
                            }
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for obj in objects {
                                    ui.group(|ui| {
                                        let badge = match &obj.author {
                                            Actor::Human => "HUMAN",
                                            Actor::Ai { .. } => "AI",
                                        };
                                        let title = obj
                                            .style
                                            .label
                                            .clone()
                                            .unwrap_or_else(|| format!("{:?}", obj.tool));
                                        ui.label(format!("[{badge}] {title}"));
                                        ui.small(format!("Layer: {}", obj.layer_id));
                                        ui.horizontal(|ui| {
                                            if matches!(obj.author, Actor::Ai { .. })
                                                && ui.small_button("Keep").clicked()
                                            {
                                                let _ = self.bus.dispatch(CommandEnvelope::new(
                                                    Actor::Human,
                                                    ChartCommand::PromoteAiObjectToHuman {
                                                        id: obj.id,
                                                    },
                                                ));
                                            }
                                            if ui.small_button("Delete").clicked() {
                                                let _ = self.bus.dispatch(CommandEnvelope::new(
                                                    Actor::Human,
                                                    ChartCommand::DeleteObject { id: obj.id },
                                                ));
                                            }
                                        });
                                    });
                                }
                            });
                        }
                    }
                });
        }

        // Bottom status bar with AGPL-3.0 Section 7(b) attribution
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status_msg);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label("Candel (candel.app) • Copyright (C) 2026 MahanYTT • AGPL-3.0");
                });
            });
        });

        // Optional lower RSI(14) pane
        if self.show_rsi {
            egui::TopBottomPanel::bottom("rsi_pane")
                .exact_height(130.0_f32)
                .show(ctx, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 0.0_f32, egui::Color32::from_rgb(9, 13, 20));
                    let rsi_y = |v: f64| -> f32 {
                        rect.bottom() - ((v.clamp(0.0, 100.0) / 100.0) as f32) * rect.height()
                    };

                    for lvl in [30.0, 50.0, 70.0] {
                        let y = rsi_y(lvl);
                        painter.line_segment(
                            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                            egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_rgba_unmultiplied(148, 163, 184, 55),
                            ),
                        );
                    }
                    painter.text(
                        egui::pos2(rect.left() + 8.0_f32, rect.top() + 4.0_f32),
                        egui::Align2::LEFT_TOP,
                        "RSI (14)",
                        egui::FontId::monospace(11.0_f32),
                        egui::Color32::from_rgb(192, 132, 252),
                    );

                    let range = self.camera.visible_range(self.raw_candles.len());
                    let bar_w = rect.width() / (self.camera.visible_bars as f32).max(1.0_f32);
                    let mut pts = Vec::with_capacity(range.len());
                    for idx in range {
                        if let Some(v) = self.indicators.rsi14[idx] {
                            let x =
                                rect.left() + ((idx as f64 - self.camera.left_bar) as f32) * bar_w;
                            pts.push(egui::pos2(x, rsi_y(v)));
                        }
                    }
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(
                            pts,
                            egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(192, 132, 252)),
                        ));
                    }
                });
        }

        // Main Chart Canvas
        egui::CentralPanel::default().show(ctx, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());

            if self.active_tool == ActiveTool::Cursor && response.dragged() {
                let dx = response.drag_delta().x as f64;
                let bars_per_px = self.camera.visible_bars / (rect.width().max(1.0_f32) as f64);
                self.camera
                    .pan_bars(-dx * bars_per_px, self.raw_candles.len());
                let candles = self.displayed_candles().to_vec();
                self.camera.auto_fit_y(&candles);
            }

            let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
            if response.hovered() && scroll_y.abs() > 0.1_f32 {
                let factor = if scroll_y > 0.0_f32 { 0.88 } else { 1.14 };
                self.camera.zoom(factor, 0.5, self.raw_candles.len());
                let candles = self.displayed_candles().to_vec();
                self.camera.auto_fit_y(&candles);
            }

            if let Some(pos) = response
                .clicked()
                .then(|| response.interact_pointer_pos())
                .flatten()
            {
                let anchor = self.screen_to_anchor(pos, rect);
                self.handle_canvas_click(anchor);
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0_f32, egui::Color32::from_rgb(11, 15, 23));

            let candles = self.displayed_candles();
            let range = self.camera.visible_range(candles.len());
            let bar_w = rect.width() / (self.camera.visible_bars as f32).max(1.0_f32);
            let span = (self.camera.max_price - self.camera.min_price).max(1e-9);
            let price_to_y = |p: f64| -> f32 {
                let t = ((p - self.camera.min_price) / span) as f32;
                rect.bottom() - t * rect.height()
            };
            let bar_to_x = |bar_idx: f64| -> f32 {
                rect.left() + ((bar_idx - self.camera.left_bar) as f32) * bar_w
            };

            // Horizontal price grid + right-edge price labels
            for step in 1..6 {
                let frac = (step as f64) / 6.0;
                let price = self.camera.min_price + frac * span;
                let y = price_to_y(price);
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(148, 163, 184, 24),
                    ),
                );
                painter.text(
                    egui::pos2(rect.right() - 6.0_f32, y - 2.0_f32),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{price:.2}"),
                    egui::FontId::monospace(10.5_f32),
                    egui::Color32::from_rgb(148, 163, 184),
                );
            }

            // Render price series by ChartType
            let chart_type = self.bus.state().chart_type;
            match chart_type {
                ChartType::Line | ChartType::Area => {
                    let mut pts = Vec::with_capacity(range.len());
                    for idx in range.clone() {
                        pts.push(egui::pos2(
                            bar_to_x(idx as f64),
                            price_to_y(candles[idx].close.to_f64()),
                        ));
                    }
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(
                            pts,
                            egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(56, 189, 248)),
                        ));
                    }
                }
                _ => {
                    let hollow = chart_type == ChartType::HollowCandles;
                    for idx in range.clone() {
                        let c = candles[idx];
                        let x = bar_to_x(idx as f64);
                        let bull = c.is_bullish();
                        let color = if bull {
                            egui::Color32::from_rgb(34, 197, 94)
                        } else {
                            egui::Color32::from_rgb(239, 68, 68)
                        };
                        painter.line_segment(
                            [
                                egui::pos2(x, price_to_y(c.high.to_f64())),
                                egui::pos2(x, price_to_y(c.low.to_f64())),
                            ],
                            egui::Stroke::new(1.0_f32, color),
                        );
                        let y_o = price_to_y(c.open.to_f64());
                        let y_c = price_to_y(c.close.to_f64());
                        let body = egui::Rect::from_min_max(
                            egui::pos2(x - bar_w * 0.35_f32, y_o.min(y_c)),
                            egui::pos2(
                                x + bar_w * 0.35_f32,
                                y_o.max(y_c).max(y_o.min(y_c) + 1.0_f32),
                            ),
                        );
                        if hollow && bull {
                            painter.rect_stroke(body, 0.0_f32, egui::Stroke::new(1.2_f32, color));
                        } else {
                            painter.rect_filled(body, 0.0_f32, color);
                        }
                    }
                }
            }

            // Indicator overlays
            let draw_line_series = |series: &[Option<f64>], color: egui::Color32, width: f32| {
                let mut pts = Vec::with_capacity(range.len());
                for idx in range.clone() {
                    if let Some(v) = series[idx] {
                        pts.push(egui::pos2(bar_to_x(idx as f64), price_to_y(v)));
                    }
                }
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(pts, egui::Stroke::new(width, color)));
                }
            };

            if self.show_ema20 {
                draw_line_series(
                    &self.indicators.ema20,
                    egui::Color32::from_rgb(250, 204, 21),
                    1.5_f32,
                );
            }
            if self.show_ema50 {
                draw_line_series(
                    &self.indicators.ema50,
                    egui::Color32::from_rgb(249, 115, 22),
                    1.5_f32,
                );
            }
            if self.show_vwap {
                let vwap_vals: Vec<Option<f64>> = self
                    .indicators
                    .vwap
                    .iter()
                    .map(|v| v.map(|p| p.vwap))
                    .collect();
                draw_line_series(&vwap_vals, egui::Color32::from_rgb(56, 189, 248), 1.6_f32);
            }
            if self.show_bb {
                let up: Vec<Option<f64>> = self
                    .indicators
                    .bb20
                    .iter()
                    .map(|b| b.map(|p| p.upper))
                    .collect();
                let lo: Vec<Option<f64>> = self
                    .indicators
                    .bb20
                    .iter()
                    .map(|b| b.map(|p| p.lower))
                    .collect();
                let bb_color = egui::Color32::from_rgba_unmultiplied(129, 140, 248, 180);
                draw_line_series(&up, bb_color, 1.1_f32);
                draw_line_series(&lo, bb_color, 1.1_f32);
            }
            if self.show_supertrend {
                for pair in range.clone().collect::<Vec<_>>().windows(2) {
                    if let (Some(a), Some(b)) = (
                        self.indicators.supertrend[pair[0]],
                        self.indicators.supertrend[pair[1]],
                    ) {
                        let col = if a.is_bullish != b.is_bullish {
                            continue;
                        } else if b.is_bullish {
                            egui::Color32::from_rgb(16, 185, 129)
                        } else {
                            egui::Color32::from_rgb(244, 63, 94)
                        };
                        painter.line_segment(
                            [
                                egui::pos2(bar_to_x(pair[0] as f64), price_to_y(a.value)),
                                egui::pos2(bar_to_x(pair[1] as f64), price_to_y(b.value)),
                            ],
                            egui::Stroke::new(1.8_f32, col),
                        );
                    }
                }
            }

            // Render all drawings from unified ChartCommand state (Human + AI)
            for obj in self.bus.state().drawings.values() {
                if !obj.visible {
                    continue;
                }
                if !self.show_ai_layers && matches!(obj.author, Actor::Ai { .. }) {
                    continue;
                }
                let is_ai = matches!(obj.author, Actor::Ai { .. });
                let accent = if is_ai {
                    egui::Color32::from_rgb(56, 189, 248)
                } else {
                    egui::Color32::from_rgb(251, 191, 36)
                };

                match &obj.tool {
                    DrawingTool::HorizontalLine => {
                        if let Some(a) = obj.anchors.first() {
                            let y = price_to_y(a.price.to_f64());
                            painter.line_segment(
                                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                                egui::Stroke::new(1.5_f32, accent),
                            );
                            if let Some(lbl) = &obj.style.label {
                                painter.text(
                                    egui::pos2(rect.left() + 10.0_f32, y - 4.0_f32),
                                    egui::Align2::LEFT_BOTTOM,
                                    lbl,
                                    egui::FontId::monospace(11.0_f32),
                                    accent,
                                );
                            }
                        }
                    }
                    DrawingTool::TrendLine { .. } if obj.anchors.len() >= 2 => {
                        let p1 = egui::pos2(
                            bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns)),
                            price_to_y(obj.anchors[0].price.to_f64()),
                        );
                        let p2 = egui::pos2(
                            bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns)),
                            price_to_y(obj.anchors[1].price.to_f64()),
                        );
                        painter.line_segment([p1, p2], egui::Stroke::new(2.0_f32, accent));
                    }
                    DrawingTool::Rectangle if obj.anchors.len() >= 2 => {
                        let x1 = bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns));
                        let y1 = price_to_y(obj.anchors[0].price.to_f64());
                        let x2 = bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns));
                        let y2 = price_to_y(obj.anchors[1].price.to_f64());
                        let box_rect =
                            egui::Rect::from_two_pos(egui::pos2(x1, y1), egui::pos2(x2, y2));
                        painter.rect_filled(
                            box_rect,
                            0.0_f32,
                            egui::Color32::from_rgba_unmultiplied(56, 189, 248, 32),
                        );
                        painter.rect_stroke(box_rect, 0.0_f32, egui::Stroke::new(1.2_f32, accent));
                    }
                    DrawingTool::FibRetracement { levels, .. } if obj.anchors.len() >= 2 => {
                        let x1 = bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns));
                        let x2 = bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns));
                        let xl = x1.min(x2);
                        let xr = x1.max(x2).max(xl + 80.0_f32);
                        let fibs =
                            compute_fib_levels(obj.anchors[0].price, obj.anchors[1].price, levels);
                        for lvl in fibs {
                            let y = price_to_y(lvl.price.to_f64());
                            painter.line_segment(
                                [egui::pos2(xl, y), egui::pos2(xr, y)],
                                egui::Stroke::new(1.0_f32, accent),
                            );
                            painter.text(
                                egui::pos2(xl + 4.0_f32, y - 2.0_f32),
                                egui::Align2::LEFT_BOTTOM,
                                format!("{:.3} ({:.2})", lvl.ratio, lvl.price.to_f64()),
                                egui::FontId::monospace(10.0_f32),
                                accent,
                            );
                        }
                    }
                    DrawingTool::LongPosition {
                        entry,
                        stop_loss,
                        take_profit,
                        ..
                    }
                    | DrawingTool::ShortPosition {
                        entry,
                        stop_loss,
                        take_profit,
                        ..
                    } if obj.anchors.len() >= 2 => {
                        let is_long = matches!(obj.tool, DrawingTool::LongPosition { .. });
                        let x1 = bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns));
                        let x2 = bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns))
                            .max(x1 + 90.0_f32);
                        let y_e = price_to_y(entry.to_f64());
                        let y_sl = price_to_y(stop_loss.to_f64());
                        let y_tp = price_to_y(take_profit.to_f64());

                        let tp_rect =
                            egui::Rect::from_two_pos(egui::pos2(x1, y_e), egui::pos2(x2, y_tp));
                        let sl_rect =
                            egui::Rect::from_two_pos(egui::pos2(x1, y_e), egui::pos2(x2, y_sl));
                        painter.rect_filled(
                            tp_rect,
                            0.0_f32,
                            egui::Color32::from_rgba_unmultiplied(34, 197, 94, 48),
                        );
                        painter.rect_filled(
                            sl_rect,
                            0.0_f32,
                            egui::Color32::from_rgba_unmultiplied(239, 68, 68, 48),
                        );
                        painter.line_segment(
                            [egui::pos2(x1, y_e), egui::pos2(x2, y_e)],
                            egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
                        );
                        let rr = compute_risk_reward(*entry, *stop_loss, *take_profit, is_long);
                        painter.text(
                            egui::pos2(x1 + 6.0_f32, y_e - 4.0_f32),
                            egui::Align2::LEFT_BOTTOM,
                            format!(
                                "{} R:R {:.2} (SL {:.2}% | TP {:.2}%)",
                                if is_long { "LONG" } else { "SHORT" },
                                rr.rr_ratio,
                                rr.risk_pct,
                                rr.reward_pct
                            ),
                            egui::FontId::monospace(10.5_f32),
                            egui::Color32::WHITE,
                        );
                    }
                    _ => {}
                }
            }

            // Crosshair + OHLCV HUD on hover
            if let Some(pos) = response.hover_pos() {
                let cross_stroke = egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(148, 163, 184, 90),
                );
                painter.line_segment(
                    [
                        egui::pos2(pos.x, rect.top()),
                        egui::pos2(pos.x, rect.bottom()),
                    ],
                    cross_stroke,
                );
                painter.line_segment(
                    [
                        egui::pos2(rect.left(), pos.y),
                        egui::pos2(rect.right(), pos.y),
                    ],
                    cross_stroke,
                );

                let anchor = self.screen_to_anchor(pos, rect);
                let idx = self.timestamp_to_bar_index(anchor.timestamp_ns) as usize;
                let c = candles[idx];
                let hud = format!(
                    "O {:.2}  H {:.2}  L {:.2}  C {:.2}  V {:.1}",
                    c.open.to_f64(),
                    c.high.to_f64(),
                    c.low.to_f64(),
                    c.close.to_f64(),
                    c.volume.to_f64()
                );
                painter.text(
                    egui::pos2(rect.left() + 10.0_f32, rect.top() + 8.0_f32),
                    egui::Align2::LEFT_TOP,
                    hud,
                    egui::FontId::monospace(12.0_f32),
                    egui::Color32::from_rgb(226, 232, 240),
                );
            }
        });
    }
}
