// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// Native chart geometry mapped from the owner's desktop CSS and canvas renderer.
// Offscreen paint, event hit-testing and chart-action previews share the scale.
use crate::chart::{price, Action, Anchor, Chart, Guide, LocalBasis, Study};
use candel_compute::{
    compute_fib_levels, compute_volume_profile, Ema, Rsi, VolumeProfileResult, Vwap,
    DEFAULT_FIB_RATIOS,
};
use candel_core::{Candle, Price, Timeframe};
use gpui::{
    fill, font, point, px, rgb, rgba, size, App, Bounds, ContentMask, PathBuilder, Pixels, Point,
    TextAlign, TextRun, Window,
};
use std::{cell::RefCell, time::Instant};

type XY = (f32, f32);
pub const UP: u32 = 0x089981;
pub const DOWN: u32 = 0xf23645;
const UP_BRIGHT: u32 = 0x14b897;
const DOWN_BRIGHT: u32 = 0xff4d5b;
const PERIWINKLE: u32 = 0xb4c5ff;
const EMA20: u32 = 0xf59e0b;
const EMA50: u32 = 0x38bdf8;
const RSI: u32 = 0xa78bfa;
const PRICE_AXIS: f32 = 76.;
const TIME_AXIS: f32 = 26.;
const DAY_NS: i64 = 86_400_000_000_000;

pub struct Indicators {
    pub ema20: bool,
    pub ema50: bool,
    pub vwap: bool,
    pub volume: bool,
    pub rsi: bool,
    pub vpvr: bool,
    pub hidden: bool,
    pub percent: bool,
    pub log: bool,
    pub light: bool,
    pub mouse_y: Option<f32>,
    cache: RefCell<Derived>,
}
impl Default for Indicators {
    fn default() -> Self {
        Self {
            ema20: true,
            ema50: true,
            vwap: true,
            volume: true,
            rsi: true,
            vpvr: true,
            hidden: false,
            percent: false,
            log: false,
            light: false,
            mouse_y: None,
            cache: RefCell::default(),
        }
    }
}

#[derive(Default)]
struct Derived {
    source: (usize, usize),
    range: Option<(usize, usize)>,
    ema20: Vec<Option<f64>>,
    ema50: Vec<Option<f64>>,
    vwap: Vec<Option<f64>>,
    rsi: Vec<Option<f64>>,
    profile: Option<VolumeProfileResult>,
}
impl Derived {
    fn prepare(&mut self, c: &Chart) {
        let bars = &c.series.candles;
        let key = (bars.as_ptr() as usize, bars.len());
        if self.source != key {
            *self = Self {
                source: key,
                ..Self::default()
            };
            let mut ema20 = Ema::new(20);
            let mut ema50 = Ema::new(50);
            self.ema20 = bars
                .iter()
                .map(|b| ema20.update(b.close.to_f64()))
                .collect();
            self.ema50 = bars
                .iter()
                .map(|b| ema50.update(b.close.to_f64()))
                .collect();
            self.rsi = Rsi::compute_closes(bars, 14);
            if c.allows_session_vwap() {
                self.vwap = Vwap::compute_daily_session(bars)
                    .into_iter()
                    .map(|p| p.map(|v| v.vwap))
                    .collect();
            }
        }
        let range = (c.start, c.end);
        if c.settings.vpvr && self.range != Some(range) {
            self.range = Some(range);
            self.profile = compute_volume_profile(c.visible(), 40, 0.70);
        }
    }
}

/// The legend, pinned statistics and paths share one warmed-up calculation.
pub(crate) fn readouts(c: &Chart, at: usize) -> [Option<f64>; 4] {
    let mut values = c.settings.cache.borrow_mut();
    values.prepare(c);
    [&values.ema20, &values.ema50, &values.vwap, &values.rsi]
        .map(|series| series.get(at).copied().flatten())
}

fn intraday(tf: Timeframe) -> bool {
    matches!(
        tf,
        Timeframe::Seconds(_) | Timeframe::Minutes(_) | Timeframe::Hours(_)
    )
}

struct Palette {
    bg: u32,
    axis: u32,
    border: u32,
    grid: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_fg: u32,
    cross: u32,
}
impl Palette {
    fn get(light: bool) -> Self {
        if light {
            Self {
                bg: 0xffffff,
                axis: 0xf7f7fa,
                border: 0xdedee1,
                grid: 0xf2f2f2,
                text: 0x656567,
                muted: 0x99999c,
                accent: 0x3b5bdb,
                accent_fg: 0xffffff,
                cross: 0xa7b5ee,
            }
        } else {
            Self {
                bg: 0x0b0c10,
                axis: 0x0a0a0d,
                border: 0x1f1f22,
                grid: 0x15161a,
                text: 0xa7a7a9,
                muted: 0x676769,
                accent: PERIWINKLE,
                accent_fg: 0x0b101b,
                cross: 0x525a74,
            }
        }
    }
}

