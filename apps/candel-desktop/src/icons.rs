// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::theme::CandelPalette;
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
    Undo,
    Redo,
    Search,
    Sun,
    Moon,
    Sidebar,
    Trash,
    Download,
}

/// Paints the signature Candel geometric brand mark (C-arc + vertical pillar + Indigo bar).
pub fn paint_brand_mark(painter: &Painter, rect: Rect, ink: Color32, indigo: Color32) {
    let h = rect.height();
    let w = rect.width();
    let cy = rect.center().y;

    // 1. Sculptural C-arc on left
    let cx = rect.left() + w * 0.34;
    let r = h * 0.38;
    let stroke = Stroke::new((h * 0.17).max(2.2), ink);
    let steps = 20;
    let start_ang = 0.72_f32;
    let end_ang = std::f32::consts::TAU - 0.72_f32;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_ang + t * (end_ang - start_ang);
        pts.push(pos2(cx + r * a.cos(), cy + r * a.sin()));
    }
    painter.add(egui::Shape::line(pts, stroke));

    // 2. Vertical capsule pillar
    let p_w = (w * 0.14).max(3.0);
    let p_h = h * 0.72;
    let p_x = rect.left() + w * 0.67;
    let pillar = Rect::from_min_size(pos2(p_x, cy - p_h * 0.5), egui::vec2(p_w, p_h));
    painter.rect_filled(pillar, p_w * 0.5, ink);

    // 3. Signature Candel Indigo bar
    let i_w = (w * 0.11).max(2.6);
    let i_h = h * 0.40;
    let i_x = rect.left() + w * 0.86;
    let ibar = Rect::from_min_size(pos2(i_x, cy - i_h * 0.5), egui::vec2(i_w, i_h));
    painter.rect_filled(ibar, i_w * 0.5, indigo);
}

/// Vector-painted `34x34` squircle icon button for the slim left drawing rail & top bar.
pub fn icon_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    icon: IconKind,
    active: bool,
    tooltip: &str,
    size: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if active {
            pal.indigo_soft
        } else if resp.hovered() {
            pal.bg_hover
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 8.0, fill);
        }
        if active {
            ui.painter()
                .rect_stroke(rect, 8.0, Stroke::new(1.0_f32, pal.indigo_bright));
        }
        let fg = if active {
            match pal.mode {
                crate::theme::ThemeMode::Dark => Color32::WHITE,
                crate::theme::ThemeMode::Light => pal.indigo,
            }
        } else if resp.hovered() {
            pal.ink_primary
        } else {
            pal.ink_secondary
        };
        paint_icon(ui.painter(), rect.shrink(size * 0.24), icon, fg, pal);
    }
    resp.on_hover_text(tooltip)
}

