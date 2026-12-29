// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! First-run desktop view: the same licensed observations as the browser.
//! Intentionally not a vendor SearchHit/paid series, price cache, or backtest.
use super::{
    view::{bold, button, col, muted, row},
    *,
};
use candel_feed::twse_archive::{
    parse_twse_archive, ArchivedTwseSession, ArchivedTwseStock, TwseArchive,
};
use gpui::{canvas, div, fill, point, rgb, Div, MouseDownEvent, Stateful};
const FILE: &[u8] = include_bytes!("../../candel-site/open-data/twse-observations.json");
const PAGE: usize = 28;
pub(super) struct OpenArchive {
    pub(super) report: Result<TwseArchive, String>,
    stock: usize,
    session: usize,
}
impl OpenArchive {
    pub fn new() -> Self {
        let report = parse_twse_archive(
            FILE,
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp(),
        )
        .map_err(|_| "The bundled open-data archive could not be verified.".to_owned());
        let stock = report
            .as_ref()
            .ok()
            .and_then(|r| r.listings.iter().position(|v| v.code == "2330"))
            .unwrap_or(0);
        let mut a = Self {
            report,
            stock,
            session: 0,
        };
        a.choose(stock);
        a
    }
    pub(super) fn choose(&mut self, n: usize) {
        let Some(x) = self.report.as_ref().ok().and_then(|r| r.listings.get(n)) else {
            return;
        };
        self.stock = n;
        self.session = x.sessions.len() - 1;
    }
    pub(super) fn selection(&self) -> Option<(&ArchivedTwseStock, &ArchivedTwseSession)> {
        let stock = self.report.as_ref().ok()?.listings.get(self.stock)?;
        Some((stock, stock.sessions.get(self.session)?))
    }
    pub(super) fn navigate(&mut self, key: &str) {
        let Some((x, _)) = self.selection() else {
            return;
        };
        let end = x.sessions.len() - 1;
        match key {
            "home" => self.session = 0,
            "end" => self.session = end,
            "left" => self.session = self.session.saturating_sub(1),
            "right" => self.session = (self.session + 1).min(end),
            "up" => self.choose(self.stock.saturating_sub(1)),
            "down" => {
                if let Ok(r) = &self.report {
                    self.choose((self.stock + 1).min(r.listings.len() - 1));
                }
            }
            _ => {}
        }
    }
    fn range(&self) -> std::ops::Range<usize> {
        let Some((x, _)) = self.selection() else {
            return 0..0;
        };
        let end = x.sessions.len() - (x.sessions.len() - 1 - self.session) / PAGE * PAGE;
        end.saturating_sub(PAGE)..end
    }
    fn pick_x(&mut self, relative: f32, width: f32) {
        let visible = self.range();
        if !visible.is_empty() && width > 0. && relative >= 0. && relative <= width {
            self.session = visible.start
                + ((relative / width * visible.len() as f32) as usize).min(visible.len() - 1);
        }
    }
}

