// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::theme::{font_mono, font_regular, CandelPalette};
use candel_compute::{
    compute_fib_levels, compute_risk_reward, BollingerPoint, SupertrendPoint, VwapPoint,
};
use candel_core::{
    Actor, AnchorPoint, Candle, ChartType, DrawingObject, DrawingTool, Price, Timeframe,
};
use candel_render::ChartCamera;
use eframe::egui::{self, epaint::Mesh, pos2, Align2, Color32, Painter, Pos2, Rect, Stroke};

pub struct IndicatorSeries<'a> {
    pub ema20: &'a [Option<f64>],
    pub ema50: &'a [Option<f64>],
    pub bb20: &'a [Option<BollingerPoint>],
    pub vwap: &'a [Option<VwapPoint>],
    pub supertrend: &'a [Option<SupertrendPoint>],
    pub rsi14: &'a [Option<f64>],
}

pub struct ChartOverlayFlags {
    pub show_volume: bool,
    pub show_ema20: bool,
    pub show_ema50: bool,
    pub show_bb: bool,
    pub show_vwap: bool,
    pub show_supertrend: bool,
    pub show_rsi: bool,
    pub show_ai_layers: bool,
    pub magnet_mode: bool,
}

pub struct SymbolHudInfo<'a> {
    pub ticker: &'a str,
    pub name: &'a str,
    pub timeframe: Timeframe,
    pub source_label: &'a str,
    pub is_live: bool,
    pub is_loading: bool,
}

pub fn format_price(p: f64) -> String {
    let abs = p.abs();
    if abs >= 1.0 {
        format!("{p:.2}")
    } else if abs >= 0.01 {
        format!("{p:.4}")
    } else {
        format!("{p:.6}")
    }
}

pub fn format_volume(v: f64) -> String {
    let abs = v.abs();
    if abs >= 1_000_000_000.0 {
        format!("{:.2}B", v / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{:.2}M", v / 1_000_000.0)
    } else if abs >= 1_000.0 {
        format!("{:.1}K", v / 1_000.0)
    } else {
        format!("{v:.1}")
    }
}

/// Converts Unix nanoseconds UTC to `(year, month, day, hour, minute)` using Howard Hinnant's civil date formula.
pub fn civil_utc_from_ns(ts_ns: i64) -> (i32, u32, u32, u32, u32) {
    let total_secs = ts_ns.div_euclid(1_000_000_000);
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400) as u32;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m, d, hour, minute)
}

pub fn format_axis_time(ts_ns: i64, tf: Timeframe, full: bool) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d, hh, mm) = civil_utc_from_ns(ts_ns);
    let mon = MONTHS
        .get((m.saturating_sub(1)) as usize)
        .copied()
        .unwrap_or("Jan");
    if full {
        return format!("{d:02} {mon} {y}  {hh:02}:{mm:02}");
    }
    match tf {
        Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_) => {
            format!("{mon} {d:02} '{:02}", y.rem_euclid(100))
        }
        _ => format!("{mon} {d:02} {hh:02}:{mm:02}"),
    }
}

pub fn nice_price_ticks(min_p: f64, max_p: f64, target_count: usize) -> Vec<f64> {
    let span = (max_p - min_p).abs();
    if !span.is_finite() || span <= 1e-12 || target_count == 0 {
        return vec![min_p];
    }
    let raw_step = span / (target_count as f64);
    let mag = 10_f64.powf(raw_step.log10().floor());
    let norm = raw_step / mag;
    let nice_norm = if norm < 1.5 {
        1.0
    } else if norm < 2.25 {
        2.0
    } else if norm < 3.5 {
        2.5
    } else if norm < 7.5 {
        5.0
    } else {
        10.0
    };
    let step = (nice_norm * mag).max(1e-9);
    let first = (min_p / step).ceil() * step;
    let mut ticks = Vec::with_capacity(target_count + 3);
    let mut v = first;
    let mut guard = 0;
    while v <= max_p && guard < 32 {
        ticks.push(v);
        v += step;
        guard += 1;
    }
    ticks
}

