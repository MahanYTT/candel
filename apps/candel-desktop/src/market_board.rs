// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Local read-only browser for the bundled exchange publication. Its records
//! must not be used to construct watchlist, commercial, broker or quote IDs.
use super::{
    view::{bold, button, col, input, muted, row},
    *,
};
use candel_feed::twse_archive::{
    board::{parse_twse_board, BoardRow, TwseBoard},
    ARCHIVE_CSV,
};
use gpui::{Div, Stateful};
const FILE: &[u8] = include_bytes!("../../candel-site/open-data/twse-daily-report.json");
const PAGE: usize = 12;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Reported,
    Missing,
}
pub(super) struct Board {
    pub(super) active: bool,
    pub(super) tpex: bool,
    pub(super) query: Entity<TextInput>,
    report: Option<Result<TwseBoard, String>>,
    matches: Vec<usize>,
    selected: usize,
    filter: Filter,
    applied: String,
}
fn edition(tpex: bool, twse: Option<&Result<TwseBoard, String>>) -> Option<&TwseBoard> {
    if tpex {
        candel_feed::tpex_publication()
    } else {
        twse?.as_ref().ok()
    }
}
impl Board {
    pub fn new(cx: &mut Context<Terminal>) -> Self {
        Self {
            active: false,
            tpex: false,
            query: cx.new(|cx| TextInput::new("Published code or security name", cx)),
            report: None,
            matches: Vec::new(),
            selected: 0,
            filter: Filter::All,
            applied: String::new(),
        }
    }
    fn load(&mut self) {
        if self.report.is_none() {
            self.report = Some(
                parse_twse_board(
                    FILE,
                    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp(),
                )
                .map_err(|_| "The daily exchange file could not be verified.".to_owned()),
            );
        }
    }
    fn apply(&mut self, query: &str) {
        self.applied = query.trim().to_owned();
        let q = self.applied.to_lowercase();
        self.matches.clear();
        self.selected = 0;
        let Some(r) = edition(self.tpex, self.report.as_ref()) else {
            return;
        };
        if q.len() > 256 {
            return;
        }
        for (i, row) in r.rows.iter().enumerate() {
            if (self.filter == Filter::Missing && row.close.is_some())
                || (self.filter == Filter::Reported && row.close.is_none())
            {
                continue;
            }
            if q.is_empty()
                || row.code.to_lowercase().contains(&q)
                || row.name.to_lowercase().contains(&q)
            {
                if row.code == self.applied {
                    self.selected = self.matches.len();
                }
                self.matches.push(i);
            }
        }
    }
    fn range(&self) -> std::ops::Range<usize> {
        let start = self.selected / PAGE * PAGE;
        start..(start + PAGE).min(self.matches.len())
    }
    fn current(&self) -> Option<&BoardRow> {
        let i = self.matches.get(self.selected)?;
        edition(self.tpex, self.report.as_ref())?.rows.get(*i)
    }
    fn page(&mut self, older: bool) {
        if self.matches.is_empty() {
            return;
        }
        let end = (self.matches.len() - 1) / PAGE;
        let current = self.selected / PAGE;
        self.selected = if older {
            (current + 1).min(end)
        } else {
            current.saturating_sub(1)
        } * PAGE;
    }
    pub(super) fn nav(&mut self, key: &str) {
        if key == "t" {
            self.tpex = !self.tpex;
            self.filter = Filter::All;
            self.apply(&self.applied.clone());
            return;
        }
        if key == "f" {
            self.filter = match self.filter {
                Filter::All => Filter::Reported,
                Filter::Reported => Filter::Missing,
                Filter::Missing => Filter::All,
            };
            let query = self.applied.clone();
            self.apply(&query);
            return;
        }
        if self.matches.is_empty() {
            return;
        }
        let last = self.matches.len() - 1;
        match key {
            "up" => self.selected = self.selected.saturating_sub(1),
            "down" => self.selected = (self.selected + 1).min(last),
            "home" => self.selected = 0,
            "end" => self.selected = last,
            "pageup" => self.page(false),
            "pagedown" => self.page(true),
            _ => {}
        }
    }
}
fn value(x: &Option<String>) -> &str {
    x.as_deref().unwrap_or("Not reported")
}
impl Terminal {
    pub(super) fn board_selected(&self) -> bool {
        self.board.active
            && self.chart.is_none()
            && self.price_history.is_none()
            && self.listing.is_none()
            && self.local_path.is_none()
    }
    pub(super) fn open_board(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_dated_board(false, w, cx)
    }
    pub(super) fn open_dated_board(&mut self, tpex: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.return_archive(cx);
        self.board.tpex = tpex;
        self.board.load();
        self.board.active = true;
        // Opening the exact dated publication is not a request for quotes.
        self.board.query.update(cx, |v, cx| v.reset(w, cx));
        self.board.filter = Filter::All;
        self.board.apply("");
        self.board.query.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    pub(super) fn filter_board(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let q = self.board.query.read(cx).content.to_string();
        self.board.apply(&q);
        self.root_focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn board_surface(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut panel = col()
            .id("official-board")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        bold(if self.board.tpex {
                            "Taipei Exchange (ROCO)"
                        } else {
                            "Taiwan Stock Exchange (XTAI)"
                        })
                        .text_size(px(17.)),
                    )
                    .child(
                        button(
                            "board-venue",
                            if self.board.tpex {
                                "Browse TWSE"
                            } else {
                                "Browse TPEx"
                            },
                            false,
                        )
                        .on_click(cx.listener(|t, _, w, cx| {
                            t.board.nav("t");
                            t.root_focus.focus(w, cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        button("board-back", "Back to stock archive", false).on_click(cx.listener(
                            |t, _, w, cx| {
                                t.return_archive(cx);
                                t.root_focus.focus(w, cx);
                            },
                        )),
                    ),
            );
        let Some(r) = edition(self.board.tpex, self.board.report.as_ref()) else {
            return panel.child(muted(
                "No verified daily report is available. No replacement data was requested.",
            ));
        };
        let (source, dataset, dataset_label) = if self.board.tpex {
            (
                candel_feed::TPEX_RESOURCE_URL,
                candel_feed::TPEX_DATASET_URL,
                "Dataset 11370",
            )
        } else {
            (ARCHIVE_CSV, candel_feed::TWSE_DATASET_URL, "Dataset 11549")
        };
        if self.board.tpex {
            panel=panel.child(muted("Four-digit codes starting 1 to 9, not the entire TPEx market. This is a different exchange from TWSE."));
        }
        panel=panel.child(muted(format!("{} / {} published securities / {} reported closes / {} without a close",r.session_date,r.rows.len(),r.reported_closes,r.rows.len()-r.reported_closes)))
    .child(muted("Exchange publication only. Currency and security class are not supplied per row. These values are not live quotes."))
    .child(row().gap_2().child(input(&self.board.query,w,cx))
      .child(button("board-find","Find",false).on_click(cx.listener(|t,_,w,cx|t.filter_board(w,cx))))
      .child(button("board-clear","Clear",false).on_click(cx.listener(|t,_,w,cx|{t.board.query.update(cx,|x,cx|x.reset(w,cx));t.filter_board(w,cx);}))))
    .child(row().gap_1().flex_wrap().children([(Filter::All,"All"),(Filter::Reported,"With a close"),(Filter::Missing,"Without a close")].into_iter().enumerate()
      .map(|(i,(f,label))|button(("board-filter",i),label,self.board.filter==f).aria_label(format!("{label}{}",if self.board.filter==f{", selected"}else{""})).on_click(cx.listener(move|t,_,w,cx|{t.board.filter=f;t.filter_board(w,cx);})))));
        if let Some(s) = self.board.current() {
            panel = panel
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(bold(format!("{}   {}", s.code, s.name)))
                        .child(muted(format!("Published close: {}", value(&s.close)))),
                )
                .child(muted(format!(
                    "Open {}    High {}    Low {}",
                    value(&s.open),
                    value(&s.high),
                    value(&s.low)
                )))
                .child(muted(format!(
                    "Reported quantity {}    Transactions {}",
                    value(&s.quantity),
                    value(&s.transactions)
                )));
            let range = self.board.range();
            let page = self.board.selected / PAGE;
            let pages = self.board.matches.len().div_ceil(PAGE);
            panel =
                panel
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(muted(format!(
                                "Rows {} to {} of {} / page {} of {}",
                                range.start + 1,
                                range.end,
                                self.board.matches.len(),
                                page + 1,
                                pages
                            )))
                            .when(page > 0, |v| {
                                v.child(button("board-prev", "Previous", false).on_click(
                                    cx.listener(|t, _, _, cx| {
                                        t.board.page(false);
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(page + 1 < pages, |v| {
                                v.child(button("board-next", "Next", false).on_click(cx.listener(
                                    |t, _, _, cx| {
                                        t.board.page(true);
                                        cx.notify();
                                    },
                                )))
                            }),
                    )
                    .children(range.map(|i| {
                        let x = &r.rows[self.board.matches[i]];
                        button(
                            ("board-row", i),
                            format!("{}  {}  /  {}", x.code, x.name, value(&x.close)),
                            self.board.selected == i,
                        )
                        .justify_start()
                        .truncate()
                        .on_click(cx.listener(move |t, _, w, cx| {
                            t.board.selected = i;
                            t.root_focus.focus(w, cx);
                            cx.notify();
                        }))
                    }));
        } else {
            panel = panel.child(bold("No matching rows in this edition."));
        }
        panel.child(muted("Enter: apply search. Up / Down: rows. Page Up / Page Down: pages. F: cycle close filter. T: switch exchange. Ctrl+F: find. Esc: archive."))
   .child(muted(format!("Original edition retrieved {} / Original CSV SHA-256 {}",r.retrieved_at,r.source_sha256)))
   .child(row().gap_1().flex_wrap()
      .child(button("board-edition","Exchange CSV",false).on_click(cx.listener(move|_,_,_,cx|cx.open_url(source))))
      .child(button("board-dataset",dataset_label,false).on_click(cx.listener(move|_,_,_,cx|cx.open_url(dataset))))
      .child(button("board-license","Data license",false).on_click(cx.listener(|_,_,_,cx|cx.open_url(candel_feed::TWSE_LICENSE_URL)))))
   .child(muted(r.attribution.clone()))
    }
}
#[cfg(feature = "native-qa")]
pub(super) fn qa(handle: gpui::WindowHandle<Terminal>, cx: &mut gpui::AsyncApp) {
    use crate::qa::{capture, key};
    use gpui::EntityInputHandler;
    key(handle, cx, "ctrl-shift-b");
    let (n, missing) = handle
        .update(cx, |app, w, cx| {
            assert!(
                app.board_selected() && app.board.query.read(cx).focus_handle(cx).is_focused(w)
            );
            assert!(
                app.fetch.task.is_none() && app.directory.task.is_none() && app.listing.is_none()
            );
            let board = app.board.report.as_ref().unwrap().as_ref().unwrap();
            (
                board.rows.len(),
                board
                    .rows
                    .iter()
                    .find(|r| r.close.is_none())
                    .map(|r| r.code.clone()),
            )
        })
        .unwrap();
    key(handle, cx, "enter");
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..n.div_ceil(PAGE) {
        handle
            .update(cx, |app, _, _| {
                let b = &app.board;
                let source = b.report.as_ref().unwrap().as_ref().unwrap();
                assert_eq!(b.selected / PAGE, i);
                for at in b.range() {
                    let x = &source.rows[b.matches[at]];
                    assert!(seen.insert(x.code.clone()));
                }
            })
            .unwrap();
        if i + 1 < n.div_ceil(PAGE) {
            key(handle, cx, "pagedown");
        }
    }
    assert_eq!(seen.len(), n);
    for mode in [Filter::Reported, Filter::Missing, Filter::All] {
        key(handle, cx, "f");
        handle
            .update(cx, |app, _, _| {
                let b = &app.board;
                let source = b.report.as_ref().unwrap().as_ref().unwrap();
                assert!(b.filter == mode);
                let want = match mode {
                    Filter::Reported => source.reported_closes,
                    Filter::Missing => n - source.reported_closes,
                    Filter::All => n,
                };
                assert_eq!(b.matches.len(), want);
                assert!(b.matches.iter().all(|i| mode == Filter::All
                    || (mode == Filter::Reported) == source.rows[*i].close.is_some()));
            })
            .unwrap();
    }

    for code in std::iter::once("0050".to_owned()).chain(missing.clone()) {
        key(handle, cx, "ctrl-f");
        handle
            .update(cx, |app, w, cx| {
                assert!(app.board.query.read(cx).focus_handle(cx).is_focused(w));
                app.board.query.update(cx, |edit, cx| {
                    edit.reset(w, cx);
                    edit.replace_text_in_range(None, &code, w, cx);
                });
            })
            .unwrap();
        key(handle, cx, "enter");
        handle
            .update(cx, |app, _, _| {
                let x = app.board.current().unwrap();
                assert_eq!(x.code, code);
                if Some(&code) == missing.as_ref() {
                    assert!(x.close.is_none());
                }
                assert!(app.fetch.task.is_none() && app.listing.is_none());
            })
            .unwrap();
        capture(
            handle,
            cx,
            if Some(&code) == missing.as_ref() {
                "flow-board-unreported"
            } else {
                "flow-board-exact"
            },
        );
    }
    key(handle, cx, "t");
    handle
        .update(cx, |app, _, _| {
            assert!(app.board_selected() && app.board.tpex && app.board.matches.is_empty())
        })
        .unwrap();
    key(handle, cx, "ctrl-f");
    let (target, n) = handle
        .update(cx, |app, w, cx| {
            let report = candel_feed::tpex_publication().unwrap();
            let target = report
                .rows
                .iter()
                .find(|r| r.code == "6488")
                .unwrap_or(&report.rows[0]);
            app.board.query.update(cx, |q, cx| {
                q.reset(w, cx);
                q.replace_text_in_range(None, &target.code, w, cx);
            });
            (target.code.clone(), report.rows.len())
        })
        .unwrap();
    key(handle, cx, "enter");
    handle
        .update(cx, |app, _, _| {
            let selected = app.board.current().unwrap();
            assert_eq!(selected.code, target);
            assert_eq!(
                selected.close,
                candel_feed::tpex_published_row(&target).unwrap().close
            );
            assert!(app.fetch.task.is_none() && app.listing.is_none());
        })
        .unwrap();
    capture(handle, cx, "flow-tpex-exact");
    key(handle, cx, "ctrl-f");
    handle
        .update(cx, |app, w, cx| {
            app.board.query.update(cx, |q, cx| q.reset(w, cx))
        })
        .unwrap();
    key(handle, cx, "enter");
    handle
        .update(cx, |app, _, _| assert_eq!(app.board.matches.len(), n))
        .unwrap();
    key(handle, cx, "end");
    handle
        .update(cx, |app, _, _| assert_eq!(app.board.selected, n - 1))
        .unwrap();
    key(handle, cx, "t");
    handle
        .update(cx, |app, _, _| {
            assert!(!app.board.tpex && app.board_selected())
        })
        .unwrap();
    key(handle, cx, "escape");
    assert!(handle
        .update(cx, |app, _, _| app.archive_selected()
            && !app.board_selected())
        .unwrap());
}
