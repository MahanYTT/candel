// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
use super::*;
use crate::{
    chart::price,
    plot::{DOWN, UP},
};
use crate::{
    chart::{Anchor, Guide},
    desk::{Drag, Drawer, Panel},
    glyphs::glyph,
};
use gpui::{
    canvas, div, rgb, ClipboardItem, Div, ElementId, FontWeight, KeyDownEvent, SharedString,
    Stateful,
};
use gpui::{rgba, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, WindowControlArea};
use std::time::Duration;

fn indicator_state(c: &Chart, index: usize, on: bool, values: &[Option<f64>; 4]) -> &'static str {
    if index == 2 && !c.allows_session_vwap() {
        return "Intraday only";
    }
    if !on {
        return "Off";
    }
    match index {
        0 if values[0].is_none() => "Needs 20 closes",
        1 if values[1].is_none() => "Needs 50 closes",
        2 if values[2].is_none() => "No session volume",
        4 if values[3].is_none() => "Needs 15 closes",
        5 if c.visible().iter().all(|bar| bar.volume.0 == 0) => "No visible volume",
        _ => "On",
    }
}
const ACCENT: u32 = 0xb4c5ff;
const BG: u32 = 0x0b0c10;
const PANEL: u32 = 0x0a0a0a;
const TILE: u32 = 0x1b1b1b;
const LINE: u32 = 0x1d1d1d;
const TEXT: u32 = 0xffffff;
const DIM: u32 = 0xbababa;
const ACTIVE: u32 = 0x282e3f;
pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(super) fn col() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
pub(super) fn muted(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(DIM))
        .child(label.into())
}
pub(super) fn bold(label: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(label.into())
}
fn keyboard_control(el: Stateful<Div>, label: impl Into<SharedString>) -> Stateful<Div> {
    el.role(gpui::Role::Button)
        .aria_label(label)
        .tab_index(0)
        .focus_visible(|s| s.border_2().border_color(rgb(ACCENT)))
}
pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let (bg, ink, hover) = if active {
        (ACTIVE, ACCENT, 0x343b53)
    } else {
        (TILE, TEXT, 0x303030)
    };
    button_palette(id, label, bg, ink, hover)
}
pub(super) fn primary(id: &'static str, label: &'static str) -> Stateful<Div> {
    button_palette(id, label, ACCENT, 0x0b101b, 0xc6d3ff)
}
// GPUI accepts exactly one hover style per element; composing a second hover
// on an already styled button panics the first time a debug build renders.
fn button_palette(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    bg: u32,
    ink: u32,
    hover: u32,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    keyboard_control(row().id(id), label.clone())
        .justify_center()
        .h(px(30.))
        .px(px(10.))
        .rounded(px(7.))
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .bg(rgb(bg))
        .text_color(rgb(ink))
        .hover(move |e| e.bg(rgb(hover)))
        .child(label)
}
pub(super) fn twelve_credit(id: impl Into<ElementId>, cx: &mut Context<Terminal>) -> Stateful<Div> {
    row()
        .id(id)
        .role(gpui::Role::Link)
        .tab_index(0)
        .aria_label("Source: Twelve Data; opens provider website")
        .cursor_pointer()
        .text_color(rgb(ACCENT))
        .text_size(px(11.))
        .px(px(2.))
        .rounded(px(3.))
        .focus_visible(|r| r.border_2().border_color(rgb(ACCENT)))
        .hover(|r| r.text_color(rgb(TEXT)))
        .child("Source: Twelve Data")
        .on_click(cx.listener(|_, _, _, cx| cx.open_url("https://twelvedata.com/")))
}
pub(super) fn input(entity: &Entity<TextInput>, window: &Window, cx: &App) -> Div {
    let focus = entity.read(cx).focus_handle(cx).is_focused(window);
    row()
        .flex_1()
        .min_w_0()
        .h(px(36.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if focus { 0x7d8cae } else { LINE }))
        .px(px(6.))
        .bg(rgb(BG))
        .child(entity.clone())
}

