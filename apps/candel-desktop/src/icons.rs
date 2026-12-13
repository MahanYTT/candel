// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::theme::{snap_px, CandelPalette};
use eframe::egui::{self, pos2, Color32, Painter, Pos2, Rect, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Crosshair,
    TrendLine,
    HorizontalLine,
    ZoneBox,
    Fibonacci,
    LongRr,
    ShortRr,
    Magnet,
    SparklesAi,
    IndicatorsSliders,
    Undo,
    Redo,
    Search,
    Sun,
    Moon,
    Sidebar,
    Trash,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinBtnKind {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Precision `28x28` / `30x30` ghost tool button with subtle active tile & 2px left accent bar.
pub fn tool_rail_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    icon: IconKind,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if active {
            ui.painter().rect_filled(rect, 6.0, pal.bg_pill_active);
            let bar = Rect::from_min_max(
                pos2(rect.left(), rect.top() + 6.0),
                pos2(rect.left() + 2.0, rect.bottom() - 6.0),
            );
            ui.painter().rect_filled(bar, 1.0, pal.indigo_bright);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, pal.bg_hover);
        }

        let fg = if active || resp.hovered() {
            pal.ink_primary
        } else {
            pal.ink_secondary
        };
        let icon_rect = Rect::from_center_size(rect.center(), egui::vec2(14.5, 14.5));
        paint_precision_icon(
            ui.painter(),
            icon_rect,
            icon,
            fg,
            pal,
            ui.ctx().pixels_per_point(),
        );
    }
    resp.on_hover_text(tooltip)
}

/// Compact `26x26` header icon button.
pub fn header_icon_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    icon: IconKind,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if active {
            ui.painter().rect_filled(rect, 5.0, pal.bg_pill_active);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 5.0, pal.bg_hover);
        }
        let fg = if active || resp.hovered() {
            pal.ink_primary
        } else {
            pal.ink_secondary
        };
        let icon_rect = Rect::from_center_size(rect.center(), egui::vec2(13.5, 13.5));
        paint_precision_icon(
            ui.painter(),
            icon_rect,
            icon,
            fg,
            pal,
            ui.ctx().pixels_per_point(),
        );
    }
    resp.on_hover_text(tooltip)
}

/// Native Windows 11 / Cursor-style flush window control button (`40x38` top-right corner).
pub fn window_control_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    kind: WinBtnKind,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let is_close = kind == WinBtnKind::Close;
        if resp.hovered() {
            let bg = if is_close {
                Color32::from_rgb(225, 29, 72)
            } else {
                pal.bg_hover
            };
            ui.painter().rect_filled(rect, 0.0, bg);
        }
        let fg = if resp.hovered() && is_close {
            Color32::WHITE
        } else if resp.hovered() {
            pal.ink_primary
        } else {
            pal.ink_secondary
        };
        let ppp = ui.ctx().pixels_per_point();
        let c = rect.center();
        let s = Stroke::new(1.15_f32, fg);

        match kind {
            WinBtnKind::Minimize => {
                let y = snap_px(c.y, ppp);
                ui.painter()
                    .line_segment([pos2(c.x - 5.0, y), pos2(c.x + 5.0, y)], s);
            }
            WinBtnKind::Maximize => {
                let b = Rect::from_center_size(
                    pos2(snap_px(c.x, ppp), snap_px(c.y, ppp)),
                    egui::vec2(9.0, 9.0),
                );
                ui.painter().rect_stroke(b, 0.5, s);
            }
            WinBtnKind::Restore => {
                let front =
                    Rect::from_center_size(pos2(c.x - 1.0, c.y + 1.0), egui::vec2(7.5, 7.5));
                let back = Rect::from_center_size(pos2(c.x + 1.2, c.y - 1.2), egui::vec2(7.5, 7.5));
                ui.painter().rect_stroke(back, 0.5, s);
                ui.painter().rect_filled(front, 0.5, pal.bg_chrome);
                ui.painter().rect_stroke(front, 0.5, s);
            }
            WinBtnKind::Close => {
                ui.painter().line_segment(
                    [pos2(c.x - 4.5, c.y - 4.5), pos2(c.x + 4.5, c.y + 4.5)],
                    Stroke::new(1.25_f32, fg),
                );
                ui.painter().line_segment(
                    [pos2(c.x + 4.5, c.y - 4.5), pos2(c.x - 4.5, c.y + 4.5)],
                    Stroke::new(1.25_f32, fg),
                );
            }
        }
    }
    resp
}