pub fn paint_dashed_hline(
    painter: &Painter,
    x_start: f32,
    x_end: f32,
    y: f32,
    dash: f32,
    gap: f32,
    stroke: Stroke,
) {
    let mut x = x_start;
    while x < x_end {
        let nx = (x + dash).min(x_end);
        painter.line_segment([pos2(x, y), pos2(nx, y)], stroke);
        x += dash + gap;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_chart_workspace(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    hud_info: &SymbolHudInfo<'_>,
    candles: &[Candle],
    raw_candles: &[Candle],
    chart_type: ChartType,
    camera: &mut ChartCamera,
    auto_y: &mut bool,
    indicators: &IndicatorSeries<'_>,
    flags: &ChartOverlayFlags,
    drawings: &[&DrawingObject],
    pending_anchor: Option<AnchorPoint>,
    preview_tool: Option<DrawingTool>,
    allow_pan: bool,
) -> Option<AnchorPoint> {
    let full_rect = ui.available_rect_before_wrap();
    ui.allocate_rect(full_rect, egui::Sense::hover());

    let price_axis_w = 76.0_f32;
    let time_axis_h = 25.0_f32;
    let rsi_h = if flags.show_rsi { 112.0_f32 } else { 0.0_f32 };

    let content_w = (full_rect.width() - price_axis_w).max(80.0);
    let content_h = (full_rect.height() - time_axis_h).max(120.0);
    let main_h = (content_h - rsi_h).max(90.0);

    let plot_rect = Rect::from_min_size(full_rect.min, egui::vec2(content_w, main_h));
    let rsi_rect = if flags.show_rsi {
        Some(Rect::from_min_size(
            pos2(full_rect.left(), plot_rect.bottom()),
            egui::vec2(content_w, rsi_h),
        ))
    } else {
        None
    };
    let price_axis_rect = Rect::from_min_size(
        pos2(plot_rect.right(), full_rect.top()),
        egui::vec2(price_axis_w, main_h),
    );
    let time_axis_rect = Rect::from_min_size(
        pos2(full_rect.left(), full_rect.top() + content_h),
        egui::vec2(content_w, time_axis_h),
    );
    let corner_rect = Rect::from_min_size(
        pos2(plot_rect.right(), price_axis_rect.bottom()),
        egui::vec2(price_axis_w, rsi_h + time_axis_h),
    );

    let plot_resp = ui.interact(
        plot_rect,
        ui.id().with("main_plot_canvas"),
        egui::Sense::click_and_drag(),
    );
    let y_axis_resp = ui.interact(
        price_axis_rect,
        ui.id().with("y_price_axis"),
        egui::Sense::click_and_drag(),
    );

    // Price axis manual drag-to-scale & double-click auto-fit
    if y_axis_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if y_axis_resp.double_clicked() {
        *auto_y = true;
        camera.auto_fit_y(candles);
    } else if y_axis_resp.dragged() {
        *auto_y = false;
        let dy = y_axis_resp.drag_delta().y as f64;
        let center = (camera.min_price + camera.max_price) * 0.5;
        let half = ((camera.max_price - camera.min_price) * 0.5 * (1.0 + dy * 0.006)).max(1e-6);
        camera.min_price = center - half;
        camera.max_price = center + half;
    }

    // Horizontal pan (and free vertical pan when auto_y is off!)
    if allow_pan && plot_resp.dragged() {
        let delta = plot_resp.drag_delta();
        let bars_per_px = camera.visible_bars / (plot_rect.width().max(1.0) as f64);
        camera.pan_bars(-(delta.x as f64) * bars_per_px, candles.len());
        if *auto_y {
            camera.auto_fit_y(candles);
        } else {
            let price_per_px =
                (camera.max_price - camera.min_price) / (plot_rect.height().max(1.0) as f64);
            let dp = (delta.y as f64) * price_per_px;
            camera.min_price += dp;
            camera.max_price += dp;
        }
    }

    // Zoom around cursor X position on mouse wheel / trackpad
    let scroll = ui.input(|i| i.raw_scroll_delta);
    let zoom_delta = ui.input(|i| i.zoom_delta());
    if plot_resp.hovered() && (scroll.y.abs() > 0.1 || (zoom_delta - 1.0).abs() > 0.005) {
        let anchor_ratio = plot_resp
            .hover_pos()
            .map(|p| {
                ((p.x - plot_rect.left()) / plot_rect.width().max(1.0)).clamp(0.05, 0.95) as f64
            })
            .unwrap_or(0.5);
        let factor = if (zoom_delta - 1.0).abs() > 0.005 {
            (1.0 / zoom_delta) as f64
        } else if scroll.y > 0.0 {
            0.87
        } else {
            1.15
        };
        camera.zoom(factor, anchor_ratio, candles.len());
        if *auto_y {
            camera.auto_fit_y(candles);
        }
    }

    let painter = ui.painter_at(full_rect);
    painter.rect_filled(full_rect, 0.0, pal.bg_canvas);
    painter.rect_filled(price_axis_rect, 0.0, pal.bg_chrome);
    painter.rect_filled(time_axis_rect, 0.0, pal.bg_chrome);
    painter.rect_filled(corner_rect, 0.0, pal.bg_chrome);

    if candles.is_empty() {
        painter.text(
            plot_rect.center(),
            Align2::CENTER_CENTER,
            "Loading market data...",
            font_regular(14.0),
            pal.ink_muted,
        );
        return None;
    }

    let plot_painter = ui.painter_at(plot_rect);
    let range = camera.visible_range(candles.len());
    let cam_min_price = camera.min_price;
    let cam_max_price = camera.max_price;
    let cam_left_bar = camera.left_bar;
    let cam_vis_bars = camera.visible_bars;
    let bar_w = plot_rect.width() / (cam_vis_bars as f32).max(1.0);
    let span = (cam_max_price - cam_min_price).max(1e-9);

    let price_to_y = |p: f64| -> f32 {
        let t = ((p - cam_min_price) / span) as f32;
        plot_rect.bottom() - t * plot_rect.height()
    };
    let bar_to_x = |bar_idx: f64| -> f32 {
        plot_rect.left() + ((bar_idx - cam_left_bar) as f32 + 0.5) * bar_w
    };
    let ts_to_bar = |ts_ns: i64| -> f64 {
        match raw_candles.binary_search_by_key(&ts_ns, |c| c.timestamp_ns) {
            Ok(i) => i as f64,
            Err(i) => i.min(raw_candles.len().saturating_sub(1)) as f64,
        }
    };

    // 1. Vertical time grid + Bottom Time Axis labels
    let target_x_ticks = ((plot_rect.width() / 135.0).round() as usize).clamp(3, 12);
    let step_bars = ((camera.visible_bars / (target_x_ticks as f64)).ceil() as usize).max(1);
    let first_grid_bar = (range.start / step_bars) * step_bars;
    let mut b = first_grid_bar;
    while b < range.end {
        let x = bar_to_x(b as f64);
        if x >= plot_rect.left() + 24.0 && x <= plot_rect.right() - 24.0 {
            plot_painter.line_segment(
                [pos2(x, plot_rect.top()), pos2(x, plot_rect.bottom())],
                Stroke::new(1.0_f32, pal.grid_line),
            );
            if let Some(rr) = rsi_rect {
                painter.line_segment(
                    [pos2(x, rr.top()), pos2(x, rr.bottom())],
                    Stroke::new(1.0_f32, pal.grid_line),
                );
            }
            let lbl = format_axis_time(candles[b].timestamp_ns, hud_info.timeframe, false);
            painter.text(
                pos2(x, time_axis_rect.center().y),
                Align2::CENTER_CENTER,
                lbl,
                font_mono(10.5),
                pal.ink_muted,
            );
        }
        b += step_bars;
    }

    // 2. Horizontal nice price grid + Right Price Axis labels
    let target_y_ticks = ((plot_rect.height() / 56.0).round() as usize).clamp(4, 12);
    for tick_p in nice_price_ticks(camera.min_price, camera.max_price, target_y_ticks) {
        let y = price_to_y(tick_p);
        if y >= plot_rect.top() + 10.0 && y <= plot_rect.bottom() - 10.0 {
            plot_painter.line_segment(
                [pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)],
                Stroke::new(1.0_f32, pal.grid_line),
            );
            painter.text(
                pos2(price_axis_rect.left() + 8.0, y),
                Align2::LEFT_CENTER,
                format_price(tick_p),
                font_mono(10.5),
                pal.ink_muted,
            );
        }
    }

    // 3. Volume Histogram (bottom 16% of plot_rect)
    if flags.show_volume && !range.is_empty() {
        let max_vol = candles[range.clone()]
            .iter()
            .map(|c| c.volume.to_f64())
            .fold(0.0_f64, f64::max)
            .max(1e-9);
        let vol_max_h = plot_rect.height() * 0.16;
        let half_w = (bar_w * 0.34).clamp(0.8, 12.0);
        for idx in range.clone() {
            let c = candles[idx];
            let frac = (c.volume.to_f64() / max_vol).clamp(0.0, 1.0) as f32;
            let h = (frac * vol_max_h).max(1.0);
            let x = bar_to_x(idx as f64);
            let col = if c.is_bullish() {
                Color32::from_rgba_unmultiplied(pal.bull.r(), pal.bull.g(), pal.bull.b(), 44)
            } else {
                Color32::from_rgba_unmultiplied(pal.bear.r(), pal.bear.g(), pal.bear.b(), 44)
            };
            plot_painter.rect_filled(
                Rect::from_min_max(
                    pos2(x - half_w, plot_rect.bottom() - h),
                    pos2(x + half_w, plot_rect.bottom()),
                ),
                1.0,
                col,
            );
        }
    }

    // 4. Shaded Bollinger Bands (20, 2)
    if flags.show_bb {
        let mut mesh = Mesh::default();
        let fill_col = Color32::from_rgba_unmultiplied(
            pal.indigo_bright.r(),
            pal.indigo_bright.g(),
            pal.indigo_bright.b(),
            20,
        );
        let mut up_pts = Vec::with_capacity(range.len());
        let mut mid_pts = Vec::with_capacity(range.len());
        let mut lo_pts = Vec::with_capacity(range.len());

        let mut prev_quad: Option<(u32, u32)> = None;
        for idx in range.clone() {
            if let Some(Some(bp)) = indicators.bb20.get(idx) {
                let x = bar_to_x(idx as f64);
                let yu = price_to_y(bp.upper);
                let ym = price_to_y(bp.middle);
                let yl = price_to_y(bp.lower);
                up_pts.push(pos2(x, yu));
                mid_pts.push(pos2(x, ym));
                lo_pts.push(pos2(x, yl));

                let top_i = mesh.vertices.len() as u32;
                mesh.colored_vertex(pos2(x, yu), fill_col);
                mesh.colored_vertex(pos2(x, yl), fill_col);
                if let Some((pt, pb)) = prev_quad {
                    mesh.add_triangle(pt, pb, top_i);
                    mesh.add_triangle(pb, top_i + 1, top_i);
                }
                prev_quad = Some((top_i, top_i + 1));
            } else {
                prev_quad = None;
            }
        }
        if !mesh.indices.is_empty() {
            plot_painter.add(egui::Shape::mesh(mesh));
        }
        let edge_col = Color32::from_rgba_unmultiplied(
            pal.indigo_bright.r(),
            pal.indigo_bright.g(),
            pal.indigo_bright.b(),
            135,
        );
        let mid_col = Color32::from_rgba_unmultiplied(
            pal.indigo_bright.r(),
            pal.indigo_bright.g(),
            pal.indigo_bright.b(),
            75,
        );
        if up_pts.len() >= 2 {
            plot_painter.add(egui::Shape::line(up_pts, Stroke::new(1.1_f32, edge_col)));
            plot_painter.add(egui::Shape::line(lo_pts, Stroke::new(1.1_f32, edge_col)));
            plot_painter.add(egui::Shape::line(mid_pts, Stroke::new(1.0_f32, mid_col)));
        }
    }

    // 5. Main Price Series (Candles / Hollow / Heikin-Ashi / Line / Gradient Area)
    match chart_type {
        ChartType::Line | ChartType::Area => {
            let mut pts = Vec::with_capacity(range.len());
            for idx in range.clone() {
                pts.push(pos2(
                    bar_to_x(idx as f64),
                    price_to_y(candles[idx].close.to_f64()),
                ));
            }
            if chart_type == ChartType::Area && pts.len() >= 2 {
                let mut mesh = Mesh::default();
                let top_col = Color32::from_rgba_unmultiplied(
                    pal.indigo_bright.r(),
                    pal.indigo_bright.g(),
                    pal.indigo_bright.b(),
                    72,
                );
                let bot_col = Color32::from_rgba_unmultiplied(
                    pal.indigo_bright.r(),
                    pal.indigo_bright.g(),
                    pal.indigo_bright.b(),
                    2,
                );
                for (i, &p) in pts.iter().enumerate() {
                    let base = (i * 2) as u32;
                    mesh.colored_vertex(p, top_col);
                    mesh.colored_vertex(pos2(p.x, plot_rect.bottom()), bot_col);
                    if i > 0 {
                        mesh.add_triangle(base - 2, base - 1, base);
                        mesh.add_triangle(base - 1, base + 1, base);
                    }
                }
                plot_painter.add(egui::Shape::mesh(mesh));
            }
            if pts.len() >= 2 {
                plot_painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(2.0_f32, pal.indigo_bright),
                ));
            }
        }
        _ => {
            let hollow = chart_type == ChartType::HollowCandles;
            let half_body = (bar_w * 0.36).clamp(0.75, 16.0);
            let body_rounding = if half_body >= 3.0 { 1.2 } else { 0.0 };
            for idx in range.clone() {
                let c = candles[idx];
                let x = bar_to_x(idx as f64);
                let bull = c.is_bullish();
                let color = if bull { pal.bull } else { pal.bear };
                let yh = price_to_y(c.high.to_f64());
                let yl = price_to_y(c.low.to_f64());
                let yo = price_to_y(c.open.to_f64());
                let yc = price_to_y(c.close.to_f64());

                plot_painter.line_segment([pos2(x, yh), pos2(x, yl)], Stroke::new(1.15_f32, color));

                let top_y = yo.min(yc);
                let bot_y = yo.max(yc).max(top_y + 1.2);
                let body =
                    Rect::from_min_max(pos2(x - half_body, top_y), pos2(x + half_body, bot_y));
                if hollow && bull {
                    plot_painter.rect_filled(body, body_rounding, pal.bg_canvas);
                    plot_painter.rect_stroke(body, body_rounding, Stroke::new(1.3_f32, color));
                } else {
                    plot_painter.rect_filled(body, body_rounding, color);
                }
            }
        }
    }

    // 6. Indicator Overlays
    let draw_series = |series: &[Option<f64>], color: Color32, width: f32| {
        let mut pts = Vec::with_capacity(range.len());
        for idx in range.clone() {
            if let Some(Some(v)) = series.get(idx) {
                pts.push(pos2(bar_to_x(idx as f64), price_to_y(*v)));
            }
        }
        if pts.len() >= 2 {
            plot_painter.add(egui::Shape::line(pts, Stroke::new(width, color)));
        }
    };

    if flags.show_ema20 {
        draw_series(indicators.ema20, pal.amber, 1.5);
    }
    if flags.show_ema50 {
        draw_series(indicators.ema50, Color32::from_rgb(249, 115, 22), 1.5);
    }
    if flags.show_vwap {
        let mut pts = Vec::with_capacity(range.len());
        for idx in range.clone() {
            if let Some(Some(vp)) = indicators.vwap.get(idx) {
                pts.push(pos2(bar_to_x(idx as f64), price_to_y(vp.vwap)));
            }
        }
        if pts.len() >= 2 {
            plot_painter.add(egui::Shape::line(pts, Stroke::new(1.6_f32, pal.cyan)));
        }
    }
    if flags.show_supertrend {
        let indices: Vec<usize> = range.clone().collect();
        for pair in indices.windows(2) {
            if let (Some(Some(a)), Some(Some(b))) = (
                indicators.supertrend.get(pair[0]),
                indicators.supertrend.get(pair[1]),
            ) {
                if a.is_bullish != b.is_bullish {
                    continue;
                }
                let col = if b.is_bullish { pal.bull } else { pal.bear };
                plot_painter.line_segment(
                    [
                        pos2(bar_to_x(pair[0] as f64), price_to_y(a.value)),
                        pos2(bar_to_x(pair[1] as f64), price_to_y(b.value)),
                    ],
                    Stroke::new(1.8_f32, col),
                );
            }
        }
    }

    // 7. Current Live Price Horizontal Dashed Line & Y-Axis Tag
    if let Some(last) = candles.last() {
        let last_p = last.close.to_f64();
        let ly = price_to_y(last_p);
        let live_col = if last.is_bullish() {
            pal.bull
        } else {
            pal.bear
        };
        if ly >= plot_rect.top() && ly <= plot_rect.bottom() {
            paint_dashed_hline(
                &plot_painter,
                plot_rect.left(),
                plot_rect.right(),
                ly,
                4.0_f32,
                4.0_f32,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(live_col.r(), live_col.g(), live_col.b(), 150),
                ),
            );
            let tag_rect = Rect::from_min_size(
                pos2(
                    price_axis_rect.left() + 2.0,
                    (ly - 9.5).clamp(price_axis_rect.top() + 2.0, price_axis_rect.bottom() - 20.0),
                ),
                egui::vec2(price_axis_w - 5.0, 19.0),
            );
            painter.rect_filled(tag_rect, 4.0, live_col);
            painter.text(
                tag_rect.center(),
                Align2::CENTER_CENTER,
                format_price(last_p),
                font_mono(10.5),
                Color32::WHITE,
            );
        }
    }

    // Helper closure for anchor snapping
    let pos_to_anchor = |pos: Pos2| -> AnchorPoint {
        let bar_f = cam_left_bar
            + ((pos.x - plot_rect.left()) as f64 / (plot_rect.width().max(1.0) as f64))
                * cam_vis_bars
            - 0.5;
        let idx = (bar_f.round() as isize).clamp(0, (raw_candles.len().saturating_sub(1)) as isize)
            as usize;
        let candle = raw_candles[idx];
        let t = ((plot_rect.bottom() - pos.y) / plot_rect.height().max(1.0)) as f64;
        let raw_price = cam_min_price + t * span;
        let snapped = if flags.magnet_mode {
            [candle.open, candle.high, candle.low, candle.close]
                .into_iter()
                .min_by(|a, b| {
                    (a.to_f64() - raw_price)
                        .abs()
                        .total_cmp(&(b.to_f64() - raw_price).abs())
                })
                .unwrap_or_else(|| Price::from_f64(raw_price))
        } else {
            Price::from_f64(raw_price)
        };
        AnchorPoint {
            timestamp_ns: candle.timestamp_ns,
            price: snapped,
        }
    };

    // 8. Render Committed Drawings (Human + AI)
    for obj in drawings {
        if !obj.visible {
            continue;
        }
        let is_ai = matches!(obj.author, Actor::Ai { .. });
        if is_ai && !flags.show_ai_layers {
            continue;
        }
        let accent = if is_ai { pal.indigo_bright } else { pal.amber };
        paint_drawing_tool(
            &plot_painter,
            pal,
            &obj.tool,
            &obj.anchors,
            obj.style.label.as_deref(),
            accent,
            plot_rect,
            &ts_to_bar,
            &bar_to_x,
            &price_to_y,
        );
    }

    // 9. Render Live Rubber-Band Drawing Preview while moving mouse!
    if let (Some(first), Some(tool), Some(hpos)) =
        (pending_anchor, preview_tool, plot_resp.hover_pos())
    {
        let second = pos_to_anchor(hpos);
        paint_drawing_tool(
            &plot_painter,
            pal,
            &tool,
            &[first, second],
            Some("Preview"),
            pal.indigo_bright,
            plot_rect,
            &ts_to_bar,
            &bar_to_x,
            &price_to_y,
        );
    }

    // 10. Optional Lower RSI(14) Sub-Pane
    if let Some(rr) = rsi_rect {
        let rsi_painter = ui.painter_at(rr);
        let rsi_y = |v: f64| -> f32 {
            rr.bottom() - ((v.clamp(0.0, 100.0) / 100.0) as f32) * (rr.height() - 8.0) - 4.0
        };
        // Shaded 30..70 channel
        let band = Rect::from_min_max(pos2(rr.left(), rsi_y(70.0)), pos2(rr.right(), rsi_y(30.0)));
        rsi_painter.rect_filled(band, 0.0, pal.indigo_soft.gamma_multiply(0.32));
        for lvl in [30.0, 50.0, 70.0] {
            let y = rsi_y(lvl);
            paint_dashed_hline(
                &rsi_painter,
                rr.left(),
                rr.right(),
                y,
                3.0_f32,
                4.0_f32,
                Stroke::new(1.0_f32, pal.border_subtle),
            );
            painter.text(
                pos2(price_axis_rect.left() + 8.0, y),
                Align2::LEFT_CENTER,
                format!("{lvl:.0}"),
                font_mono(9.5),
                pal.ink_muted,
            );
        }

        let mut pts = Vec::with_capacity(range.len());
        let mut last_rsi = None;
        for idx in range.clone() {
            if let Some(Some(v)) = indicators.rsi14.get(idx) {
                pts.push(pos2(bar_to_x(idx as f64), rsi_y(*v)));
                last_rsi = Some(*v);
            }
        }
        if pts.len() >= 2 {
            rsi_painter.add(egui::Shape::line(
                pts,
                Stroke::new(1.6_f32, pal.indigo_bright),
            ));
        }
        let rsi_lbl = match last_rsi {
            Some(v) => format!("RSI (14)  {v:.1}"),
            None => "RSI (14)".into(),
        };
        rsi_painter.text(
            pos2(rr.left() + 12.0, rr.top() + 6.0),
            Align2::LEFT_TOP,
            rsi_lbl,
            font_mono(11.0),
            pal.indigo_bright,
        );
        painter.line_segment(
            [
                pos2(full_rect.left(), rr.top()),
                pos2(full_rect.right(), rr.top()),
            ],
            Stroke::new(1.0_f32, pal.border_subtle),
        );
    }

    // Structural gutter borders & AUTO badge
    painter.line_segment(
        [
            pos2(price_axis_rect.left(), full_rect.top()),
            pos2(price_axis_rect.left(), full_rect.bottom()),
        ],
        Stroke::new(1.0_f32, pal.border_subtle),
    );
    painter.line_segment(
        [
            pos2(full_rect.left(), time_axis_rect.top()),
            pos2(full_rect.right(), time_axis_rect.top()),
        ],
        Stroke::new(1.0_f32, pal.border_subtle),
    );

    let auto_rect = Rect::from_center_size(
        pos2(corner_rect.center().x, time_axis_rect.center().y),
        egui::vec2(46.0, 17.0),
    );
    let auto_resp = ui.interact(auto_rect, ui.id().with("auto_y_btn"), egui::Sense::click());
    if auto_resp.clicked() {
        *auto_y = !*auto_y;
        if *auto_y {
            camera.auto_fit_y(candles);
        }
    }
    painter.rect_filled(
        auto_rect,
        4.0,
        if *auto_y {
            pal.indigo_soft
        } else {
            pal.bg_dock
        },
    );
    painter.text(
        auto_rect.center(),
        Align2::CENTER_CENTER,
        "AUTO",
        font_mono(9.5),
        if *auto_y {
            pal.indigo_bright
        } else {
            pal.ink_muted
        },
    );

    // 11. Crosshair + Axis Tags + Floating Top-Left OHLCV & Indicator Legend
    let mut inspected_idx = candles.len().saturating_sub(1);
    if let Some(hpos) = plot_resp.hover_pos() {
        let cross_col = Color32::from_rgba_unmultiplied(
            pal.ink_secondary.r(),
            pal.ink_secondary.g(),
            pal.ink_secondary.b(),
            110,
        );
        paint_dashed_hline(
            &plot_painter,
            plot_rect.left(),
            plot_rect.right(),
            hpos.y,
            4.0_f32,
            4.0_f32,
            Stroke::new(1.0_f32, cross_col),
        );

        let anchor = pos_to_anchor(hpos);
        let idx = (ts_to_bar(anchor.timestamp_ns) as usize).min(candles.len().saturating_sub(1));
        inspected_idx = idx;
        let snap_x = bar_to_x(idx as f64);

        // Vertical crosshair line across main + RSI pane
        let v_bot = rsi_rect.map(|r| r.bottom()).unwrap_or(plot_rect.bottom());
        painter.line_segment(
            [pos2(snap_x, plot_rect.top()), pos2(snap_x, v_bot)],
            Stroke::new(1.0_f32, cross_col),
        );

        if flags.magnet_mode {
            let snap_y = price_to_y(anchor.price.to_f64());
            plot_painter.circle_stroke(
                pos2(snap_x, snap_y),
                4.0,
                Stroke::new(1.4_f32, pal.indigo_bright),
            );
        }

        // Crosshair Y-axis price pill
        let t = ((plot_rect.bottom() - hpos.y) / plot_rect.height().max(1.0)) as f64;
        let hover_price = cam_min_price + t * span;
        let y_pill = Rect::from_min_size(
            pos2(
                price_axis_rect.left() + 2.0,
                (hpos.y - 9.5).clamp(price_axis_rect.top() + 2.0, price_axis_rect.bottom() - 20.0),
            ),
            egui::vec2(price_axis_w - 5.0, 19.0),
        );
        painter.rect_filled(y_pill, 4.0, pal.ink_primary);
        painter.text(
            y_pill.center(),
            Align2::CENTER_CENTER,
            format_price(hover_price),
            font_mono(10.5),
            pal.bg_canvas,
        );

        // Crosshair X-axis time pill
        let time_txt = format_axis_time(candles[idx].timestamp_ns, hud_info.timeframe, true);
        let tx_w = 136.0_f32;
        let x_pill = Rect::from_min_size(
            pos2(
                (snap_x - tx_w * 0.5).clamp(
                    time_axis_rect.left() + 2.0,
                    time_axis_rect.right() - tx_w - 2.0,
                ),
                time_axis_rect.top() + 3.0,
            ),
            egui::vec2(tx_w, 19.0),
        );
        painter.rect_filled(x_pill, 4.0, pal.ink_primary);
        painter.text(
            x_pill.center(),
            Align2::CENTER_CENTER,
            time_txt,
            font_mono(10.0),
            pal.bg_canvas,
        );
    }

    // Floating Top-Left Legend Card
    paint_chart_legend(
        &plot_painter,
        pal,
        plot_rect,
        hud_info,
        candles,
        inspected_idx,
        indicators,
        flags,
    );

    if plot_resp.clicked() {
        plot_resp.interact_pointer_pos().map(pos_to_anchor)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_chart_legend(
    painter: &Painter,
    pal: &CandelPalette,
    plot_rect: Rect,
    hud: &SymbolHudInfo<'_>,
    candles: &[Candle],
    idx: usize,
    ind: &IndicatorSeries<'_>,
    flags: &ChartOverlayFlags,
) {
    let c = candles[idx];
    let o = c.open.to_f64();
    let h = c.high.to_f64();
    let l = c.low.to_f64();
    let cl = c.close.to_f64();
    let chg = cl - o;
    let chg_pct = if o.abs() > 1e-9 {
        (chg / o) * 100.0
    } else {
        0.0
    };
    let bar_col = if c.is_bullish() { pal.bull } else { pal.bear };

    let x0 = plot_rect.left() + 14.0;
    let y0 = plot_rect.top() + 12.0;

    let _ = (
        hud.ticker,
        hud.name,
        hud.timeframe,
        hud.source_label,
        hud.is_live,
        hud.is_loading,
    );

    // Row 1: Hovered / Active Bar OHLC + Change + Volume
    let ohlc = format!(
        "O {}   H {}   L {}   C {}   {:+.2} ({:+.2}%)   Vol {}",
        format_price(o),
        format_price(h),
        format_price(l),
        format_price(cl),
        chg,
        chg_pct,
        format_volume(c.volume.to_f64())
    );
    painter.text(
        pos2(x0, y0),
        Align2::LEFT_TOP,
        ohlc,
        font_mono(11.0),
        bar_col,
    );

    // Row 2: Active indicator values at inspected bar
    let mut cx = x0;
    let iy = y0 + 18.0;
    if flags.show_ema20 {
        if let Some(Some(v)) = ind.ema20.get(idx) {
            let txt = format!("EMA 20  {}   ", format_price(*v));
            let g = painter.layout_no_wrap(txt.clone(), font_mono(10.5), pal.amber);
            let w = g.size().x;
            painter.galley(pos2(cx, iy), g, pal.amber);
            cx += w;
        }
    }
    if flags.show_ema50 {
        if let Some(Some(v)) = ind.ema50.get(idx) {
            let col = Color32::from_rgb(249, 115, 22);
            let txt = format!("EMA 50  {}   ", format_price(*v));
            let g = painter.layout_no_wrap(txt, font_mono(10.5), col);
            let w = g.size().x;
            painter.galley(pos2(cx, iy), g, col);
            cx += w;
        }
    }
    if flags.show_vwap {
        if let Some(Some(vp)) = ind.vwap.get(idx) {
            let txt = format!("VWAP  {}   ", format_price(vp.vwap));
            let g = painter.layout_no_wrap(txt, font_mono(10.5), pal.cyan);
            let w = g.size().x;
            painter.galley(pos2(cx, iy), g, pal.cyan);
            cx += w;
        }
    }
    if flags.show_bb {
        if let Some(Some(bp)) = ind.bb20.get(idx) {
            let txt = format!(
                "BB 20  {} / {}",
                format_price(bp.upper),
                format_price(bp.lower)
            );
            let g = painter.layout_no_wrap(txt, font_mono(10.5), pal.indigo_bright);
            painter.galley(pos2(cx, iy), g, pal.indigo_bright);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_drawing_tool(
    painter: &Painter,
    pal: &CandelPalette,
    tool: &DrawingTool,
    anchors: &[AnchorPoint],
    label: Option<&str>,
    accent: Color32,
    plot_rect: Rect,
    ts_to_bar: &dyn Fn(i64) -> f64,
    bar_to_x: &dyn Fn(f64) -> f32,
    price_to_y: &dyn Fn(f64) -> f32,
) {
    match tool {
        DrawingTool::HorizontalLine => {
            if let Some(a) = anchors.first() {
                let y = price_to_y(a.price.to_f64());
                painter.line_segment(
                    [pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)],
                    Stroke::new(1.5_f32, accent),
                );
                if let Some(lbl) = label {
                    let pill_txt = format!(" {lbl} ");
                    let g = painter.layout_no_wrap(pill_txt, font_mono(10.0), accent);
                    let bg = Rect::from_min_size(
                        pos2(plot_rect.left() + 12.0, y - g.size().y - 5.0),
                        g.size() + egui::vec2(6.0, 3.0),
                    );
                    painter.rect_filled(bg, 4.0, pal.bg_chrome);
                    painter.rect_stroke(bg, 4.0, Stroke::new(1.0_f32, accent));
                    painter.galley(pos2(bg.left() + 3.0, bg.top() + 1.5), g, accent);
                }
            }
        }
        DrawingTool::TrendLine { .. } if anchors.len() >= 2 => {
            let p1 = pos2(
                bar_to_x(ts_to_bar(anchors[0].timestamp_ns)),
                price_to_y(anchors[0].price.to_f64()),
            );
            let p2 = pos2(
                bar_to_x(ts_to_bar(anchors[1].timestamp_ns)),
                price_to_y(anchors[1].price.to_f64()),
            );
            painter.line_segment([p1, p2], Stroke::new(1.9_f32, accent));
            painter.circle_filled(p1, 3.2, accent);
            painter.circle_filled(p2, 3.2, accent);
        }
        DrawingTool::Rectangle if anchors.len() >= 2 => {
            let p1 = pos2(
                bar_to_x(ts_to_bar(anchors[0].timestamp_ns)),
                price_to_y(anchors[0].price.to_f64()),
            );
            let p2 = pos2(
                bar_to_x(ts_to_bar(anchors[1].timestamp_ns)),
                price_to_y(anchors[1].price.to_f64()),
            );
            let box_rect = Rect::from_two_pos(p1, p2);
            painter.rect_filled(
                box_rect,
                3.0,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28),
            );
            painter.rect_stroke(box_rect, 3.0, Stroke::new(1.3_f32, accent));
            if let Some(lbl) = label {
                painter.text(
                    pos2(box_rect.left() + 6.0, box_rect.top() + 4.0),
                    Align2::LEFT_TOP,
                    lbl,
                    font_mono(10.0),
                    accent,
                );
            }
        }
        DrawingTool::FibRetracement { levels, .. } if anchors.len() >= 2 => {
            let x1 = bar_to_x(ts_to_bar(anchors[0].timestamp_ns));
            let x2 = bar_to_x(ts_to_bar(anchors[1].timestamp_ns));
            let xl = x1.min(x2);
            let xr = x1.max(x2).max(xl + 110.0);
            let fibs = compute_fib_levels(anchors[0].price, anchors[1].price, levels);

            // Subtle golden pocket (0.5..0.618) highlight
            if let (Some(f50), Some(f618)) = (
                fibs.iter().find(|l| (l.ratio - 0.5).abs() < 0.01),
                fibs.iter().find(|l| (l.ratio - 0.618).abs() < 0.01),
            ) {
                let gp = Rect::from_two_pos(
                    pos2(xl, price_to_y(f50.price.to_f64())),
                    pos2(xr, price_to_y(f618.price.to_f64())),
                );
                painter.rect_filled(
                    gp,
                    0.0,
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26),
                );
            }

            for lvl in fibs {
                let y = price_to_y(lvl.price.to_f64());
                painter.line_segment([pos2(xl, y), pos2(xr, y)], Stroke::new(1.1_f32, accent));
                painter.text(
                    pos2(xl + 5.0, y - 2.0),
                    Align2::LEFT_BOTTOM,
                    format!("{:.3}  ({})", lvl.ratio, format_price(lvl.price.to_f64())),
                    font_mono(10.0),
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
        } if anchors.len() >= 2 => {
            let is_long = matches!(tool, DrawingTool::LongPosition { .. });
            let x1 = bar_to_x(ts_to_bar(anchors[0].timestamp_ns));
            let x2 = bar_to_x(ts_to_bar(anchors[1].timestamp_ns)).max(x1 + 110.0);
            let ye = price_to_y(entry.to_f64());
            let ysl = price_to_y(stop_loss.to_f64());
            let ytp = price_to_y(take_profit.to_f64());

            let tp_rect = Rect::from_two_pos(pos2(x1, ye), pos2(x2, ytp));
            let sl_rect = Rect::from_two_pos(pos2(x1, ye), pos2(x2, ysl));
            painter.rect_filled(tp_rect, 3.0, pal.bull_soft);
            painter.rect_stroke(tp_rect, 3.0, Stroke::new(1.0_f32, pal.bull));
            painter.rect_filled(sl_rect, 3.0, pal.bear_soft);
            painter.rect_stroke(sl_rect, 3.0, Stroke::new(1.0_f32, pal.bear));
            painter.line_segment(
                [pos2(x1, ye), pos2(x2, ye)],
                Stroke::new(1.6_f32, pal.ink_primary),
            );

            let rr = compute_risk_reward(*entry, *stop_loss, *take_profit, is_long);
            let badge = format!(
                "{} {:.2}R  •  TP {:+.2}%  •  SL -{:.2}%",
                if is_long { "LONG" } else { "SHORT" },
                rr.rr_ratio,
                rr.reward_pct,
                rr.risk_pct
            );
            let g = painter.layout_no_wrap(badge, font_mono(10.0), pal.ink_primary);
            let pill = Rect::from_min_size(
                pos2(x1 + 6.0, ye - g.size().y - 5.0),
                g.size() + egui::vec2(10.0, 4.0),
            );
            painter.rect_filled(pill, 4.0, pal.bg_chrome);
            painter.rect_stroke(pill, 4.0, Stroke::new(1.0_f32, pal.border_strong));
            painter.galley(
                pos2(pill.left() + 5.0, pill.top() + 2.0),
                g,
                pal.ink_primary,
            );
        }
        _ => {}
    }
}