pub fn paint_icon(painter: &Painter, r: Rect, icon: IconKind, color: Color32, pal: &CandelPalette) {
    let s = Stroke::new(1.6_f32, color);
    let c = r.center();

    match icon {
        IconKind::Crosshair => {
            let gap = 2.4;
            painter.line_segment([pos2(c.x, r.top()), pos2(c.x, c.y - gap)], s);
            painter.line_segment([pos2(c.x, c.y + gap), pos2(c.x, r.bottom())], s);
            painter.line_segment([pos2(r.left(), c.y), pos2(c.x - gap, c.y)], s);
            painter.line_segment([pos2(c.x + gap, c.y), pos2(r.right(), c.y)], s);
            painter.circle_filled(c, 1.3, color);
        }
        IconKind::TrendLine => {
            let p1 = pos2(r.left() + 1.5, r.bottom() - 1.5);
            let p2 = pos2(r.right() - 1.5, r.top() + 1.5);
            painter.line_segment([p1, p2], s);
            painter.circle_filled(p1, 2.2, color);
            painter.circle_filled(p2, 2.2, color);
        }
        IconKind::HorizontalLine => {
            painter.line_segment([pos2(r.left(), c.y), pos2(r.right(), c.y)], s);
            painter.circle_filled(c, 2.4, color);
        }
        IconKind::ZoneBox => {
            let zr = Rect::from_min_max(
                pos2(r.left() + 0.5, r.top() + 2.5),
                pos2(r.right() - 0.5, r.bottom() - 2.5),
            );
            painter.rect_filled(
                zr,
                2.5,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 38),
            );
            painter.rect_stroke(zr, 2.5, s);
        }
        IconKind::Fibonacci => {
            for frac in [0.15_f32, 0.5_f32, 0.85_f32] {
                let y = r.top() + r.height() * frac;
                painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], s);
            }
            painter.circle_filled(
                pos2(r.left() + 3.0, r.top() + r.height() * 0.15),
                1.8,
                color,
            );
            painter.circle_filled(
                pos2(r.right() - 3.0, r.top() + r.height() * 0.85),
                1.8,
                color,
            );
        }
        IconKind::LongRr => {
            let top_box = Rect::from_min_max(
                pos2(r.left() + 1.0, r.top() + 1.0),
                pos2(r.right() - 1.0, c.y),
            );
            let bot_box = Rect::from_min_max(
                pos2(r.left() + 1.0, c.y),
                pos2(r.right() - 1.0, r.bottom() - 1.0),
            );
            painter.rect_filled(top_box, 2.0, pal.bull_soft);
            painter.rect_filled(bot_box, 2.0, pal.bear_soft);
            painter.line_segment(
                [pos2(r.left(), c.y), pos2(r.right(), c.y)],
                Stroke::new(1.5_f32, color),
            );
            // Upward chevron
            painter.line_segment(
                [pos2(c.x - 3.0, r.top() + 5.0), pos2(c.x, r.top() + 2.0)],
                Stroke::new(1.5_f32, pal.bull),
            );
            painter.line_segment(
                [pos2(c.x, r.top() + 2.0), pos2(c.x + 3.0, r.top() + 5.0)],
                Stroke::new(1.5_f32, pal.bull),
            );
        }
        IconKind::ShortRr => {
            let top_box = Rect::from_min_max(
                pos2(r.left() + 1.0, r.top() + 1.0),
                pos2(r.right() - 1.0, c.y),
            );
            let bot_box = Rect::from_min_max(
                pos2(r.left() + 1.0, c.y),
                pos2(r.right() - 1.0, r.bottom() - 1.0),
            );
            painter.rect_filled(top_box, 2.0, pal.bear_soft);
            painter.rect_filled(bot_box, 2.0, pal.bull_soft);
            painter.line_segment(
                [pos2(r.left(), c.y), pos2(r.right(), c.y)],
                Stroke::new(1.5_f32, color),
            );
            // Downward chevron
            painter.line_segment(
                [
                    pos2(c.x - 3.0, r.bottom() - 5.0),
                    pos2(c.x, r.bottom() - 2.0),
                ],
                Stroke::new(1.5_f32, pal.bear),
            );
            painter.line_segment(
                [
                    pos2(c.x, r.bottom() - 2.0),
                    pos2(c.x + 3.0, r.bottom() - 5.0),
                ],
                Stroke::new(1.5_f32, pal.bear),
            );
        }
        IconKind::Magnet => {
            let lx = r.left() + 2.5;
            let rx = r.right() - 2.5;
            let top = r.top() + 2.0;
            let mid = c.y + 1.5;
            painter.line_segment([pos2(lx, top), pos2(lx, mid)], s);
            painter.line_segment([pos2(rx, top), pos2(rx, mid)], s);
            let rad = (rx - lx) * 0.5;
            let mut arc = Vec::with_capacity(11);
            for i in 0..=10 {
                let a = std::f32::consts::PI * (i as f32 / 10.0);
                arc.push(pos2(c.x - rad * a.cos(), mid + rad * a.sin() * 0.85));
            }
            painter.add(egui::Shape::line(arc, s));
        }
        IconKind::SparklesAi => {
            let rx = r.width() * 0.46;
            let ry = r.height() * 0.46;
            let pts: [Pos2; 9] = [
                pos2(c.x, c.y - ry),
                pos2(c.x + rx * 0.28, c.y - ry * 0.28),
                pos2(c.x + rx, c.y),
                pos2(c.x + rx * 0.28, c.y + ry * 0.28),
                pos2(c.x, c.y + ry),
                pos2(c.x - rx * 0.28, c.y + ry * 0.28),
                pos2(c.x - rx, c.y),
                pos2(c.x - rx * 0.28, c.y - ry * 0.28),
                pos2(c.x, c.y - ry),
            ];
            painter.add(egui::Shape::line(pts.to_vec(), s));
        }
        IconKind::Undo => {
            let y = c.y - 1.0;
            painter.line_segment([pos2(r.left() + 2.0, y), pos2(r.right() - 3.0, y)], s);
            painter.line_segment([pos2(r.left() + 2.0, y), pos2(r.left() + 6.0, y - 3.8)], s);
            painter.line_segment([pos2(r.left() + 2.0, y), pos2(r.left() + 6.0, y + 3.8)], s);
        }
        IconKind::Redo => {
            let y = c.y - 1.0;
            painter.line_segment([pos2(r.left() + 3.0, y), pos2(r.right() - 2.0, y)], s);
            painter.line_segment(
                [pos2(r.right() - 2.0, y), pos2(r.right() - 6.0, y - 3.8)],
                s,
            );
            painter.line_segment(
                [pos2(r.right() - 2.0, y), pos2(r.right() - 6.0, y + 3.8)],
                s,
            );
        }
        IconKind::Search => {
            let sc = pos2(c.x - 1.5, c.y - 1.5);
            let rad = r.width() * 0.30;
            painter.circle_stroke(sc, rad, s);
            painter.line_segment(
                [
                    pos2(sc.x + rad * 0.72, sc.y + rad * 0.72),
                    pos2(r.right() - 1.5, r.bottom() - 1.5),
                ],
                s,
            );
        }
        IconKind::Sun => {
            let rad = r.width() * 0.24;
            painter.circle_stroke(c, rad, s);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p1 = pos2(c.x + (rad + 2.0) * a.cos(), c.y + (rad + 2.0) * a.sin());
                let p2 = pos2(c.x + (rad + 4.0) * a.cos(), c.y + (rad + 4.0) * a.sin());
                painter.line_segment([p1, p2], Stroke::new(1.4_f32, color));
            }
        }
        IconKind::Moon => {
            let rad = r.width() * 0.36;
            painter.circle_stroke(c, rad, s);
            painter.circle_filled(
                pos2(c.x + rad * 0.45, c.y - rad * 0.35),
                rad * 0.78,
                pal.bg_chrome,
            );
        }
        IconKind::Sidebar => {
            painter.rect_stroke(r, 2.5, s);
            let x = r.right() - r.width() * 0.34;
            painter.line_segment([pos2(x, r.top() + 1.0), pos2(x, r.bottom() - 1.0)], s);
        }
        IconKind::Trash => {
            let top = r.top() + 3.5;
            painter.line_segment([pos2(r.left() + 1.0, top), pos2(r.right() - 1.0, top)], s);
            let body = Rect::from_min_max(
                pos2(r.left() + 2.8, top),
                pos2(r.right() - 2.8, r.bottom() - 1.0),
            );
            painter.rect_stroke(body, 1.5, s);
        }
        IconKind::Download => {
            painter.line_segment([pos2(c.x, r.top() + 1.5), pos2(c.x, r.bottom() - 4.5)], s);
            painter.line_segment(
                [
                    pos2(c.x - 3.5, r.bottom() - 8.0),
                    pos2(c.x, r.bottom() - 4.5),
                ],
                s,
            );
            painter.line_segment(
                [
                    pos2(c.x + 3.5, r.bottom() - 8.0),
                    pos2(c.x, r.bottom() - 4.5),
                ],
                s,
            );
            painter.line_segment(
                [
                    pos2(r.left() + 2.0, r.bottom() - 1.5),
                    pos2(r.right() - 2.0, r.bottom() - 1.5),
                ],
                s,
            );
        }
    }
}