pub fn paint_precision_icon(
    painter: &Painter,
    r: Rect,
    icon: IconKind,
    color: Color32,
    pal: &CandelPalette,
    ppp: f32,
) {
    let s = Stroke::new(1.35_f32, color);
    let cx = snap_px(r.center().x, ppp);
    let cy = snap_px(r.center().y, ppp);
    let c = pos2(cx, cy);

    match icon {
        IconKind::Crosshair => {
            let gap = 2.2;
            painter.line_segment([pos2(cx, r.top()), pos2(cx, cy - gap)], s);
            painter.line_segment([pos2(cx, cy + gap), pos2(cx, r.bottom())], s);
            painter.line_segment([pos2(r.left(), cy), pos2(cx - gap, cy)], s);
            painter.line_segment([pos2(cx + gap, cy), pos2(r.right(), cy)], s);
        }
        IconKind::TrendLine => {
            let p1 = pos2(r.left() + 1.8, r.bottom() - 1.8);
            let p2 = pos2(r.right() - 1.8, r.top() + 1.8);
            painter.line_segment([p1, p2], s);
            painter.circle_filled(p1, 2.0, pal.bg_chrome);
            painter.circle_stroke(p1, 1.8, s);
            painter.circle_filled(p2, 2.0, pal.bg_chrome);
            painter.circle_stroke(p2, 1.8, s);
        }
        IconKind::HorizontalLine => {
            painter.line_segment([pos2(r.left(), cy), pos2(r.right(), cy)], s);
            painter.circle_filled(c, 2.0, pal.bg_chrome);
            painter.circle_stroke(c, 1.8, s);
        }
        IconKind::ZoneBox => {
            let zr = Rect::from_min_max(
                pos2(snap_px(r.left() + 0.5, ppp), snap_px(r.top() + 2.0, ppp)),
                pos2(
                    snap_px(r.right() - 0.5, ppp),
                    snap_px(r.bottom() - 2.0, ppp),
                ),
            );
            painter.rect_stroke(zr, 2.0, s);
        }
        IconKind::Fibonacci => {
            for frac in [0.12_f32, 0.38_f32, 0.64_f32, 0.88_f32] {
                let y = snap_px(r.top() + r.height() * frac, ppp);
                let x_end = if (frac - 0.38).abs() < 0.05 {
                    r.right() - 2.5
                } else {
                    r.right()
                };
                painter.line_segment([pos2(r.left(), y), pos2(x_end, y)], s);
            }
        }
        IconKind::LongRr => {
            // Crisp upward trend arrow + baseline (zero muddy color blobs!)
            let yb = snap_px(r.bottom() - 1.5, ppp);
            painter.line_segment(
                [pos2(r.left() + 1.0, yb), pos2(r.right() - 1.0, yb)],
                Stroke::new(1.15_f32, pal.ink_muted),
            );
            let p1 = pos2(r.left() + 1.5, r.bottom() - 3.5);
            let pm = pos2(cx - 0.5, cy + 0.5);
            let p2 = pos2(r.right() - 1.5, r.top() + 2.0);
            painter.line_segment([p1, pm], s);
            painter.line_segment([pm, p2], s);
            painter.line_segment([pos2(p2.x - 4.0, p2.y), p2], s);
            painter.line_segment([pos2(p2.x, p2.y + 4.0), p2], s);
        }
        IconKind::ShortRr => {
            // Crisp downward trend arrow + ceiling line
            let yt = snap_px(r.top() + 1.5, ppp);
            painter.line_segment(
                [pos2(r.left() + 1.0, yt), pos2(r.right() - 1.0, yt)],
                Stroke::new(1.15_f32, pal.ink_muted),
            );
            let p1 = pos2(r.left() + 1.5, r.top() + 3.5);
            let pm = pos2(cx - 0.5, cy - 0.5);
            let p2 = pos2(r.right() - 1.5, r.bottom() - 2.0);
            painter.line_segment([p1, pm], s);
            painter.line_segment([pm, p2], s);
            painter.line_segment([pos2(p2.x - 4.0, p2.y), p2], s);
            painter.line_segment([pos2(p2.x, p2.y - 4.0), p2], s);
        }
        IconKind::Magnet => {
            let lx = snap_px(r.left() + 2.5, ppp);
            let rx = snap_px(r.right() - 2.5, ppp);
            let top = snap_px(r.top() + 2.0, ppp);
            let mid = cy + 0.8;
            painter.line_segment([pos2(lx, top), pos2(lx, mid)], s);
            painter.line_segment([pos2(rx, top), pos2(rx, mid)], s);
            painter.line_segment([pos2(lx - 1.2, top + 2.2), pos2(lx + 1.2, top + 2.2)], s);
            painter.line_segment([pos2(rx - 1.2, top + 2.2), pos2(rx + 1.2, top + 2.2)], s);
            let rad = (rx - lx) * 0.5;
            let mut arc = Vec::with_capacity(17);
            for i in 0..=16 {
                let a = std::f32::consts::PI * (i as f32 / 16.0);
                arc.push(pos2(c.x - rad * a.cos(), mid + rad * a.sin() * 0.92));
            }
            painter.add(egui::Shape::line(arc, s));
        }
        IconKind::SparklesAi => {
            let rx = r.width() * 0.44;
            let ry = r.height() * 0.44;
            let pts: [Pos2; 9] = [
                pos2(c.x, c.y - ry),
                pos2(c.x + rx * 0.25, c.y - ry * 0.25),
                pos2(c.x + rx, c.y),
                pos2(c.x + rx * 0.25, c.y + ry * 0.25),
                pos2(c.x, c.y + ry),
                pos2(c.x - rx * 0.25, c.y + ry * 0.25),
                pos2(c.x - rx, c.y),
                pos2(c.x - rx * 0.25, c.y - ry * 0.25),
                pos2(c.x, c.y - ry),
            ];
            painter.add(egui::Shape::line(pts.to_vec(), s));
        }
        IconKind::IndicatorsSliders => {
            for (frac, knob_t) in [
                (0.24_f32, 0.32_f32),
                (0.52_f32, 0.70_f32),
                (0.80_f32, 0.42_f32),
            ] {
                let y = snap_px(r.top() + r.height() * frac, ppp);
                painter.line_segment([pos2(r.left() + 0.5, y), pos2(r.right() - 0.5, y)], s);
                let kx = r.left() + 1.5 + (r.width() - 3.0) * knob_t;
                painter.circle_filled(pos2(kx, y), 1.9, pal.bg_chrome);
                painter.circle_stroke(pos2(kx, y), 1.6, s);
            }
        }
        IconKind::Undo => {
            painter.line_segment([pos2(r.left() + 2.0, cy), pos2(r.right() - 2.0, cy)], s);
            painter.line_segment(
                [pos2(r.left() + 2.0, cy), pos2(r.left() + 5.5, cy - 3.5)],
                s,
            );
            painter.line_segment(
                [pos2(r.left() + 2.0, cy), pos2(r.left() + 5.5, cy + 3.5)],
                s,
            );
        }
        IconKind::Redo => {
            painter.line_segment([pos2(r.left() + 2.0, cy), pos2(r.right() - 2.0, cy)], s);
            painter.line_segment(
                [pos2(r.right() - 2.0, cy), pos2(r.right() - 5.5, cy - 3.5)],
                s,
            );
            painter.line_segment(
                [pos2(r.right() - 2.0, cy), pos2(r.right() - 5.5, cy + 3.5)],
                s,
            );
        }
        IconKind::Search => {
            let sc = pos2(c.x - 1.2, c.y - 1.2);
            let rad = r.width() * 0.30;
            painter.circle_stroke(sc, rad, s);
            painter.line_segment(
                [
                    pos2(sc.x + rad * 0.72, sc.y + rad * 0.72),
                    pos2(r.right() - 1.2, r.bottom() - 1.2),
                ],
                s,
            );
        }
        IconKind::Sun => {
            let rad = r.width() * 0.23;
            painter.circle_stroke(c, rad, s);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p1 = pos2(c.x + (rad + 1.8) * a.cos(), c.y + (rad + 1.8) * a.sin());
                let p2 = pos2(c.x + (rad + 3.4) * a.cos(), c.y + (rad + 3.4) * a.sin());
                painter.line_segment([p1, p2], Stroke::new(1.2_f32, color));
            }
        }
        IconKind::Moon => {
            let rad = r.width() * 0.34;
            painter.circle_stroke(c, rad, s);
            painter.circle_filled(
                pos2(c.x + rad * 0.46, c.y - rad * 0.36),
                rad * 0.78,
                pal.bg_chrome,
            );
        }
        IconKind::Sidebar => {
            let sr = Rect::from_min_max(
                pos2(snap_px(r.left() + 0.5, ppp), snap_px(r.top() + 1.2, ppp)),
                pos2(
                    snap_px(r.right() - 0.5, ppp),
                    snap_px(r.bottom() - 1.2, ppp),
                ),
            );
            painter.rect_stroke(sr, 2.0, s);
            let x = snap_px(sr.right() - sr.width() * 0.34, ppp);
            painter.line_segment([pos2(x, sr.top()), pos2(x, sr.bottom())], s);
        }
        IconKind::Trash => {
            let top = snap_px(r.top() + 3.0, ppp);
            painter.line_segment([pos2(r.left() + 1.2, top), pos2(r.right() - 1.2, top)], s);
            let body = Rect::from_min_max(
                pos2(snap_px(r.left() + 2.6, ppp), top),
                pos2(
                    snap_px(r.right() - 2.6, ppp),
                    snap_px(r.bottom() - 1.0, ppp),
                ),
            );
            painter.rect_stroke(body, 1.2, s);
        }
        IconKind::Download => {
            painter.line_segment([pos2(cx, r.top() + 1.2), pos2(cx, r.bottom() - 4.0)], s);
            painter.line_segment(
                [pos2(cx - 3.2, r.bottom() - 7.2), pos2(cx, r.bottom() - 4.0)],
                s,
            );
            painter.line_segment(
                [pos2(cx + 3.2, r.bottom() - 7.2), pos2(cx, r.bottom() - 4.0)],
                s,
            );
            let by = snap_px(r.bottom() - 1.2, ppp);
            painter.line_segment([pos2(r.left() + 2.0, by), pos2(r.right() - 2.0, by)], s);
        }
    }
}
