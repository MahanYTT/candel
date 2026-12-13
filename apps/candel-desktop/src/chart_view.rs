// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use crate::theme::{font_mono, font_regular, font_semibold, snap_px, CandelPalette};
use candel_compute::{
    compute_fib_levels, compute_risk_reward, BollingerPoint, SupertrendPoint, VwapPoint,
};
use candel_core::{
    Actor, AnchorPoint, Candle, ChartType, DrawingObject, DrawingTool, Price, Timeframe,
};
use candel_render::ChartCamera;
use eframe::egui::{self, epaint::Mesh, pos2, Align2, Color32, Painter, Pos2, Rect, Stroke};

const DAY_NS: i64 = 86_400_000_000_000;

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

/// Paints a smooth anti-aliased mini sparkline inside watchlist rows.
pub fn paint_sparkline(painter: &Painter, rect: Rect, candles: &[Candle], color: Color32) {
    let take = candles.len().min(28);
    if take < 3 {
        return;
    }
    let slice = &candles[candles.len() - take..];
    let mut min_p = f64::INFINITY;
    let mut max_p = f64::NEG_INFINITY;
    for c in slice {
        let v = c.close.to_f64();
        if v < min_p {
            min_p = v;
        }
        if v > max_p {
            max_p = v;
        }
    }
    let span = (max_p - min_p).max(1e-9);
    let mut pts = Vec::with_capacity(take);
    for (i, c) in slice.iter().enumerate() {
        let tx = (i as f32) / ((take - 1) as f32);
        let ty = ((c.close.to_f64() - min_p) / span) as f32;
        pts.push(pos2(
            rect.left() + tx * rect.width(),
            rect.bottom() - 1.5 - ty * (rect.height() - 3.0),
        ));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(1.25_f32, color)));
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
    let ppp = ui.ctx().pixels_per_point();
    let full_rect = ui.available_rect_before_wrap();
    ui.allocate_rect(full_rect, egui::Sense::hover());

    let price_axis_w = 68.0_f32;
    let time_axis_h = 22.0_f32;
    let rsi_h = if flags.show_rsi { 104.0_f32 } else { 0.0_f32 };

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
            0.88
        } else {
            1.14
        };
        camera.zoom(factor, anchor_ratio, candles.len());
        if *auto_y {
            camera.auto_fit_y(candles);
        }
    }

    let painter = ui.painter_at(full_rect);
    painter.rect_filled(full_rect, 0.0, pal.bg_canvas);
    painter.rect_filled(price_axis_rect, 0.0, pal.bg_canvas);
    painter.rect_filled(time_axis_rect, 0.0, pal.bg_canvas);
    painter.rect_filled(corner_rect, 0.0, pal.bg_canvas);

    if candles.is_empty() {
        painter.text(
            plot_rect.center(),
            Align2::CENTER_CENTER,
            "Loading market data...",
            font_regular(13.0),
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

    // 1. Pixel-snapped Vertical Time Grid + Bottom Time Axis labels
    let target_x_ticks = ((plot_rect.width() / 145.0).round() as usize).clamp(3, 12);
    let step_bars = ((cam_vis_bars / (target_x_ticks as f64)).ceil() as usize).max(1);
    let first_grid_bar = (range.start / step_bars) * step_bars;
    let mut b = first_grid_bar;
    while b < range.end {
        let x = snap_px(bar_to_x(b as f64), ppp);
        if x >= plot_rect.left() + 30.0 && x <= plot_rect.right() - 30.0 {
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
                font_mono(10.0),
                pal.ink_muted,
            );
        }
        b += step_bars;
    }

    // 2. Pixel-snapped Horizontal Price Grid + Right Price Axis labels
    let target_y_ticks = ((plot_rect.height() / 58.0).round() as usize).clamp(4, 12);
    for tick_p in nice_price_ticks(cam_min_price, cam_max_price, target_y_ticks) {
        let y = snap_px(price_to_y(tick_p), ppp);
        if y >= plot_rect.top() + 12.0 && y <= plot_rect.bottom() - 12.0 {
            plot_painter.line_segment(
                [pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)],
                Stroke::new(1.0_f32, pal.grid_line),
            );
            painter.text(
                pos2(price_axis_rect.left() + 7.0, y),
                Align2::LEFT_CENTER,
                format_price(tick_p),
                font_mono(10.0),
                pal.ink_muted,
            );
        }
    }

    // 3. Subtle Volume Histogram (bottom 14% of plot_rect)
    if flags.show_volume && !range.is_empty() {
        let max_vol = candles[range.clone()]
            .iter()
            .map(|c| c.volume.to_f64())
            .fold(0.0_f64, f64::max)
            .max(1e-9);
        let vol_max_h = plot_rect.height() * 0.14;
        let half_w = (bar_w * 0.34).clamp(0.75, 11.0);
        for idx in range.clone() {
            let c = candles[idx];
            let frac = (c.volume.to_f64() / max_vol).clamp(0.0, 1.0) as f32;
            let h = (frac * vol_max_h).max(1.0);
            let x = snap_px(bar_to_x(idx as f64), ppp);
            let col = if c.is_bullish() {
                Color32::from_rgba_unmultiplied(pal.bull.r(), pal.bull.g(), pal.bull.b(), 34)
            } else {
                Color32::from_rgba_unmultiplied(pal.bear.r(), pal.bear.g(), pal.bear.b(), 34)
            };
            plot_painter.rect_filled(
                Rect::from_min_max(
                    pos2(x - half_w, plot_rect.bottom() - h),
                    pos2(x + half_w, plot_rect.bottom()),
                ),
                0.5,
                col,
            );
        }
    }

    // 4. Delicate 4x-MSAA Bollinger Band Channel (when enabled)
    if flags.show_bb {
        let mut mesh = Mesh::default();
        let fill_col = Color32::from_rgba_unmultiplied(
            pal.indigo_bright.r(),
            pal.indigo_bright.g(),
            pal.indigo_bright.b(),
            12,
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
            115,
        );
        let mid_col = Color32::from_rgba_unmultiplied(
            pal.indigo_bright.r(),
            pal.indigo_bright.g(),
            pal.indigo_bright.b(),
            55,
        );
        if up_pts.len() >= 2 {
            plot_painter.add(egui::Shape::line(up_pts, Stroke::new(1.15_f32, edge_col)));
            plot_painter.add(egui::Shape::line(lo_pts, Stroke::new(1.15_f32, edge_col)));
            plot_painter.add(egui::Shape::line(mid_pts, Stroke::new(1.0_f32, mid_col)));
        }
    }

    // 5. Main Price Series (Pixel-snapped wicks + crisp candles / smooth Area gradient)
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
                    58,
                );
                let bot_col = Color32::from_rgba_unmultiplied(
                    pal.indigo_bright.r(),
                    pal.indigo_bright.g(),
                    pal.indigo_bright.b(),
                    0,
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
                    Stroke::new(1.8_f32, pal.indigo_bright),
                ));
            }
        }
        _ => {
            let hollow = chart_type == ChartType::HollowCandles;
            let half_body = (bar_w * 0.35).clamp(0.75, 14.0);
            let body_rounding = if half_body >= 3.5 { 1.0 } else { 0.0 };
            for idx in range.clone() {
                let c = candles[idx];
                let x = snap_px(bar_to_x(idx as f64), ppp);
                let bull = c.is_bullish();
                let color = if bull { pal.bull } else { pal.bear };
                let yh = price_to_y(c.high.to_f64());
                let yl = price_to_y(c.low.to_f64());
                let yo = price_to_y(c.open.to_f64());
                let yc = price_to_y(c.close.to_f64());

                plot_painter.line_segment([pos2(x, yh), pos2(x, yl)], Stroke::new(1.05_f32, color));

                let top_y = yo.min(yc);
                let bot_y = yo.max(yc).max(top_y + 1.0);
                let body =
                    Rect::from_min_max(pos2(x - half_body, top_y), pos2(x + half_body, bot_y));
                if hollow && bull {
                    plot_painter.rect_filled(body, body_rounding, pal.bg_canvas);
                    plot_painter.rect_stroke(body, body_rounding, Stroke::new(1.2_f32, color));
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
        draw_series(indicators.ema20, pal.amber, 1.4);
    }
    if flags.show_ema50 {
        draw_series(indicators.ema50, Color32::from_rgb(249, 115, 22), 1.4);
    }
    if flags.show_vwap {
        // Split polylines across daily UTC session boundaries so session resets have zero jump lines!
        let mut seg = Vec::new();
        let mut prev_day: Option<i64> = None;
        for idx in range.clone() {
            if let Some(Some(vp)) = indicators.vwap.get(idx) {
                let day = candles[idx].timestamp_ns.div_euclid(DAY_NS);
                if prev_day.is_some() && prev_day != Some(day) && seg.len() >= 2 {
                    plot_painter.add(egui::Shape::line(
                        std::mem::take(&mut seg),
                        Stroke::new(1.45_f32, pal.cyan),
                    ));
                } else if prev_day != Some(day) {
                    seg.clear();
                }
                prev_day = Some(day);
                seg.push(pos2(bar_to_x(idx as f64), price_to_y(vp.vwap)));
            }
        }
        if seg.len() >= 2 {
            plot_painter.add(egui::Shape::line(seg, Stroke::new(1.45_f32, pal.cyan)));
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
                    Stroke::new(1.6_f32, col),
                );
            }
        }
    }

    // 7. Current Live Price Horizontal Dashed Line & Y-Axis Tag
    if let Some(last) = candles.last() {
        let last_p = last.close.to_f64();
        let ly = snap_px(price_to_y(last_p), ppp);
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
                3.0_f32,
                3.0_f32,
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(live_col.r(), live_col.g(), live_col.b(), 130),
                ),
            );
            let tag_rect = Rect::from_min_size(
                pos2(
                    price_axis_rect.left() + 3.0,
                    (ly - 8.5).clamp(price_axis_rect.top() + 2.0, price_axis_rect.bottom() - 18.0),
                ),
                egui::vec2(price_axis_w - 6.0, 17.0),
            );
            painter.rect_filled(tag_rect, 3.5, live_col);
            painter.text(
                tag_rect.center(),
                Align2::CENTER_CENTER,
                format_price(last_p),
                font_mono(10.0),
                Color32::WHITE,
            );
        }
    }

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

    // 8. Committed Drawings (Human + AI) + Live Rubber-Band Preview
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

    // 9. Optional Lower RSI(14) Sub-Pane
    if let Some(rr) = rsi_rect {
        let rsi_painter = ui.painter_at(rr);
        let rsi_y = |v: f64| -> f32 {
            rr.bottom() - ((v.clamp(0.0, 100.0) / 100.0) as f32) * (rr.height() - 8.0) - 4.0
        };
        let band = Rect::from_min_max(pos2(rr.left(), rsi_y(70.0)), pos2(rr.right(), rsi_y(30.0)));
        rsi_painter.rect_filled(band, 0.0, pal.indigo_soft.gamma_multiply(0.35));
        for lvl in [30.0, 50.0, 70.0] {
            let y = snap_px(rsi_y(lvl), ppp);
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
                pos2(price_axis_rect.left() + 7.0, y),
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
                Stroke::new(1.45_f32, pal.indigo_bright),
            ));
        }
        let rsi_lbl = match last_rsi {
            Some(v) => format!("RSI 14  {v:.1}"),
            None => "RSI 14".into(),
        };
        rsi_painter.text(
            pos2(rr.left() + 14.0, rr.top() + 5.0),
            Align2::LEFT_TOP,
            rsi_lbl,
            font_mono(10.5),
            pal.indigo_bright,
        );
        let ry = snap_px(rr.top(), ppp);
        painter.line_segment(
            [pos2(full_rect.left(), ry), pos2(full_rect.right(), ry)],
            Stroke::new(1.0_f32, pal.border_subtle),
        );
    }

    // Structural pixel-snapped gutter borders & AUTO badge
    let ax_x = snap_px(price_axis_rect.left(), ppp);
    let tx_y = snap_px(time_axis_rect.top(), ppp);
    painter.line_segment(
        [pos2(ax_x, full_rect.top()), pos2(ax_x, full_rect.bottom())],
        Stroke::new(1.0_f32, pal.border_subtle),
    );
    painter.line_segment(
        [pos2(full_rect.left(), tx_y), pos2(full_rect.right(), tx_y)],
        Stroke::new(1.0_f32, pal.border_subtle),
    );

    let auto_rect = Rect::from_center_size(
        pos2(corner_rect.center().x, time_axis_rect.center().y),
        egui::vec2(40.0, 15.0),
    );
    let auto_resp = ui.interact(auto_rect, ui.id().with("auto_y_btn"), egui::Sense::click());
    if auto_resp.clicked() {
        *auto_y = !*auto_y;
        if *auto_y {
            camera.auto_fit_y(candles);
        }
    }
    if *auto_y || auto_resp.hovered() {
        painter.rect_filled(auto_rect, 3.0, pal.bg_pill_active);
    }
    painter.text(
        auto_rect.center(),
        Align2::CENTER_CENTER,
        "AUTO",
        font_mono(9.0),
        if *auto_y {
            pal.ink_primary
        } else {
            pal.ink_muted
        },
    );

    // 10. Crosshair + Axis Tags + Single Clean TradingView Top-Left Legend
    let mut inspected_idx = candles.len().saturating_sub(1);
    if let Some(hpos) = plot_resp.hover_pos() {
        let cross_col = Color32::from_rgba_unmultiplied(
            pal.ink_secondary.r(),
            pal.ink_secondary.g(),
            pal.ink_secondary.b(),
            95,
        );
        let hy = snap_px(hpos.y, ppp);
        paint_dashed_hline(
            &plot_painter,
            plot_rect.left(),
            plot_rect.right(),
            hy,
            3.5_f32,
            3.5_f32,
            Stroke::new(1.0_f32, cross_col),
        );

        let anchor = pos_to_anchor(hpos);
        let idx = (ts_to_bar(anchor.timestamp_ns) as usize).min(candles.len().saturating_sub(1));
        inspected_idx = idx;
        let snap_x = snap_px(bar_to_x(idx as f64), ppp);

        let v_bot = rsi_rect.map(|r| r.bottom()).unwrap_or(plot_rect.bottom());
        painter.line_segment(
            [pos2(snap_x, plot_rect.top()), pos2(snap_x, v_bot)],
            Stroke::new(1.0_f32, cross_col),
        );

        if flags.magnet_mode {
            let snap_y = price_to_y(anchor.price.to_f64());
            plot_painter.circle_stroke(
                pos2(snap_x, snap_y),
                3.5,
                Stroke::new(1.3_f32, pal.indigo_bright),
            );
        }

        let t = ((plot_rect.bottom() - hpos.y) / plot_rect.height().max(1.0)) as f64;
        let hover_price = cam_min_price + t * span;
        let y_pill = Rect::from_min_size(
            pos2(
                price_axis_rect.left() + 3.0,
                (hpos.y - 8.5).clamp(price_axis_rect.top() + 2.0, price_axis_rect.bottom() - 18.0),
            ),
            egui::vec2(price_axis_w - 6.0, 17.0),
        );
        painter.rect_filled(y_pill, 3.5, pal.bg_pill_active);
        painter.rect_stroke(y_pill, 3.5, Stroke::new(1.0_f32, pal.border_strong));
        painter.text(
            y_pill.center(),
            Align2::CENTER_CENTER,
            format_price(hover_price),
            font_mono(10.0),
            pal.ink_primary,
        );

        let time_txt = format_axis_time(candles[idx].timestamp_ns, hud_info.timeframe, true);
        let tx_w = 126.0_f32;
        let x_pill = Rect::from_min_size(
            pos2(
                (snap_x - tx_w * 0.5).clamp(
                    time_axis_rect.left() + 2.0,
                    time_axis_rect.right() - tx_w - 2.0,
                ),
                time_axis_rect.top() + 2.5,
            ),
            egui::vec2(tx_w, 17.0),
        );
        painter.rect_filled(x_pill, 3.5, pal.bg_pill_active);
        painter.rect_stroke(x_pill, 3.5, Stroke::new(1.0_f32, pal.border_strong));
        painter.text(
            x_pill.center(),
            Align2::CENTER_CENTER,
            time_txt,
            font_mono(9.5),
            pal.ink_primary,
        );
    }

    paint_tradingview_header(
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
fn paint_tradingview_header(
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
    let val_col = if c.is_bullish() { pal.bull } else { pal.bear };

    let x0 = plot_rect.left() + 14.0;
    let y0 = plot_rect.top() + 10.0;
    let mut cx = x0;

    // 1. Instrument Title · Timeframe · Exchange + Live Dot
    let display_name = if hud.name.is_empty() {
        hud.ticker
    } else {
        hud.name
    };
    let g_name = painter.layout_no_wrap(
        display_name.to_owned(),
        font_semibold(12.5),
        pal.ink_primary,
    );
    let nw = g_name.size().x;
    painter.galley(pos2(cx, y0), g_name, pal.ink_primary);
    cx += nw + 6.0;

    let meta_txt = format!("· {} · {}", hud.timeframe.label(), hud.source_label);
    let g_meta = painter.layout_no_wrap(meta_txt, font_regular(11.5), pal.ink_muted);
    let mw = g_meta.size().x;
    painter.galley(pos2(cx, y0 + 0.5), g_meta, pal.ink_muted);
    cx += mw + 9.0;

    let dot_col = if hud.is_loading {
        pal.amber
    } else if hud.is_live {
        pal.bull
    } else {
        pal.ink_muted
    };
    painter.circle_filled(pos2(cx, y0 + 7.5), 3.0, dot_col);
    cx += 12.0;

    // 2. Two-tone OHLCV inline (muted key + colored tabular value, exact TradingView standard)
    for (k, v) in [
        ("O ", format_price(o)),
        ("H ", format_price(h)),
        ("L ", format_price(l)),
        ("C ", format_price(cl)),
    ] {
        let gk = painter.layout_no_wrap(k.to_owned(), font_mono(10.5), pal.ink_muted);
        let kw = gk.size().x;
        painter.galley(pos2(cx, y0 + 1.5), gk, pal.ink_muted);
        cx += kw;

        let gv = painter.layout_no_wrap(format!("{v}  "), font_mono(10.5), val_col);
        let vw = gv.size().x;
        painter.galley(pos2(cx, y0 + 1.5), gv, val_col);
        cx += vw;
    }

    let delta_str = format!("{chg:+.2} ({chg_pct:+.2}%)   ");
    let gd = painter.layout_no_wrap(delta_str, font_mono(10.5), val_col);
    let dw = gd.size().x;
    painter.galley(pos2(cx, y0 + 1.5), gd, val_col);
    cx += dw;

    let gvk = painter.layout_no_wrap("Vol ".to_owned(), font_mono(10.5), pal.ink_muted);
    let vkw = gvk.size().x;
    painter.galley(pos2(cx, y0 + 1.5), gvk, pal.ink_muted);
    cx += vkw;
    let gvv = painter.layout_no_wrap(
        format_volume(c.volume.to_f64()),
        font_mono(10.5),
        pal.ink_secondary,
    );
    painter.galley(pos2(cx, y0 + 1.5), gvv, pal.ink_secondary);

    // 3. Second row: Compact active indicator values
    let mut ix = x0;
    let iy = y0 + 19.0;
    if flags.show_ema20 {
        if let Some(Some(v)) = ind.ema20.get(idx) {
            let g = painter.layout_no_wrap(
                format!("EMA 20  {}    ", format_price(*v)),
                font_mono(10.0),
                pal.amber,
            );
            let w = g.size().x;
            painter.galley(pos2(ix, iy), g, pal.amber);
            ix += w;
        }
    }
    if flags.show_ema50 {
        if let Some(Some(v)) = ind.ema50.get(idx) {
            let col = Color32::from_rgb(249, 115, 22);
            let g = painter.layout_no_wrap(
                format!("EMA 50  {}    ", format_price(*v)),
                font_mono(10.0),
                col,
            );
            let w = g.size().x;
            painter.galley(pos2(ix, iy), g, col);
            ix += w;
        }
    }
    if flags.show_vwap {
        if let Some(Some(vp)) = ind.vwap.get(idx) {
            let g = painter.layout_no_wrap(
                format!("VWAP  {}    ", format_price(vp.vwap)),
                font_mono(10.0),
                pal.cyan,
            );
            let w = g.size().x;
            painter.galley(pos2(ix, iy), g, pal.cyan);
            ix += w;
        }
    }
    if flags.show_bb {
        if let Some(Some(bp)) = ind.bb20.get(idx) {
            let g = painter.layout_no_wrap(
                format!(
                    "BB 20  {} / {}",
                    format_price(bp.upper),
                    format_price(bp.lower)
                ),
                font_mono(10.0),
                pal.indigo_bright,
            );
            painter.galley(pos2(ix, iy), g, pal.indigo_bright);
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
                    Stroke::new(1.4_f32, accent),
                );
                if let Some(lbl) = label {
                    let g = painter.layout_no_wrap(format!(" {lbl} "), font_mono(9.5), accent);
                    let bg = Rect::from_min_size(
                        pos2(plot_rect.left() + 12.0, y - g.size().y - 4.0),
                        g.size() + egui::vec2(6.0, 2.0),
                    );
                    painter.rect_filled(bg, 3.0, pal.bg_chrome);
                    painter.rect_stroke(bg, 3.0, Stroke::new(1.0_f32, accent));
                    painter.galley(pos2(bg.left() + 3.0, bg.top() + 1.0), g, accent);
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
            painter.line_segment([p1, p2], Stroke::new(1.7_f32, accent));
            painter.circle_filled(p1, 2.8, pal.bg_canvas);
            painter.circle_stroke(p1, 2.8, Stroke::new(1.4_f32, accent));
            painter.circle_filled(p2, 2.8, pal.bg_canvas);
            painter.circle_stroke(p2, 2.8, Stroke::new(1.4_f32, accent));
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
                2.5,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 22),
            );
            painter.rect_stroke(box_rect, 2.5, Stroke::new(1.2_f32, accent));
            if let Some(lbl) = label {
                painter.text(
                    pos2(box_rect.left() + 6.0, box_rect.top() + 4.0),
                    Align2::LEFT_TOP,
                    lbl,
                    font_mono(9.5),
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
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 20),
                );
            }

            for lvl in fibs {
                let y = price_to_y(lvl.price.to_f64());
                painter.line_segment([pos2(xl, y), pos2(xr, y)], Stroke::new(1.05_f32, accent));
                painter.text(
                    pos2(xl + 5.0, y - 2.0),
                    Align2::LEFT_BOTTOM,
                    format!("{:.3}  ({})", lvl.ratio, format_price(lvl.price.to_f64())),
                    font_mono(9.5),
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
            painter.rect_filled(tp_rect, 2.5, pal.bull_soft);
            painter.rect_stroke(tp_rect, 2.5, Stroke::new(1.0_f32, pal.bull));
            painter.rect_filled(sl_rect, 2.5, pal.bear_soft);
            painter.rect_stroke(sl_rect, 2.5, Stroke::new(1.0_f32, pal.bear));
            painter.line_segment(
                [pos2(x1, ye), pos2(x2, ye)],
                Stroke::new(1.4_f32, pal.ink_primary),
            );

            let rr = compute_risk_reward(*entry, *stop_loss, *take_profit, is_long);
            let badge = format!(
                "{} {:.2}R  •  TP {:+.2}%  •  SL -{:.2}%",
                if is_long { "LONG" } else { "SHORT" },
                rr.rr_ratio,
                rr.reward_pct,
                rr.risk_pct
            );
            let g = painter.layout_no_wrap(badge, font_mono(9.5), pal.ink_primary);
            let pill = Rect::from_min_size(
                pos2(x1 + 6.0, ye - g.size().y - 4.0),
                g.size() + egui::vec2(8.0, 3.0),
            );
            painter.rect_filled(pill, 3.5, pal.bg_chrome);
            painter.rect_stroke(pill, 3.5, Stroke::new(1.0_f32, pal.border_strong));
            painter.galley(
                pos2(pill.left() + 4.0, pill.top() + 1.5),
                g,
                pal.ink_primary,
            );
        }
        _ => {}
    }
}