struct Scale {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    step: f32,
    first_x: f32,
    axis: f32,
    start: usize,
    bottom: f32,
    main_bottom: f32,
    frame_height: f32,
    min: f64,
    span: f64,
    log: bool,
    base: f64,
}
pub fn fit_count(width: f32) -> usize {
    ((width - 105f32.min(width * 0.28)) / 10.5)
        .round()
        .clamp(10., 500.) as usize
}
pub fn bar_positions(width: f32, count: usize) -> (f32, f32) {
    let available = width - 105f32.min(width * 0.28);
    let step = if count == fit_count(width) && available > 100. {
        10.5
    } else {
        (available / count.max(1) as f32).max(0.1)
    };
    let first = if count < 5 {
        step * 0.5
    } else {
        available - count.saturating_sub(1) as f32 * step
    };
    (first, step)
}
impl Scale {
    fn new(bounds: Bounds<Pixels>, c: &Chart, data: &Derived) -> Self {
        let (lo, hi) = c.bounds();
        let mut min = lo.value;
        let mut max = hi.value;
        for (on, series) in [
            (c.settings.ema20, &data.ema20),
            (c.settings.ema50, &data.ema50),
            (c.settings.vwap, &data.vwap),
        ] {
            if on && !series.is_empty() {
                for &v in series[c.start..c.end].iter().flatten() {
                    min = min.min(v);
                    max = max.max(v);
                }
            }
        }
        if !c.settings.hidden {
            // The preview and committed study use exactly the same bounds.
            for study in c
                .overlays
                .iter()
                .chain(c.flight.iter().map(|f| &f.study))
                .filter(|study| c.permits(study))
            {
                for anchor in study.path(c.start, c.end) {
                    min = min.min(anchor.value);
                    max = max.max(anchor.value);
                }
            }
        }
        let span = (max - min).max(max.abs() * 0.004).max(1e-8);
        let mut min = min - 0.11 * span;
        let mut max = max + 0.11 * span;
        if c.settings.log {
            if min <= 0. {
                min = (max * 0.05).max(1e-8)
            }
            min = min.ln();
            max = max.max(1e-7).ln();
        }
        let full = f32::from(bounds.size.width);
        let axis = PRICE_AXIS.min((full * 0.42).max(0.));
        let width = (full - axis).max(1.);
        let top = f32::from(bounds.top());
        let frame_height = f32::from(bounds.size.height);
        let available = (frame_height - TIME_AXIS).max(1.);
        let sub = if c.settings.rsi {
            122_f32.min((available * 0.52).floor())
        } else {
            0.
        };
        // Original right-anchored 10.5px candle pitch. Preserve spacing on
        // fit, and anchor a zoomed / short series at its last visible candle.
        let (first_x, step) = bar_positions(width, c.count());
        Self {
            left: f32::from(bounds.left()),
            top,
            width,
            height: available - sub,
            step,
            first_x,
            axis,
            start: c.start,
            bottom: top + available,
            main_bottom: top + available - sub,
            frame_height,
            min,
            span: (max - min).max(1e-12),
            log: c.settings.log,
            base: c.visible()[0].open.to_f64(),
        }
    }
    fn x(&self, i: usize) -> f32 {
        self.left + self.first_x + (i as isize - self.start as isize) as f32 * self.step
    }
    fn y(&self, value: f64) -> f32 {
        let value = if self.log {
            value.max(1e-8).ln()
        } else {
            value
        };
        self.top + self.height * (1. - ((value - self.min) / self.span) as f32)
    }
    fn value(&self, fraction: f64) -> f64 {
        let x = self.min + self.span * fraction;
        if self.log {
            x.exp()
        } else {
            x
        }
    }
    fn anchor(&self, a: Anchor) -> XY {
        (self.x(a.at), self.y(a.value))
    }
    fn right(&self) -> f32 {
        self.left + self.width
    }
    fn rsi_y(&self, value: f64) -> f32 {
        self.main_bottom
            + 12.
            + (self.bottom - self.main_bottom - 20.).max(1.) * (1. - value as f32 / 100.)
    }
}

fn with_scale<T>(bounds: Bounds<Pixels>, c: &Chart, read: impl FnOnce(&Scale, &Derived) -> T) -> T {
    let mut data = c.settings.cache.borrow_mut();
    data.prepare(c);
    read(&Scale::new(bounds, c, &data), &data)
}
pub fn index(bounds: Bounds<Pixels>, c: &Chart, x: f32) -> Option<usize> {
    with_scale(bounds, c, |s, _| {
        let dx = x - s.left;
        (0.0..s.width)
            .contains(&dx)
            .then(|| (c.start + ((dx - s.first_x) / s.step).round() as usize).min(c.end - 1))
    })
}
pub fn handle_at(bounds: Bounds<Pixels>, c: &Chart, x: f32, y: f32) -> Option<(usize, usize)> {
    if c.settings.hidden || c.flight.is_some() {
        return None;
    }
    with_scale(bounds, c, |s, _| {
        c.overlays
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, item)| c.permits(item) && matches!(item.action, Action::Guide(_)))
            .flat_map(|(i, item)| item.levels.iter().enumerate().map(move |(n, &a)| (i, n, a)))
            .filter(|&(_, _, a)| (c.start..c.end).contains(&a.at))
            .filter_map(|(i, n, a)| {
                let (ax, ay) = s.anchor(a);
                let d = (x - ax).hypot(y - ay);
                (d <= 10.).then_some((i, n, d))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, n, _)| (i, n))
    })
}
#[cfg(feature = "native-qa")]
pub fn anchor_point(bounds: Bounds<Pixels>, c: &Chart, a: Anchor) -> XY {
    with_scale(bounds, c, |s, _| s.anchor(a))
}

