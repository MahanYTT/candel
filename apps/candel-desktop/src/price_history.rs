// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// A stock may have verified OHLC prices without verified quantities. Keep its
// data type disjoint from Candle so absent volume never enters a volume study.
use super::{
    view::{bold, button, col, muted, row},
    *,
};
use candel_feed::{ObservedStockBar, ObservedStockHistory};
use gpui::{
    canvas, div, point, rgb, Bounds as GBounds, Div, MouseMoveEvent, PathBuilder, Pixels, Stateful,
};
const PAGE: usize = 8;
const PLOT_BARS: usize = 300;
enum Origin {
    Market {
        tf: Timeframe,
        currency: String,
    },
    File {
        basis: chart::LocalBasis,
        spacing: Option<i64>,
    },
}
pub(super) struct ObservationSet {
    pub(super) symbol: Symbol,
    pub(super) bars: Vec<ObservedStockBar>,
    source: String,
    origin: Origin,
}
impl ObservationSet {
    pub(super) fn source_label(&self) -> String {
        self.source.clone()
    }
}
pub(super) struct PriceHistory {
    pub(super) data: Arc<ObservationSet>,
    pub(super) page: usize,
    pub(super) selected: usize,
    pub(super) missing: usize,
    jump_status: String,
}
impl PriceHistory {
    pub(super) fn verified(
        data: ObservedStockHistory,
        hit: &SearchHit,
        tf: Timeframe,
    ) -> Result<Self, String> {
        let id = &data.identity;
        if hit.market_provider_id() != Some("twelve")
            || hit.symbol != data.symbol
            || hit.symbol.ticker != id.symbol
            || hit.symbol.exchange != id.mic_code
            || !hit.exchange_name.eq_ignore_ascii_case(&id.exchange)
            || hit.currency.as_deref() != Some(id.currency.as_str())
            || !hit.kind.eq_ignore_ascii_case(&id.instrument_type)
        {
            return Err("The returned OHLC observations did not match the selected ticker, venue, currency and instrument. History withheld.".into());
        }
        let source = data.source_label();
        Self::checked(
            ObservationSet {
                symbol: data.symbol,
                bars: data.bars,
                source,
                origin: Origin::Market {
                    tf,
                    currency: data.identity.currency,
                },
            },
            300,
        )
    }
    pub(super) fn local(data: candel_feed::ImportedObservedOhlcv) -> Result<Self, String> {
        if data.symbol.exchange != "LOCAL" {
            return Err("A local price file must not claim a verified exchange identity.".into());
        }
        let basis = match data.time_basis {
            candel_feed::OhlcvTimeBasis::SessionDate => chart::LocalBasis::SessionDates,
            candel_feed::OhlcvTimeBasis::UtcInstant => chart::LocalBasis::UtcObservations,
        };
        Self::checked(
            ObservationSet {
                symbol: data.symbol,
                bars: data.bars,
                source: data.source_label,
                origin: Origin::File {
                    basis,
                    spacing: data.observed_spacing_ns,
                },
            },
            50_000,
        )
    }
    fn checked(data: ObservationSet, cap: usize) -> Result<Self, String> {
        let rows = &data.bars;
        if rows.is_empty()
            || rows.len() > cap
            || rows
                .windows(2)
                .any(|p| p[0].timestamp_ns >= p[1].timestamp_ns)
            || rows.iter().any(|b| {
                b.open.raw() <= 0
                    || b.low.raw() <= 0
                    || b.low > b.open.min(b.close)
                    || b.high < b.open.max(b.close)
                    || b.volume.is_some_and(|v| v.0 < 0)
            })
        {
            return Err("The source returned invalid or unordered OHLC observations.".into());
        }
        let missing = rows.iter().filter(|r| r.volume.is_none()).count();
        if missing == 0 {
            return Err("This price-only response did not contain missing volume.".into());
        }
        let selected = rows.len() - 1;
        Ok(Self {
            data: Arc::new(data),
            page: 0,
            selected,
            missing,
            jump_status: String::new(),
        })
    }
    pub(super) fn local_basis(&self) -> Option<chart::LocalBasis> {
        match self.data.origin {
            Origin::File { basis, .. } => Some(basis),
            _ => None,
        }
    }
    pub(super) fn market_interval(&self) -> Option<Timeframe> {
        match self.data.origin {
            Origin::Market { tf, .. } => Some(tf),
            _ => None,
        }
    }
    pub(super) fn interval_label(&self) -> String {
        match self.data.origin {
            Origin::Market { tf, .. } => tf.label(),
            Origin::File { basis, .. } => basis.label().into(),
        }
    }
    fn unit(&self) -> &str {
        match &self.data.origin {
            Origin::Market { currency, .. } => currency,
            Origin::File { .. } => "currency not established",
        }
    }
    fn time(&self, ns: i64) -> String {
        match self.data.origin {
            Origin::Market { tf, .. } => chart::stamp_time(ns, tf),
            Origin::File {
                basis: chart::LocalBasis::SessionDates,
                ..
            } => chrono::DateTime::from_timestamp_nanos(ns)
                .format("%Y-%m-%d")
                .to_string(),
            Origin::File { .. } => chrono::DateTime::from_timestamp_nanos(ns)
                .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        }
    }
    pub(super) fn clock_detail(&self) -> Option<String> {
        match self.data.origin{
        Origin::File{basis:chart::LocalBasis::SessionDates,..}=>Some("Session dates as supplied; no exchange-open time inferred.".into()),
        Origin::File{spacing:Some(n),..}=>Some(format!("As-supplied UTC observations; observed spacing {}. This is not a declared provider interval.",chart::spacing_text(n))),
        Origin::File{..}=>Some("As-supplied UTC observations. No uniform spacing established or interval inferred.".into()),
        _=>None
    }
    }
    fn plot_range(&self) -> std::ops::Range<usize> {
        let n = self.data.bars.len();
        let window = (n - 1 - self.selected) / PLOT_BARS;
        let end = n - window * PLOT_BARS;
        end.saturating_sub(PLOT_BARS)..end
    }
    fn jump(&mut self, raw: &str) -> Result<(), String> {
        let s = raw.trim();
        let digits = s.strip_prefix('#').unwrap_or(s);
        let at = if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            digits
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .filter(|n| *n < self.data.bars.len())
                .ok_or("That observation number is outside this file or history.")?
        } else if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            let at = self.data.bars.partition_point(|b| {
                chrono::DateTime::from_timestamp_nanos(b.timestamp_ns).date_naive() < d
            });
            if self.data.bars.get(at).is_none_or(|b| {
                chrono::DateTime::from_timestamp_nanos(b.timestamp_ns).date_naive() != d
            }) {
                return Err("No observation has that recorded date.".into());
            }
            at
        } else if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
            let t = t
                .timestamp_nanos_opt()
                .ok_or("That instant is outside the supported range.")?;
            self.data
                .bars
                .binary_search_by_key(&t, |b| b.timestamp_ns)
                .map_err(|_| "No observation was reported at that exact instant.")?
        } else {
            return Err(
                "Enter a row number, YYYY-MM-DD or an RFC 3339 instant with UTC offset.".into(),
            );
        };
        self.select(at);
        Ok(())
    }
    fn pages(&self) -> usize {
        self.data.bars.len().div_ceil(PAGE)
    }
    pub(super) fn range(&self) -> std::ops::Range<usize> {
        let end = self.data.bars.len().saturating_sub(self.page * PAGE);
        end.saturating_sub(PAGE)..end
    }
    pub(super) fn previous_page(&mut self, older: bool) {
        self.page = if older {
            (self.page + 1).min(self.pages() - 1)
        } else {
            self.page.saturating_sub(1)
        };
        self.selected = self.range().end - 1;
    }
    pub(super) fn select(&mut self, at: usize) {
        self.selected = at.min(self.data.bars.len() - 1);
        self.page = (self.data.bars.len() - 1 - self.selected) / PAGE;
    }
    pub(super) fn summary(&self) -> String {
        let first = &self.data.bars[0];
        let last = self.data.bars.last().unwrap();
        format!("{} · {} historical {} observations · {} to {}. First open {} · last close {} {}. Volume was not reported on {} of {} bars. Volume-based studies are unavailable. Not a current quote.",if self.local_basis().is_some(){"Local CSV".to_owned()}else{self.data.symbol.to_string()},self.data.bars.len(),self.interval_label(),self.time(first.timestamp_ns),self.time(last.timestamp_ns),crate::chart::exact(first.open.raw(),2),crate::chart::exact(last.close.raw(),2),self.unit(),self.missing,self.data.bars.len())
    }
    pub(super) fn selected_text(&self) -> String {
        let b = &self.data.bars[self.selected];
        format!(
            "{} · O {} · H {} · L {} · C {} · volume {}",
            self.time(b.timestamp_ns),
            crate::chart::exact(b.open.raw(), 2),
            crate::chart::exact(b.high.raw(), 2),
            crate::chart::exact(b.low.raw(), 2),
            crate::chart::exact(b.close.raw(), 2),
            volume(b)
        )
    }
}
fn volume(b: &ObservedStockBar) -> String {
    b.volume
        .map(|q| crate::chart::exact(q.0, 0))
        .unwrap_or_else(|| "not reported".into())
}
fn paint_chart(b: GBounds<Pixels>, p: &PriceHistory, candles: bool, w: &mut Window) {
    use gpui::{fill, size};
    let range = p.plot_range();
    let selected = p.selected - range.start;
    let rows = &p.data.bars[range];
    let x0 = f32::from(b.left()) + 8.;
    let xw = (f32::from(b.size.width) - 16.).max(1.);
    let y0 = f32::from(b.top()) + 8.;
    let yh = (f32::from(b.size.height) - 16.).max(1.);
    let (low, high) = rows.iter().fold((i64::MAX, i64::MIN), |(l, h), x| {
        if candles {
            (l.min(x.low.raw()), h.max(x.high.raw()))
        } else {
            (l.min(x.close.raw()), h.max(x.close.raw()))
        }
    });
    // Subtract in integer space first: two adjacent Candel units can differ
    // below f64 resolution at a large absolute quoted price.
    let y = |v: i64| {
        if high == low {
            y0 + yh * 0.5
        } else {
            y0 + yh
                * (1.
                    - ((i128::from(v) - i128::from(low)) as f64
                        / (i128::from(high) - i128::from(low)) as f64) as f32)
        }
    };
    let dx = xw / rows.len() as f32;
    let x = |i: usize| x0 + dx * (i as f32 + 0.5);
    let rect = |w: &mut Window, l: f32, t: f32, width: f32, height: f32, color: u32| {
        w.paint_quad(fill(
            GBounds::new(
                point(px(l), px(t)),
                size(px(width.max(0.7)), px(height.max(0.7))),
            ),
            rgb(color),
        ));
    };
    for k in 0..=3 {
        rect(w, x0, y0 + yh * k as f32 / 3., xw, 1., 0x252731);
    }
    rect(w, x(selected), y0, 1., yh, 0x646784);
    if candles {
        for (i, bar) in rows.iter().enumerate() {
            let color = if bar.close >= bar.open {
                0x14b897
            } else {
                0xff4d5b
            };
            rect(
                w,
                x(i),
                y(bar.high.raw()),
                1.,
                y(bar.low.raw()) - y(bar.high.raw()),
                color,
            );
            let bw = (dx * 0.65).clamp(1., 11.);
            rect(
                w,
                x(i) - bw / 2.,
                y(bar.open.max(bar.close).raw()),
                bw,
                (y(bar.open.raw()) - y(bar.close.raw())).abs(),
                color,
            );
        }
    } else {
        let mut path = PathBuilder::stroke(px(1.8));
        for (i, bar) in rows.iter().enumerate() {
            let at = point(px(x(i)), px(y(bar.close.raw())));
            if i == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if rows.len() > 1 {
            if let Ok(line) = path.build() {
                w.paint_path(line, rgb(0xb4c5ff));
            }
        }
        let chosen = &rows[selected];
        rect(
            w,
            x(selected) - 2.,
            y(chosen.close.raw()) - 2.,
            4.,
            4.,
            0xffffff,
        );
    }
}
impl Terminal {
    pub(super) fn accept_price_history(&mut self, key: WorkspaceKey, data: PriceHistory) {
        let keep = self.active_workspace.as_ref() == Some(&key);
        let previous = if keep {
            self.price_history
                .as_ref()
                .filter(|p| p.selected + 1 < p.data.bars.len())
                .map(|p| p.data.bars[p.selected].timestamp_ns)
        } else {
            None
        };
        self.forget_displayed_chart();
        let mut data = data;
        if let Some(time) = previous {
            if let Ok(at) = data
                .data
                .bars
                .binary_search_by_key(&time, |b| b.timestamp_ns)
            {
                data.select(at);
            }
        }
        self.price_history = Some(data);
        self.active_workspace = Some(key);
        self.desk.recalc = false;
        self.desk.playing = false;
        self.desk.reset_tool();
    }
    pub(super) fn jump_observation(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.price_history.as_mut() else {
            return;
        };
        let raw = self.price_jump.read(cx).content.trim();
        p.jump_status = match p.jump(raw) {
            Ok(()) => format!("Observation {} of {}.", p.selected + 1, p.data.bars.len()),
            Err(e) => e,
        };
        cx.notify();
    }
    pub(super) fn price_history_surface(
        &self,
        p: &PriceHistory,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let current = &p.data.bars[p.selected];
        let last = p.data.bars.last().unwrap();
        let cell = self.line_bounds.clone();
        let weak = cx.weak_entity();
        let marker = if p.selected == p.data.bars.len() - 1 {
            "Last reported bar"
        } else {
            "Selected bar"
        };
        col().id("price-data-only").flex_1().min_h_0().overflow_y_scroll().p_3().gap_2()
            .child(row().gap_2().flex_wrap().child(bold(p.data.symbol.to_string())).child(muted(format!("Historical OHLC · {} · {}",p.interval_label(),p.unit()))))
            .child(muted(p.data.source_label()))
            .when_some(p.clock_detail(),|r,text|r.child(muted(text)))
            .when(p.data.bars.len()>PLOT_BARS,|r|{let range=p.plot_range();r.child(muted(format!("Plot: observations {}–{} of {}. Jump by row or date for another range.",range.start+1,range.end,p.data.bars.len())))})
            .when(self.uses_twelve_history(),|r|r.child(super::view::twelve_credit("price-history-credit",cx)))
            .child(muted(format!("Volume was not reported on {} of {} bars. Reported prices remain available. No missing quantities are replaced with zero.",p.missing,p.data.bars.len())))
            .child(row().gap_2().flex_wrap().child(bold(format!("{} {}",chart::exact(last.close.raw(),2),p.unit()))).child(muted(format!("Last close · {}",p.time(last.timestamp_ns)))))
            .child(div().id("price-only-plot").relative().h(px(124.)).w_full().flex_shrink_0().rounded(px(7.)).bg(rgb(0x12141a))
                .child(canvas(move|b,_,_|cell.set(Some(b)),move|bounds,_,w,cx|{let _=weak.update(cx,|s,_|{if let Some(p)=&s.price_history{paint_chart(bounds,p,s.bar_style,w);}});}).size_full())
                .on_mouse_move(cx.listener(|s,e:&MouseMoveEvent,_,cx|{
                    if let (Some(b),Some(p))=(s.line_bounds.get(),s.price_history.as_mut()){
                        let x=f32::from(e.position.x-b.left())-8.;let w=(f32::from(b.size.width)-16.).max(1.);if x>=0.&&x<=w {
                            let range=p.plot_range();let at=range.start+(((x/w)*range.len() as f32)as usize).min(range.len()-1);
                            if at!=p.selected {p.select(at);cx.notify();}
                        }
                    }
                })))
            .child(bold(format!("{marker} · {}",p.time(current.timestamp_ns))))
            .child(muted(p.selected_text()))
            .child(row().gap_2().flex_wrap().child(bold("Reported bars")).child(muted(format!("{} / {}",p.page+1,p.pages())))
                .when(p.page>0,|r|r.child(button("price-newer","Newer",false).on_click(cx.listener(|s,_,_,cx|{if let Some(p)=&mut s.price_history{p.previous_page(false);cx.notify();}}))))
                .when(p.page+1<p.pages(),|r|r.child(button("price-older","Older",false).on_click(cx.listener(|s,_,_,cx|{if let Some(p)=&mut s.price_history{p.previous_page(true);cx.notify();}})))))
            .child(row().gap_1().child(super::view::input(&self.price_jump,w,cx))
                .child(button("goto-observation","Go to observation",false).on_click(cx.listener(|s,_,_,cx|s.jump_observation(cx)))))
            .child(muted("Row numbers start at 1 (oldest). Dates select the first reported observation on that date."))
            .when(!p.jump_status.is_empty(),|r|r.child(muted(p.jump_status.clone())))
            .children(p.range().rev().map(|i|{
                let b=&p.data.bars[i];button(("observed-bar",i),format!("{} · close {} · volume {}",p.time(b.timestamp_ns),chart::exact(b.close.raw(),2),volume(b)),i==p.selected)
                    .justify_start().on_click(cx.listener(move|s,_,_,cx|{if let Some(p)=&mut s.price_history{p.select(i);cx.notify();}}))
            }))
    }
}

#[cfg(any(test, feature = "native-qa"))]
pub(super) fn fixture() -> (SearchHit, ObservedStockHistory) {
    use candel_core::{Price, Quantity};
    const MIC: &str = "XQAA";
    const TICKER: &str = "QAOHLC";
    let hit = SearchHit {
        reference_provider: Some(candel_feed::ReferenceProvider::TwelveData),
        symbol: Symbol::new(MIC, TICKER),
        exchange_name: "QAEX".into(),
        kind: "Common Stock".into(),
        currency: Some("USD".into()),
        name: "Isolated QA test fixture".into(),
        source: "Generated QA fixture; never market data".into(),
    };
    let identity = candel_feed::StockHistoryIdentity {
        symbol: TICKER.into(),
        exchange: "QAEX".into(),
        mic_code: MIC.into(),
        currency: "USD".into(),
        interval: "1day".into(),
        instrument_type: "Common Stock".into(),
        exchange_timezone: None,
    };
    let bars = (0..23)
        .map(|i| ObservedStockBar {
            timestamp_ns: 1_704_067_200_000_000_000 + i * 86_400_000_000_000,
            open: Price::from_f64(40. + i as f64),
            high: Price::from_f64(43. + i as f64),
            low: Price::from_f64(38. + i as f64),
            close: Price::from_f64(41. + i as f64),
            volume: match i % 3 {
                0 => None,
                1 => Some(Quantity(0)),
                _ => Some(Quantity::from_f64(100.)),
            },
        })
        .collect();
    (
        hit.clone(),
        ObservedStockHistory {
            symbol: hit.symbol,
            identity,
            bars,
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_all_missing_zero_and_known_units_and_checks_exact_venue() {
        let (hit, data) = fixture();
        let view = PriceHistory::verified(data.clone(), &hit, Timeframe::Days(1)).unwrap();
        assert_eq!(view.missing, 8);
        assert_eq!(view.data.bars.len(), 23);
        assert_eq!(volume(&view.data.bars[0]), "not reported");
        assert_eq!(volume(&view.data.bars[1]), "0");
        assert_eq!(volume(&view.data.bars[2]), "100");
        assert!(view.summary().contains("8 of 23"));
        let mut bad = hit.clone();
        bad.symbol.exchange = "XQAB".into();
        assert!(PriceHistory::verified(data.clone(), &bad, Timeframe::Days(1)).is_err());
        bad = hit;
        bad.currency = Some("usd".into());
        assert!(PriceHistory::verified(data, &bad, Timeframe::Days(1)).is_err());
    }
    #[test]
    fn local_ohlc_keeps_real_zero_unknown_privacy_ns_and_observation_navigation() {
        let text="timestamp_ns,open,high,low,close,volume\n1704067200000000001,12,13,11,12,\n1704067200000000037,14,15,12,13,0\n";
        let src = candel_feed::parse_observed_ohlcv_csv("private-research-name", text).unwrap();
        let mut p = PriceHistory::local(src).unwrap();
        assert_eq!(p.market_interval(), None);
        assert_eq!(p.local_basis(), Some(chart::LocalBasis::UtcObservations));
        assert_eq!(p.data.symbol.exchange, "LOCAL");
        assert!(
            p.summary().contains("currency not established")
                && !p.summary().contains("private-research-name")
        );
        p.jump("#1").unwrap();
        assert!(
            p.selected_text().contains("000000001Z")
                && p.selected_text().ends_with("volume not reported")
        );
        p.jump("2024-01-01T01:00:00.000000037+01:00").unwrap();
        assert_eq!(p.selected, 1);
        assert!(p.selected_text().ends_with("volume 0"));
        p.jump("2024-01-01").unwrap();
        assert_eq!(p.selected, 0);
        assert!(p.jump("#0").is_err() && p.jump("2024-01-02").is_err());
    }
    #[test]
    fn local_plot_remains_bounded_even_for_large_nullable_files() {
        let (_, data) = fixture();
        let unit = data.bars[0];
        let bars = (0..50_000)
            .map(|i| candel_feed::ObservedStockBar {
                timestamp_ns: unit.timestamp_ns + i * 10_000,
                ..unit
            })
            .collect::<Vec<_>>();
        let mut p = PriceHistory::checked(
            ObservationSet {
                symbol: Symbol::new("LOCAL", "large"),
                bars,
                source: "user CSV".into(),
                origin: Origin::File {
                    basis: chart::LocalBasis::UtcObservations,
                    spacing: Some(10_000),
                },
            },
            50_000,
        )
        .unwrap();
        assert_eq!(p.plot_range(), 49_700..50_000);
        p.jump("#35000").unwrap();
        assert!(p.plot_range().contains(&34_999) && p.plot_range().len() <= 300);
        p.jump("#1").unwrap();
        assert!(p.plot_range().contains(&0) && p.plot_range().len() <= 300);
    }
    #[test]
    fn observation_rows_page_without_skips_and_preserve_known_zero() {
        let (hit, data) = fixture();
        let mut p = PriceHistory::verified(data, &hit, Timeframe::Days(1)).unwrap();
        assert_eq!(p.range(), 15..23);
        p.previous_page(true);
        assert_eq!(p.range(), 7..15);
        p.previous_page(true);
        assert_eq!(p.range(), 0..7);
        p.select(1);
        assert!(p.selected_text().ends_with("volume 0"));
        p.select(0);
        assert!(p.selected_text().ends_with("volume not reported"));
        p.select(usize::MAX);
        assert_eq!((p.selected, p.page), (22, 0));
        p.previous_page(false);
        assert_eq!(p.page, 0);
    }
}
#[cfg(feature = "native-qa")]
pub(super) async fn exercise(handle: gpui::WindowHandle<Terminal>, cx: &mut gpui::AsyncApp) {
    handle
        .update(cx, |s, w, cx| {
            let (hit, history) = fixture();
            let tf = Timeframe::Days(1);
            let id = WorkspaceKey::Listing(hit.symbol.clone(), hit.currency.clone(), tf);
            let price = PriceHistory::verified(history, &hit, tf).unwrap();
            s.listing = Some(hit);
            s.local_path = None;
            s.accept_price_history(id, price);
            s.desk.notice("Offline OHLC fixture, not market data.");
            s.root_focus.focus(w, cx);
            cx.notify();
        })
        .unwrap();
    qa::key(handle, cx, "home");
    assert!(handle
        .update(cx, |s, _, _| s.chart.is_none()
            && s.price_history
                .as_ref()
                .unwrap()
                .selected_text()
                .ends_with("volume not reported")
            && s.fetch.task.is_none())
        .unwrap());
    qa::key(handle, cx, "right");
    assert!(handle
        .update(cx, |s, _, _| s
            .price_history
            .as_ref()
            .unwrap()
            .selected_text()
            .ends_with("volume 0"))
        .unwrap());
    qa::key(handle, cx, "end");
    qa::key(handle, cx, "pagedown");
    assert!(handle
        .update(cx, |s, _, _| s.price_history.as_ref().unwrap().page == 1)
        .unwrap());
    qa::capture(handle, cx, "flow-15-reported-price-no-invented-volume");
    qa::key(handle, cx, "ctrl-o");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |s, _, _| s.chart.is_some() && s.price_history.is_none() && s.local_path.is_some(),
        "recover full-volume CSV after price-only observations",
    )
    .await
    .unwrap();
}
