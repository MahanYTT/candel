// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use candel_core::{
    generate_synthetic_candles, Actor, AnchorPoint, Candle, ChartCommand, ChartState, CommandBus,
    CommandEnvelope, DrawingObject, DrawingStyle, DrawingTool, Price,
};
use candel_render::ChartCamera;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Candel — candel.app (v0.1)")
            .with_inner_size([1440.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Candel",
        options,
        Box::new(|_cc| Ok(Box::new(CandelApp::new()))),
    )
}

struct CandelApp {
    candles: Vec<Candle>,
    camera: ChartCamera,
    bus: CommandBus,
    show_ai_layers: bool,
    status_msg: String,
}

impl CandelApp {
    fn new() -> Self {
        let candles = generate_synthetic_candles(100_000, 95_000.0, 60);
        let mut camera = ChartCamera {
            left_bar: (candles.len().saturating_sub(140)) as f64,
            visible_bars: 140.0,
            ..Default::default()
        };
        camera.auto_fit_y(&candles);

        Self {
            candles,
            camera,
            bus: CommandBus::new(ChartState::default()),
            show_ai_layers: true,
            status_msg: "v0.1 Ready — 100,000 candles loaded | Drag to pan, scroll to zoom".into(),
        }
    }

    fn run_demo_ai_pass(&mut self) {
        let range = self.camera.visible_range(self.candles.len());
        if range.len() < 10 {
            return;
        }
        let first = self.candles[range.start];
        let last = self.candles[range.end - 1];
        let low = self.candles[range.clone()]
            .iter()
            .map(|c| c.low)
            .min()
            .unwrap_or(first.low);
        let high = self.candles[range]
            .iter()
            .map(|c| c.high)
            .max()
            .unwrap_or(last.high);

        let obj = DrawingObject::new(
            "AI: Structure",
            Actor::Ai {
                agent_id: "structure-demo".into(),
                rationale: Some("Visible range liquidity & support zone".into()),
            },
            DrawingTool::HorizontalLine,
            vec![
                AnchorPoint {
                    timestamp_ns: first.timestamp_ns,
                    price: low,
                },
                AnchorPoint {
                    timestamp_ns: last.timestamp_ns,
                    price: high,
                },
            ],
            DrawingStyle {
                stroke_color: "#38BDF8".into(),
                label: Some(format!("AI Support {:.2}", low.to_f64())),
                ..Default::default()
            },
        );

        let _ = self.bus.dispatch(CommandEnvelope::new(
            obj.author.clone(),
            ChartCommand::DrawObject { object: obj },
        ));
        self.status_msg = format!(
            "AI drew structure object ({} total drawings on unified bus)",
            self.bus.state().drawings.len()
        );
    }
}

impl eframe::App for CandelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong(format!(
                    "CANDEL  |  {}  |  {}",
                    self.bus.state().symbol,
                    self.bus.state().timeframe.label()
                ));
                ui.separator();
                if ui.button("AI: Mark Support").clicked() {
                    self.run_demo_ai_pass();
                }
                if ui.button("Undo").clicked() {
                    let _ = self.bus.undo();
                }
                if ui.button("Redo").clicked() {
                    let _ = self.bus.redo();
                }
                ui.checkbox(&mut self.show_ai_layers, "AI Layers");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label("candel.app • Copyright (C) 2026 MahanYTT (AGPL-3.0)");
                });
            });
        });

        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.label(&self.status_msg);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());

            if response.dragged() {
                let dx = response.drag_delta().x as f64;
                let bars_per_px = self.camera.visible_bars / (rect.width().max(1.0) as f64);
                self.camera.pan_bars(-dx * bars_per_px, self.candles.len());
                self.camera.auto_fit_y(&self.candles);
            }

            let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
            if response.hovered() && scroll_y.abs() > 0.1 {
                let factor = if scroll_y > 0.0 { 0.88 } else { 1.14 };
                self.camera.zoom(factor, 0.5, self.candles.len());
                self.camera.auto_fit_y(&self.candles);
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(11, 15, 23));

            let range = self.camera.visible_range(self.candles.len());
            let bar_w = rect.width() / (self.camera.visible_bars as f32).max(1.0);
            let span = (self.camera.max_price - self.camera.min_price).max(1e-9);
            let price_to_y = |p: Price| -> f32 {
                let t = ((p.to_f64() - self.camera.min_price) / span) as f32;
                rect.bottom() - t * rect.height()
            };

            for idx in range {
                let c = self.candles[idx];
                let x = rect.left() + ((idx as f64 - self.camera.left_bar) as f32) * bar_w;
                let color = if c.is_bullish() {
                    egui::Color32::from_rgb(34, 197, 94)
                } else {
                    egui::Color32::from_rgb(239, 68, 68)
                };

                painter.line_segment(
                    [
                        egui::pos2(x, price_to_y(c.high)),
                        egui::pos2(x, price_to_y(c.low)),
                    ],
                    egui::Stroke::new(1.0_f32, color),
                );
                let y_open = price_to_y(c.open);
                let y_close = price_to_y(c.close);
                let body = egui::Rect::from_min_max(
                    egui::pos2(x - bar_w * 0.35, y_open.min(y_close)),
                    egui::pos2(
                        x + bar_w * 0.35,
                        y_open.max(y_close).max(y_open.min(y_close) + 1.0),
                    ),
                );
                painter.rect_filled(body, 0.0, color);
            }

            // Render active drawings from unified ChartCommand state
            for obj in self.bus.state().drawings.values() {
                if !obj.visible {
                    continue;
                }
                if !self.show_ai_layers && matches!(obj.author, Actor::Ai { .. }) {
                    continue;
                }
                if let Some(anchor) = obj.anchors.first() {
                    let y = price_to_y(anchor.price);
                    painter.line_segment(
                        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                        egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(56, 189, 248)),
                    );
                    if let Some(label) = &obj.style.label {
                        painter.text(
                            egui::pos2(rect.left() + 10.0, y - 6.0),
                            egui::Align2::LEFT_BOTTOM,
                            label,
                            egui::FontId::monospace(12.0),
                            egui::Color32::from_rgb(56, 189, 248),
                        );
                    }
                }
            }
        });
    }
}
