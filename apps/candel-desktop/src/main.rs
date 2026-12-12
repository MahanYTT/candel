// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_compute::{
    compute_fib_levels, compute_risk_reward, to_heikin_ashi, BollingerBands, BollingerPoint, Ema,
    Rsi, Supertrend, SupertrendPoint, Vwap, VwapPoint,
};
use candel_core::{
    generate_synthetic_candles, Actor, AnchorPoint, Candle, ChartCommand, ChartState, ChartType,
    CommandBus, CommandEnvelope, DrawingObject, DrawingStyle, DrawingTool, Price,
};
use candel_render::ChartCamera;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Candel — candel.app (v0.3)")
            .with_inner_size([1480.0_f32, 920.0_f32]),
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
    show_object_tree: bool,
    show_ema20: bool,
    show_ema50: bool,
    show_bb: bool,
    show_vwap: bool,
    show_supertrend: bool,
    show_rsi: bool,
    status_msg: String,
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
            show_object_tree: true,
            show_ema20: true,
            show_ema50: false,
            show_bb: false,
            show_vwap: true,
            show_supertrend: false,
            show_rsi: true,
            status_msg: "v0.3 Ready — 100k candles | O(1) indicators + full Human-AI drawing bus"
                .into(),
        }
    }

    fn displayed_candles(&self) -> &[Candle] {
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

    fn run_demo_ai_structure_pass(&mut self) {
        let range = self.camera.visible_range(self.raw_candles.len());
        if range.len() < 15 {
            return;
        }
        let slice = &self.raw_candles[range.clone()];
        let (min_idx, min_c) = slice
            .iter()
            .enumerate()
            .min_by_key(|(_, c)| c.low)
            .unwrap_or((0, &slice[0]));
        let (max_idx, max_c) = slice
            .iter()
            .enumerate()
            .max_by_key(|(_, c)| c.high)
            .unwrap_or((slice.len() - 1, &slice[slice.len() - 1]));

        let ai_actor = Actor::Ai {
            agent_id: "structure-council".into(),
            rationale: Some("Visible swing Fib + liquidity demand zone".into()),
        };

        // 1. AI Fib Retracement from swing low to swing high
        let fib = DrawingObject::new(
            "AI: Structure",
            ai_actor.clone(),
            DrawingTool::FibRetracement {
                levels: vec![
                    0.0_f32, 0.236_f32, 0.382_f32, 0.5_f32, 0.618_f32, 0.786_f32, 1.0_f32,
                ],
                extend_right: false,
            },
            vec![
                AnchorPoint {
                    timestamp_ns: min_c.timestamp_ns,
                    price: min_c.low,
                },
                AnchorPoint {
                    timestamp_ns: max_c.timestamp_ns,
                    price: max_c.high,
                },
            ],
            DrawingStyle {
                stroke_color: "#38BDF8".into(),
                label: Some("AI Swing Fib".into()),
                ..Default::default()
            },
        );
        let _ = self.bus.dispatch(CommandEnvelope::new(
            ai_actor.clone(),
            ChartCommand::DrawObject { object: fib },
        ));

        // 2. AI Long Position R:R Box at 0.618 retrace
        let span = max_c.high.to_f64() - min_c.low.to_f64();
        let entry = max_c.high.to_f64() - span * 0.618;
        let sl = min_c.low.to_f64() - span * 0.05;
        let tp = max_c.high.to_f64();
        let start_bar = range.start + min_idx.max(max_idx);
        let end_bar = (start_bar + 20).min(self.raw_candles.len().saturating_sub(1));
        let rr_box = DrawingObject::new(
            "AI: Scenarios",
            ai_actor.clone(),
            DrawingTool::LongPosition {
                entry: Price::from_f64(entry),
                stop_loss: Price::from_f64(sl),
                take_profit: Price::from_f64(tp),
                risk_percent: Some(1.0_f32),
            },
            vec![
                AnchorPoint {
                    timestamp_ns: self.raw_candles[start_bar].timestamp_ns,
                    price: Price::from_f64(entry),
                },
                AnchorPoint {
                    timestamp_ns: self.raw_candles[end_bar].timestamp_ns,
                    price: Price::from_f64(entry),
                },
            ],
            DrawingStyle {
                label: Some("AI 0.618 Long Plan".into()),
                ..Default::default()
            },
        );
        let _ = self.bus.dispatch(CommandEnvelope::new(
            ai_actor,
            ChartCommand::DrawObject { object: rr_box },
        ));

        self.status_msg = format!(
            "AI plotted Swing Fib + 0.618 Long R:R plan ({} objects on bus)",
            self.bus.state().drawings.len()
        );
    }
}

impl eframe::App for CandelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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
                    self.run_demo_ai_structure_pass();
                }
                if ui.button("Undo").clicked() {
                    let _ = self.bus.undo();
                }
                if ui.button("Redo").clicked() {
                    let _ = self.bus.redo();
                }
                ui.checkbox(&mut self.show_ai_layers, "AI Layers");
                ui.checkbox(&mut self.show_object_tree, "Objects");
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

        // Right object tree & layer inspector
        if self.show_object_tree {
            egui::SidePanel::right("object_tree")
                .exact_width(240.0_f32)
                .show(ctx, |ui| {
                    ui.heading("Object Tree");
                    ui.separator();
                    let objects: Vec<DrawingObject> =
                        self.bus.state().drawings.values().cloned().collect();
                    if objects.is_empty() {
                        ui.label("No drawings yet. Pick a tool or click AI: Auto-Structure.");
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
                                            ChartCommand::PromoteAiObjectToHuman { id: obj.id },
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

                    // 70 / 30 reference lines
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
                    DrawingTool::TrendLine { .. } => {
                        if obj.anchors.len() >= 2 {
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
                    }
                    DrawingTool::Rectangle => {
                        if obj.anchors.len() >= 2 {
                            let x1 =
                                bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns));
                            let y1 = price_to_y(obj.anchors[0].price.to_f64());
                            let x2 =
                                bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns));
                            let y2 = price_to_y(obj.anchors[1].price.to_f64());
                            let box_rect =
                                egui::Rect::from_two_pos(egui::pos2(x1, y1), egui::pos2(x2, y2));
                            painter.rect_filled(
                                box_rect,
                                0.0_f32,
                                egui::Color32::from_rgba_unmultiplied(56, 189, 248, 32),
                            );
                            painter.rect_stroke(
                                box_rect,
                                0.0_f32,
                                egui::Stroke::new(1.2_f32, accent),
                            );
                        }
                    }
                    DrawingTool::FibRetracement { levels, .. } => {
                        if obj.anchors.len() >= 2 {
                            let x1 =
                                bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns));
                            let x2 =
                                bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns));
                            let xl = x1.min(x2);
                            let xr = x1.max(x2).max(xl + 80.0_f32);
                            let fibs = compute_fib_levels(
                                obj.anchors[0].price,
                                obj.anchors[1].price,
                                levels,
                            );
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
                    } => {
                        if obj.anchors.len() >= 2 {
                            let is_long = matches!(obj.tool, DrawingTool::LongPosition { .. });
                            let x1 =
                                bar_to_x(self.timestamp_to_bar_index(obj.anchors[0].timestamp_ns));
                            let x2 =
                                bar_to_x(self.timestamp_to_bar_index(obj.anchors[1].timestamp_ns))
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
