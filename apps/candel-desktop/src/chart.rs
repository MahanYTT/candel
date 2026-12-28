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
    let date = DateTime::from_timestamp_nanos(candle.timestamp_ns);
    let fmt = match tf {
        Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_) => "%Y-%m-%d",
        _ => "%Y-%m-%d %H:%M UTC",
    };
    date.format(fmt).to_string()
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

pub struct Chart {
    pub series: LoadedSeries,
    pub tf: Timeframe,
    pub start: usize,
    pub end: usize,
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
            start: end.saturating_sub(100),
            end,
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
            self.series.symbol,
            self.count(),
            self.tf.label(),
            stamp(&self.visible()[0], self.tf),
            stamp(self.latest(), self.tf),
            price(open),
            price(close),
            change,
            price(high.value),
            price(low.value)
        )
    }
    pub fn reposition(&mut self, step: isize, count: usize) {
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

    #[cfg(test)]
    pub fn restore(&mut self, action: Action, times: &[i64]) -> bool {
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
                        stamp(&self.series.candles[p.at], self.tf)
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
