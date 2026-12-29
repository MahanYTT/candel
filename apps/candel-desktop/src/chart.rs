// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// Chart operations are local display changes. Addresses are actual bar indices,
// not pixels or model-supplied coordinates. View changes invalidate previews.
use candel_compute::{Ema, Sma};
use candel_core::{Candle, Timeframe};
use candel_feed::LoadedSeries;
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Instant};
const PALETTE: [u32; 6] = [0xf9bd68, 0x88aaff, 0xd398f5, 0x82e0d9, 0xf39186, 0xe9ec8a];

pub fn stamp(candle: &Candle, tf: Timeframe) -> String {
    stamp_time(candle.timestamp_ns, tf)
}
pub(super) fn stamp_time(timestamp_ns: i64, tf: Timeframe) -> String {
    let date = DateTime::from_timestamp_nanos(timestamp_ns);
    let fmt = match tf {
        Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_) => "%Y-%m-%d",
        Timeframe::Seconds(_) => "%Y-%m-%d %H:%M:%S UTC",
        _ => "%Y-%m-%d %H:%M UTC",
    };
    date.format(fmt).to_string()
}

/// Exact decimal from Candel's fixed-point storage. Use on quotes, raw OHLCV
/// rows and prices quoted as source data. The graph axes may use compact labels.
pub fn exact(raw: i64, min_fraction: usize) -> String {
    let v = raw.unsigned_abs();
    let mut digits = format!("{:08}", v % candel_core::Price::SCALE as u64);
    while digits.len() > min_fraction.min(8) && digits.ends_with('0') {
        digits.pop();
    }
    let sign = if raw < 0 { "-" } else { "" };
    let unit = v / candel_core::Price::SCALE as u64;
    if digits.is_empty() {
        format!("{sign}{unit}")
    } else {
        format!("{sign}{unit}.{digits}")
    }
}
pub fn signed_exact(raw: i64) -> String {
    format!("{}{}", if raw >= 0 { "+" } else { "" }, exact(raw, 2))
}
pub fn price(n: f64) -> String {
    let scale = if n.abs() >= 10. {
        2
    } else if n.abs() >= 1. {
        4
    } else {
        8
    };
    format!("{n:.scale$}")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Guide {
    Trend,
    Ray,
    Horizontal,
    Hray,
    Channel,
    Fib,
    Rectangle,
    Measure,
}
impl Guide {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trend => "Trend line",
            Self::Ray => "Ray",
            Self::Horizontal => "Horizontal line",
            Self::Hray => "Horizontal ray",
            Self::Channel => "Parallel channel",
            Self::Fib => "Fibonacci retracement",
            Self::Rectangle => "Rectangle",
            Self::Measure => "Measure",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Guide(Guide),
    High,
    Low,
    Range,
    Close,
    Ema(usize),
    Sma(usize),
    Summary,
    Undo,
    Redo,
    Remove(usize),
    Clear,
}
impl Action {
    // Both text commands and optional model suggestions must match whole commands.
    pub fn parse(text: &str) -> Option<Self> {
        let lower = text
            .trim()
            .trim_start_matches('/')
            .trim_end_matches(['.', '?'])
            .to_ascii_lowercase();
        let mut words = lower.split_whitespace().collect::<Vec<_>>();
        if matches!(words.first(), Some(&"please")) {
            words.remove(0);
        }
        if matches!(
            words.first(),
            Some(&"show" | &"mark" | &"add" | &"draw" | &"plot" | &"place")
        ) {
            words.remove(0);
        }
        if matches!(words.first(), Some(&"the")) {
            words.remove(0);
        }
        let period = |p: &str| p.parse::<usize>().ok().filter(|n| (2..=500).contains(n));
        match words.as_slice() {
            ["high"] | ["visible", "high"] => Some(Self::High),
            ["low"] | ["visible", "low"] => Some(Self::Low),
            ["range"] | ["high", "and", "low"] | ["visible", "range"] => Some(Self::Range),
            ["close"] | ["last", "close"] => Some(Self::Close),
            ["ema", p] | [p, "ema"] => Some(Self::Ema(period(p)?)),
            ["sma", p] | [p, "sma"] => Some(Self::Sma(period(p)?)),
            ["summary"]
            | ["summarize"]
            | ["summarize", "chart"]
            | ["summarize", "this", "chart"] => Some(Self::Summary),
            ["clear"] | ["clear", "drawings"] => Some(Self::Clear),
            ["undo"] => Some(Self::Undo),
            ["redo"] => Some(Self::Redo),
            _ => None,
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Guide(g) => g.label().into(),
            Self::High => "Visible high".into(),
            Self::Low => "Visible low".into(),
            Self::Range => "High and low".into(),
            Self::Close => "Last close".into(),
            Self::Ema(p) => format!("EMA {p}"),
            Self::Sma(p) => format!("SMA {p}"),
            Self::Summary => "Summary".into(),
            Self::Undo => "Undo".into(),
            Self::Redo => "Redo".into(),
            Self::Remove(i) => format!("Remove overlay {}", i.saturating_add(1)),
            Self::Clear => "Clear drawings".into(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub at: usize,
    pub value: f64,
}
#[derive(Clone, Debug)]
pub struct Study {
    /// Last bar visible when created or repositioned; do not reveal later decisions in replay.
    known_at_ns: i64,
    pub action: Action,
    pub levels: Vec<Anchor>,
    pub curve: Arc<[Anchor]>,
    pub color: u32,
}

impl Study {
    pub fn path(&self, start: usize, end: usize) -> &[Anchor] {
        let first = self.curve.partition_point(|p| p.at < start);
        let last = self.curve.partition_point(|p| p.at < end);
        &self.curve[first..last]
    }
}

pub struct Flight {
    pub study: Study,
    pub started: Instant,
    pub reply: String,
}
impl Flight {
    pub fn fraction(&self, now: Instant) -> f32 {
        let duration = if self.study.levels.len() == 2 {
            1.8
        } else if self.study.curve.is_empty() {
            1.05
        } else {
            1.6
        };
        (now.saturating_duration_since(self.started).as_secs_f32() / duration).min(1.)
    }
}

/// Only coordinates, controls and drawing definitions are cached. Never retain a
/// quote or price series and never restore across an exchange, currency, interval
/// or local-file boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum LocalBasis {
    SessionDates,
    UtcObservations,
}
impl LocalBasis {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::SessionDates => "Session dates",
            Self::UtcObservations => "UTC observations",
        }
    }
}
#[derive(Clone, Copy)]
struct LocalClock {
    basis: LocalBasis,
    spacing: Option<i64>,
    multiple_on_day: bool,
}
pub(super) fn spacing_text(step: i64) -> String {
    for (unit, suffix) in [
        (86_400_000_000_000i64, "d"),
        (3_600_000_000_000, "h"),
        (60_000_000_000, "min"),
        (1_000_000_000, "s"),
        (1_000_000, "ms"),
        (1_000, "µs"),
        (1, "ns"),
    ] {
        if step >= unit && step % unit == 0 {
            return format!("{} {suffix}", step / unit);
        }
    }
    format!("{step} ns")
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceKey {
    Listing(candel_core::Symbol, Option<String>, Timeframe),
    File(std::path::PathBuf, LocalBasis),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedAnchor {
    time_ns: i64,
    // A manually placed price is user-authored geometry. Computed levels
    // retain only their bar time and are recalculated from loaded data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
}
fn unknown_drawing_time() -> i64 {
    i64::MAX
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedDrawing {
    #[serde(default = "unknown_drawing_time")]
    known_at_ns: i64,
    action: Action,
    color: u32,
    anchors: Vec<SavedAnchor>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartView {
    end_stamp: Option<i64>,
    bars: usize,
    indicators: [bool; 10],
    drawings: Vec<SavedDrawing>,
}
impl ChartView {
    pub(super) fn drawing_count(&self) -> usize {
        self.drawings.len()
    }
    pub(super) fn validate_layout(&self) -> Result<(), &'static str> {
        if !(1..=500).contains(&self.bars) || self.drawings.len() > PALETTE.len() {
            return Err("Layout exceeds the supported viewport or six-drawing limit.");
        }
        for d in &self.drawings {
            let count = match d.action {
                Action::Guide(Guide::Channel) => 3,
                Action::Guide(Guide::Horizontal | Guide::Hray)
                | Action::High
                | Action::Low
                | Action::Close => 1,
                Action::Guide(_) | Action::Range => 2,
                Action::Ema(p) | Action::Sma(p) if (2..=500).contains(&p) => 0,
                _ => return Err("Layout contains an unsupported drawing."),
            };
            let manual = matches!(d.action, Action::Guide(_));
            if d.color > 0xffffff
                || d.anchors.len() != count
                || d.anchors.iter().any(|a| {
                    if manual {
                        !a.value.is_some_and(|v| v.is_finite() && v > 0.)
                    } else {
                        a.value.is_some()
                    }
                })
            {
                return Err("Layout contains invalid geometry or saved market values.");
            }
        }
        Ok(())
    }
}
/// Bounded, session-only UI state; no automatic price or account storage.
#[derive(Default)]
pub struct Workspaces(std::collections::VecDeque<(WorkspaceKey, ChartView)>);
impl Workspaces {
    pub fn remember(&mut self, key: WorkspaceKey, chart: &Chart) {
        self.0.retain(|(old, _)| old != &key);
        while self.0.len() >= 16 {
            self.0.pop_front();
        }
        self.0.push_back((key, chart.capture_view()));
    }
    pub fn take(&mut self, key: &WorkspaceKey) -> Option<ChartView> {
        let n = self.0.iter().position(|(existing, _)| existing == key)?;
        self.0.remove(n).map(|(_, view)| view)
    }
}
pub struct Chart {
    pub series: LoadedSeries,
    pub tf: Timeframe,
    local_clock: Option<LocalClock>,
    pub start: usize,
    pub end: usize,
    pub(super) replay_span: Option<usize>,
    pub overlays: Vec<Study>,
    pub flight: Option<Flight>,
    pub hover: Option<usize>,
    pub settings: crate::plot::Indicators,
    pub draft: Option<Study>,
    pub editing: Option<usize>,
    undo: Vec<Vec<Study>>,
    redo: Vec<Vec<Study>>,
}
impl Chart {
    pub fn new(series: LoadedSeries, tf: Timeframe) -> Result<Self, String> {
        let candles = &series.candles;
        if candles.is_empty() {
            return Err("The provider returned no bars.".into());
        }
        if candles
            .windows(2)
            .any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
            || candles.iter().any(|b| {
                b.low > b.open.min(b.close) || b.high < b.open.max(b.close) || b.volume.0 < 0
            })
        {
            return Err("The series contained unordered timestamps or inconsistent bars.".into());
        }
        let end = candles.len();
        Ok(Self {
            series,
            tf,
            local_clock: None,
            start: end.saturating_sub(100),
            end,
            replay_span: None,
            overlays: vec![],
            flight: None,
            hover: None,
            settings: Default::default(),
            draft: None,
            editing: None,
            undo: vec![],
            redo: vec![],
        })
    }
    pub(super) fn from_import(import: candel_feed::ImportedOhlcv) -> Result<Self, String> {
        let basis = match import.time_basis {
            candel_feed::OhlcvTimeBasis::SessionDate => LocalBasis::SessionDates,
            candel_feed::OhlcvTimeBasis::UtcInstant => LocalBasis::UtcObservations,
        };
        let day = 86_400_000_000_000i64;
        let multiple_on_day =
            basis == LocalBasis::UtcObservations
                && import.series.candles.windows(2).any(|p| {
                    p[0].timestamp_ns.div_euclid(day) == p[1].timestamp_ns.div_euclid(day)
                });
        // The provider field is never presented, routed or persisted as the
        // interval for a CSV. File observations carry their own distinct basis.
        let mut c = Self::new(import.series, Timeframe::Days(1))?;
        c.local_clock = Some(LocalClock {
            basis,
            spacing: import.observed_spacing_ns,
            multiple_on_day,
        });
        Ok(c)
    }
    pub(super) fn local_basis(&self) -> Option<LocalBasis> {
        self.local_clock.map(|v| v.basis)
    }
    pub(super) fn interval_label(&self) -> String {
        self.local_basis()
            .map_or_else(|| self.tf.label(), |v| v.label().into())
    }
    pub(super) fn clock_detail(&self) -> String {
        match self.local_clock{
        None=>format!("Provider interval: {}",self.tf.label()),
        Some(LocalClock{basis:LocalBasis::SessionDates,..})=>"Session dates as supplied. No exchange-open time or continuous daily calendar is inferred.".into(),
        Some(LocalClock{spacing:Some(step),..})=>format!("UTC timestamps as supplied. Observed spacing in this file: {}. This is not a declared provider interval.",spacing_text(step)),
        Some(_)=>"UTC timestamps as supplied. No uniform spacing established; no gaps are filled.".into()
    }
    }
    pub(super) fn label_stamp(&self, bar: &Candle) -> String {
        if self.local_basis() == Some(LocalBasis::UtcObservations) {
            return DateTime::from_timestamp_nanos(bar.timestamp_ns)
                .format("%Y-%m-%d %H:%M:%S%.f UTC")
                .to_string();
        }
        stamp(bar, self.tf)
    }
    pub(super) fn allows_session_vwap(&self) -> bool {
        self.local_clock.map_or(
            {
                matches!(
                    self.tf,
                    Timeframe::Seconds(_) | Timeframe::Minutes(_) | Timeframe::Hours(_)
                )
            },
            |v| v.multiple_on_day,
        )
    }
    pub(super) fn capture_export_view(&self) -> ChartView {
        let mut view = self.capture_view();
        if self.replay_limited() {
            view.drawings.retain(|d| {
                d.known_at_ns <= self.latest().timestamp_ns
                    && d.anchors
                        .iter()
                        .all(|a| a.time_ns <= self.latest().timestamp_ns)
            });
        }
        view
    }
    pub fn capture_view(&self) -> ChartView {
        let t = &self.settings;
        ChartView {
            end_stamp: (self.end != self.series.candles.len()).then(|| self.latest().timestamp_ns),
            bars: self.count(),
            indicators: [
                t.ema20, t.ema50, t.vwap, t.volume, t.rsi, t.vpvr, t.hidden, t.percent, t.log,
                t.light,
            ],
            drawings: self
                .overlays
                .iter()
                .map(|study| SavedDrawing {
                    known_at_ns: study.known_at_ns,
                    action: study.action,
                    color: study.color,
                    anchors: study
                        .levels
                        .iter()
                        .map(|p| SavedAnchor {
                            time_ns: self.series.candles[p.at].timestamp_ns,
                            value: matches!(study.action, Action::Guide(_)).then_some(p.value),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
    /// Return the number of drawings whose data/anchors are no longer available.
    pub fn restore_view(&mut self, view: ChartView) -> usize {
        let n = self.series.candles.len();
        self.end = view
            .end_stamp
            .map(|t| {
                self.series
                    .candles
                    .partition_point(|b| b.timestamp_ns <= t)
                    .max(1)
            })
            .unwrap_or(n);
        self.start = self.end.saturating_sub(view.bars.max(1));
        let t = &mut self.settings;
        [
            t.ema20, t.ema50, t.vwap, t.volume, t.rsi, t.vpvr, t.hidden, t.percent, t.log, t.light,
        ] = view.indicators;
        let mut missing = 0;
        for drawing in view.drawings {
            let restored = if let Action::Guide(g) = drawing.action {
                let anchors: Option<Vec<_>> = drawing
                    .anchors
                    .iter()
                    .map(|a| {
                        let value = a.value?;
                        self.series
                            .candles
                            .binary_search_by_key(&a.time_ns, |b| b.timestamp_ns)
                            .ok()
                            .map(|at| Anchor { at, value })
                    })
                    .collect();
                match anchors.as_deref() {
                    Some([a, b, c]) if g == Guide::Channel => {
                        self.channel(*a, *b, *c, true).is_ok()
                    }
                    Some([a, b])
                        if !matches!(g, Guide::Channel | Guide::Horizontal | Guide::Hray) =>
                    {
                        self.guide(g, *a, *b, true).is_ok()
                    }
                    Some([a]) if matches!(g, Guide::Horizontal | Guide::Hray) => {
                        self.guide(g, *a, *a, true).is_ok()
                    }
                    _ => false,
                }
            } else {
                // Prices/curves from the old feed response are never reused for
                // computed annotations. Recalculate from the newly verified bars.
                let times: Vec<_> = drawing.anchors.iter().map(|a| a.time_ns).collect();
                self.restore(drawing.action, &times)
            };
            if restored {
                if let Some(item) = self.overlays.last_mut() {
                    item.color = drawing.color;
                    item.known_at_ns = drawing.known_at_ns;
                }
            } else {
                missing += 1;
            }
        }
        // Navigating is not a drawing edit. Restored snapshots have no stale
        // undo chain into the previous set of prices.
        self.undo.clear();
        self.redo.clear();
        missing
    }
    /// Apply all or nothing. A missing bar or unavailable indicator never
    /// leaves an existing chart half replaced, nor moves an anchor by a bar.
    pub(super) fn replace_layout(&mut self, view: ChartView) -> Result<(), String> {
        view.validate_layout()?;
        if self.flight.is_some() || self.draft.is_some() {
            return Err("Finish or cancel the current drawing first.".into());
        }
        if view.end_stamp.is_some_and(|at| {
            self.series
                .candles
                .binary_search_by_key(&at, |b| b.timestamp_ns)
                .is_err()
        }) {
            return Err(
                "The layout's final visible bar isn't in this chart. No changes were made.".into(),
            );
        }
        let old_range = (self.start, self.end);
        let mut old = self.capture_view();
        let old_overlays = std::mem::take(&mut self.overlays);
        let old_undo = std::mem::take(&mut self.undo);
        let old_redo = std::mem::take(&mut self.redo);
        let missing = self.restore_view(view);
        if missing != 0 {
            self.overlays.clear();
            old.drawings.clear();
            self.restore_view(old);
            (self.start, self.end) = old_range;
            self.overlays = old_overlays;
            self.undo = old_undo;
            self.redo = old_redo;
            return Err(format!("{missing} drawing(s) need bars not available on this chart, or repeat a drawing. No changes were made."));
        }
        self.hover = None;
        self.editing = None;
        self.settings.mouse_y = None;
        self.replay_span = None;
        Ok(())
    }
    pub fn refresh(&mut self, mut fresh: Self) -> usize {
        debug_assert_eq!(self.series.symbol, fresh.series.symbol);
        debug_assert_eq!(self.tf, fresh.tf);
        if self.series.candles == fresh.series.candles {
            // Keep the backed allocations, indicator caches, drawings and undo
            // history, but renew all source metadata.
            std::mem::swap(&mut self.series.candles, &mut fresh.series.candles);
            self.series = fresh.series;
            self.local_clock = fresh.local_clock;
            return 0;
        }
        let missing = fresh.restore_view(self.capture_view());
        if let Some(span) = self.replay_span {
            fresh.replay_to(fresh.end, span);
        }
        *self = fresh;
        missing
    }
    pub fn prior_close_change(&self, at: usize) -> Option<(i64, f64)> {
        let previous = self.series.candles.get(at.checked_sub(1)?)?.close.raw();
        let delta = self
            .series
            .candles
            .get(at)?
            .close
            .raw()
            .checked_sub(previous)?;
        if previous > 0 {
            Some((delta, 100. * (delta as f64 / previous as f64)))
        } else {
            None
        }
    }
    pub fn visible(&self) -> &[Candle] {
        &self.series.candles[self.start..self.end]
    }
    pub fn count(&self) -> usize {
        self.end - self.start
    }
    pub fn latest(&self) -> &Candle {
        &self.series.candles[self.end - 1]
    }
    pub fn bounds(&self) -> (Anchor, Anchor) {
        let mut low = Anchor {
            at: self.start,
            value: f64::INFINITY,
        };
        let mut high = Anchor {
            at: self.start,
            value: f64::NEG_INFINITY,
        };
        for (i, c) in self.visible().iter().enumerate() {
            if c.low.to_f64() <= low.value {
                low = Anchor {
                    at: self.start + i,
                    value: c.low.to_f64(),
                };
            }
            if c.high.to_f64() >= high.value {
                high = Anchor {
                    at: self.start + i,
                    value: c.high.to_f64(),
                };
            }
        }
        (low, high)
    }
    pub fn summary(&self) -> String {
        self.named_summary(&self.series.symbol.to_string())
    }
    pub(super) fn model_summary(&self) -> String {
        if self.local_basis().is_some() {
            self.named_summary("Local CSV")
        } else {
            self.summary()
        }
    }
    fn named_summary(&self, name: &str) -> String {
        let (low, high) = self.bounds();
        let open = self.visible()[0].open.to_f64();
        let close = self.latest().close.to_f64();
        let change = if open > 0. {
            format!(" ({:+.2}%)", (close - open) / open * 100.)
        } else {
            String::new()
        };
        format!(
            "{} · {} bars at {}\n{} to {}\nOpen {} · close {}{}\nHigh {} · low {}",
            name,
            self.count(),
            self.interval_label(),
            self.label_stamp(&self.visible()[0]),
            self.label_stamp(self.latest()),
            exact(self.visible()[0].open.raw(), 2),
            exact(self.latest().close.raw(), 2),
            change,
            exact(self.series.candles[high.at].high.raw(), 2),
            exact(self.series.candles[low.at].low.raw(), 2)
        )
    }
    pub(super) fn replay_limited(&self) -> bool {
        self.replay_span.is_some() && self.end < self.series.candles.len()
    }
    pub(super) fn permits(&self, study: &Study) -> bool {
        !self.replay_limited()
            || (study.known_at_ns <= self.latest().timestamp_ns
                && study.levels.iter().all(|p| p.at < self.end))
    }
    /// One-based exclusive end: at the start a growing prefix is smaller than
    /// the desired window. Stepping from bar 1 can never reveal bar 5 or 30.
    pub(super) fn replay_to(&mut self, end: usize, span: usize) {
        let n = self.series.candles.len();
        let span = span.clamp(1, n.min(500));
        self.replay_span = Some(span);
        self.end = end.clamp(1, n);
        self.start = self.end.saturating_sub(span);
        self.hover = None;
        self.clear_preview();
        self.flight = None;
    }
    pub fn reposition(&mut self, step: isize, count: usize) {
        if self.replay_span.is_some() {
            self.replay_to(self.end.saturating_add_signed(step), count);
            return;
        }
        let max = self.series.candles.len();
        let count = count.clamp(1, max.min(500));
        self.end = self.end.saturating_add_signed(step).clamp(count, max);
        self.start = self.end - count;
        self.hover = None;
        self.clear_preview();
        self.flight = None;
    }
    pub fn cancel(&mut self) -> bool {
        self.flight.take().is_some()
    }
    pub fn finish(&mut self, now: Instant, reduce: bool) -> Option<String> {
        if self
            .flight
            .as_ref()
            .is_some_and(|f| reduce || f.fraction(now) >= 1.)
        {
            let flight = self.flight.take()?;
            self.checkpoint();
            self.overlays.push(flight.study);
            return Some(flight.reply);
        }
        None
    }

    fn checkpoint(&mut self) {
        if self.undo.len() == 32 {
            self.undo.remove(0);
        }
        self.undo.push(self.overlays.clone());
        self.redo.clear();
    }
    fn next_color(&self) -> u32 {
        PALETTE
            .into_iter()
            .find(|color| !self.overlays.iter().any(|study| study.color == *color))
            .unwrap_or(PALETTE[0])
    }
    pub fn guide(
        &mut self,
        tool: Guide,
        first: Anchor,
        last: Anchor,
        commit: bool,
    ) -> Result<(), String> {
        if self.flight.is_some() {
            return Err("Stop the assistant drawing first.".into());
        }
        if self.overlays.len() >= PALETTE.len() {
            self.draft = None;
            return Err("Remove one of the six drawings first.".into());
        }
        if [first, last]
            .iter()
            .any(|a| a.at >= self.series.candles.len() || !a.value.is_finite() || a.value <= 0.)
        {
            return Err("Choose a visible price on the chart.".into());
        }
        let single = matches!(tool, Guide::Horizontal | Guide::Hray);
        if commit && !single && first.at == last.at {
            return Err("Choose a different bar for the second point.".into());
        }
        let levels = if single {
            vec![first]
        } else {
            vec![first, last]
        };
        let study = Study {
            known_at_ns: self.latest().timestamp_ns,
            action: Action::Guide(tool),
            levels,
            curve: Arc::from([]),
            color: self.next_color(),
        };
        if commit {
            self.checkpoint();
            self.overlays.push(study);
            self.draft = None;
        } else {
            self.draft = Some(study);
        }
        Ok(())
    }

    pub fn channel(&mut self, a: Anchor, b: Anchor, c: Anchor, commit: bool) -> Result<(), String> {
        if a.at == b.at
            || c.at >= self.series.candles.len()
            || !c.value.is_finite()
            || c.value <= 0.
        {
            return Err("Choose a valid third point.".into());
        }
        self.guide(Guide::Channel, a, b, false)?;
        if let Some(item) = &mut self.draft {
            item.levels.push(c);
        }
        if commit {
            self.checkpoint();
            if let Some(item) = self.draft.take() {
                self.overlays.push(item);
            }
        }
        Ok(())
    }
    pub fn clear_preview(&mut self) {
        self.draft = None;
        self.editing = None;
    }

    /// Preview only during pointer movement. Commit creates a single undo entry.
    pub fn move_anchor(
        &mut self,
        index: usize,
        n: usize,
        anchor: Anchor,
        commit: bool,
    ) -> Result<bool, String> {
        let Some(item) = self.overlays.get(index) else {
            return Err("Drawing no longer exists.".into());
        };
        let Action::Guide(tool) = item.action else {
            return Err("Only hand-drawn objects have movable handles.".into());
        };
        if n >= item.levels.len()
            || anchor.at >= self.series.candles.len()
            || !anchor.value.is_finite()
            || anchor.value <= 0.
        {
            return Err("Choose a visible bar and price.".into());
        }
        let mut next = item.clone();
        let same = anchor.at == item.levels[n].at && anchor.value == item.levels[n].value;
        next.levels[n] = anchor;
        next.known_at_ns = self.latest().timestamp_ns;
        if !matches!(tool, Guide::Hray | Guide::Horizontal)
            && next.levels[0].at == next.levels[1].at
        {
            return Err("Choose different bars for the base anchors.".into());
        }
        if commit {
            self.clear_preview();
            if !same {
                self.checkpoint();
                self.overlays[index] = next;
            }
        } else {
            self.editing = Some(index);
            self.draft = Some(next);
        }
        Ok(!same)
    }
    pub fn recolor(&mut self, index: usize, color: u32) {
        if self
            .overlays
            .get(index)
            .is_some_and(|study| study.color != color)
        {
            self.checkpoint();
            self.overlays[index].color = color;
        }
    }

    fn restore(&mut self, action: Action, times: &[i64]) -> bool {
        if self.overlays.len() >= PALETTE.len() {
            return false;
        }
        if matches!(action, Action::Ema(_) | Action::Sma(_)) {
            let range = (self.start, self.end);
            self.start = 0;
            self.end = self.series.candles.len();
            let ok = times.is_empty() && self.apply(action, false, Instant::now()).is_ok();
            self.start = range.0;
            self.end = range.1;
            return ok;
        }
        let count = match action {
            Action::High | Action::Low | Action::Close => 1,
            Action::Range => 2,
            _ => return false,
        };
        if times.len() != count {
            return false;
        }
        let mut levels = Vec::new();
        for (index, time) in times.iter().enumerate() {
            let Ok(at) = self
                .series
                .candles
                .binary_search_by_key(time, |b| b.timestamp_ns)
            else {
                return false;
            };
            let bar = self.series.candles[at];
            let value = match action {
                Action::Low => bar.low,
                Action::Close => bar.close,
                Action::Range if index == 1 => bar.low,
                _ => bar.high,
            };
            levels.push(Anchor {
                at,
                value: value.to_f64(),
            });
        }
        if self.overlays.iter().any(|s| {
            s.action == action
                && s.levels
                    .iter()
                    .map(|a| a.at)
                    .eq(levels.iter().map(|a| a.at))
        }) {
            return false;
        }
        let color = self.next_color();
        self.checkpoint();
        self.overlays.push(Study {
            known_at_ns: self.latest().timestamp_ns,
            action,
            levels,
            curve: Arc::from([]),
            color,
        });
        true
    }
    pub fn apply(
        &mut self,
        action: Action,
        animate: bool,
        now: Instant,
    ) -> Result<Option<String>, String> {
        if self.flight.is_some() {
            return Err("Finish or cancel the current drawing first.".into());
        }
        match action {
            Action::Summary => return Ok(Some(self.summary())),
            Action::Guide(_) => return Err("Choose anchors on the chart.".into()),

            Action::Undo | Action::Redo => {
                let undo = action == Action::Undo;
                let (from, to) = if undo {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                let previous = from.pop().ok_or(if undo {
                    "Nothing to undo."
                } else {
                    "Nothing to redo."
                })?;
                to.push(std::mem::replace(&mut self.overlays, previous));
                return Ok(Some(format!(
                    "{} · {} overlays on this chart.",
                    action.label(),
                    self.overlays.len()
                )));
            }
            Action::Remove(i) => {
                if i >= self.overlays.len() {
                    return Err("That overlay is no longer here.".into());
                }
                self.checkpoint();
                let removed = self.overlays.remove(i);
                return Ok(Some(format!("Removed {}.", removed.action.label())));
            }
            Action::Clear => {
                if self.overlays.is_empty() {
                    return Err("Nothing to clear.".into());
                }
                self.checkpoint();
                self.overlays.clear();
                return Ok(Some("Cleared all chart overlays.".into()));
            }
            _ => {}
        }
        if self.overlays.len() >= PALETTE.len() {
            return Err("Six overlays are visible. Undo one before adding another.".into());
        }
        let (low, high) = self.bounds();
        let mut study = Study {
            known_at_ns: self.latest().timestamp_ns,
            action,
            levels: Vec::new(),
            curve: Arc::from([]),
            color: self.next_color(),
        };
        match action {
            Action::High => study.levels.push(high),
            Action::Low => study.levels.push(low),
            Action::Range => study.levels.extend([high, low]),
            Action::Close => study.levels.push(Anchor {
                at: self.end - 1,
                value: self.latest().close.to_f64(),
            }),
            Action::Ema(n) | Action::Sma(n) => {
                if !(2..=500).contains(&n) || n >= self.end || self.count() < 2 {
                    return Err(format!(
                        "{} needs at least {} bars ending in this view.",
                        action.label(),
                        n.saturating_add(1)
                    ));
                }
                let mut curve = Vec::with_capacity(self.series.candles.len());
                let mut ema = Ema::new(n);
                let mut sma = Sma::new(n);
                for (i, c) in self.series.candles.iter().enumerate() {
                    let value = if matches!(action, Action::Ema(_)) {
                        ema.update(c.close.to_f64())
                    } else {
                        sma.update(c.close.to_f64())
                    };
                    if let Some(value) = value {
                        curve.push(Anchor { at: i, value });
                    }
                }
                study.curve = curve.into();
            }
            _ => unreachable!(),
        }
        if self.overlays.iter().any(|s| {
            s.action == action
                && s.levels
                    .iter()
                    .map(|a| a.at)
                    .eq(study.levels.iter().map(|a| a.at))
        }) {
            return Err(format!("{} is already on this chart.", action.label()));
        }
        let detail = if study.levels.is_empty() {
            format!(
                "{} at the last visible close",
                price(
                    study
                        .path(self.start, self.end)
                        .last()
                        .ok_or("No visible indicator values")?
                        .value
                )
            )
        } else {
            study
                .levels
                .iter()
                .map(|p| {
                    format!(
                        "{} · {}",
                        price(p.value),
                        self.label_stamp(&self.series.candles[p.at])
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let reply = format!("{} · {}\n{}", self.series.symbol, action.label(), detail);
        self.flight = Some(Flight {
            study,
            started: now,
            reply,
        });
        Ok(self.finish(now, !animate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Price, Quantity, Symbol};
    use candel_feed::AssetClass;
    use std::time::Duration;
    fn chart() -> Chart {
        Chart::new(
            LoadedSeries {
                symbol: Symbol::new("LOCAL", "TEST"),
                asset_class: AssetClass::Stock,
                source_label: "fixture".into(),
                is_live_source: false,
                candles: (1..=140)
                    .map(|i| Candle {
                        timestamp_ns: i * 86_400_000_000_000,
                        open: Price::from_f64(i as f64),
                        high: Price::from_f64(i as f64 + 2.),
                        low: Price::from_f64(i as f64 - 1.),
                        close: Price::from_f64(i as f64 + 1.),
                        volume: Quantity(i),
                    })
                    .collect(),
            },
            Timeframe::Days(1),
        )
        .unwrap()
    }
    #[test]
    fn file_dates_and_irregular_utc_observations_never_claim_a_daily_provider_interval() {
        let input="timestamp,open,high,low,close,volume\n2024-01-02T15:00:00.000000017Z,10,12,9,11,3\n2024-01-02T15:00:33.33Z,11,12,10,12,6\n2024-01-03T08:02:15Z,12,16,11,15,7";
        let c = Chart::from_import(candel_feed::parse_ohlcv_csv("test", input).unwrap()).unwrap();
        assert_eq!(c.local_basis(), Some(LocalBasis::UtcObservations));
        assert_eq!(c.interval_label(), "UTC observations");
        assert_eq!(
            c.label_stamp(&c.visible()[0]),
            "2024-01-02 15:00:00.000000017 UTC"
        );
        assert!(c.summary().contains("UTC observations") && !c.summary().contains(" at 1D"));
        assert!(c.clock_detail().contains("No uniform spacing") && c.allows_session_vwap());
        let dates =
            "Date,Open,High,Low,Close,Volume\n2024-01-02,10,12,9,11,3\n2024-02-20,11,13,10,12,6";
        let d = Chart::from_import(candel_feed::parse_ohlcv_csv("test", dates).unwrap()).unwrap();
        assert_eq!(d.interval_label(), "Session dates");
        assert!(!d.allows_session_vwap());
        assert_eq!(d.label_stamp(d.latest()), "2024-02-20");
    }
    #[test]
    fn replay_steps_from_first_observation_without_minimum_zoom_jump_and_never_uses_future_drawings(
    ) {
        for n in [1, 2, 6, 30, 140] {
            let mut s = chart().series;
            s.candles.truncate(n);
            let mut c = Chart::new(s, Timeframe::Days(1)).unwrap();
            let span = 30.min(n);
            c.replay_to(1, span);
            assert_eq!((c.start, c.end), (0, 1));
            for next in 2..=n {
                c.reposition(1, span);
                assert_eq!(c.end, next);
                assert_eq!(c.count(), next.min(span));
            }
            c.reposition(1000, span);
            assert_eq!(c.end, n);
            c.reposition(-1000, span);
            assert_eq!(c.end, 1);
        }
        let mut c = chart();
        // Both guide coordinates belong to early bars, but the decision to draw
        // it was made at the end of the dataset and would reveal hindsight.
        c.guide(
            Guide::Trend,
            Anchor { at: 0, value: 20. },
            Anchor { at: 1, value: 30. },
            true,
        )
        .unwrap();
        c.replay_to(2, 30);
        assert!(!c.permits(&c.overlays[0]));
        assert_eq!(c.capture_export_view().drawing_count(), 0);
        c.apply(Action::High, false, Instant::now()).unwrap();
        assert!(c.permits(&c.overlays[1]));
        c.replay_to(1, 30);
        assert!(!c.permits(&c.overlays[1]));
        c.replay_to(140, 30);
        assert!(c.permits(&c.overlays[0]) && c.permits(&c.overlays[1]));
    }
    #[test]
    fn commands_are_closed() {
        for invalid in [
            "buy NVDA",
            "mark high then execute",
            "place order",
            "ema 0",
            "ema 501",
            "/mark low; tool",
            "draw mark high",
        ] {
            assert_eq!(Action::parse(invalid), None);
        }
        assert_eq!(
            Action::parse("Please draw the high and low."),
            Some(Action::Range)
        );
        assert_eq!(Action::parse("/EMA 12"), Some(Action::Ema(12)));
    }
    #[test]
    fn commits_exactly_once_and_cancels() {
        let mut c = chart();
        let t = Instant::now();
        assert_eq!(c.apply(Action::Range, true, t), Ok(None));
        assert_eq!(c.finish(t + Duration::from_millis(300), false), None);
        assert!(c.cancel());
        assert_eq!(c.finish(t + Duration::from_secs(3), false), None);
        assert!(c.overlays.is_empty());
        c.apply(Action::Range, true, t).unwrap();
        assert!(c.finish(t + Duration::from_secs(2), false).is_some());
        assert!(c.finish(t + Duration::from_secs(3), false).is_none());
        assert_eq!(c.overlays.len(), 1);
        assert_eq!(c.overlays[0].levels[0].at, 139);
        assert_eq!(c.overlays[0].levels[1].at, 40);
    }
    #[test]
    fn history_warmup_and_navigation() {
        let mut c = chart();
        let t = Instant::now();
        assert!(c.apply(Action::Ema(10), false, t).unwrap().is_some());
        assert!((c.overlays[0].path(c.start, c.end)[0].value - 37.5).abs() < 1e-8);
        assert!(c.apply(Action::Ema(10), false, t).is_err());
        assert!(c.apply(Action::Sma(200), true, t).is_err());
        c.apply(Action::High, true, t).unwrap();
        c.reposition(-500, 80);
        assert_eq!((c.start, c.end), (0, 80));
        assert!(c.flight.is_none());
        c.reposition(500, usize::MAX);
        assert_eq!(c.count(), 140);
        c.apply(Action::Undo, true, t).unwrap();
        assert!(c.overlays.is_empty());
    }
    #[test]
    fn rejects_invalid_series() {
        let mut series = chart().series;
        series.candles[1].timestamp_ns = series.candles[0].timestamp_ns;
        assert!(Chart::new(series.clone(), Timeframe::Days(1)).is_err());
        series.candles.clear();
        assert!(Chart::new(series, Timeframe::Days(1)).is_err());
    }

    #[test]
    fn refresh_preserves_manual_geometry_and_recomputes_actual_anchor_prices() {
        let mut c = chart();
        let time = c.series.candles[50].timestamp_ns;
        let original_end = c.series.candles[98].timestamp_ns;
        c.guide(
            Guide::Trend,
            Anchor { at: 50, value: 42. },
            Anchor { at: 80, value: 51. },
            true,
        )
        .unwrap();
        assert!(c.restore(Action::High, &[time]));
        c.recolor(0, 0x123456);
        c.reposition(-41, 40);
        let mut revised = c.series.clone();
        revised.candles.remove(0);
        revised.candles[49].high = Price::from_f64(10000.);
        let fresh = Chart::new(revised, c.tf).unwrap();
        assert_eq!(c.refresh(fresh), 0);
        assert_eq!(c.latest().timestamp_ns, original_end);
        assert_eq!(c.count(), 40);
        assert_eq!(c.overlays[0].levels[0].at, 49);
        assert_eq!(c.overlays[0].levels[0].value, 42.);
        assert_eq!(c.overlays[0].color, 0x123456);
        assert_eq!(c.overlays[1].levels[0].value, 10000.);
        assert!(c.apply(Action::Undo, false, Instant::now()).is_err());
    }
    #[test]
    fn identical_refresh_preserves_undo_but_missing_anchors_do_not_shift() {
        let mut c = chart();
        c.guide(
            Guide::Horizontal,
            Anchor { at: 0, value: 42. },
            Anchor { at: 0, value: 42. },
            true,
        )
        .unwrap();
        let same = Chart::new(c.series.clone(), c.tf).unwrap();
        assert_eq!(c.refresh(same), 0);
        c.apply(Action::Undo, false, Instant::now()).unwrap();
        c.apply(Action::Redo, false, Instant::now()).unwrap();
        let mut revised = c.series.clone();
        revised.candles.remove(0);
        assert_eq!(c.refresh(Chart::new(revised, c.tf).unwrap()), 1);
        assert!(c.overlays.is_empty());
    }
    #[test]
    fn saved_views_are_venue_currency_interval_and_exact_file_specific() {
        let c = chart();
        let mut saved = Workspaces::default();
        let key = |venue: &str, currency: &str, tf| {
            WorkspaceKey::Listing(Symbol::new(venue, "TEST"), Some(currency.into()), tf)
        };
        saved.remember(key("XNAS", "USD", c.tf), &c);
        assert!(saved.take(&key("XTSE", "CAD", c.tf)).is_none());
        assert!(saved.take(&key("XNAS", "CAD", c.tf)).is_none());
        assert!(saved
            .take(&key("XNAS", "USD", Timeframe::Hours(1)))
            .is_none());
        assert!(saved.take(&key("XNAS", "USD", c.tf)).is_some());
        saved.remember(
            WorkspaceKey::File("one/bars.csv".into(), LocalBasis::SessionDates),
            &c,
        );
        assert!(saved
            .take(&WorkspaceKey::File(
                "two/bars.csv".into(),
                LocalBasis::SessionDates
            ))
            .is_none());
        for i in 0..18 {
            saved.remember(key(&i.to_string(), "USD", c.tf), &c);
        }
        assert_eq!(saved.0.len(), 16);
        assert!(saved.take(&key("0", "USD", c.tf)).is_none());
    }
    #[test]
    fn initial_bar_is_not_presented_as_a_period_change() {
        let c = chart();
        assert_eq!(c.prior_close_change(0), None);
        assert_eq!(c.prior_close_change(c.series.candles.len()), None);
        let p = c.series.candles[0].close.raw();
        let expected = c.series.candles[1].close.raw() - p;
        assert_eq!(
            c.prior_close_change(1),
            Some((expected, 100. * (expected as f64 / p as f64)))
        );
    }
    #[test]
    fn exact_display_preserves_original_provider_ticks_without_float_rounding() {
        assert_eq!(exact(2_345_671_231, 2), "23.45671231");
        assert_eq!(exact(10_000_000_000, 2), "100.00");
        assert_eq!(exact(1, 2), "0.00000001");
        assert_eq!(exact(i64::MAX, 0), "92233720368.54775807");
        assert_eq!(exact(i64::MIN, 0), "-92233720368.54775808");
        assert_eq!(exact(10_000_000_000, 0), "100");
        assert_eq!(signed_exact(-1), "-0.00000001");
        assert_eq!(signed_exact(1), "+0.00000001");
    }
    #[test]
    fn edit_redo_and_branch_are_atomic() {
        let mut c = chart();
        let t = Instant::now();
        c.apply(Action::High, false, t).unwrap();
        c.apply(Action::Sma(8), false, t).unwrap();
        let curve = c.overlays[1].curve.clone();
        c.apply(Action::Remove(0), false, t).unwrap();
        assert_eq!(c.overlays.len(), 1);
        c.apply(Action::Undo, false, t).unwrap();
        assert!(Arc::ptr_eq(&curve, &c.overlays[1].curve));
        c.apply(Action::Redo, false, t).unwrap();
        assert_eq!(c.overlays[0].action, Action::Sma(8));
        c.apply(Action::Clear, false, t).unwrap();
        c.apply(Action::Undo, false, t).unwrap();
        assert_eq!(c.overlays.len(), 1);
        c.apply(Action::Close, true, t).unwrap();
        c.cancel();
        assert!(c.apply(Action::Redo, false, t).is_ok());
        c.apply(Action::Undo, false, t).unwrap();
        c.apply(Action::Low, false, t).unwrap();
        assert!(c.apply(Action::Redo, false, t).is_err());
        assert_ne!(c.overlays[0].color, c.overlays[1].color);
        assert!(c.apply(Action::Remove(3), false, t).is_err());
    }
    #[test]
    fn restore_uses_exact_time_and_fresh_bar_not_shifted_index() {
        let mut c = chart();
        let time = c.series.candles[50].timestamp_ns;
        c.series.candles.remove(0);
        c.end -= 1;
        c.series.candles[49].high = Price::from_f64(127.5);
        assert!(!c.restore(Action::High, &[time + 1]));
        assert!(!c.restore(Action::Range, &[time]));
        assert!(c.restore(Action::High, &[time]));
        assert_eq!(c.overlays[0].levels[0].at, 49);
        assert_eq!(c.overlays[0].levels[0].value, 127.5);
        assert!(!c.restore(Action::High, &[time]));
        assert!(!c.restore(Action::Clear, &[]));
        assert!(c.restore(Action::Ema(20), &[]));
        assert!(!c.restore(Action::Sma(12), &[time]));
    }

    #[test]
    fn guides_preview_commit_remove_and_recolor() {
        let mut c = chart();
        let t = Instant::now();
        let a = Anchor { at: 50, value: 51. };
        let b = Anchor { at: 75, value: 76. };
        c.guide(Guide::Trend, a, b, false).unwrap();
        assert!(c.draft.is_some());
        assert!(c.overlays.is_empty());
        assert!(c.guide(Guide::Trend, a, a, true).is_err());
        c.guide(Guide::Trend, a, b, true).unwrap();
        assert_eq!(c.overlays.len(), 1);
        assert!(c.draft.is_none());
        let original = c.overlays[0].color;
        c.recolor(0, 0x8999dd);
        c.apply(Action::Undo, false, t).unwrap();
        assert_eq!(c.overlays[0].color, original);
        c.apply(Action::Remove(0), false, t).unwrap();
        assert!(c.overlays.is_empty());
        assert!(c
            .guide(
                Guide::Hray,
                Anchor {
                    at: 0,
                    value: f64::NAN
                },
                a,
                true
            )
            .is_err());
    }
}