impl Terminal {
    pub(super) fn import_listing_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.results_open = true;
        self.directory.stop();
        self.matches.clear();
        self.match_rows.clear();
        self.active_match = None;
        self.match_page = 0;
        self.last_query.clear();
        self.search_warning = None;
        let inputs = paths.len();
        if inputs > 2 {
            self.search_note="Select one SEC JSON file, or one or both complementary NasdaqTrader TXT files. Your previous directory is unchanged.".into();
            cx.notify();
            return;
        }
        self.search_note = format!(
            "Reading {inputs} selected local listing file{}.",
            if inputs == 1 { "" } else { "s" }
        );
        let router = self.router.clone();
        let job = self.runtime.spawn(async move {
            router
                .load_listing_directories(&paths)
                .await
                .map_err(|e| e.to_string())
        });
        let id = self.directory.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move|entity,cx|{
            let result=job.await.unwrap_or_else(|_|Err("Directory import interrupted.".into()));
            let _=entity.update(cx,|this,cx|{
                if !this.directory.finish(id){return;}
                this.search_note=match result{
                    Ok(count)=>{this.imported_directory=true;this.file_browse_mode();this.invalidate_catalog(cx);format!("Imported {count} listing records from {inputs} file{} for this session. Search by company, ticker or venue.",if inputs==1{""}else{"s"})},
                    Err(err)=>format!("Directory import failed. Your previous directory is unchanged. {err}")
                };cx.notify();
            });
        }).detach();
    }
    fn find_reference_pricing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui::EntityInputHandler;
        let Some(hit) = self.listing.as_ref() else {
            return;
        };
        let ticker = hit.symbol.ticker.clone();
        self.show_search(w, cx);
        self.search.update(cx, |field, cx| {
            field.reset(w, cx);
            field.replace_text_in_range(None, &ticker, w, cx);
        });
        if self.imported_directory {
            self.clear_directory_file(cx);
        } else {
            self.lookup(ticker, cx);
        }
    }
    fn clear_directory_file(&mut self, cx: &mut Context<Self>) {
        self.directory.stop();
        self.matches.clear();
        self.match_rows.clear();
        self.search_warning = None;
        self.active_match = None;
        self.match_page = 0;
        self.last_query.clear();
        self.results_open = true;
        self.search_note = "Switching to online directories.".into();
        let router = self.router.clone();
        let job = self
            .runtime
            .spawn(async move { router.clear_local_directory().await });
        let id = self.directory.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let outcome = job.await;
            let _ = entity.update(cx, |this, cx| {
                if !this.directory.finish(id) {
                    return;
                }
                if outcome.is_ok() {
                    this.imported_directory = false;
                    this.file_browse_mode();
                    this.invalidate_catalog(cx);
                    this.search_note =
                        "Using online directories. Search by name, ticker or EXCHANGE:TICKER."
                            .into();
                    let query = this.search.read(cx).content.trim().to_owned();
                    if !query.is_empty() {
                        this.lookup(query, cx);
                    }
                } else {
                    this.search_note = "Could not switch directories. Try again.".into();
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn open_directory_file(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "native-qa")]
        if let Some(path) = self.qa_files.as_ref().map(|f| f.sec.clone()) {
            self.import_listing_paths(vec![path], cx);
            return;
        }
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open one SEC JSON or one/both NasdaqTrader TXT files".into()),
        });
        cx.spawn(async move |entity, cx| match response.await {
            Ok(Ok(Some(paths))) => {
                let _ = entity.update(cx, |this, cx| this.import_listing_paths(paths, cx));
            }
            Ok(Ok(None)) => {}
            _ => {
                let _ = entity.update(cx, |s, cx| {
                    s.directory.stop();
                    s.matches.clear();
                    s.match_rows.clear();
                    s.search_warning = None;
                    s.results_open = true;
                    s.search_note = "The directory file picker could not open.".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }
    pub(super) fn dismiss_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.directory.stop();
        self.matches.clear();
        self.results_open = false;
        self.active_match = None;
        self.root_focus.focus(w, cx);
        cx.notify();
    }
    fn pick_result(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.results_open
            || self.search.read(cx).marked_range.is_some()
            || self.search.read(cx).content.trim() != self.last_query
        {
            return;
        }
        if let Some(hit) = self
            .match_rows
            .get(index)
            .and_then(|row| self.matches.get(*row))
            .cloned()
        {
            self.dismiss_search(w, cx);
            self.open_listing(hit, cx);
        }
    }
    fn select_result(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.matches.len() {
            self.match_page = index / SEARCH_PAGE;
            self.active_match = Some(index);
            self.results_scroll.scroll_to_item(index % SEARCH_PAGE);
            cx.notify();
        }
    }
    fn results(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let bounds = page_bounds(self.matches.len(), self.match_page);
        let start = bounds.start;
        let end = bounds.end;
        col()
            .id("instrument-dialog")
            .track_focus(&self.modal_focus)
            .role(gpui::Role::Dialog)
            .aria_label("Find an instrument")
            .child(row().gap_2().child(input(&self.search, w, cx)).child(
                primary("lookup", "Search").on_click(cx.listener(|this, _, _, cx| {
                    this.lookup(this.search.read(cx).content.to_string(), cx)
                })),
            ))
            .h_full()
            .p_4()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(bold("Instruments").text_size(px(19.)))
                    .child(
                        button("close-results", "Close", false)
                            .on_click(cx.listener(|this, _, w, cx| this.dismiss_search(w, cx))),
                    ),
            )
            .child(
                muted(self.search_note.clone())
                    .id("search-status")
                    .role(gpui::Role::Status)
                    .aria_label(self.search_note.clone()),
            )
            .when(
                self.match_rows
                    .iter()
                    .skip(start)
                    .take(end - start)
                    .filter_map(|i| self.matches.get(*i))
                    .any(|h| {
                        h.reference_provider == Some(candel_feed::ReferenceProvider::TwelveData)
                    }),
                |e| e.child(twelve_credit("search-data-credit", cx)),
            )
            .when_some(self.search_warning.clone(), |e, note| {
                e.child(muted(note).text_color(rgb(0xffcb96)))
            })
            .child(
                col()
                    .id("results")
                    .track_scroll(&self.results_scroll)
                    .overflow_y_scroll()
                    .flex_1()
                    .gap_1()
                    .children(
                        self.match_rows
                            .get(bounds)
                            .unwrap_or_default()
                            .iter()
                            .enumerate()
                            .filter_map(|(offset, &original)| {
                                let i = start + offset;
                                let hit = self.matches.get(original)?;
                                let expected = hit.clone();
                                let generation = self.directory.generation;
                                Some(
                                    col()
                                        .id(format!(
                                            "listing:{generation}:{original}:{}:{}",
                                            hit.symbol,
                                            hit.currency.as_deref().unwrap_or("")
                                        ))
                                        .role(gpui::Role::Button)
                                        .aria_label(format!(
                                            "Open {}, {}, {}, {}",
                                            hit.symbol,
                                            hit.name,
                                            hit.exchange_name,
                                            hit.currency
                                                .as_deref()
                                                .unwrap_or("currency unspecified")
                                        ))
                                        .flex_shrink_0()
                                        .rounded(px(7.))
                                        .cursor_pointer()
                                        .p_3()
                                        .gap_1()
                                        .bg(rgb(if self.active_match == Some(i) {
                                            ACTIVE
                                        } else {
                                            PANEL
                                        }))
                                        .hover(|e| e.bg(rgb(TILE)))
                                        .child(
                                            row()
                                                .gap_3()
                                                .child(
                                                    bold(hit.symbol.to_string())
                                                        .text_color(rgb(ACCENT))
                                                        .truncate(),
                                                )
                                                .child(muted(hit.class_caption()).truncate())
                                                .child(
                                                    muted(hit.currency.clone().unwrap_or_else(
                                                        || "Currency not supplied".into(),
                                                    ))
                                                    .truncate(),
                                                ),
                                        )
                                        .child(div().child(if hit.name.is_empty() {
                                            "Name not supplied".to_owned()
                                        } else {
                                            hit.name.clone()
                                        }))
                                        .child(muted(format!(
                                            "{} · {}",
                                            hit.exchange_name, hit.source
                                        )))
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            if this.directory.generation == generation
                                                && this
                                                    .match_rows
                                                    .get(i)
                                                    .and_then(|row| this.matches.get(*row))
                                                    == Some(&expected)
                                            {
                                                this.pick_result(i, w, cx);
                                            }
                                        })),
                                )
                            }),
                    ),
            )
            .when(!self.matches.is_empty(), |e| {
                e.child(
                    row()
                        .gap_2()
                        .justify_between()
                        .child(
                            button(
                                "result-order",
                                format!("Sort: {}", self.match_order.label()),
                                false,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.match_order = s.match_order.next();
                                s.match_rows = s.match_order.indices(&s.matches);
                                s.match_page = 0;
                                s.active_match = None;
                                s.results_scroll.set_offset(Default::default());
                                cx.notify();
                            })),
                        )
                        .child(muted(format!(
                            "{}–{} of {} listings",
                            start + 1,
                            end,
                            self.matches.len()
                        )))
                        .child(
                            row()
                                .gap_1()
                                .when(start > 0, |e| {
                                    e.child(
                                        button("previous-listings", "Previous", false).on_click(
                                            cx.listener(move |s, _, _, cx| {
                                                s.select_result(
                                                    start.saturating_sub(SEARCH_PAGE),
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                })
                                .when(end < self.matches.len(), |e| {
                                    e.child(button("next-listings", "Next", false).on_click(
                                        cx.listener(move |s, _, _, cx| s.select_result(end, cx)),
                                    ))
                                }),
                        ),
                )
            })
            .child(
                row()
                    .gap_2()
                    .child(
                        button("sec-file", "Import listing files", false)
                            .when(!self.imported_directory, |e| {
                                e.track_focus(&self.modal_last)
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.open_directory_file(cx))),
                    )
                    .when(self.imported_directory, |e| {
                        e.child(
                            button("use-online-directory", "Use online directories", false)
                                .track_focus(&self.modal_last)
                                .on_click(cx.listener(|s, _, _, cx| s.clear_directory_file(cx))),
                        )
                    })
                    .when(!self.imported_directory, |e| {
                        e.child(muted("Listing metadata only. Price history is separate."))
                    }),
            )
    }
    fn welcome(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let loading = self.fetch.task.is_some();
        let problem = !self.data_error.is_empty();
        let reference_only = self
            .listing
            .as_ref()
            .is_some_and(|h| !Self::history_allowed(h));
        let pinned = self.listing.as_ref().is_some_and(|h| {
            self.watch
                .iter()
                .any(|w| crate::watchlist::same_listing(w, h))
        });
        let title = if loading {
            "Loading history…"
        } else if reference_only {
            "Directory record"
        } else if problem {
            "History unavailable"
        } else {
            "Open a chart"
        };
        let detail = if loading {
            "Checking the selected instrument and returned bars.".to_owned()
        } else if problem {
            self.data_error.clone()
        } else {
            "Search by company, ticker or exchange. Choose the exact listing before loading price history.".into()
        };
        col().id("welcome").flex_1().overflow_y_scroll().items_center().p_4().child(div().flex_1())
        .child(col().max_w(px(550.)).w_full().gap_4().flex_shrink_0()
            .when_some(self.listing.as_ref(),|e,item|e.child(bold(format!("{}   {}",item.symbol,item.name)).text_color(rgb(ACCENT))))
            .child(bold(title).text_size(px(27.)).line_height(px(34.)))
            .child(div().text_color(rgb(if problem{0xffb594}else{DIM})).line_height(px(21.)).child(detail))
            .when(!loading,|e|e.child(row().gap_2().flex_wrap()
                .when(problem && !reference_only && self.listing.is_some() && self.timeframe!=Timeframe::Days(1),|e|e.child(button("daily","Daily",true).on_click(cx.listener(|this,_,_,cx|this.load(Timeframe::Days(1),cx)))))
                .when(problem&&!reference_only&&(self.listing.is_some()||self.local_path.is_some()),|e|e.child(primary("retry","Retry").on_click(cx.listener(|this,_,_,cx|this.load(this.timeframe,cx)))))
                .when(reference_only,|e|e.child(button("verify-listed-ticker","Find priced listing",true).on_click(cx.listener(|s,_,w,cx|s.find_reference_pricing(w,cx)))))
                .child(primary("focus-search","Find listing").on_click(cx.listener(|this,_,w,cx|this.show_search(w,cx))))
                .when(!problem,|e|e.child(button("coinbase","Load Coinbase BTC-USD",false).on_click(cx.listener(|this,_,w,cx|{
                    use gpui::EntityInputHandler;
                    let pair="COINBASE:BTC-USD";
                    this.show_search(w,cx);
                    this.search.update(cx,|field,cx|{field.reset(w,cx);field.replace_text_in_range(None,pair,w,cx);});
                    this.lookup_request(pair.to_string(),Some(Symbol::new("COINBASE","BTC-USD")),cx);
                }))))
                .child(button("csv","Open price CSV",false).on_click(cx.listener(|this,_,_,cx|this.import(cx))))
                .when(self.listing.is_some(),|e|e.child(button("pin-unloaded",if pinned{"Watching"}else{"+ Watch"},pinned).on_click(cx.listener(|this,_,_,cx|{this.watch_toggle(cx);cx.notify();}))))))
            .when(loading,|e|e.child(button("stop-load","Cancel",false).on_click(cx.listener(|this,_,_,cx|{this.cancel_history();cx.notify();}))))
            .when(!loading,|e|e.child(col().pt_4().border_t_1().border_color(rgb(LINE)).gap_2()
                .child(bold("Data sources"))
                .child(muted("Search does not require price access. Twelve Data history and quotes require a key with venue coverage. Eligible Taiwan listings also offer an official published close without a key. Crypto history comes from the selected exchange."))
                .child(button("welcome-market-access","Market data access",false).on_click(cx.listener(|s,_,w,cx|s.open_market_access(w,cx))))
                .when(self.equity_listing().is_some(),|e|e.child(button("open-quote-details","View quote sources",false).on_click(cx.listener(|s,_,w,cx|s.presentation(Panel::Details,w,cx)))))
                .child(muted("Offline price CSV: include Date or an exact timestamp and Open, High, Low, Close. Volume is optional; missing quantities stay unknown."))))
        ).child(div().flex_1())
    }
    fn assistant(&self, w: &Window, cx: &mut Context<Self>, width: f32) -> Div {
        let busy = self.busy();
        let model = self
            .model
            .clone()
            .unwrap_or_else(|| "Chart commands".into());
        col()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .child(
                row()
                    .px_3()
                    .h(px(54.))
                    .flex_shrink_0()
                    .gap_2()
                    .justify_between()
                    .child(
                        col()
                            .child(
                                row()
                                    .gap_1()
                                    .text_color(rgb(ACCENT))
                                    .child(glyph("inlineAiToggleBtn", 14.).text_color(rgb(ACCENT)))
                                    .child(bold("Copilot")),
                            )
                            .child(muted(model).truncate()),
                    )
                    .child(
                        button(
                            "model",
                            if self.setup { "Done" } else { "Model" },
                            self.setup,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.setup = !this.setup;
                            cx.notify();
                        })),
                    ),
            )
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .when(self.setup, |e| e.child(self.setup_body(cx)))
            .when(!self.setup, |e| e.child(self.timeline(cx)))
            .child(
                col()
                    .p_3()
                    .gap_2()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(
                        row()
                            .gap_1()
                            .child(input(&self.composer, w, cx))
                            .when(busy, |e| {
                                e.child(button("stop", "Stop", true).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.cancel();
                                        cx.notify();
                                    },
                                )))
                            })
                            .when(!busy, |e| {
                                e.child(
                                    primary("send", "Send")
                                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                                )
                            }),
                    )
                    .child(
                        row()
                            .justify_between()
                            .child(
                                button(
                                    "motion",
                                    if self.reduced {
                                        "Motion off"
                                    } else {
                                        "Motion on"
                                    },
                                    !self.reduced,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.set_appearance(
                                            appearance::Setting::Motion(!this.reduced),
                                            cx,
                                        );
                                    },
                                )),
                            )
                            .child(button("clear", "New chat", false).on_click(cx.listener(
                                |this, _, w, cx| {
                                    this.cancel();
                                    this.turns.clear();
                                    this.composer.update(cx, |i, cx| i.reset(w, cx));
                                    cx.notify();
                                },
                            ))),
                    ),
            )
    }
    fn setup_body(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        col().id("models").flex_1().overflow_y_scroll().gap_3().p_4()
            .child(bold("Ollama on this computer"))
            .child(muted("Candel connects only to Ollama on this computer (127.0.0.1:11434). It checks that your selected model has local weights before sending your message, recent chat and chart summary. Remote-backed models are not used. Trust the service running on your computer."))
            .child(button("find-models","Find installed models",true).on_click(cx.listener(|this,_,_,cx|this.discover(cx))))
            .child(muted(self.model_note.clone()))
            .child(button("disconnect","Chart commands only",self.model.is_none()).on_click(cx.listener(|this,_,_,cx|{
                this.invalidate();this.model=None;this.setup=false;cx.notify();
            })))
            .children(self.models.iter().enumerate().map(|(i,m)|{
                let name=m.clone();
                button(("model",i),m.clone(),self.model.as_ref()==Some(m)).overflow_hidden()
                    .on_click(cx.listener(move|this,_,_,cx|{this.invalidate();this.model=Some(name.clone());this.setup=false;cx.notify();}))
            }))
    }
    fn timeline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        col().id("turns").track_scroll(&self.scroll).flex_1().overflow_y_scroll().p_3().gap_4()
        .when(self.turns.is_empty()&&self.archive_selected()&&!self.setup,|e|e.child(col().gap_3().flex_shrink_0().pt_3()
            .child(bold("Explore the archive").text_size(px(17.)))
            .child(muted("Select a dated session to inspect the published prices. Open a market listing or your own price file to use chart tools and Copilot."))
            .child(button("copilot-archive-file","Open price CSV",false).on_click(cx.listener(|s,_,_,cx|s.import(cx))))
            .child(button("copilot-archive-find","Find a listing",false).on_click(cx.listener(|s,_,w,cx|s.show_search(w,cx))))))
          .when(self.turns.is_empty()&&self.board_selected()&&!self.setup,|e|e.child(col().gap_3()
                .child(bold("Read the publication"))
                .child(muted("Search the exact exchange code or name. A missing close stays missing, and a board entry alone does not establish a trading currency or access to vendor prices."))))
          .when(self.turns.is_empty()&&self.chart.is_none()&&self.price_history.is_none()&&!self.archive_selected()&&!self.board_selected()&&!self.setup,|e|e.child(col().gap_3().flex_shrink_0().pt_3()
            .child(bold("A workspace for your chart").text_size(px(17.)))
            .child(muted("Open a listing or a price CSV. Copilot can summarize reported observations and, on complete OHLCV, mark price levels and draw moving averages."))
            .child(button("copilot-open","Open price CSV",false).on_click(cx.listener(|s,_,_,cx|s.import(cx))))
            .child(button("copilot-find","Find a listing",false).on_click(cx.listener(|s,_,w,cx|s.show_search(w,cx))))))
        .when(self.turns.is_empty()&&self.price_history.is_some(),|e|e.child(col().gap_2().child(bold("Reported prices")).child(muted("Price history is available; complete reported volume is not.")).child(button("summarize-price-only","Summarize reported prices",false).on_click(cx.listener(|s,_,_,cx|s.draw(Action::Summary,cx))))))
        .when(self.turns.is_empty()&&self.chart.is_some(),|e|e.child(col().gap_3().flex_shrink_0().pt_3()
            .child(bold("Work with this chart").text_size(px(17.)))
            .child(muted("Draw levels and indicators from actual bars. Press Esc to stop a drawing."))
            .children([("Mark high and low",Action::Range),("Trace EMA 20",Action::Ema(20)),("Summarize this view",Action::Summary)].into_iter().enumerate().map(|(i,(label,action))|
                button(("suggestion",i),label,false).justify_start().on_click(cx.listener(move|this,_,_,cx|this.draw(action,cx)))))
            .when(self.model.is_none(),|e|e.child(button("set-model","Connect local chat",true).on_click(cx.listener(|this,_,_,cx|this.discover(cx)))))))
        .children(self.turns.iter().enumerate().map(|(i,t)|{
            let last=i+1==self.turns.len();
            let text=if t.twelve_chart_data{format!("{}\n\nChart data: Twelve Data (https://twelvedata.com/)",t.answer)}else{t.answer.clone()};let amount=if last&&!self.reduced{self.desk.floating.as_ref().map(|(_,start)|1.-(1.-(start.elapsed().as_secs_f32()/0.16).clamp(0.,1.)).powi(3)).unwrap_or(1.)}else{1.};
            col().gap_2().flex_shrink_0().text_size(px(12.5)).opacity(amount).pt(px(4.*(1.-amount)))
                .child(div().ml_5().p(px(11.)).rounded(px(12.)).bg(rgb(0x1e222b)).border_1().border_color(rgb(0x343947)).line_height(px(18.)).child(t.prompt.clone()))
                .child(row().gap_2()
                    .child(div().size(px(6.)).rounded_full().bg(rgb(if t.error{DOWN}else{UP})))
                    .child(muted(t.status.clone()).flex_1())
                    .when(!t.answer.is_empty(),|e|e.child(button(("copy",i),"Copy",false).h(px(23.))
                        .on_click(cx.listener(move|_,_,_,cx|cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))))))
                .when(!t.answer.is_empty(),|e|e.child(div().line_height(px(18.)).bg(rgb(0x141414)).p(px(11.)).border_1().border_color(rgb(LINE)).rounded(px(12.)).child(t.answer.clone())))
                .when(t.twelve_chart_data&&!t.answer.is_empty(),|e|e.child(twelve_credit(("assistant-data-credit",i),cx)))
                .when_some(t.offer.filter(|_|last && t.context==self.context && !self.busy()),|e,action|
                    e.child(button(("approve",i),format!("Draw: {}",action.label()),true).on_click(cx.listener(move|this,_,_,cx|{
                        if this.turns.last().is_some_and(|t|t.context==this.context && t.offer==Some(action)){
                            this.draw(action,cx);
                        }
                    }))))
        }))
    }

    pub(super) fn show_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel();
        if self.desk.drag.is_some() || self.desk.tool.is_some() {
            self.tool(None);
        }
        self.directory.stop();
        self.active_match = None;
        self.desk.playing = false;
        self.results_open = true;
        self.last_query.clear();
        self.match_page = 0;
        self.match_rows.clear();
        self.search_warning = None;
        self.results_scroll.set_offset(Default::default());
        self.search_note = "Search by company, ticker or EXCHANGE:TICKER. Use Up/Down to choose, then Enter to open.".into();
        self.matches.clear();
        self.search.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    pub(super) fn presentation(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        self.desk.show_right = true;
        self.desk.panel = panel;
        if w.viewport_size().width < px(1190.) {
            self.chat_open = false;
        }
        // Switching away from a focused row unmounts that focus handle. Start
        // the next panel at an actually available action, never an old row.
        let primary =
            if panel == Panel::Details && !self.chart.as_ref().is_some_and(Chart::replay_limited) {
                self.equity_listing().map(|h| {
                    if h.market_provider_id() == Some("twelve") {
                        &self.market_ui.quote_focus
                    } else {
                        &self.market_ui.twse_focus
                    }
                })
            } else {
                None
            };
        primary.unwrap_or(&self.root_focus).focus(w, cx);
        cx.notify();
    }
    fn toggle_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.chat_open = !self.chat_open;
        if self.chat_open {
            self.composer.read(cx).focus_handle(cx).focus(w, cx);
        } else {
            self.root_focus.focus(w, cx);
        }
        cx.notify();
    }
    fn keys(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if event.is_held {
            return;
        }
        let key = event.keystroke.key.as_str();
        let m = &event.keystroke.modifiers;
        let jump_focused = self.browse.jump.read(cx).focus_handle(cx).is_focused(w);
        let issuer_focused = self
            .browse
            .issuer_query
            .read(cx)
            .focus_handle(cx)
            .is_focused(w);
        let price_focused = self.price_jump.read(cx).focus_handle(cx).is_focused(w);
        let board_focused =
            self.board_selected() && self.board.query.read(cx).focus_handle(cx).is_focused(w);
        let typing = board_focused
            || price_focused
            || self.composer.read(cx).focus_handle(cx).is_focused(w)
            || self.search.read(cx).focus_handle(cx).is_focused(w)
            || jump_focused
            || issuer_focused;
        if key == "tab" && !m.control && !m.platform && !m.alt {
            // Search and credentials occlude the rest of the desk. Keyboard
            // focus must stay in the same modal just like pointer input.
            if m.shift {
                w.focus_prev(cx);
            } else {
                w.focus_next(cx);
            }
            if (self.market_ui.access_open || self.results_open)
                && !self.modal_focus.contains_focused(w, cx)
            {
                if m.shift {
                    self.modal_last.focus(w, cx);
                } else if self.market_ui.access_open {
                    self.market_ui
                        .key_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(w, cx);
                } else {
                    self.search.read(cx).focus_handle(cx).focus(w, cx);
                }
            }
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.market_ui.access_open {
            if self.market_ui.key_input.read(cx).marked_range.is_none() {
                if key == "escape" {
                    self.close_market_access(w, cx);
                    cx.stop_propagation();
                } else if key == "enter"
                    && self
                        .market_ui
                        .key_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(w)
                {
                    self.save_market_key(w, cx);
                    cx.stop_propagation();
                }
            }
            // Never run background chart/search shortcuts while editing a credential.
            return;
        }
        // Let the system input method handle its own candidate choices and Escape.
        if (self.search.read(cx).focus_handle(cx).is_focused(w)
            && self.search.read(cx).marked_range.is_some())
            || (self.composer.read(cx).focus_handle(cx).is_focused(w)
                && self.composer.read(cx).marked_range.is_some())
            || (issuer_focused && self.browse.issuer_query.read(cx).marked_range.is_some())
            || (jump_focused && self.browse.jump.read(cx).marked_range.is_some())
            || (price_focused && self.price_jump.read(cx).marked_range.is_some())
            || (board_focused && self.board.query.read(cx).marked_range.is_some())
        {
            return;
        }
        if self.results_open
            && (m.control || m.platform)
            && !matches!(key, "k" | "o" | "a" | "c" | "v" | "x")
        {
            return;
        }
        if key == "escape" {
            if self.results_open {
                self.dismiss_search(w, cx);
            } else if self.board_selected() && self.desk.drawer.is_none() {
                self.return_archive(cx);
            } else if self.export_ui.dismiss() {
                // No prepared CSV or optional source note is saved on Escape.
            } else if self.layout_ui.dismiss() {
                // The preview was dismissed without replacing drawings.
            } else if self.setup {
                self.model_lookup.stop();
                self.setup = false;
            } else if self.busy() {
                self.cancel();
            } else if self.fetch.task.is_some() {
                self.cancel_history();
            } else if self.market_ui.cancel_quote() || self.cancel_catalog() {
                // Both helpers cancel only a pending request, with scoped status.
            } else if self.desk.tool.is_some() || self.desk.drag.is_some() {
                self.tool(None);
                self.desk.message = None;
            } else {
                self.desk.drawer = None;
                self.desk.playing = false;
            }
            self.root_focus.focus(w, cx);
        } else if m.control || m.platform {
            match key {
                "k" => self.show_search(w, cx),
                "b" if m.shift && !self.results_open && !typing => self.open_board(w, cx),
                "f" if self.board_selected() && !self.results_open => {
                    self.board.query.read(cx).focus_handle(cx).focus(w, cx)
                }
                "m" if m.shift => self.open_market_access(w, cx),
                "j" => self.toggle_chat(w, cx),
                "o" if m.shift && !self.results_open && !typing => self.choose_layout(false, w, cx),
                "s" if !self.results_open && !typing => self.choose_layout(true, w, cx),
                "e" if m.shift && !self.results_open && !typing => {
                    self.prepare_export(observation_export::Scope::View, cx)
                }
                "enter"
                    if !self.results_open
                        && !typing
                        && self.desk.drawer == Some(Drawer::Data)
                        && self.export_ui.ready() =>
                {
                    self.save_export(
                        if m.shift {
                            observation_export::Output::Source
                        } else {
                            observation_export::Output::Csv
                        },
                        cx,
                    )
                }
                "enter" if !self.results_open && !typing && self.desk.panel == Panel::Objects => {
                    self.apply_layout(cx)
                }
                "o" if !m.shift => self.import(cx),
                "z" if !typing => {
                    self.edit_chart(if m.shift { Action::Redo } else { Action::Undo }, cx)
                }
                "y" if !typing => self.edit_chart(Action::Redo, cx),
                "," => {
                    self.chat_open = true;
                    self.setup = true;
                }
                _ => return,
            }
        } else if self.results_open && matches!(key, "up" | "down" | "pageup" | "pagedown") {
            if let Some(index) = next_search_match(self.matches.len(), self.active_match, key) {
                self.select_result(index, cx);
            }
            cx.stop_propagation();
        } else if issuer_focused
            && !self.results_open
            && key == "down"
            && self.browse.issuer_query.read(cx).marked_range.is_none()
        {
            self.focus_issuer_result(w, cx);
            cx.stop_propagation();
        } else if key == "enter" {
            if board_focused && !self.results_open {
                self.filter_board(w, cx);
            } else if price_focused && !self.results_open {
                if self.price_jump.read(cx).marked_range.is_none() {
                    self.jump_observation(cx);
                }
            } else if issuer_focused && !self.results_open {
                self.filter_taiwan_issuers(cx);
            } else if jump_focused && !self.results_open {
                self.jump_catalog_page(w, cx);
            } else if self.search.read(cx).focus_handle(cx).is_focused(w) {
                let query = self.search.read(cx).content.trim();
                if self.results_open && query == self.last_query && !self.matches.is_empty() {
                    let exact = self
                        .matches
                        .first()
                        .filter(|hit| {
                            self.matches.len() == 1
                                && (hit.symbol.ticker.eq_ignore_ascii_case(query)
                                    || format!("{}:{}", hit.symbol.exchange, hit.symbol.ticker)
                                        .eq_ignore_ascii_case(query))
                        })
                        .map(|_| 0);
                    if let Some(index) = self.active_match.or(exact) {
                        self.pick_result(index, w, cx);
                    } else {
                        self.select_result(0, cx);
                    }
                } else {
                    self.lookup(self.search.read(cx).content.to_string(), cx);
                }
            } else if self.composer.read(cx).focus_handle(cx).is_focused(w) {
                self.submit(w, cx);
            }
        } else if !typing && !self.results_open {
            match key {
                "m" if m.alt => self.set_appearance(appearance::Setting::Motion(!self.reduced), cx),
                "c" if m.alt => {
                    self.set_appearance(appearance::Setting::Candles(!self.bar_style), cx)
                }
                "left" if m.alt && m.shift => self.change_dock_width(-24, cx),
                "right" if m.alt && m.shift => self.change_dock_width(24, cx),
                "/" => self.presentation(Panel::Indicators, w, cx),
                "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "f" | "t"
                    if self.board_selected()
                        && self.desk.drawer.is_none()
                        && self.root_focus.is_focused(w)
                        && !m.alt
                        && !m.shift =>
                {
                    self.board.nav(key);
                    cx.stop_propagation();
                }
                "left" | "right" | "up" | "down" | "home" | "end"
                    if self.archive_selected()
                        && self.desk.drawer.is_none()
                        && self.root_focus.is_focused(w)
                        && !m.alt
                        && !m.shift =>
                {
                    self.archive.navigate(key);
                    cx.stop_propagation();
                }
                "left" | "right" | "home" | "end" | "pageup" | "pagedown"
                    if self.price_history.is_some() =>
                {
                    let p = self.price_history.as_mut().unwrap();
                    match key {
                        "left" => p.select(p.selected.saturating_sub(1)),
                        "right" => p.select(p.selected + 1),
                        "home" => p.select(0),
                        "end" => p.select(p.data.bars.len() - 1),
                        _ => p.previous_page(key == "pagedown"),
                    }
                }
                "left" if self.desk.drawer == Some(Drawer::Replay) => {
                    self.desk.playing = false;
                    self.replay_step(-1);
                }
                "right" if self.desk.drawer == Some(Drawer::Replay) => {
                    self.desk.playing = false;
                    self.replay_step(1);
                }
                "home" if self.desk.drawer == Some(Drawer::Replay) => self.replay_begin(),
                "end" if self.desk.drawer == Some(Drawer::Replay) => self.replay_latest(),
                "left" => self.scroll(-1, 1.),
                "right" => self.scroll(1, 1.),
                "d" if m.alt => self.presentation(Panel::Details, w, cx),
                "r" if m.alt => self.desk_action(Drawer::Replay),
                "t" if m.alt && m.shift => self.focus_taiwan_search(w, cx),
                "t" if m.alt => self.tool(Some(Guide::Trend)),
                "h" if m.alt => self.tool(Some(Guide::Horizontal)),
                "delete" if self.desk.objects.is_some() => {
                    self.edit_chart(Action::Remove(self.desk.objects.unwrap()), cx)
                }
                _ => return,
            }
        }
        cx.notify();
    }
    fn replay_seek(&mut self, end: usize) {
        self.invalidate();
        self.desk.recalc = false;
        self.desk.reset_tool();
        if let Some(c) = &mut self.chart {
            let span = c.replay_span.unwrap_or_else(|| c.count());
            c.replay_to(end, span);
        }
    }
    fn replay_begin(&mut self) {
        self.desk.playing = false;
        self.replay_seek(1);
    }
    fn replay_latest(&mut self) {
        self.desk.playing = false;
        if let Some(c) = &self.chart {
            self.replay_seek(c.series.candles.len());
        }
        if let Some(c) = &mut self.chart {
            c.replay_span = None;
        }
    }
    fn replay_step(&mut self, delta: isize) {
        let Some(c) = self.chart.as_ref() else { return };
        let end = c
            .end
            .saturating_add_signed(delta)
            .clamp(1, c.series.candles.len());
        if c.end != end {
            self.replay_seek(end);
        }
    }
    fn scroll(&mut self, step: isize, zoom: f32) {
        self.desk.playing = false;
        if let Some(chart) = &self.chart {
            let count = ((chart.replay_span.unwrap_or_else(|| chart.count()) as f32 * zoom).round()
                as usize)
                .clamp(5, 500);
            self.pan(step, count);
        }
    }
    fn tool(&mut self, t: Option<Guide>) {
        self.cancel();
        self.desk.reset_tool();
        self.desk.playing = false;
        if let Some(c) = &mut self.chart {
            c.clear_preview();
            if t.is_some() {
                c.settings.hidden = false;
            }
        }
        if let Some(tool) = t {
            if self.chart.is_none() {
                self.desk.notice("Open a market or CSV before drawing.");
                return;
            }
            self.desk
                .notice(format!("{} · choose a point on the chart", tool.label()));
        }
        self.desk.tool = t;
    }
    fn desk_action(&mut self, drawer: Drawer) {
        if self.desk.drawer != Some(drawer) {
            self.desk.drawer = Some(drawer);
        } else {
            self.desk.drawer = None;
        }
        self.desk.playing = false;
    }
    fn header(&self, w: &Window, cx: &mut Context<Self>, r: f32) -> Div {
        let width = f32::from(w.viewport_size().width);
        let full = width >= 1380.;
        let mid = width >= 1150.;
        let label = self
            .chart
            .as_ref()
            .map(|c| c.series.symbol.ticker.clone())
            .or_else(|| {
                self.price_history
                    .as_ref()
                    .map(|p| p.data.symbol.ticker.clone())
            })
            .or_else(|| self.listing.as_ref().map(|s| s.symbol.ticker.clone()))
            .or_else(|| {
                self.archive_selected()
                    .then(|| self.archive.selection().unwrap().0.code.clone())
            })
            .or_else(|| {
                self.board_selected().then(|| {
                    if self.board.tpex {
                        "TPEx board".into()
                    } else {
                        "TWSE board".into()
                    }
                })
            })
            .unwrap_or_else(|| "Search".into());
        let archive = self.archive_selected();
        let category = self
            .chart
            .as_ref()
            .map(|c| c.series.asset_class.badge())
            .or_else(|| {
                self.price_history
                    .as_ref()
                    .filter(|p| p.local_basis().is_some())
                    .map(|_| "CSV")
            })
            .or_else(|| archive.then_some("ARCHIVE"))
            .or_else(|| self.board_selected().then_some("REPORT"));
        let local = self.local_path.is_some();
        let source = self
            .listing
            .as_ref()
            .map(|h| h.symbol.clone())
            .or_else(|| local.then(|| Symbol::new("LOCAL", "CSV")));
        let choices = [
            Timeframe::Minutes(1),
            Timeframe::Minutes(5),
            Timeframe::Minutes(15),
            Timeframe::Minutes(30),
            Timeframe::Hours(1),
            Timeframe::Hours(4),
            Timeframe::Days(1),
            Timeframe::Weeks(1),
        ];
        island(r, PANEL)
            .h(px(44.))
            .flex_shrink_0()
            .flex_row()
            .items_center()
            .pl(px(10.))
            .pr(px(8.))
            .gap(px(3.))
            .child(
                keyboard_control(row().id("home"), "Find an instrument")
                    .cursor_pointer()
                    .gap(px(7.))
                    .pl(px(4.))
                    .pr(px(7.))
                    .h(px(30.))
                    .rounded(px(8.))
                    .hover(|e| e.bg(rgb(TILE)))
                    .child(glyph("brand", 20.))
                    .when(mid, |e| e.child(bold("Candel").text_size(px(13.5))))
                    .on_click(cx.listener(|s, _, w, cx| s.show_search(w, cx))),
            )
            .child(sep())
            .child(
                keyboard_control(row().id("symbol"), "Search symbols and companies")
                    .h(px(30.))
                    .px(px(10.))
                    .gap(px(7.))
                    .rounded(px(8.))
                    .bg(rgb(TILE))
                    .cursor_pointer()
                    .hover(|e| e.bg(rgb(0x282828)))
                    .child(glyph("symbolSearchBtn", 13.))
                    .child(
                        bold(label)
                            .max_w(px(if mid { 108. } else { 72. }))
                            .truncate(),
                    )
                    .when_some(category.filter(|_| mid), |e, k| {
                        e.child(
                            bold(k)
                                .text_size(px(9.5))
                                .px(px(5.))
                                .rounded(px(5.))
                                .bg(rgb(ACTIVE))
                                .text_color(rgb(ACCENT)),
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.show_search(w, cx))),
            )
            .child(icon("compareBtn", "", false).on_click(cx.listener(|s, _, _, cx| s.import(cx))))
            .child(sep())
            .child(
                row()
                    .gap(px(1.))
                    .bg(rgb(0x141414))
                    .p(px(2.))
                    .rounded(px(9.))
                    .when(archive,|e|e.child(muted("Published sessions").px_2()))
                    .when(self.board_selected(),|e|e.child(muted("Daily report").px_2()))
                    .when(local,|e|e.child(muted(self.chart.as_ref().map(Chart::interval_label).or_else(||self.price_history.as_ref().map(|p|p.interval_label())).unwrap_or_else(||"File observations".into())).px_2()))
                    .children(
                        choices
                            .into_iter()
                            .enumerate()
                            .filter(|_|!local && !archive && !self.board_selected())
                            .filter(|(_, tf)| {
                                mid || matches!(
                                    tf,
                                    Timeframe::Minutes(5)
                                        | Timeframe::Minutes(15)
                                        | Timeframe::Hours(1)
                                        | Timeframe::Days(1)
                                )
                            })
                            .map(|(i, tf)| {
                                let selected = tf == self.timeframe;
                                let supported = self.listing.as_ref().is_some_and(Self::history_allowed) && source.as_ref().is_some_and(|sym|candel_feed::supports_timeframe(sym,tf));
                                tab_palette(("interval",i),tf.label().replace('h',"H"),selected,true)
                                    .h(px(24.)).px(px(5.5))
                                    .when(!supported, |e| e.opacity(0.35))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        if s.listing.is_none() && !local {
                                            s.desk.notice("Choose a listing first.");
                                        } else if !supported {
                                            s.desk.notice("This source does not provide that interval. See Data for supported intervals.");
                                        } else if !selected {
                                            s.load(tf, cx);
                                        }
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
            .child(sep())
            .child(
                icon(
                    "chartTypeBtn",
                    if !mid {
                        ""
                    } else if self.bar_style {
                        "Candles"
                    } else if archive {
                        "Close marks"
                    } else {
                        "Line"
                    },
                    false,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.set_appearance(appearance::Setting::Candles(!s.bar_style),cx);
                })),
            )
            .child(
                icon(
                    "indicatorsModalBtn",
                    if mid { "Indicators" } else { "" },
                    self.desk.panel == Panel::Indicators && self.desk.show_right,
                )
                .on_click(cx.listener(|s, _, w, cx| s.presentation(Panel::Indicators, w, cx))),
            )
            .child(
                icon(
                    "vpvrToggleBtn",
                    if full { "VPVR" } else { "" },
                    self.chart.as_ref().is_some_and(|c| c.settings.vpvr),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.flip_indicator(5);
                    cx.notify();
                })),
            )
            .child(
                icon(
                    "replayModeBtn",
                    if full { "Replay" } else { "" },
                    self.desk.drawer == Some(Drawer::Replay),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.desk_action(Drawer::Replay);
                    cx.notify();
                })),
            )
            .when(full, |e| {
                e.child(
                    icon(
                        "topQuantHubBtn",
                        "Statistics",
                        self.desk.drawer == Some(Drawer::Stats),
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.desk_action(Drawer::Stats);
                        cx.notify();
                    })),
                )
            })
            .child(
                div()
                    .h_full()
                    .min_w(px(18.))
                    .flex_1()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                icon_palette("inlineAiToggleBtn","Ask AI",false,IconTint::Accent).font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_chat(w, cx))),
            )
            .child(sep())
            .child(
                icon("undoBtn", "", false)
                    .on_click(cx.listener(|s, _, _, cx| s.edit_chart(Action::Undo, cx))),
            )
            .child(
                icon("redoBtn", "", false)
                    .on_click(cx.listener(|s, _, _, cx| s.edit_chart(Action::Redo, cx))),
            )
            .when(width >= 1440., |e| {
                e.child(
                    muted(concat!("v", env!("CARGO_PKG_VERSION")))
                        .font_family("JetBrains Mono")
                        .text_size(px(11.))
                        .px_1(),
                )
            })
            .child(
                icon("aiSettingsBtn", "", self.setup).on_click(cx.listener(|s, _, _, cx| {
                    s.chat_open = true;
                    s.setup = !s.setup;
                    cx.notify();
                })),
            )
            .child(
                icon(
                    "sidebarToggleBtn",
                    "",
                    self.desk.show_right && (!self.chat_open || width >= 1190.),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if width < 1190. && s.chat_open {
                        s.chat_open = false;
                        s.desk.show_right = true;
                    } else {
                        s.desk.show_right = !s.desk.show_right;
                    }
                    cx.notify();
                })),
            )
            .when(cfg!(target_os = "windows"), |e| {
                e.child(sep()).child(
                    row()
                        .gap(px(2.))
                        .ml(px(2.))
                        .child(
                            icon("winMinBtn", "", false)
                                .size(px(26.))
                                .on_click(|_, w, _| w.minimize_window()),
                        )
                        .child(
                            icon("winMaxBtn", "", false)
                                .size(px(26.))
                                .window_control_area(WindowControlArea::Max)
                                .on_click(|_, w, _| w.zoom_window()),
                        )
                        .child(
                            icon_palette("winCloseBtn","",false,IconTint::Danger).size(px(26.))
                                .on_click(|_, w, _| w.remove_window()),
                        ),
                )
            })
    }
    fn rail(&self, r: f32, cx: &mut Context<Self>) -> impl IntoElement {
        island(r, PANEL)
            .id("rail")
            .w(px(46.))
            .h_full()
            .flex_shrink_0()
            .py(px(6.))
            .gap(px(3.))
            .items_center()
            .overflow_y_scroll()
            .child(
                rail("cursor", self.desk.tool.is_none()).on_click(cx.listener(|s, _, _, cx| {
                    s.tool(None);
                    cx.notify();
                })),
            )
            .child(hsep())
            .children(
                [
                    ("trend_line", Guide::Trend),
                    ("ray", Guide::Ray),
                    ("horizontal_line", Guide::Horizontal),
                    ("horizontal_ray", Guide::Hray),
                    ("parallel_channel", Guide::Channel),
                    ("fib_retracement", Guide::Fib),
                    ("rectangle", Guide::Rectangle),
                    ("measure", Guide::Measure),
                ]
                .into_iter()
                .map(|(id, tool)| {
                    rail(id, self.desk.tool == Some(tool)).on_click(cx.listener(
                        move |s, _, w, cx| {
                            s.root_focus.focus(w, cx);
                            s.tool(if s.desk.tool == Some(tool) {
                                None
                            } else {
                                Some(tool)
                            });
                            cx.notify();
                        },
                    ))
                }),
            )
            .child(hsep())
            .child(
                rail(
                    "anchored_vwap",
                    self.chart.as_ref().is_some_and(|c| c.settings.vwap),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.flip_indicator(2);
                    cx.notify();
                })),
            )
            .child(
                rail("frvp", self.chart.as_ref().is_some_and(|c| c.settings.vpvr)).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.flip_indicator(5);
                        cx.notify();
                    }),
                ),
            )
            .child(
                rail("advToolsBtn", false)
                    .on_click(cx.listener(|s, _, w, cx| s.presentation(Panel::Objects, w, cx))),
            )
            .child(hsep())
            .child(
                rail("magnetBtn", self.desk.magnet).on_click(cx.listener(|s, _, _, cx| {
                    s.desk.magnet = !s.desk.magnet;
                    s.desk.notice(if s.desk.magnet {
                        "Snap to closest OHLC"
                    } else {
                        "Free price anchors"
                    });
                    cx.notify();
                })),
            )
            .child(
                rail("railAiStructureBtn", false)
                    .on_click(cx.listener(|s, _, _, cx| s.draw(Action::Range, cx))),
            )
            .child(
                rail(
                    "hideDrawingsBtn",
                    self.chart.as_ref().is_some_and(|c| c.settings.hidden),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    if let Some(c) = &mut s.chart {
                        c.settings.hidden = !c.settings.hidden;
                    }
                    cx.notify();
                })),
            )
            .child(
                rail("clearDrawingsBtn", false)
                    .on_click(cx.listener(|s, _, _, cx| s.edit_chart(Action::Clear, cx))),
            )
    }
    fn flip_indicator(&mut self, n: usize) {
        let Some(c) = self.chart.as_mut() else {
            self.desk.notice("Open a chart to configure indicators.");
            return;
        };
        if n == 2 && !c.allows_session_vwap() {
            self.desk
                .notice("Session VWAP needs multiple intraday observations with reported volume.");
            return;
        }
        let state = match n {
            0 => &mut c.settings.ema20,
            1 => &mut c.settings.ema50,
            2 => &mut c.settings.vwap,
            3 => &mut c.settings.volume,
            4 => &mut c.settings.rsi,
            _ => &mut c.settings.vpvr,
        };
        *state = !*state;
    }

    fn sidebar(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.desk.panel;
        let tabs = row()
            .flex_shrink_0()
            .pt(px(8.))
            .px(px(10.))
            .pb(px(6.))
            .gap(px(2.))
            .children(
                [
                    (Panel::Markets, "Markets"),
                    (Panel::Details, "Details"),
                    (Panel::Indicators, "Indicators"),
                    (Panel::Objects, "Objects"),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (key, label))| {
                    tab(("panel", i), label, key == p)
                        .flex_1()
                        .px(px(3.))
                        .h(px(27.))
                        .on_click(cx.listener(move |s, _, w, cx| s.presentation(key, w, cx)))
                }),
            );
        let mut frame = col().w(px(330.)).h_full().child(tabs);
        if p == Panel::Markets {
            let pinned = self.listing.as_ref().is_some_and(|h| {
                self.watch
                    .iter()
                    .any(|w| crate::watchlist::same_listing(w, h))
            });
            let list = if self.desk.filter == 3 {
                candel_feed::builtin_watchlist()
            } else {
                Vec::new()
            };
            let market_filter = self.desk.filter;
            frame = frame
                .child(
                    col()
                        .flex_shrink_0()
                        .px(px(10.))
                        .py(px(8.))
                        .gap(px(7.))
                        .border_y_1()
                        .border_color(rgb(LINE))
                        .child(
                            row()
                                .rounded(px(9.))
                                .p(px(2.))
                                .bg(rgb(TILE))
                                .gap(px(1.))
                                .children(
                                    ["All", "Stocks", "ETFs", "Crypto", "Pinned"]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(i, t)| {
                                            tab_palette(("filter",i),t,i==market_filter,true)
                                                .flex_1().px(px(3.)).h(px(23.))
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    s.set_market_filter(i,cx);
                                                }))
                                        }),
                                ),
                        )
                        .when(!self.results_open, |e| {
                            e.child(
                                row()
                                    .gap_1()
                                    .child(input(&self.search, w, cx).h(px(30.)))
                                    .child(button("submit-listing", "Find", false).on_click(
                                        cx.listener(|s, _, _, cx| {
                                            s.lookup(s.search.read(cx).content.to_string(), cx)
                                        }),
                                    ))
                                    .when(self.listing.is_some(), |e| {
                                        e.child(
                                            button(
                                                "toggle-pin",
                                                if pinned { "Unpin" } else { "Pin" },
                                                pinned,
                                            )
                                            .on_click(
                                                cx.listener(|s, _, _, cx| {
                                                    s.watch_toggle(cx);
                                                    s.desk.filter = 4;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                    }),
                            )
                        }),
                )
                .when(market_filter <= 2, |e|e.child(self.catalog_sidebar(w,cx)))
                .when(market_filter > 2, |e|e.child(
                    col()
                        .id(("tickers", market_filter))
                        .overflow_y_scroll()
                        .flex_1()
                        .when(market_filter == 4 && self.watch.is_empty(), |e| {
                            e.child(muted("No pinned listings. Open a listing, then choose Pin to add it here.").p_3())
                                .child(button("pinned-find","Find a listing",false)
                                    .on_click(cx.listener(|s,_,w,cx|s.show_search(w,cx))))
                        })
                        .when(market_filter == 4, |e| {
                            e.children(self.watch.iter().map(|hit| {
                                let h = hit.clone();
                                self.market_row(
                                    format!("pinned:{}:{}",hit.symbol,hit.currency.as_deref().unwrap_or("")),
                                    &hit.symbol,
                                    &hit.name,
                                    "Open",
                                    &hit.kind,
                                    Some(hit),
                                )
                                .on_click(
                                    cx.listener(move |s, _, _, cx| {
                                        if s.watch.iter().any(|current|crate::watchlist::same_listing(current,&h)) {
                                            s.open_listing(h.clone(),cx);
                                        }
                                    }),
                                )
                            }))
                        })
                        .when(market_filter == 3, |e| {
                            e.children(
                                list.iter()
                                    .enumerate()
                                    .filter(|(_, info)| info.asset_class == candel_feed::AssetClass::Crypto)
                                    .map(|(i, info)| {
                                        let query=format!("{}:{}",info.symbol.exchange,info.symbol.ticker);
                                        self.market_row(
                                            ("shortcut", i),
                                            &info.symbol,
                                            info.name,
                                            "Look up",
                                            info.asset_class.badge(),
                                            None,
                                        )
                                        .on_click(
                                            cx.listener(move |s, _, w, cx| {
                                                use gpui::EntityInputHandler;
                                                s.show_search(w,cx);
                                                s.search.update(cx, |field, cx| {
                                                    field.reset(w, cx);
                                                    field
                                                        .replace_text_in_range(None, &query, w, cx);
                                                });
                                                s.lookup(query.clone(), cx)
                                            }),
                                        )
                                    }),
                            )
                        }),
                ));
            if let Some(chart) = self.chart.as_ref() {
                frame = frame.child(self.stats_tile(chart));
            }
            return frame;
        }
        let mut panel = col()
            .id("side-detail")
            .overflow_y_scroll()
            .flex_1()
            .gap_3()
            .p_3();
        let Some(c) = self.chart.as_ref() else {
            if let Some(data) = &self.price_history {
                if p == Panel::Details {
                    return frame.child(
                        panel
                            .child(bold("Reported OHLC prices"))
                            .child(muted(data.summary()))
                            .when(data.local_basis().is_none(),|p|p.child(self.quote_panel(cx)))
                            .when(data.local_basis().is_some(),|p|p.child(muted("A local file does not establish a market venue, currency or a live quote."))),
                    );
                }
                return frame.child(panel.child(muted("This source reports price observations but not a complete volume series. The native OHLCV drawing and indicator workspace is unavailable. Choose a bar in the price history to inspect it.")));
            }
            if p == Panel::Details {
                if let Some(hit) = self.listing.as_ref() {
                    let pane = panel
                        .child(bold(hit.symbol.to_string()))
                        .child(muted(if hit.name.is_empty() {
                            "Name not supplied".into()
                        } else {
                            hit.name.clone()
                        }))
                        .child(muted(format!(
                            "{} · {} · {}",
                            hit.exchange_name,
                            if hit.kind.is_empty() {
                                "Classification not supplied"
                            } else {
                                &hit.kind
                            },
                            hit.currency.as_deref().unwrap_or("Currency not supplied")
                        )))
                        .child(muted(hit.source.clone()));
                    return frame.child(if self.equity_listing().is_some() {
                        pane.child(self.quote_panel(cx))
                            .when(!Self::history_allowed(hit), |p| {
                                p.child(
                                    button("details-find-priced", "Find priced listing", false)
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            s.find_reference_pricing(w, cx)
                                        })),
                                )
                            })
                    } else {
                        pane.child(muted(Self::reference_notice(hit))).child(
                            button("details-find-priced", "Find priced listing", false).on_click(
                                cx.listener(|s, _, w, cx| s.find_reference_pricing(w, cx)),
                            ),
                        )
                    });
                }
            }
            return frame.child(
                panel
                    .child(muted("Choose a listing or open a price file first."))
                    .child(
                        button("choose-market", "Find a listing", true)
                            .on_click(cx.listener(|s, _, w, cx| s.show_search(w, cx))),
                    ),
            );
        };
        let latest = c.latest();
        panel = panel
            .child(
                row()
                    .gap_2()
                    .child(
                        bold(c.series.symbol.ticker.clone())
                            .text_size(px(15.))
                            .truncate(),
                    )
                    .child(muted(c.series.symbol.exchange.clone())),
            )
            .child(muted(c.series.source_label.clone()))
            .when(self.uses_twelve_history(), |p| {
                p.child(twelve_credit("side-data-credit", cx))
            });
        match p {
            Panel::Details => {
                panel = panel
                    .child(muted("Historical chart · not a streaming quote"))
                    .child(
                        bold(chart::exact(latest.close.raw(), 2))
                            .font_family("JetBrains Mono")
                            .text_size(px(23.))
                            .line_height(px(30.)),
                    )
                    .child(muted(format!(
                        "Last visible bar · {}",
                        c.label_stamp(latest)
                    )))
                    .when(c.local_basis().is_some(), |p| {
                        p.child(muted(c.clock_detail()))
                    })
                    .child(div().child(c.summary()).line_height(px(22.)))
                    .child(
                        button("details-refresh", "Reload history", false)
                            .on_click(cx.listener(|s, _, _, cx| s.load(s.timeframe, cx))),
                    )
                    .when(self.equity_listing().is_some() && c.replay_limited(),|e|e.child(muted("Current quotes are hidden during replay. Choose Latest to return to the newest bar.")))
                    .when(self.equity_listing().is_some() && !c.replay_limited(), |e| {
                        e.child(self.quote_panel(cx))
                    });
            }
            Panel::Indicators => {
                let t = &c.settings;
                let values = plot::readouts(c, c.end - 1);
                panel=panel.children([("EMA 20",t.ema20,0xf59e0b),("EMA 50",t.ema50,0x38bdf8),("Session VWAP",t.vwap,ACCENT),("Volume",t.volume,UP),("RSI 14",t.rsi,0xa78bfa),("Volume profile",t.vpvr,0x459ad1)].into_iter().enumerate().map(|(i,(label,on,color))|{
                    let status=indicator_state(c,i,on,&values);
                    keyboard_control(row().id(("study",i)),format!("{label}: {status}")).cursor_pointer().rounded(px(8.)).p_2().gap_2().flex_shrink_0().hover(|e|e.bg(rgb(TILE)))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(color))).child(bold(label).flex_1())
                    .child(muted(status).text_color(rgb(if status=="On"{ACCENT}else{DIM})))
                    .on_click(cx.listener(move|s,_,_,cx|{s.flip_indicator(i);cx.notify();}))
                }))
                    .child(muted("Session VWAP weights each bar's typical price by its reported volume, resetting at 00:00 UTC. Volume profile estimates the price distribution from visible bars, not order book data."))
                    .child(muted("Custom moving averages are managed under Objects."));
            }
            Panel::Objects => {
                panel=panel.child(self.chart_layout_controls(cx)).child(row().justify_between().child(bold(format!("Drawings · {}/6",c.overlays.len())))
                    .child(tab("show-all",if c.settings.hidden{"Show all"}else{"Hide all"},false)
                        .on_click(cx.listener(|s,_,_,cx|{if let Some(c)=&mut s.chart{c.settings.hidden = !c.settings.hidden;}cx.notify();}))))
                    .when(c.overlays.is_empty(),|e|e.child(muted("Select a drawing tool in the left rail, then click the chart to place its anchors.")))
                    .children(c.overlays.iter().enumerate().filter(|(_,study)|c.permits(study)).map(|(i,study)|{
                        let selected=self.desk.objects==Some(i);
                        col().p_2().flex_shrink_0().gap_2().rounded(px(10.)).bg(rgb(if selected{ACTIVE}else{TILE}))
                            .child(row().gap_2().child(div().size(px(8.)).rounded_full().bg(rgb(study.color)))
                                .child(tab(("choose-object",i),study.action.label(),false).flex_1().justify_start()
                                    .on_click(cx.listener(move|s,_,w,cx|{s.root_focus.focus(w,cx);s.desk.objects=if selected{None}else{Some(i)};cx.notify();})))
                                .child(tab(("remove-object",i),"Remove",false).on_click(cx.listener(move|s,_,_,cx|s.draw(Action::Remove(i),cx)))))
                            .when(selected,|e|e.child(row().gap_2().children([0xf59e0b,0x38bdf8,UP,DOWN,0xa78bfa,ACCENT].into_iter().enumerate().map(|(j,color)|
                                keyboard_control(div().id(("recolor",i*6+j)),format!("Recolor {} {}",study.action.label(),["amber","blue","green","red","violet","periwinkle"][j])).size(px(21.)).rounded_full().bg(rgb(color)).cursor_pointer()
                                    .on_click(cx.listener(move|s,_,_,cx|{if let Some(c)=&mut s.chart{c.recolor(i,color);}cx.notify();}))))))
                    }));
            }
            Panel::Markets => {}
        }
        frame.child(panel)
    }
    fn stats_tile(&self, c: &Chart) -> Div {
        let last = c.latest();
        let close = last.close.to_f64();
        let change = c.prior_close_change(c.end - 1);
        let [a, b, vwap, rsi] = plot::readouts(c, c.end - 1);
        let low = last.low.to_f64();
        let high = last.high.to_f64();
        let value = if high > low {
            ((close - low) / (high - low)).clamp(0., 1.) as f32
        } else {
            0.5
        };
        let ink = change
            .map(|(delta, _)| if delta >= 0 { UP } else { DOWN })
            .unwrap_or(DIM);
        let pair = |label: &'static str, number: Option<f64>, unavailable: &'static str| {
            row()
                .flex_1()
                .justify_between()
                .gap_1()
                .child(muted(label).text_size(px(10.5)))
                .child(
                    div()
                        .child(number.map(price).unwrap_or_else(|| unavailable.into()))
                        .truncate(),
                )
        };
        col()
            .h(px(133.))
            .flex_shrink_0()
            .p_3()
            .gap_1()
            .bg(rgb(0x141414))
            .border_t_1()
            .border_color(rgb(0x272727))
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(
                        col()
                            .flex_1()
                            .child(
                                bold(format!(
                                    "{} · {}",
                                    c.series.symbol.ticker, c.series.symbol.exchange
                                ))
                                .truncate(),
                            )
                            .child(muted(c.label_stamp(last)).text_size(px(10.5)).truncate()),
                    )
                    .child(
                        col()
                            .items_end()
                            .font_family("JetBrains Mono")
                            .child(
                                bold(chart::exact(last.close.raw(), 2))
                                    .text_size(px(16.))
                                    .line_height(px(19.)),
                            )
                            .child(
                                div().text_size(px(11.)).text_color(rgb(ink)).child(
                                    change
                                        .map(|(_, pct)| format!("{pct:+.2}% vs prior bar"))
                                        .unwrap_or_else(|| "No prior close".into()),
                                ),
                            ),
                    ),
            )
            .child(
                row()
                    .font_family("JetBrains Mono")
                    .text_size(px(10.))
                    .text_color(rgb(0x929292))
                    .justify_between()
                    .child(format!("L {}", chart::exact(last.low.raw(), 2)))
                    .child(if high > low { "Bar range" } else { "Flat bar" })
                    .child(format!("H {}", chart::exact(last.high.raw(), 2))),
            )
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .h(px(4.))
                    .bg(rgb(if high > low { UP } else { TILE }))
                    .rounded_full()
                    .when(high > low, |e| {
                        e.child(
                            div()
                                .h_full()
                                .bg(rgb(0xd75868))
                                .rounded_full()
                                .w(gpui::relative(value)),
                        )
                        .child(
                            div()
                                .absolute()
                                .rounded_full()
                                .size(px(8.))
                                .left(gpui::relative(value))
                                .ml(px(-4.))
                                .top(px(-2.))
                                .bg(rgb(TEXT))
                                .border_1()
                                .border_color(rgb(PANEL)),
                        )
                    }),
            )
            .child(
                col()
                    .mt_1()
                    .font_family("JetBrains Mono")
                    .text_size(px(10.5))
                    .child(
                        row()
                            .gap_3()
                            .child(pair(
                                "VWAP (UTC)",
                                vwap,
                                if c.allows_session_vwap() {
                                    "No volume"
                                } else {
                                    "Intraday only"
                                },
                            ))
                            .child(pair("RSI (14)", rsi, "Needs 15 closes")),
                    )
                    .child(
                        row()
                            .gap_3()
                            .child(pair("EMA (20)", a, "Needs 20 closes"))
                            .child(pair("EMA (50)", b, "Needs 50 closes")),
                    ),
            )
    }
    pub(super) fn market_row(
        &self,
        id: impl Into<ElementId>,
        symbol: &Symbol,
        name: &str,
        hint: &'static str,
        class: &str,
        verified: Option<&SearchHit>,
    ) -> Stateful<Div> {
        let class = verified
            .map(SearchHit::class_caption)
            .unwrap_or_else(|| class.to_owned());
        let matching = verified.zip(self.listing.as_ref()).is_some_and(|(a, b)| {
            crate::watchlist::same_listing(a, b)
                && a.reference_provider == b.reference_provider
                && Self::history_allowed(a)
        });
        let active = self
            .chart
            .as_ref()
            .filter(|c| matching && &c.series.symbol == symbol);
        let venue = if let Some(ccy) = verified.and_then(|hit| hit.currency.as_deref()) {
            format!("{} · {ccy}", symbol.exchange)
        } else {
            symbol.exchange.clone()
        };
        let report = active
            .map(|c| (c.latest().open, c.latest().close))
            .or_else(|| {
                self.price_history
                    .as_ref()
                    .filter(|p| matching && &p.data.symbol == symbol)
                    .and_then(|p| p.data.bars.last())
                    .map(|b| (b.open, b.close))
            });
        let last = report.map(|(_, close)| chart::exact(close.raw(), 2));
        let tone = report
            .map(|(open, close)| if close >= open { UP } else { DOWN })
            .unwrap_or(DIM);
        keyboard_control(
            row().id(id),
            format!(
                "{hint} {symbol}, {name}, {venue}, {class}{}",
                last.as_ref()
                    .map(|p| format!(", displayed historical close {p}"))
                    .unwrap_or_default()
            ),
        )
        .px_3()
        .h(px(42.))
        .flex_shrink_0()
        .gap(px(5.))
        .cursor_pointer()
        .bg(rgb(if report.is_some() { 0x1b1d26 } else { PANEL }))
        .hover(|e| e.bg(rgb(0x1d1d1e)))
        .child(
            col()
                .flex_1()
                .child(
                    row()
                        .gap(px(5.))
                        .child(bold(symbol.ticker.clone()).truncate())
                        .child(
                            muted(class.to_string())
                                .truncate()
                                .text_size(px(8.5))
                                .line_height(px(13.))
                                .bg(rgb(0x1d1d1d))
                                .px(px(4.))
                                .rounded(px(4.))
                                .text_color(rgb(match class.as_str() {
                                    "CRYPTO" => 0xf5bd63,
                                    "ETF" => 0x86deb9,
                                    _ => ACCENT,
                                })),
                        ),
                )
                .child(
                    muted(name.to_string())
                        .text_size(px(10.5))
                        .text_color(rgb(0x848484))
                        .truncate(),
                ),
        )
        .child(muted(venue).w(px(82.)).text_size(px(10.5)).truncate())
        .child(
            muted(last.unwrap_or_else(|| hint.to_string()))
                .text_color(rgb(tone))
                .w(px(80.))
                .text_right()
                .truncate(),
        )
    }

    fn interval_picker(&self, cx: &mut Context<Self>) -> Div {
        if self
            .listing
            .as_ref()
            .is_some_and(|h| !Self::history_allowed(h))
        {
            return col().child(muted(
                "This directory source does not supply chart intervals.",
            ));
        }
        if self.local_path.is_some() {
            return col().gap_1().child(bold("Observation times")).child(muted(
                self.chart
                    .as_ref()
                    .map(Chart::clock_detail)
                    .or_else(|| self.price_history.as_ref().and_then(|p| p.clock_detail()))
                    .unwrap_or_else(|| "Local data as supplied.".into()),
            ));
        }
        let symbol = self.listing.as_ref().map(|h| h.symbol.clone()).or_else(|| {
            self.local_path
                .as_ref()
                .map(|_| Symbol::new("LOCAL", "CSV"))
        });
        let Some(symbol) = symbol else {
            return col().child(muted(
                "Select a listing to see the intervals its source supports.",
            ));
        };
        use Timeframe::{
            Days as D, Hours as H, Minutes as M, Months as Mo, Seconds as S, Weeks as W,
        };
        let choices = [
            S(1),
            M(1),
            M(3),
            M(5),
            M(15),
            M(30),
            M(45),
            H(1),
            H(2),
            H(4),
            H(6),
            H(8),
            H(12),
            D(1),
            D(3),
            W(1),
            Mo(1),
        ];
        col()
            .gap_1()
            .child(bold("Supported chart intervals"))
            .child(
                row().gap_1().flex_wrap().children(
                    choices
                        .into_iter()
                        .enumerate()
                        .filter(|(_, tf)| candel_feed::supports_timeframe(&symbol, *tf))
                        .map(|(i, tf)| {
                            tab(("data-interval", i), tf.label(), self.timeframe == tf).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    if s.timeframe != tf || !s.data_error.is_empty() {
                                        s.load(tf, cx);
                                    }
                                }),
                            )
                        }),
                ),
            )
    }
    fn drawer(&self, cx: &mut Context<Self>, height: f32, r: f32) -> Div {
        let active = self.desk.drawer;
        let mut shell = island(r, PANEL).h(px(height)).flex_shrink_0().child(
            row()
                .h(px(32.))
                .flex_shrink_0()
                .gap(px(2.))
                .px(px(6.))
                .children(
                    [
                        (Drawer::Bars, "Bars"),
                        (Drawer::Stats, "Statistics"),
                        (Drawer::Replay, "Replay"),
                        (Drawer::Data, "Data"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (d, t))| {
                        tab(("drawer", i), t, active == Some(d))
                            .text_size(px(10.8))
                            .px(px(6.))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.desk_action(d);
                                cx.notify();
                            }))
                    }),
                )
                .child(div().flex_1())
                .when_some(self.chart.as_ref(), |e, c| {
                    e.child(
                        tab("percent", "%", c.settings.percent).on_click(cx.listener(
                            |s, _, _, cx| {
                                if let Some(c) = &mut s.chart {
                                    c.settings.percent = !c.settings.percent;
                                }
                                cx.notify();
                            },
                        )),
                    )
                    .child(tab("log", "Log", c.settings.log).on_click(cx.listener(
                        |s, _, _, cx| {
                            if let Some(c) = &mut s.chart {
                                c.settings.log = !c.settings.log;
                            }
                            cx.notify();
                        },
                    )))
                    .child(
                        tab("auto", "Fit", false).on_click(cx.listener(|s, _, _, cx| {
                            s.desk.recalc = true;
                            cx.notify();
                        })),
                    )
                })
                .when(active.is_some(), |e| {
                    e.child(tab("collapse-drawer", "×", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.desk.playing = false;
                            s.desk.drawer = None;
                            cx.notify();
                        },
                    )))
                }),
        );
        let Some(key) = active else { return shell };
        let mut content = col()
            .id("drawer-content")
            .overflow_y_scroll()
            .flex_1()
            .px_3()
            .py_2()
            .gap_2();
        if key == Drawer::Data {
            content=content.child(row().gap_2().flex_wrap().child(button("data-csv","Open price CSV",false).on_click(cx.listener(|s,_,_,cx|s.import(cx))))
                .child(button("data-open-board","Full TWSE daily report",self.board_selected()&&!self.board.tpex).on_click(cx.listener(|s,_,w,cx|s.open_board(w,cx))))
                .child(button("data-open-tpex","Taipei Exchange four-digit report",self.board_selected()&&self.board.tpex).on_click(cx.listener(|s,_,w,cx|s.open_dated_board(true,w,cx))))
                .when(self.archive.report.is_ok(),|e|e.child(button("data-open-archive","Published Taiwan sessions",self.archive_selected()).on_click(cx.listener(|s,_,_,cx|s.return_archive(cx)))))
                .child(button("data-sec","Import listing files",false).on_click(cx.listener(|s,_,_,cx|s.open_directory_file(cx))))
                .when(self.listing.as_ref().is_some_and(Self::history_allowed)||self.local_path.is_some(),|e|e.child(button("data-reload","Reload history",false).on_click(cx.listener(|s,_,_,cx|s.load(s.timeframe,cx)))))
                .when(self.listing.as_ref().is_some_and(|h|!Self::history_allowed(h)),|e|e.child(button("data-find-priced","Find priced listing",false).on_click(cx.listener(|s,_,w,cx|s.find_reference_pricing(w,cx))))))
                .child(self.export_controls(cx))
                .child(self.appearance_controls(cx))
                .child(self.interval_picker(cx))
                .child(button("drawer-market-access","Market data access",false).on_click(cx.listener(|s,_,w,cx|s.open_market_access(w,cx))))
                .child(muted("CSV: session dates or exact timestamped OHLCV observations, as supplied. Select one SEC JSON or one/both NasdaqTrader symbol TXT files for directory records, not prices. Provider data coverage varies by venue."))
                .child(muted("Alt R: replay · Ctrl S: save layout · Ctrl Shift O: open layout · Ctrl Enter: apply preview"))
                .child(muted("Ctrl K: find · Ctrl O: CSV · Ctrl J: Copilot · Alt D: details · Ctrl Shift M: market access · Ctrl Z / Y: undo / redo · Esc: cancel"));
        } else if let Some(c) = &self.chart {
            let end = c.end;
            let n = c.series.candles.len();
            content = content
                .child(muted(c.series.source_label.clone()))
                .when(self.uses_twelve_history(), |p| {
                    p.child(twelve_credit("drawer-data-credit", cx))
                });
            match key {
                Drawer::Bars => {
                    content = content
                        .child(bold(
                            "Time   ·   Open   ·   High   ·   Low   ·   Close   ·   Volume",
                        ))
                        .children(c.visible().iter().rev().map(|b| {
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.5))
                                .line_height(px(21.))
                                .text_color(rgb(if b.close.to_f64() >= b.open.to_f64() {
                                    UP
                                } else {
                                    DOWN
                                }))
                                .child(format!(
                                    "{}    {}    {}    {}    {}    {}",
                                    c.label_stamp(b),
                                    chart::exact(b.open.raw(), 2),
                                    chart::exact(b.high.raw(), 2),
                                    chart::exact(b.low.raw(), 2),
                                    chart::exact(b.close.raw(), 2),
                                    chart::exact(b.volume.0, 0)
                                ))
                        }));
                }
                Drawer::Stats => {
                    content = content.child(div().child(c.summary()).line_height(px(22.)))
                }
                Drawer::Replay => {
                    content=content.child(bold(format!("Historical replay · {end} of {n} bars · {}",c.label_stamp(c.latest()))))
                        .child(row().gap_2().flex_wrap()
                            .child(button("begin","Restart",false).on_click(cx.listener(|s,_,_,cx|{s.replay_begin();cx.notify();})))
                            .when(n>1,|r|r.child(button("advance",if self.desk.playing{"Pause"}else{"Play"},true).on_click(cx.listener(move|s,_,_,cx|{
                                if s.desk.playing{s.desk.playing=false;}else{
                                    if end==n{s.replay_begin();}s.desk.playing=true;s.desk.next=Instant::now()+Duration::from_millis(450);
                                }cx.notify();
                            }))))
                            .when(end>1,|r|r.child(button("back-one","Back one",false).on_click(cx.listener(|s,_,_,cx|{s.desk.playing=false;s.replay_step(-1);cx.notify();}))))
                            .when(end<n,|r|r.child(button("tick","Step",false).on_click(cx.listener(|s,_,_,cx|{s.desk.playing=false;s.replay_step(1);cx.notify();}))))
                            .child(button("resume","Latest",false).on_click(cx.listener(|s,_,_,cx|{s.replay_latest();cx.notify();}))))
                        .child(muted(if n==1{"Only one observation was supplied. There is nothing to replay."}else{"Left / Right: one bar. Home: first. End: latest. Later drawings and current quotes stay hidden during replay. Previous chat messages are not rewound."}));
                }
                Drawer::Data => {}
            }
        } else {
            content = if let Some(data) = &self.price_history {
                content.child(muted(data.summary())).child(muted("Select a reported bar in the chart above. Volume-based indicators, full OHLCV replay and drawing tools are unavailable for this source."))
            } else {
                content.child(muted(
                    "Open a market or a price CSV to inspect reported observations.",
                ))
            };
        }
        shell = shell.child(content);
        shell
    }

    fn pointer_anchor(&self, x: f32, y: f32) -> Option<Anchor> {
        let c = self.chart.as_ref()?;
        let b = self.line_bounds.get()?;
        let available = f32::from(b.size.height) - 26.;
        let height = available
            - if c.settings.rsi {
                122f32.min((available * 0.52).floor())
            } else {
                0.
            };
        if y < f32::from(b.top()) || y > f32::from(b.top()) + height {
            return None;
        }
        let at = plot::index(b, c, x)?;
        let mut value = plot::price_at(b, c, y);
        if self.desk.magnet {
            let bar = &c.series.candles[at];
            value = [bar.open, bar.high, bar.low, bar.close]
                .into_iter()
                .map(|p| p.to_f64())
                .min_by(|a, b| (value - *a).abs().total_cmp(&(value - *b).abs()))?;
        }
        Some(Anchor { at, value })
    }
    fn place_anchor(&mut self, mark: Anchor, commit: bool) {
        let Some(tool) = self.desk.tool else { return };
        let Some(chart) = &mut self.chart else { return };
        let single = matches!(tool, Guide::Horizontal | Guide::Hray);
        let first = self.desk.first.unwrap_or(mark);
        if !single && self.desk.first.is_none() {
            if commit {
                self.desk.first = Some(mark);
                self.desk.notice("Click the second anchor · Esc to cancel");
            }
            return;
        }
        let outcome = if tool == Guide::Channel {
            if let Some(second) = self.desk.second {
                chart.channel(first, second, mark, commit)
            } else {
                if commit {
                    if first.at == mark.at {
                        self.desk.notice("Choose a different bar.");
                        return;
                    }
                    self.desk.second = Some(mark);
                    self.desk
                        .notice("Click the third anchor to set channel width");
                }
                let _ = chart.guide(tool, first, mark, false);
                return;
            }
        } else {
            chart.guide(tool, first, mark, commit)
        };
        if commit {
            match outcome {
                Ok(()) => {
                    self.desk.reset_tool();
                    self.desk.message = None;
                }
                Err(note) => self.desk.notice(note),
            }
        }
    }
    fn chart_press(&mut self, event: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.results_open {
            return;
        }
        self.root_focus.focus(w, cx);
        self.desk.playing = false;
        let x = f32::from(event.position.x);
        let y = f32::from(event.position.y);
        if self.desk.tool.is_some() {
            if let Some(mark) = self.pointer_anchor(x, y) {
                self.place_anchor(mark, true);
            }
        } else if let (Some(b), Some(c)) = (self.line_bounds.get(), self.chart.as_ref()) {
            if let Some((object, point)) = plot::handle_at(b, c, x, y) {
                self.desk.objects = Some(object);
                self.desk.drag = Some(Drag::Anchor { object, point });
                cx.notify();
                return;
            }
            self.desk.objects = None;
            let width = (f32::from(b.size.width) - 76.).max(1.);
            let (_, step) = plot::bar_positions(width, c.count());
            self.desk.drag = Some(Drag::Pan {
                origin: x,
                end: c.end,
                step,
            });
        }
        cx.notify();
    }
    fn drag(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.desk.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.desk.drag = None;
            if let Some(c) = &mut self.chart {
                c.clear_preview();
            }
            cx.notify();
            return;
        }
        let x = f32::from(event.position.x);
        match drag {
            Drag::Grip { origin, width } => {
                self.desk.chat_size = (width + x - origin).clamp(256., 490.)
            }
            Drag::Anchor { object, point } => {
                if let Some(anchor) = self.pointer_anchor(x, event.position.y.into()) {
                    if let Some(c) = &mut self.chart {
                        let _ = c.move_anchor(object, point, anchor, false);
                    }
                }
            }
            Drag::Pan { origin, end, step } => {
                if let Some(c) = &self.chart {
                    let new = end
                        .saturating_add_signed(((origin - x) / step).round() as isize)
                        .clamp(c.count(), c.series.candles.len());
                    if new == c.end {
                        return;
                    }
                    self.pan(new as isize - c.end as isize, c.count());
                }
            }
        }
        cx.notify();
    }
    fn release_drag(&mut self, event: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.desk.drag.take() else {
            return;
        };
        if let Drag::Grip { width, .. } = drag {
            if (self.desk.chat_size - width).abs() >= 1. {
                self.set_appearance(
                    appearance::Setting::Width(self.desk.chat_size.round() as u16),
                    cx,
                );
            }
        }
        if let Drag::Anchor { object, point } = drag {
            let at = self.pointer_anchor(event.position.x.into(), event.position.y.into());
            if let Some(c) = &mut self.chart {
                c.clear_preview();
                if let Some(anchor) = at {
                    if let Err(note) = c.move_anchor(object, point, anchor, true) {
                        self.desk.notice(note);
                    }
                }
            }
        }
        cx.notify();
    }
    fn chart_surface(
        &self,
        c: &Chart,
        cx: &mut Context<Self>,
        width: f32,
        height: f32,
    ) -> impl IntoElement {
        let tiny = height < 330.;
        let cell = self.line_bounds.clone();
        let view = cx.weak_entity();
        let idx = c
            .hover
            .filter(|i| (c.start..c.end).contains(i))
            .unwrap_or(c.end - 1);
        let b = &c.series.candles[idx];
        let tone = if b.close.to_f64() >= b.open.to_f64() {
            UP
        } else {
            DOWN
        };
        let settings = &c.settings;
        let [a, b50, vwap, rsi] = plot::readouts(c, idx);
        let change = c.prior_close_change(idx);
        let volume = b.volume.to_f64();
        let v = if volume >= 1e9 {
            format!("{:.1}B", volume / 1e9)
        } else if volume >= 1e6 {
            format!("{:.1}M", volume / 1e6)
        } else if volume >= 1e3 {
            format!("{:.1}K", volume / 1e3)
        } else {
            price(volume)
        };
        let denom = self
            .listing
            .as_ref()
            .and_then(|hit| hit.currency.as_deref())
            .map(|code| format!(" · {code}"))
            .unwrap_or_default();
        let title = format!(
            "{} · {} · {}{denom}",
            c.series.symbol.ticker,
            c.series.symbol.exchange,
            c.interval_label()
        );
        let shown = [
            ("Vol", settings.volume, UP, Some(v)),
            ("EMA 20", settings.ema20, 0xf59e0b, a.map(price)),
            ("EMA 50", settings.ema50, 0x38bdf8, b50.map(price)),
            (
                "VWAP (UTC)",
                settings.vwap && vwap.is_some(),
                ACCENT,
                vwap.map(price),
            ),
            ("RSI 14", settings.rsi, 0xa78bfa, rsi.map(price)),
        ];
        div()
            .id("plot")
            .size_full()
            .relative()
            .overflow_hidden()
            .cursor(CursorStyle::Crosshair)
            .child(
                canvas(
                    move |b, _, _| cell.set(Some(b)),
                    move |b, _, w, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if let Some(c) = &this.chart {
                                plot::paint(b, c, this.bar_style, this.desk.objects, w, cx);
                            }
                        });
                    },
                )
                .size_full(),
            )
            .child(
                col()
                    .absolute()
                    .left(px(12.))
                    .top(px(10.))
                    .gap(px(2.))
                    .items_start()
                    .max_w(px((width - 105.).max(180.)))
                    .child(
                        row()
                            .flex_wrap()
                            .rounded(px(8.))
                            .px(px(8.))
                            .py(px(3.))
                            .gap(px(7.))
                            .bg(rgba(0x0a0a0dc8))
                            .child(div().size(px(6.)).rounded_full().bg(rgb(0xf59e0b)))
                            .child(bold(title).text_size(px(13.)).truncate())
                            .when(self.uses_twelve_history(), |r| {
                                r.child(twelve_credit("chart-data-credit", cx))
                            })
                            .when(width > 840., |e| {
                                e.child(
                                    muted(c.series.source_label.clone())
                                        .max_w(px(258.))
                                        .text_size(px(11.))
                                        .truncate(),
                                )
                            })
                            .child(
                                row()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.5))
                                    .gap(px(6.))
                                    .text_color(rgb(tone))
                                    .children(
                                        [
                                            ("O", b.open),
                                            ("H", b.high),
                                            ("L", b.low),
                                            ("C", b.close),
                                        ]
                                        .into_iter()
                                        .filter(|(k, _)| *k == "C" || (!tiny && width > 550.))
                                        .map(|(k, v)| {
                                            row()
                                                .gap(px(1.))
                                                .child(div().text_color(rgb(0x878787)).child(k))
                                                .child(chart::exact(v.raw(), 2))
                                        }),
                                    )
                                    .when(width > 620. && !tiny, |e| {
                                        e.child(
                                            change
                                                .map(|(delta, pct)| {
                                                    format!(
                                                        "{} ({pct:+.2}% vs prior bar)",
                                                        chart::signed_exact(delta)
                                                    )
                                                })
                                                .unwrap_or_else(|| "No prior close".into()),
                                        )
                                    }),
                            ),
                    )
                    .when(width <= 840. || c.hover.is_some(), |e| {
                        e.child(
                            muted(format!(
                                "{}   ·   {}",
                                c.label_stamp(b),
                                c.series.source_label
                            ))
                            .text_size(px(10.8))
                            .truncate()
                            .px_2()
                            .bg(rgba(0x0a0a0db8))
                            .rounded(px(6.)),
                        )
                    })
                    .when(!tiny, |e| {
                        e.children(shown.into_iter().filter(|(_, on, _, _)| *on).map(
                            |(name, _, color, value)| {
                                row()
                                    .gap(px(7.))
                                    .px(px(7.))
                                    .h(px(22.))
                                    .rounded(px(6.))
                                    .bg(rgba(0x0a0a0da0))
                                    .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
                                    .child(muted(name).text_size(px(11.5)))
                                    .child(
                                        div()
                                            .font_family("JetBrains Mono")
                                            .text_color(rgb(color))
                                            .text_size(px(11.5))
                                            .child(value.unwrap_or_else(|| "—".into())),
                                    )
                            },
                        ))
                    }),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(Self::chart_press))
            .on_mouse_move(cx.listener(|s, event: &MouseMoveEvent, _, cx| {
                if s.desk.drag.is_some() {
                    return;
                }
                let x = f32::from(event.position.x);
                let y = f32::from(event.position.y);
                if let (Some(b), Some(c)) = (s.line_bounds.get(), s.chart.as_mut()) {
                    c.hover = plot::index(b, c, x);
                    c.settings.mouse_y = Some(y);
                }
                if s.desk.tool.is_some() {
                    if let Some(mark) = s.pointer_anchor(x, y) {
                        s.place_anchor(mark, false);
                    }
                }
                cx.notify();
            }))
            .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                if !*inside && !matches!(s.desk.drag, Some(Drag::Anchor { .. })) {
                    if let Some(c) = &mut s.chart {
                        c.hover = None;
                        c.settings.mouse_y = None;
                        c.draft = None;
                    }
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|s, event: &gpui::ScrollEvent, _, cx| {
                if s.results_open || s.desk.drag.is_some() {
                    return;
                }
                let delta = event.delta.pixel_delta(px(30.));
                let x = f32::from(delta.x);
                let y = f32::from(delta.y);
                s.desk.playing = false;
                if x.abs() > y.abs() {
                    s.scroll((-x / 9.).round() as isize, 1.);
                } else if y != 0. {
                    s.scroll(0, (-y.clamp(-90., 90.) / 240.).exp());
                }
                cx.notify();
            }))
    }
}