pub fn price_at(bounds: Bounds<Pixels>, c: &Chart, y: f32) -> f64 {
    with_scale(bounds, c, |s, _| {
        s.value(1. - ((y - s.top) / s.height.max(1.)).clamp(0., 1.) as f64)
    })
}

fn pt((x, y): XY) -> Point<Pixels> {
    point(px(x), px(y))
}
fn rect(w: &mut Window, x: f32, y: f32, width: f32, height: f32, color: u32) {
    if width > 0. && height > 0. {
        w.paint_quad(fill(
            Bounds::new(pt((x, y)), size(px(width), px(height))),
            rgb(color),
        ));
    }
}
fn path(w: &mut Window, pts: &[XY], width: f32, color: u32, filled: bool) {
    if pts.len() < 2 {
        return;
    }
    let mut path = if filled {
        PathBuilder::fill()
    } else {
        PathBuilder::stroke(px(width))
    };
    path.move_to(pt(pts[0]));
    for p in &pts[1..] {
        path.line_to(pt(*p));
    }
    if filled {
        path.close();
    }
    if let Ok(p) = path.build() {
        w.paint_path(p, rgb(color));
    }
}
fn label(w: &mut Window, cx: &mut App, p: XY, value: String, color: u32, mono: bool, center: bool) {
    let run = TextRun {
        len: value.len(),
        font: font(if mono { "JetBrains Mono" } else { "Inter" }),
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = w
        .text_system()
        .shape_line(value.into(), px(10.5), &[run], None);
    let at = (
        if center {
            p.0 - f32::from(line.width) * 0.5
        } else {
            p.0
        },
        p.1 - 7.,
    );
    let _ = line.paint(pt(at), px(14.), TextAlign::Left, None, w, cx);
}
fn rounded(w: &mut Window, x: f32, y: f32, width: f32, height: f32, r: f32, color: u32) {
    if width > 0. && height > 0. {
        w.paint_quad(
            fill(
                Bounds::new(pt((x, y)), size(px(width), px(height))),
                rgb(color),
            )
            .corner_radii(px(r)),
        );
    }
}
fn alpha_rect(w: &mut Window, x: f32, y: f32, width: f32, height: f32, color: u32, opacity: u8) {
    if width > 0. && height > 0. {
        w.paint_quad(fill(
            Bounds::new(pt((x, y)), size(px(width), px(height))),
            rgba((color << 8) | opacity as u32),
        ));
    }
}
fn ease(t: f32) -> f32 {
    // Solve the original CSS cubic-bezier(.22, 1, .36, 1) by bisection.
    let goal = t.clamp(0., 1.);
    if goal == 0. || goal == 1. {
        return goal;
    }
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..14 {
        let u = (lo + hi) * 0.5;
        let v = 1. - u;
        let x = 0.66 * v * v * u + 1.08 * v * u * u + u * u * u;
        if x < goal {
            lo = u
        } else {
            hi = u
        }
    }
    let v = 1. - (lo + hi) * 0.5;
    1. - v * v * v
}
fn lerp(a: XY, b: XY, t: f32) -> XY {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}
fn pointer(w: &mut Window, p: XY, t: f32) {
    let (x, y) = p;
    let r = 4. + 9. * (std::f32::consts::PI * t.clamp(0., 1.)).sin();
    w.paint_quad(
        fill(
            Bounds::new(pt((x - r, y - r)), size(px(2. * r), px(2. * r))),
            rgba(0xb4c5ff38),
        )
        .corner_radii(px(r)),
    );
    let shape = [
        (0., 0.),
        (5., 20.),
        (9., 13.),
        (16., 19.),
        (19., 16.),
        (12., 10.),
        (20., 7.),
    ];
    for (dx, dy, k, color) in [(0., 1., 1.12, 0x202335), (0., 0., 1., PERIWINKLE)] {
        let points = shape.map(|(a, b)| (x + dx + a * k, y + dy + b * k));
        path(w, &points, 1., color, true);
    }
}
fn study(w: &mut Window, cx: &mut App, s: &Scale, c: &Chart, item: &Study, fraction: Option<f32>) {
    if let Action::Guide(guide) = item.action {
        paint_guide(w, cx, s, guide, item);
        return;
    }
    let amount = fraction.unwrap_or(1.);
    let origin = (s.left + 14., s.top + 0.65 * s.height);
    let mut cursor = None;
    let points = item.path(c.start, c.end);
    if !points.is_empty() {
        let start = s.anchor(points[0]);
        let progress = ease((amount - 0.31) / 0.67) * (points.len() - 1) as f32;
        let upto = (progress as usize).min(points.len() - 1);
        let tip = lerp(
            s.anchor(points[upto]),
            s.anchor(points[(upto + 1).min(points.len() - 1)]),
            progress.fract(),
        );
        if amount >= 0.31 {
            let mut line = points[..=upto]
                .iter()
                .map(|a| s.anchor(*a))
                .collect::<Vec<_>>();
            if progress.fract() > 0. {
                line.push(tip);
            }
            path(w, &line, 1.8, item.color, false);
        }
        cursor = Some(if amount < 0.31 {
            lerp(origin, start, ease(amount / 0.31))
        } else {
            tip
        });
    }
    let mut from = origin;
    for (i, &anchor) in item.levels.iter().enumerate() {
        let y = s.y(anchor.value);
        if y < s.top || y > s.top + s.height {
            continue;
        }
        let local = (amount * item.levels.len() as f32 - i as f32).clamp(0., 1.);
        if local <= 0. {
            break;
        }
        let x = if (c.start..c.end).contains(&anchor.at) {
            s.x(anchor.at)
        } else {
            s.left
        };
        let at = (x, y);
        let draw = ease((local - 0.52) / 0.45);
        let left = x - (x - s.left) * draw;
        let right = x + (s.right() - x) * draw;
        if local >= 0.52 {
            rect(w, left, y, right - left, 1.3, item.color);
            if (c.start..c.end).contains(&anchor.at) {
                w.paint_quad(
                    fill(
                        Bounds::new(pt((x - 3.5, y - 3.5)), size(px(7.), px(7.))),
                        rgb(item.color),
                    )
                    .corner_radii(px(3.5)),
                );
            }
        }
        cursor = Some(if local < 0.52 {
            lerp(from, at, ease(local / 0.52))
        } else {
            (right, y)
        });
        from = (s.right(), y);
    }
    if let (Some(t), Some(p)) = (fraction, cursor) {
        // A rendered tool marker. Never sends OS input, and only drawn while
        // a real chart action is progressing.
        {
            pointer(
                w,
                (
                    p.0.clamp(s.left, (s.right() - 20.).max(s.left)),
                    p.1.clamp(s.top, (s.main_bottom - 21.).max(s.top)),
                ),
                t,
            );
        }
    }
}

/// Clip extended rays and off-screen time anchors, so a tool can't draw over axes
/// or adjacent panels when the viewport changes.
fn segment(w: &mut Window, s: &Scale, a: XY, b: XY, width: f32, color: u32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for (p, q) in [
        (-dx, a.0 - s.left),
        (dx, s.right() - a.0),
        (-dy, a.1 - s.top),
        (dy, s.main_bottom - a.1),
    ] {
        if p.abs() <= f32::EPSILON {
            if q < 0. {
                return;
            }
        } else if p < 0. {
            lo = lo.max(q / p);
        } else {
            hi = hi.min(q / p);
        }
    }
    if lo <= hi {
        path(w, &[lerp(a, b, lo), lerp(a, b, hi)], width, color, false);
    }
}
fn paint_guide(w: &mut Window, cx: &mut App, s: &Scale, guide: Guide, item: &Study) {
    let Some(&first) = item.levels.first() else {
        return;
    };
    let a = s.anchor(first);
    let c = item.color;
    let seg = |w: &mut Window, a: XY, b: XY| segment(w, s, a, b, 1.35, c);
    if guide == Guide::Horizontal {
        seg(w, (s.left, a.1), (s.right(), a.1));
        return;
    }
    if guide == Guide::Hray {
        seg(w, a, (s.right().max(a.0), a.1));
        return;
    }
    let Some(&second) = item.levels.get(1) else {
        return;
    };
    let b = s.anchor(second);
    match guide {
        Guide::Trend => seg(w, a, b),
        Guide::Ray => {
            let dx = b.0 - a.0;
            if dx.abs() > 0.01 {
                let x = if dx > 0. { s.right() } else { s.left };
                let stop = (x, a.1 + (b.1 - a.1) * (x - a.0) / dx);
                seg(w, a, stop);
            } else {
                seg(w, a, (b.0, if b.1 < a.1 { s.top } else { s.main_bottom }));
            }
        }
        Guide::Channel => {
            seg(w, a, b);
            if let Some(third) = item.levels.get(2) {
                let t = s.anchor(*third);
                let dx = b.0 - a.0;
                let dy = if dx.abs() > 0.01 {
                    t.1 - (a.1 + (b.1 - a.1) * (t.0 - a.0) / dx)
                } else {
                    t.1 - a.1
                };
                seg(w, (a.0, a.1 + dy), (b.0, b.1 + dy));
            }
        }
        Guide::Fib => {
            let left = a.0.min(b.0);
            let right = a.0.max(b.0);
            for level in compute_fib_levels(
                Price::from_f64(first.value),
                Price::from_f64(second.value),
                DEFAULT_FIB_RATIOS,
            ) {
                let y = s.y(level.price.to_f64());
                seg(w, (left, y), (right, y));
                if y > s.top + 8.
                    && y < s.main_bottom - 8.
                    && left >= s.left
                    && left + 52. < s.right()
                {
                    label(
                        w,
                        cx,
                        (left + 4., y - 7.),
                        format!("{:.1}%", level.ratio * 100.),
                        c,
                        true,
                        false,
                    );
                }
            }
        }
        Guide::Rectangle | Guide::Measure => {
            let x0 = a.0.min(b.0).max(s.left);
            let x1 = a.0.max(b.0).min(s.right());
            let y0 = a.1.min(b.1).max(s.top);
            let y1 = a.1.max(b.1).min(s.main_bottom);
            alpha_rect(w, x0, y0, x1 - x0, y1 - y0, c, 34);
            for pair in [
                [a, (a.0, b.1)],
                [(a.0, b.1), b],
                [b, (b.0, a.1)],
                [(b.0, a.1), a],
            ] {
                seg(w, pair[0], pair[1]);
            }
            if guide == Guide::Measure && x1 - x0 > 84. && y1 - y0 >= 18. {
                let delta = second.value - first.value;
                let pct = delta / first.value.max(1e-8) * 100.;
                label(
                    w,
                    cx,
                    (x0 + 5., y0 + 10.),
                    format!("{delta:+.2} · {pct:+.2}%"),
                    c,
                    true,
                    false,
                );
            }
        }
        Guide::Horizontal | Guide::Hray => {}
    }
}

fn dash_h(w: &mut Window, x: f32, y: f32, width: f32, mark: f32, gap: f32, color: u32) {
    let mut dx = 0.;
    while dx < width {
        rect(w, x + dx, y, (width - dx).min(mark), 1., color);
        dx += mark + gap;
    }
}
fn dash_v(w: &mut Window, x: f32, y: f32, height: f32, mark: f32, gap: f32, color: u32) {
    let mut dy = 0.;
    while dy < height {
        rect(w, x, y + dy, 1., (height - dy).min(mark), color);
        dy += mark + gap;
    }
}
fn format_axis_value(s: &Scale, p: f64, percent: bool) -> String {
    if percent && s.base > 0. {
        format!("{:+.2}%", 100. * (p - s.base) / s.base)
    } else {
        price(p)
    }
}
fn nice_prices(s: &Scale) -> Vec<f64> {
    let target = (s.height / 54.).floor().max(4.) as f64;
    let lo = s.value(0.);
    let hi = s.value(1.);
    let raw = (hi - lo) / target;
    let base = 10_f64.powf(raw.log10().floor());
    let ratio = raw / base;
    let clean = [1., 2., 2.5, 5., 10.]
        .into_iter()
        .find(|r| *r >= ratio)
        .unwrap_or(10.);
    let step = clean * base;
    if !step.is_finite() || step <= 0. {
        return Vec::new();
    }
    let mut p = (lo / step).ceil() * step;
    let mut result = Vec::new();
    while p <= hi && result.len() < 160 {
        result.push(p);
        p += step;
    }
    result
}
fn date_text(b: &Candle, c: &Chart) -> String {
    let t = chrono::DateTime::from_timestamp_nanos(b.timestamp_ns);
    let observations = c.local_basis() == Some(LocalBasis::UtcObservations);
    let span = c
        .latest()
        .timestamp_ns
        .saturating_sub(c.visible()[0].timestamp_ns);
    if observations && span < 1_000_000_000 {
        return format!("{}ns", b.timestamp_ns.rem_euclid(1_000_000_000));
    }
    if observations && span < 60_000_000_000 {
        return t.format("%S%.3f s").to_string();
    }
    if (observations || intraday(c.tf)) && b.timestamp_ns.rem_euclid(DAY_NS) != 0 {
        if matches!(c.tf, Timeframe::Seconds(_)) || (observations && span < 3_600_000_000_000) {
            t.format("%H:%M:%S").to_string()
        } else {
            t.format("%H:%M").to_string()
        }
    } else {
        t.format("%b %d").to_string()
    }
}

#[derive(Clone, Copy)]
struct CurveStroke {
    color: u32,
    width: f32,
    separate_days: bool,
}
fn plot_curve(
    w: &mut Window,
    s: &Scale,
    c: &Chart,
    values: &[Option<f64>],
    map: impl Fn(f64) -> f32,
    stroke: CurveStroke,
) {
    let CurveStroke {
        color,
        width,
        separate_days,
    } = stroke;
    if values.len() < c.end {
        return;
    }
    let mut pts = Vec::with_capacity(c.count());
    let mut prior = None;
    for (i, &sample) in values.iter().enumerate().take(c.end).skip(c.start) {
        let day = c.series.candles[i].timestamp_ns.div_euclid(DAY_NS);
        if (separate_days && prior != Some(day)) || sample.is_none() {
            path(w, &pts, width, color, false);
            pts.clear();
        }
        if let Some(v) = sample {
            pts.push((s.x(i), map(v)));
        }
        prior = Some(day);
    }
    path(w, &pts, width, color, false);
}
fn profile(w: &mut Window, s: &Scale, profile: &VolumeProfileResult) {
    if profile.max_bin_volume <= 0. {
        return;
    }
    let max_w = 138_f32.min(s.width * 0.2);
    for b in &profile.bins {
        if b.total_volume <= 0. {
            continue;
        }
        let (y0, y1) = (s.y(b.price_high), s.y(b.price_low));
        let x = (b.total_volume / profile.max_bin_volume) as f32 * max_w;
        let buy = x * (b.buy_volume / b.total_volume) as f32;
        let sell = (x - buy).max(0.);
        let opacity = if b.is_poc {
            117
        } else if b.in_value_area {
            64
        } else {
            28
        };
        let h = (y1 - y0 - 0.7).max(1.2);
        alpha_rect(w, s.right() - x, y0, buy, h, UP, opacity);
        alpha_rect(w, s.right() - sell, y0, sell, h, DOWN, opacity);
    }
    let y = s.y(profile.poc_price);
    alpha_rect(
        w,
        (s.right() - max_w - 10.).max(s.left),
        y,
        (max_w + 10.).min(s.width),
        1.3,
        EMA20,
        199,
    );
}
fn paint_rsi(w: &mut Window, cx: &mut App, s: &Scale, c: &Chart, data: &Derived, p: &Palette) {
    rect(w, s.left, s.main_bottom, s.width + s.axis, 1., p.border);
    let hi = s.rsi_y(70.);
    let lo = s.rsi_y(30.);
    alpha_rect(w, s.left, hi, s.width, lo - hi, RSI, 18);
    for value in [70., 50., 30.] {
        let y = s.rsi_y(value);
        dash_h(w, s.left, y, s.width, 3., 3., p.grid);
        label(
            w,
            cx,
            (s.right() + 7., y),
            format!("{value:.0}"),
            p.muted,
            true,
            false,
        );
    }
    label(
        w,
        cx,
        (s.left + 12., s.main_bottom + 12.),
        "RSI 14".into(),
        p.text,
        false,
        false,
    );
    plot_curve(
        w,
        s,
        c,
        &data.rsi,
        |v| s.rsi_y(v),
        CurveStroke {
            color: RSI,
            width: 1.55,
            separate_days: false,
        },
    );
    if let Some(v) = data.rsi.get(c.end - 1).copied().flatten() {
        let y = s.rsi_y(v).clamp(
            s.main_bottom + 10.,
            (s.bottom - 10.).max(s.main_bottom + 10.),
        );
        rounded(
            w,
            s.right() + 2.,
            y - 8.5,
            (s.axis - 4.).max(0.),
            17.,
            4.,
            RSI,
        );
        label(
            w,
            cx,
            (s.right() + 7., y),
            format!("{v:.2}"),
            0x0b101b,
            true,
            false,
        );
    }
}

pub fn paint(
    bounds: Bounds<Pixels>,
    c: &Chart,
    candles: bool,
    selected: Option<usize>,
    w: &mut Window,
    cx: &mut App,
) {
    if f32::from(bounds.size.width) < 50. || f32::from(bounds.size.height) < 60. {
        return;
    }
    w.with_content_mask(Some(ContentMask { bounds }), |w| {
        with_scale(bounds, c, |s, data| {
            paint_scaled(s, c, candles, selected, data, w, cx)
        })
    })
}

fn paint_scaled(
    s: &Scale,
    c: &Chart,
    candles: bool,
    selected: Option<usize>,
    data: &Derived,
    w: &mut Window,
    cx: &mut App,
) {
    let p = Palette::get(c.settings.light);
    let bars = c.visible();
    let hover = c.hover.filter(|i| (c.start..c.end).contains(i));
    rect(w, s.left, s.top, s.width + s.axis, s.frame_height, p.bg);
    rect(w, s.right(), s.top, s.axis, s.bottom - s.top, p.axis);
    rect(w, s.left, s.bottom, s.width + s.axis, TIME_AXIS, p.axis);
    rect(w, s.right(), s.top, 1., s.frame_height, p.border);
    rect(w, s.left, s.bottom, s.width + s.axis, 1., p.border);

    let latest = c.latest();
    let close = latest.close.to_f64();
    let last_y = s
        .y(close)
        .clamp(s.top + 9.5, (s.main_bottom - 9.5).max(s.top + 9.5));
    for tick in nice_prices(s) {
        let y = s.y(tick).round();
        rect(w, s.left, y, s.width, 1., p.grid);
        if (last_y - y).abs() > 12. && y >= s.top + 10. && y <= s.main_bottom - 10. {
            label(
                w,
                cx,
                (s.right() + 7., y),
                format_axis_value(s, tick, c.settings.percent),
                p.text,
                true,
                false,
            );
        }
    }
    let stride = ((105. / s.step).round() as usize).max(1);
    let first = c.start.div_ceil(stride) * stride;
    for i in (first..c.end).step_by(stride) {
        let x = s.x(i).round();
        rect(w, x, s.top, 1., s.bottom - s.top, p.grid);
        if x >= s.left + 35. && x <= s.right() - 35. {
            label(
                w,
                cx,
                (x, s.bottom + TIME_AXIS / 2.),
                date_text(&c.series.candles[i], c),
                p.muted,
                false,
                true,
            );
        }
    }
    if let Some(v) = data.profile.as_ref().filter(|_| c.settings.vpvr) {
        profile(w, s, v);
    }
    let max_volume = bars.iter().map(|b| b.volume.0).max().unwrap_or(0).max(1) as f64;
    let body = (s.step * 0.72).clamp(1.5, 28.);
    let vol_width = (s.step * 0.68).max(1.);
    let mut main = Vec::with_capacity(bars.len());
    for (i, b) in bars.iter().enumerate() {
        let x = s.x(c.start + i).round() + 0.5;
        let color = if b.is_bullish() { UP } else { DOWN };
        let close = s.y(b.close.to_f64());
        if c.settings.volume {
            let h = (b.volume.0 as f64 / max_volume) as f32 * s.height * 0.16;
            alpha_rect(
                w,
                x - vol_width / 2.,
                s.main_bottom - h,
                vol_width,
                h,
                color,
                56,
            );
        }
        if candles {
            let o = s.y(b.open.to_f64());
            let h = s.y(b.high.to_f64());
            let l = s.y(b.low.to_f64());
            rect(w, x - 0.5, h, 1., (l - h).max(1.), color);
            rect(
                w,
                x - body / 2.,
                o.min(close),
                body,
                (close - o).abs().max(1.),
                color,
            );
        } else {
            main.push((x, close));
        }
    }
    if !candles {
        let color = if latest.close >= bars[0].close {
            UP_BRIGHT
        } else {
            DOWN_BRIGHT
        };
        if main.len() == 1 {
            rounded(w, main[0].0 - 2., main[0].1 - 2., 4., 4., 2., color);
        } else {
            path(w, &main, 2., color, false);
        }
    }
    for (show, values, color, width, separate_days, action) in [
        (
            c.settings.ema20,
            &data.ema20,
            EMA20,
            1.6,
            false,
            Some(Action::Ema(20)),
        ),
        (
            c.settings.ema50,
            &data.ema50,
            EMA50,
            1.6,
            false,
            Some(Action::Ema(50)),
        ),
        (c.settings.vwap, &data.vwap, PERIWINKLE, 1.75, true, None),
    ] {
        let overridden = action.is_some_and(|a| {
            c.flight.as_ref().is_some_and(|f| f.study.action == a)
                || c.overlays.iter().any(|o| c.permits(o) && o.action == a)
        });
        if show && !overridden {
            plot_curve(
                w,
                s,
                c,
                values,
                |v| s.y(v),
                CurveStroke {
                    color,
                    width,
                    separate_days,
                },
            );
        }
    }
    let bucket = if latest.is_bullish() { UP } else { DOWN };
    let bright = if latest.is_bullish() {
        UP_BRIGHT
    } else {
        DOWN_BRIGHT
    };
    dash_h(w, s.left, last_y, s.width, 3., 3., bright);
    rounded(
        w,
        s.right() + 2.,
        last_y - 9.5,
        (s.axis - 4.).max(0.),
        19.,
        5.,
        bucket,
    );
    label(
        w,
        cx,
        (s.right() + 7., last_y),
        format_axis_value(s, close, c.settings.percent),
        0xffffff,
        true,
        false,
    );

    if c.settings.rsi {
        paint_rsi(w, cx, s, c, data, &p);
    }
    for (i, item) in c.overlays.iter().enumerate() {
        if !c.permits(item) {
            continue;
        }
        if c.editing != Some(i) && (!c.settings.hidden || !item.curve.is_empty()) {
            study(w, cx, s, c, item, None);
            if selected == Some(i) && matches!(item.action, Action::Guide(_)) {
                for &a in &item.levels {
                    let (x, y) = s.anchor(a);
                    if (s.left..s.right()).contains(&x) && (s.top..s.main_bottom).contains(&y) {
                        rounded(w, x - 4., y - 4., 8., 8., 4., p.accent);
                        rounded(w, x - 2., y - 2., 4., 4., 2., p.bg);
                    }
                }
            }
        }
    }
    if let Some(draft) = c
        .draft
        .as_ref()
        .filter(|d| !c.settings.hidden && c.permits(d))
    {
        study(w, cx, s, c, draft, None);
    }
    if let Some(flight) = &c.flight {
        study(
            w,
            cx,
            s,
            c,
            &flight.study,
            Some(flight.fraction(Instant::now())),
        );
    } else if let Some(i) = hover {
        let bar = &c.series.candles[i];
        let x = s.x(i).round();
        let y = c
            .settings
            .mouse_y
            .filter(|y| y.is_finite())
            .unwrap_or_else(|| s.y(bar.close.to_f64()))
            .clamp(s.top, s.bottom)
            .round();
        let in_main = y < s.main_bottom;
        let value = if in_main {
            s.value(1. - ((y - s.top) / s.height.max(1.)).clamp(0., 1.) as f64)
        } else {
            (100. * (1. - (y - s.main_bottom - 12.) / (s.bottom - s.main_bottom - 20.).max(1.)))
                .clamp(0., 100.) as f64
        };
        dash_v(w, x, s.top, s.bottom - s.top, 4., 4., p.cross);
        dash_h(w, s.left, y, s.width, 4., 4., p.cross);
        let date = c.label_stamp(bar);
        let width = (date.chars().count() as f32 * 6.4 + 16.)
            .max(108.)
            .min(s.width - 8.);
        let tx = (x - width * 0.5).clamp(s.left + 4., (s.right() - width - 4.).max(s.left + 4.));
        rounded(w, tx, s.bottom + 3., width, 20., 5., p.accent);
        label(
            w,
            cx,
            (tx + width * 0.5, s.bottom + 13.),
            date,
            p.accent_fg,
            true,
            true,
        );
        if !in_main || (y - last_y).abs() >= 19. {
            rounded(
                w,
                s.right() + 2.,
                y - 9.5,
                (s.axis - 4.).max(0.),
                19.,
                5.,
                0x272935,
            );
            label(
                w,
                cx,
                (s.right() + 7., y),
                if in_main {
                    format_axis_value(s, value, c.settings.percent)
                } else {
                    format!("{value:.2}")
                },
                0xffffff,
                true,
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Quantity, Symbol};
    use candel_feed::{AssetClass, LoadedSeries};
    fn fixture() -> Chart {
        let candles = (0..60)
            .map(|i| Candle {
                timestamp_ns: 1_704_067_200_000_000_000 + i * DAY_NS,
                open: Price::from_f64(40. + i as f64),
                high: Price::from_f64(43. + i as f64),
                low: Price::from_f64(39. + i as f64),
                close: Price::from_f64(41. + i as f64),
                volume: Quantity::from_f64(50.),
            })
            .collect();
        Chart::new(
            LoadedSeries {
                symbol: Symbol::new("LOCAL", "PLOT_FIXTURE"),
                asset_class: AssetClass::Local,
                source_label: "Offline chart geometry fixture".into(),
                candles,
                is_live_source: false,
            },
            Timeframe::Days(1),
        )
        .unwrap()
    }
    #[test]
    fn original_axis_dimensions_and_hittest_share_one_transform() {
        let c = fixture();
        let bounds = Bounds::new(point(px(58.), px(56.)), size(px(700.), px(758.)));
        let center = with_scale(bounds, &c, |s, _| {
            assert_eq!(s.axis, 76.);
            assert_eq!(s.bottom, 788.);
            assert_eq!(s.main_bottom, 666.);
            assert!(s.x(c.end - 1) < s.right() - 90.);
            s.anchor(Anchor { at: 16, value: 65. })
        });
        assert_eq!(index(bounds, &c, center.0), Some(16));
        assert_eq!(index(bounds, &c, 695.), None);
        assert!((price_at(bounds, &c, center.1) - 65.).abs() < 1e-4);
    }
    #[test]
    fn derived_values_dont_synthesize_an_ema_before_warmup_and_reuse_profile() {
        let c = fixture();
        let bounds = Bounds::new(point(px(58.), px(56.)), size(px(700.), px(758.)));
        let address = with_scale(bounds, &c, |_, d| {
            assert!(d.ema20[18].is_none());
            assert!(d.ema20[19].is_some());
            assert!(d.ema50[48].is_none());
            assert!(d.ema50[49].is_some());
            assert_eq!(d.rsi[59], Some(100.));
            assert!(d.vwap.is_empty());
            d.profile.as_ref().unwrap().bins.as_ptr()
        });
        assert_eq!(
            address,
            with_scale(bounds, &c, |_, d| d.profile.as_ref().unwrap().bins.as_ptr())
        );
    }
    #[test]
    fn progress_eases_monotonically_over_bounded_geometry() {
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(1.), 1.);
        assert!(ease(0.25) > 0.25);
        assert!((1..=100).all(|i| ease(i as f32 / 100.) >= ease((i - 1) as f32 / 100.)));
    }
}