fn display_amount(v: Option<u64>) -> String {
    match v {
        None => "not reported".into(),
        Some(x) => {
            let ns = x.to_string();
            let mut s = String::new();
            for (i, c) in ns.chars().enumerate() {
                if i > 0 && (ns.len() - i) % 3 == 0 {
                    s.push(',')
                }
                s.push(c)
            }
            s
        }
    }
}
/// Independent session glyphs. The archive is sampled; no line is drawn over
/// unobserved days. Missing OHLC yields only the separately published close.
fn paint_archive(b: gpui::Bounds<gpui::Pixels>, a: &OpenArchive, candles: bool, w: &mut Window) {
    let Some((l, _)) = a.selection() else { return };
    let range = a.range();
    let rows = &l.sessions[range.clone()];
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    for s in rows {
        for v in [
            Some(&s.close),
            s.open.as_ref(),
            s.high.as_ref(),
            s.low.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if candles {
                lo = lo.min(v.value.raw());
                hi = hi.max(v.value.raw())
            }
        }
        if !candles {
            lo = lo.min(s.close.value.raw());
            hi = hi.max(s.close.value.raw());
        }
    }
    let width = f32::from(b.size.width).max(1.);
    let height = f32::from(b.size.height).max(1.);
    let left = f32::from(b.left());
    let top = f32::from(b.top());
    let margin = 12.;
    let dx = width / (rows.len().max(1) as f32);
    let y = |v: i64| {
        if hi <= lo {
            top + height / 2.
        } else {
            top + margin
                + (height - 2. * margin).max(1.)
                    * (1.
                        - ((i128::from(v) - i128::from(lo)) as f64
                            / (i128::from(hi) - i128::from(lo)) as f64)
                            as f32)
        }
    };
    let rect = |w: &mut Window, x: f32, y: f32, ww: f32, h: f32, color: u32| {
        w.paint_quad(fill(
            Bounds::new(point(px(x), px(y)), size(px(ww.max(1.)), px(h.max(1.)))),
            rgb(color),
        ))
    };
    for i in 0..=2 {
        rect(
            w,
            left,
            top + margin + (height - 2. * margin) * i as f32 / 2.,
            width,
            1.,
            0x252731,
        );
    }
    for (i, s) in rows.iter().enumerate() {
        let x = left + (i as f32 + 0.5) * dx;
        let bw = (dx * 0.44).clamp(2., 22.);
        if range.start + i == a.session {
            rect(w, x - 0.8, top, 1.6, height, 0x53586a);
        }
        if let (true, Some(o), Some(h), Some(l)) =
            (candles, s.open.as_ref(), s.high.as_ref(), s.low.as_ref())
        {
            let ink = if s.close.value >= o.value {
                0x39c09c
            } else {
                0xed6e78
            };
            rect(
                w,
                x - 1.,
                y(h.value.raw()),
                2.,
                y(l.value.raw()) - y(h.value.raw()),
                ink,
            );
            let u = y(o.value.raw());
            let v = y(s.close.value.raw());
            rect(w, x - bw / 2., u.min(v), bw, (u - v).abs().max(2.), ink);
        } else {
            rect(
                w,
                x - bw / 2.,
                y(s.close.value.raw()) - 1.,
                bw,
                3.,
                0xb3bfff,
            );
        }
    }
}
impl Terminal {
    pub(super) fn archive_selected(&self) -> bool {
        !self.board.active
            && self.listing.is_none()
            && self.local_path.is_none()
            && self.chart.is_none()
            && self.price_history.is_none()
            && self.data_error.is_empty()
            && self.archive.selection().is_some()
    }
    pub(super) fn return_archive(&mut self, cx: &mut Context<Self>) {
        self.board.active = false;
        self.fetch.stop();
        self.directory.stop();
        self.results_open = false;
        self.matches.clear();
        self.active_match = None;
        self.invalidate();
        self.desk.reset_tool();
        self.desk.playing = false;
        self.desk.drawer = None;
        self.forget_displayed_chart();
        self.market_ui.clear_quote();
        self.listing = None;
        self.local_path = None;
        self.data_error.clear();
        self.timeframe = Timeframe::Days(1);
        if let Err(message) = &self.archive.report {
            self.data_error = message.clone();
        }
        cx.notify();
    }
    pub(super) fn archive_surface(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let report = self
            .archive
            .report
            .as_ref()
            .expect("visible validated archive");
        let (stock, s) = self
            .archive
            .selection()
            .expect("visible selected observation");
        let cell = self.line_bounds.clone();
        let weak = cx.weak_entity();
        let range = self.archive.range();
        let first = &stock.sessions[range.start];
        let last = &stock.sessions[range.end - 1];
        let edition = s.resource;
        let price = |p: Option<&candel_feed::twse_archive::ArchivedPrice>| {
            p.map_or_else(|| "not reported".into(), |x| x.decimal.clone())
        };
        col().id("open-stock-archive").flex_1().min_h_0().overflow_y_scroll().p_3().gap_2()
            .child(row().gap_2().flex_wrap().child(bold("Published sessions").text_size(px(17.)))
                .child(muted("Taiwan Stock Exchange / bundled archive")))
            .child(row().gap_2().flex_wrap().child(button("archive-full-board","Browse full exchange report",false)
                .on_click(cx.listener(|t,_,w,cx|t.open_board(w,cx)))).child(muted("All codes in the bundled daily edition")))
            .child(row().gap_2().flex_wrap().children(report.listings.iter().enumerate().map(|(i,l)|
                button(("open-archive-stock",i),format!("{}  {}",l.short_name_en,l.code),self.archive.stock==i)
                    .aria_label(format!("{} {}{}",l.short_name_en,l.code,if self.archive.stock==i{", selected"}else{""}))
                    .on_click(cx.listener(move|t,_,_,cx|{t.archive.choose(i);cx.notify();})))))
            .child(row().gap_2().flex_wrap().child(bold(format!("{} TWD",s.close.decimal)).text_size(px(26.)))
                .child(muted(format!("Published close / {} / XTAI:{}",s.date,stock.code))))
            .child(muted(format!("{} observed session{} in this archive. No live quote or values inferred between sessions.",stock.sessions.len(),if stock.sessions.len()==1{""}else{"s"})))
            .child(div().id("archive-price-plot").relative().h(px(120.)).w_full().flex_shrink_0().rounded(px(7.)).bg(rgb(0x12141a))
                .child(canvas(move|b,_,_|cell.set(Some(b)),move|b,_,w,cx|{let _=weak.update(cx,|t,_|{paint_archive(b,&t.archive,t.bar_style,w);});}).size_full())
                .on_mouse_down(gpui::MouseButton::Left,cx.listener(|t,e:&MouseDownEvent,_,cx|{
                    if let Some(b)=t.line_bounds.get(){t.archive.pick_x(f32::from(e.position.x-b.left()),f32::from(b.size.width));cx.notify();}
                })))
            .child(row().justify_between().child(muted(first.date.to_string())).child(muted(if range.len()>1{last.date.to_string()}else{String::new()})))
            .child(row().gap_2().flex_wrap().child(button("archive-earlier","Earlier session",false)
                    .when(self.archive.session==0,|e|e.opacity(0.45)).on_click(cx.listener(|t,_,_,cx|{t.archive.session=t.archive.session.saturating_sub(1);cx.notify();})))
                .child(button("archive-later","Later session",false).when(self.archive.session+1==stock.sessions.len(),|e|e.opacity(0.45)).on_click(cx.listener(|t,_,_,cx|{
                    if t.archive.selection().is_some_and(|(x,_)|t.archive.session+1<x.sessions.len()){t.archive.session+=1;cx.notify();}
                }))))
            .child(muted("Left / Right: sessions. Up / Down: stocks. Click a mark to inspect it."))
            .child(muted(format!("Open {}    High {}    Low {}    Close {} TWD",price(s.open.as_ref()),price(s.high.as_ref()),price(s.low.as_ref()),s.close.decimal)))
            .child(muted(format!("{} shares    {} transactions",display_amount(s.shares),display_amount(s.transactions))))
            .child(muted(format!("{} / venue FIGI {} / venue identity checked {}",stock.name,stock.figi,stock.reference_checked_at)))
            .child(muted(format!("Original edition retrieved {}. No provider request on open.",s.retrieved_at)))
            .child(row().gap_2().flex_wrap().child(button("archive-source","Exchange edition",false).on_click(cx.listener(move|_,_,_,cx|cx.open_url(edition))))
                .child(button("archive-license","Data license",false).on_click(cx.listener(|_,_,_,cx|cx.open_url(candel_feed::TWSE_LICENSE_URL))))
                .child(button("archive-figi","Venue reference",false).on_click(cx.listener(|_,_,_,cx|cx.open_url(candel_feed::OPENFIGI_REFERENCE_URL)))))
            .child(muted(report.attribution.clone())).child(muted(report.reference_attribution.clone()))
            .child(row().gap_2().flex_wrap().child(button("archive-search","Find another listing",false)
                .on_click(cx.listener(|t,_,w,cx|t.show_search(w,cx))))
                .child(button("archive-import","Open price CSV",false).on_click(cx.listener(|t,_,_,cx|t.import(cx)))))
    }
}