fn island(radius: f32, bg: u32) -> Div {
    col()
        .rounded(px(radius))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(bg))
        .overflow_hidden()
}
fn tab(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Stateful<Div> {
    tab_palette(id, label, selected, false)
}
fn tab_palette(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    accent: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    keyboard_control(row().id(id), label.clone())
        .when(selected, |e| e.aria_description("Selected"))
        .h(px(24.))
        .px(px(7.))
        .rounded(px(7.))
        .justify_center()
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .whitespace_nowrap()
        .flex_shrink_0()
        .text_color(rgb(if selected && accent {
            0x0b101b
        } else if selected {
            TEXT
        } else {
            DIM
        }))
        .when(selected, |e| {
            e.bg(rgb(if accent { ACCENT } else { 0x303030 }))
        })
        .hover(move |e| {
            e.bg(rgb(if selected && accent {
                0xc6d3ff
            } else {
                0x292929
            }))
            .text_color(rgb(if selected && accent { 0x0b101b } else { TEXT }))
        })
        .active(move |e| {
            e.bg(rgb(if selected && accent {
                0x9caee8
            } else {
                0x393939
            }))
        })
        .child(label)
}
fn sep() -> Div {
    div()
        .w(px(1.))
        .h(px(18.))
        .mx(px(3.))
        .bg(rgb(0x282828))
        .flex_shrink_0()
}
fn hsep() -> Div {
    div()
        .w(px(24.))
        .h(px(1.))
        .my(px(3.))
        .bg(rgb(0x232323))
        .flex_shrink_0()
}
struct Tip(&'static str);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .bg(rgb(0x232323))
            .border_1()
            .border_color(rgb(0x383838))
            .text_color(rgb(TEXT))
            .text_size(px(12.))
            .child(self.0)
    }
}
fn hint(id: &str) -> &'static str {
    match id {
        "symbolSearchBtn" => "Search · Ctrl K",
        "compareBtn" => "Open price CSV · Ctrl O",
        "chartTypeBtn" => "Switch candles / line",
        "indicatorsModalBtn" => "Indicators · /",
        "vpvrToggleBtn" | "frvp" => "Visible range volume profile",
        "replayModeBtn" => "Historical replay",
        "topQuantHubBtn" => "Statistics",
        "inlineAiToggleBtn" => "Toggle Copilot · Ctrl J",
        "undoBtn" => "Undo · Ctrl Z",
        "redoBtn" => "Redo · Ctrl Y",
        "aiSettingsBtn" => "Chat & motion settings",
        "sidebarToggleBtn" => "Toggle markets panel",
        "winMinBtn" => "Minimize",
        "winMaxBtn" => "Maximize or restore",
        "winCloseBtn" => "Close",
        "cursor" => "Crosshair and drag to pan",
        "trend_line" => "Trend line · Alt T",
        "ray" => "Ray",
        "horizontal_line" => "Horizontal line · Alt H",
        "horizontal_ray" => "Horizontal ray",
        "parallel_channel" => "Parallel channel · 3 anchors",
        "fib_retracement" => "Fibonacci retracement",
        "rectangle" => "Rectangle",
        "measure" => "Measure",
        "anchored_vwap" => "Daily VWAP · UTC days",
        "advToolsBtn" => "Objects",
        "magnetBtn" => "Snap to nearest OHLC",
        "railAiStructureBtn" => "Draw visible high and low",
        "hideDrawingsBtn" => "Show or hide drawings",
        "clearDrawingsBtn" => "Clear drawings",
        _ => "Candel",
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum IconTint {
    Normal,
    Accent,
    Danger,
}
fn icon(id: &'static str, label: &'static str, selected: bool) -> Stateful<Div> {
    icon_palette(id, label, selected, IconTint::Normal)
}
fn icon_palette(
    id: &'static str,
    label: &'static str,
    selected: bool,
    tint: IconTint,
) -> Stateful<Div> {
    keyboard_control(row().id(id), hint(id))
        .when(selected, |e| e.aria_description("Selected"))
        .h(px(28.))
        .min_w(px(28.))
        .gap(px(6.))
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_size(px(11.8))
        .text_color(rgb(if tint == IconTint::Accent {
            0x0b101b
        } else if selected {
            ACCENT
        } else {
            TEXT
        }))
        .when(selected || tint == IconTint::Accent, |e| {
            e.bg(rgb(if tint == IconTint::Accent {
                ACCENT
            } else {
                ACTIVE
            }))
        })
        .hover(move |e| {
            e.bg(rgb(match tint {
                IconTint::Normal => 0x262626,
                IconTint::Accent => 0xc6d3ff,
                IconTint::Danger => 0xe81123,
            }))
        })
        .active(move |e| {
            e.bg(rgb(match tint {
                IconTint::Normal => 0x303030,
                IconTint::Accent => 0x9caee8,
                IconTint::Danger => 0xa20e1b,
            }))
        })
        .child(glyph(id, 15.))
        .when(!label.is_empty(), |e| e.px(px(8.)).child(label))
        .tooltip(move |_, cx| cx.new(|_| Tip(hint(id))).into())
}
fn rail(id: &'static str, selected: bool) -> Stateful<Div> {
    let mode = matches!(
        id,
        "cursor"
            | "trend_line"
            | "ray"
            | "horizontal_line"
            | "horizontal_ray"
            | "parallel_channel"
            | "fib_retracement"
            | "rectangle"
            | "measure"
    );
    let ink = if selected && mode {
        0x0b101b
    } else {
        match id {
            "anchored_vwap" => 0x38bdf8,
            "frvp" => 0xf59e0b,
            "advToolsBtn" => 0xa78bfa,
            "railAiStructureBtn" => ACCENT,
            _ => DIM,
        }
    };
    keyboard_control(row().id(SharedString::from(format!("tool-{id}"))), hint(id))
        .when(selected, |e| e.aria_description("Selected"))
        .size(px(34.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(9.))
        .cursor_pointer()
        .text_color(rgb(if selected { ACCENT } else { DIM }))
        .when(selected, |e| e.bg(rgb(if mode { ACCENT } else { ACTIVE })))
        .hover(move |e| e.bg(rgb(if selected && mode { 0xc6d3ff } else { 0x262626 })))
        .active(move |e| e.bg(rgb(if selected && mode { 0x9caee8 } else { 0x303030 })))
        .child(glyph(id, 16.).text_color(rgb(ink)))
        .tooltip(move |_, cx| cx.new(|_| Tip(hint(id))).into())
}
impl Render for Terminal {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.start_appearance(cx);
        let now = Instant::now();
        self.finish_flight(now);
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let max = w.is_maximized();
        let (r, g, p) = if max { (0., 1., 0.) } else { (14., 6., 6.) };
        let (left, right, lower) =
            self.desk
                .layout(width, height, self.chat_open, self.reduced, now);
        let center = (width
            - 2. * p
            - 46.
            - g
            - if left > 0. { left + g } else { 0. }
            - if right > 0. { right + g } else { 0. })
        .max(1.);
        if self.desk.playing
            && (!self.results_open
                && self
                    .chart
                    .as_ref()
                    .is_some_and(|c| c.end < c.series.candles.len())
                && !self.busy())
        {
            if now >= self.desk.next {
                self.replay_step(1);
                self.desk.next = now + Duration::from_millis(450);
            }
        } else {
            self.desk.playing = false;
        }
        if self.desk.recalc && !self.desk.moving() && !self.busy() && self.chart.is_some() {
            let plot_width = (center - 78.).max(1.);
            let count = plot::fit_count(plot_width);
            self.pan(0, count);
        }
        if self.desk.floating.as_ref().is_some_and(|(_, time)| {
            self.reduced || now.saturating_duration_since(*time) > Duration::from_millis(160)
        }) {
            self.desk.floating = None;
        }
        if self.desk.moving()
            || self.desk.floating.is_some()
            || self.chart.as_ref().is_some_and(|c| c.flight.is_some())
        {
            w.request_animation_frame();
        }
        if (self.desk.playing || self.desk.message.is_some()) && !self.desk.ticking {
            self.desk.ticking = true;
            let delay = if self.desk.playing {
                self.desk.next.saturating_duration_since(now)
            } else {
                Duration::from_millis(220)
            };
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(delay).await;
                let _ = view.update(cx, |s, cx| {
                    s.desk.ticking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let chart =
            island(r, BG)
                .relative()
                .flex_1()
                .when_some(self.chart.as_ref(), |e, c| {
                    e.child(self.chart_surface(c, cx, center, height - lower - 66.))
                })
                .when_some(self.price_history.as_ref(), |e, p| {
                    e.child(self.price_history_surface(p, w, cx))
                })
                .when(self.board_selected(), |e| {
                    e.child(self.board_surface(w, cx))
                })
                .when(self.archive_selected(), |e| {
                    e.child(self.archive_surface(cx))
                })
                .when(
                    self.chart.is_none()
                        && self.price_history.is_none()
                        && !self.board_selected()
                        && !self.archive_selected(),
                    |e| e.child(self.welcome(cx)),
                )
                .when(
                    (self.chart.is_some() || self.price_history.is_some())
                        && (self.fetch.task.is_some() || !self.data_error.is_empty()),
                    |e| {
                        let pending = self.fetch.task.is_some();
                        let text = if pending {
                            if self.history_request == HistoryRequest::Import {
                                "Opening CSV. Showing the previous chart.".into()
                            } else {
                                "Refreshing. Showing previously loaded history.".into()
                            }
                        } else {
                            format!(
                                "Not refreshed. Showing previously loaded history. {}",
                                self.data_error
                            )
                        };
                        e.child(
                            row()
                                .absolute()
                                .left(px(10.))
                                .bottom(px(34.))
                                .max_w(px((center - 24.).max(60.)))
                                .px_2()
                                .py_1()
                                .gap_2()
                                .rounded(px(7.))
                                .bg(rgb(ACTIVE))
                                .child(div().min_w_0().flex_1().text_size(px(11.)).child(text))
                                .when(pending, |r| {
                                    r.child(button("cancel-refresh", "Cancel", false).on_click(
                                        cx.listener(|s, _, _, cx| {
                                            s.cancel_history();
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when(!pending, |r| {
                                    r.child(button("retry-refresh", "Retry", false).on_click(
                                        cx.listener(|s, _, _, cx| s.load(s.timeframe, cx)),
                                    ))
                                    .child(
                                        button("dismiss-refresh", "Dismiss", false).on_click(
                                            cx.listener(|s, _, _, cx| {
                                                s.data_error.clear();
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                }),
                        )
                    },
                )
                .when_some(self.desk.message.as_ref(), |e, (note, _)| {
                    e.child(
                        row()
                            .absolute()
                            .left(px(14.))
                            .bottom(px(36.))
                            .max_w(px((center - 28.).max(60.)))
                            .rounded(px(8.))
                            .px_3()
                            .py_2()
                            .bg(rgb(ACTIVE))
                            .text_color(rgb(ACCENT))
                            .child(note.clone()),
                    )
                });
        let mut work = row()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_start()
            .child(self.rail(r, cx))
            .child(div().w(px(g)).flex_shrink_0());
        if left > 0. {
            work = work
                .child(
                    island(r, PANEL)
                        .w(px(left))
                        .h_full()
                        .flex_shrink_0()
                        .child(self.assistant(w, cx, (left - 2.).max(254.))),
                )
                .child(
                    row()
                        .id("grip")
                        .w(px(g))
                        .h_full()
                        .flex_shrink_0()
                        .justify_center()
                        .cursor(CursorStyle::ResizeLeftRight)
                        .hover(|e| e.bg(rgb(ACTIVE)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                                s.desk.drag = Some(Drag::Grip {
                                    origin: f32::from(event.position.x),
                                    width: left,
                                });
                                cx.notify();
                            }),
                        ),
                );
        }
        work = work.child(
            col()
                .flex_1()
                .h_full()
                .gap(px(g))
                .child(chart)
                .child(self.drawer(cx, lower, r)),
        );
        if right > 0. {
            work = work.child(div().w(px(g)).flex_shrink_0()).child(
                island(r, PANEL)
                    .w(px(right))
                    .h_full()
                    .flex_shrink_0()
                    .child(self.sidebar(w, cx)),
            );
        }
        col()
            .size_full()
            .bg(rgb(0))
            .p(px(p))
            .gap(px(g))
            .font_family("Inter")
            .text_color(rgb(TEXT))
            .text_size(px(12.5))
            .line_height(px(18.))
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(Self::keys))
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_drag))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    if s.desk.drag.take().is_some() {
                        if let Some(chart) = &mut s.chart {
                            chart.clear_preview();
                        }
                        cx.notify();
                    }
                }),
            )
            .child(self.header(w, cx, r))
            .child(work)
            .when(self.results_open, |e| {
                e.child(
                    row()
                        .id("search-scrim")
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x00000086))
                        .justify_center()
                        .items_start()
                        .pt(px(73.))
                        .occlude()
                        .child(
                            island(14., 0x141414)
                                .w(px((width - 36.).clamp(300., 650.)))
                                .h(px((height - 110.).clamp(330., 485.)))
                                .border_color(rgb(0x303036))
                                .child(self.results(w, cx)),
                        ),
                )
            })
            .when(self.market_ui.access_open, |e| {
                e.child(
                    row()
                        .id("market-access-scrim")
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x000000a8))
                        .justify_center()
                        .items_center()
                        .occlude()
                        .child(
                            island(14., 0x141414)
                                .w(px((width - 36.).clamp(300., 570.)))
                                .max_h(px((height - 34.).max(260.)))
                                .border_color(rgb(0x303036))
                                .child(self.market_access_form(w, cx)),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod native_indicator_status_tests {
    use super::*;
    #[test]
    fn warmup_and_inapplicable_volume_never_report_on() {
        let one = Chart::from_import(
            candel_feed::parse_ohlcv_csv(
                "fixture",
                "Date,Open,High,Low,Close,Volume\n2024-12-10,23,23,23,23,0",
            )
            .unwrap(),
        )
        .unwrap();
        let data = plot::readouts(&one, 0);
        assert_eq!(indicator_state(&one, 0, true, &data), "Needs 20 closes");
        assert_eq!(indicator_state(&one, 2, true, &data), "Intraday only");
        assert_eq!(indicator_state(&one, 4, true, &data), "Needs 15 closes");
        assert_eq!(indicator_state(&one, 5, true, &data), "No visible volume");
        assert_eq!(indicator_state(&one, 0, false, &data), "Off");
    }
}

#[cfg(test)]
mod control_tests {
    use super::*;
    #[test]
    fn cold_start_and_selected_market_buttons_compose_one_interactive_style() {
        let _welcome = primary("welcome-action", "Find a listing");
        let _plain = button("basic", "Pick", false);
        let _ai = icon_palette("inlineAiToggleBtn", "Ask AI", false, IconTint::Accent);
        let _close = icon_palette("winCloseBtn", "", false, IconTint::Danger);
        let _interval = tab_palette(("interval-check", 0_usize), "1D", true, true);
        for selected in [false, true] {
            let _regular = tab(("panel-check", 0_usize), "Details", selected);
            let _market = tab_palette(("filter-check", 0_usize), "Stocks", selected, true);
        }
    }
}
