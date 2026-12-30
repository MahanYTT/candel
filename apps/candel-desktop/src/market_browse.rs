// Bounded, explicitly opened directory browser. No quote requests and no
// hardcoded list pretending to represent the stock universe.
use super::view::{bold, button, col, input, muted, row};
use super::*;
use candel_feed::{BrowseKind, DirectoryPage};
use gpui::Div;
const SIZE: usize = 32;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CatalogSource {
    Market,
    TaiwanIssuers,
}
pub(super) struct BrowseState {
    source: CatalogSource,
    pub(super) issuer_query: Entity<TextInput>,
    issuer_applied: String,
    pub(super) first_hit: gpui::FocusHandle,
    info_open: bool,
    pub jump: Entity<TextInput>,
    lane: Lane,
    kind: Option<BrowseKind>,
    page: Option<DirectoryPage>,
    wanted: usize,
    error: String,
    attempted: bool,
    scroll: ScrollHandle,
}
impl BrowseState {
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_page(&self) -> Option<&DirectoryPage> {
        self.page.as_ref()
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_error(&self) -> &str {
        &self.error
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_pending(&self) -> bool {
        self.lane.task.is_some()
    }
    pub fn new(cx: &mut Context<Terminal>) -> Self {
        Self {
            jump: cx.new(|cx| TextInput::new("Page #", cx)),
            source: CatalogSource::Market,
            issuer_query: cx.new(|cx| TextInput::new("Issuer code or name", cx)),
            issuer_applied: String::new(),
            first_hit: cx.focus_handle().tab_index(0).tab_stop(true),
            info_open: false,

            lane: Lane::default(),
            kind: None,
            page: None,
            wanted: 0,
            error: String::new(),
            attempted: false,
            scroll: ScrollHandle::new(),
        }
    }
}
fn kind_for(index: usize) -> Option<BrowseKind> {
    match index {
        0 => Some(BrowseKind::All),
        1 => Some(BrowseKind::Stocks),
        2 => Some(BrowseKind::Etfs),
        _ => None,
    }
}
fn page_from_input(raw: &str, total: usize, page_size: usize) -> Result<usize, &'static str> {
    let s = raw.trim();
    if page_size == 0 || s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Enter a page number.");
    }
    let Some(p) = s.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
        return Err("Pages start at 1.");
    };
    if p >= total.div_ceil(page_size) {
        return Err("That page is outside this directory.");
    }
    Ok(p)
}
impl Terminal {
    pub(super) fn cancel_catalog(&mut self) -> bool {
        if self.browse.lane.task.is_none() {
            return false;
        }
        self.browse.lane.stop();
        self.browse.error = "Directory request cancelled.".into();
        true
    }
    pub(super) fn focus_taiwan_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.presentation(desk::Panel::Markets, w, cx);
        self.switch_catalog(CatalogSource::TaiwanIssuers, w, cx);
        self.browse
            .issuer_query
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        cx.notify();
    }
    pub(super) fn focus_issuer_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.browse.source != CatalogSource::TaiwanIssuers {
            return;
        }
        if self.browse.issuer_query.read(cx).content.trim() != self.browse.issuer_applied
            || !self.browse.attempted
        {
            self.filter_taiwan_issuers(cx);
            return;
        }
        if self.browse.lane.task.is_none()
            && self.browse.error.is_empty()
            && self
                .browse
                .page
                .as_ref()
                .is_some_and(|p| !p.hits.is_empty())
        {
            self.browse.first_hit.focus(w, cx);
        }
    }
    pub(super) fn file_browse_mode(&mut self) {
        self.browse.source = CatalogSource::Market;
        self.browse.issuer_applied.clear();
    }
    fn switch_catalog(&mut self, source: CatalogSource, w: &mut Window, cx: &mut Context<Self>) {
        if self.browse.source == source && self.browse.attempted {
            return;
        }
        self.browse.source = source;
        self.browse.issuer_applied.clear();
        self.browse.page = None;
        self.browse.info_open = false;
        self.desk.filter = 0;
        self.browse
            .issuer_query
            .update(cx, |field, cx| field.reset(w, cx));
        self.browse.jump.update(cx, |field, cx| field.reset(w, cx));
        self.request_catalog(BrowseKind::All, 0, cx);
    }
    pub(super) fn filter_taiwan_issuers(&mut self, cx: &mut Context<Self>) {
        if self.browse.source != CatalogSource::TaiwanIssuers {
            return;
        }
        let text = self.browse.issuer_query.read(cx).content.trim().to_owned();
        if text.chars().count() > 128 || text.chars().any(char::is_control) {
            self.browse.error = "Use up to 128 characters for an issuer code or name.".into();
            cx.notify();
            return;
        }
        self.browse.issuer_applied = text;
        self.browse.page = None;
        self.request_catalog(kind_for(self.desk.filter).unwrap_or(BrowseKind::All), 0, cx);
    }
    pub(super) fn set_market_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        self.desk.filter = index;
        if let Some(kind) = kind_for(index) {
            if self.browse.kind != Some(kind)
                || (!self.browse.attempted && self.browse.lane.task.is_none())
            {
                self.request_catalog(kind, 0, cx);
            }
        } else if self.browse.lane.task.is_some() {
            self.browse.lane.stop();
            if self.browse.page.is_none() {
                self.browse.attempted = false;
            }
        }
        cx.notify();
    }
    pub(super) fn invalidate_catalog(&mut self, cx: &mut Context<Self>) {
        let previously_open = self.browse.attempted || self.browse.lane.task.is_some();
        self.browse.lane.stop();
        self.browse.page = None;
        self.browse.kind = None;
        self.browse.error.clear();
        self.browse.attempted = false;
        if previously_open {
            if let Some(kind) = kind_for(self.desk.filter) {
                self.request_catalog(kind, 0, cx);
            }
        }
    }
    fn request_catalog(&mut self, kind: BrowseKind, page: usize, cx: &mut Context<Self>) {
        self.browse.lane.stop();
        if self.browse.kind != Some(kind) {
            self.browse.page = None;
        }
        self.browse.kind = Some(kind);
        self.browse.error.clear();
        self.browse.wanted = page;
        self.browse.attempted = true;
        let router = self.router.clone();
        let source = self.browse.source;
        let query = self.browse.issuer_applied.clone();
        let job = self.runtime.spawn(async move {
            match source {
                CatalogSource::Market => router.browse_directory(kind, page, SIZE).await,
                CatalogSource::TaiwanIssuers => {
                    router.twse_issuer_directory(&query, kind, page, SIZE).await
                }
            }
            .map_err(|e| e.to_string())
        });
        let id = self.browse.lane.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let outcome = job
                .await
                .unwrap_or_else(|_| Err("Directory request interrupted.".into()));
            let _ = entity.update(cx, |s, cx| {
                if !s.browse.lane.finish(id)
                    || s.browse.kind != Some(kind)
                    || s.browse.source != source
                {
                    return;
                }
                match outcome {
                    Ok(page) => {
                        s.browse.page = Some(page);
                        s.browse.scroll.set_offset(Default::default());
                    }
                    Err(err) => s.browse.error = err,
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn jump_catalog_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(kind), Some(page)) = (self.browse.kind, self.browse.page.as_ref()) else {
            return;
        };
        let raw = self.browse.jump.read(cx).content.trim();
        match page_from_input(raw, page.total, page.page_size) {
            Ok(n) => {
                self.browse.jump.update(cx, |f, cx| f.reset(w, cx));
                self.request_catalog(kind, n, cx);
            }
            Err(note) => {
                self.browse.error = note.into();
                cx.notify();
            }
        }
    }
    pub(super) fn catalog_sidebar(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let kind = kind_for(self.desk.filter).unwrap_or(BrowseKind::All);
        let noun = if self.browse.source == CatalogSource::TaiwanIssuers && kind == BrowseKind::All
        {
            "issuer"
        } else {
            match kind {
                BrowseKind::All => "stock and ETF",
                BrowseKind::Stocks => "stock",
                BrowseKind::Etfs => "ETF",
            }
        };
        let loading = self.browse.lane.task.is_some();
        let page = self
            .browse
            .page
            .as_ref()
            .filter(|_| self.browse.kind == Some(kind));
        let taiwan = self.browse.source == CatalogSource::TaiwanIssuers;
        let mut frame = col().min_h_0().flex_1().child(
            row()
                .gap_1()
                .p_2()
                .flex_wrap()
                .child(
                    button(
                        "catalog-market-source",
                        if self.imported_directory {
                            "Imported file"
                        } else {
                            "Market directories"
                        },
                        !taiwan,
                    )
                    .on_click(
                        cx.listener(|s, _, w, cx| s.switch_catalog(CatalogSource::Market, w, cx)),
                    ),
                )
                .child(
                    button("catalog-taiwan-source", "Taiwan issuers", taiwan).on_click(
                        cx.listener(|s, _, w, cx| {
                            s.switch_catalog(CatalogSource::TaiwanIssuers, w, cx)
                        }),
                    ),
                ),
        );
        if taiwan {
            frame=frame.child(col().gap_1().px_2()
                .child(muted("Official Taiwan Stock Exchange issuer directory. A company record is not a verified priced security."))
                .child(row().gap_1().child(input(&self.browse.issuer_query,w,cx))
                      .child(button("filter-twse-issuers","Filter",false).on_click(cx.listener(|s,_,_,cx|s.filter_taiwan_issuers(cx))))));
        }
        if !self.browse.attempted && page.is_none() {
            return frame.child(col().p_3().gap_2()
                .child(bold("Stock and ETF directory"))
                .child(muted("Browse actual listings by venue and currency, or search for a ticker above. Browsing does not request prices."))
                .child(button("open-directory","Browse listings",true)
                    .on_click(cx.listener(move|s,_,_,cx|s.request_catalog(kind,0,cx)))));
        }
        if loading {
            frame =
                frame.child(
                    row()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .child(
                            muted(format!(
                                "Loading {noun} directory, page {}…",
                                self.browse.wanted.saturating_add(1)
                            ))
                            .flex_1(),
                        )
                        .child(button("cancel-directory-page", "Cancel", false).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.browse.lane.stop();
                                s.browse.error = "Directory request cancelled.".into();
                                cx.notify();
                            }),
                        )),
                );
        }
        if !self.browse.error.is_empty() {
            frame = frame.child(
                col()
                    .p_2()
                    .gap_1()
                    .child(muted(self.browse.error.clone()))
                    .child(
                        button("retry-directory-page", "Retry page", false).on_click(cx.listener(
                            move |s, _, _, cx| s.request_catalog(kind, s.browse.wanted, cx),
                        )),
                    ),
            );
        }
        let Some(page) = page else {
            return frame;
        };
        let current = page.page;
        let total_pages = page.total.div_ceil(page.page_size.max(1));
        frame = frame
            .child(
                col()
                    .id("catalog-metadata")
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .child(muted(format!(
                        "{} · {} listing records",
                        page.scope, page.total
                    )))
                    .when(
                        page.sources.iter().any(|src| {
                            matches!(src.id, "stocks" | "etf")
                                && src.identifiable_rows.unwrap_or(0) > 0
                        }),
                        |e| e.child(super::view::twelve_credit("directory-data-credit", cx)),
                    )
                    .when(page.partial || page.stale, |e| {
                        e.child(
                            muted(match (page.partial, page.stale) {
                                (true, true) => "Partial coverage; one or more sources are cached.",
                                (true, false) => "Partial coverage: a source is unavailable.",
                                _ => "One or more sources are cached.",
                            })
                            .text_color(gpui::rgb(0xffcb96)),
                        )
                    })
                    .when(!page.sources.is_empty(), |e| {
                        e.child(
                            button(
                                "catalog-provenance",
                                if self.browse.info_open {
                                    "Hide source details"
                                } else {
                                    "Source details"
                                },
                                self.browse.info_open,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.browse.info_open = !s.browse.info_open;
                                cx.notify();
                            })),
                        )
                    })
                    .when(self.browse.info_open, |e| {
                        e.children(page.sources.iter().map(|src| {
                            use candel_feed::DirectorySourceState::*;
                            let state = match src.state {
                                Fresh => "fetched",
                                Stale => "cached",
                                Unavailable => "unavailable",
                                Imported => "local file",
                            };
                            let timestamp = src
                                .retrieved_unix_ms
                                .and_then(|m| i64::try_from(m).ok())
                                .and_then(chrono::DateTime::from_timestamp_millis)
                                .map(|d| format!(" · retrieved {}", d.format("%Y-%m-%d %H:%M UTC")))
                                .unwrap_or_default();
                            let count = src
                                .identifiable_rows
                                .map(|n| format!(" · {n} identifiable records"))
                                .unwrap_or_default();
                            let as_of = src
                                .as_of_date
                                .as_deref()
                                .map(|d| format!("; source report {d}"))
                                .unwrap_or_default();
                            col()
                                .child(muted(format!(
                                    "{}: {state}{count}{as_of}{timestamp}",
                                    src.label
                                )))
                                .when_some(src.warning.clone(), |c, n| c.child(muted(n)))
                        }))
                    })
                    .when_some(page.warning.clone(), |e, note| {
                        e.child(muted(note).text_color(gpui::rgb(0xffcb96)))
                    }),
            )
            .child(
                col()
                    .id("directory-rows")
                    .track_scroll(&self.browse.scroll)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .when(page.hits.is_empty(), |r| {
                        r.child(
                            muted(if taiwan && kind == BrowseKind::All {
                                "No matching issuers in this Taiwan Stock Exchange directory."
                                    .to_owned()
                            } else {
                                format!("No classified {noun} listings in this source.")
                            })
                            .p_2(),
                        )
                    })
                    .children(page.hits.iter().enumerate().map(|(index, hit)| {
                        let selected = hit.clone();
                        let expected_generation = self.browse.lane.generation;
                        self.market_row(
                            format!(
                                "directory-row:{expected_generation}:{index}:{}:{}",
                                hit.symbol,
                                hit.currency.as_deref().unwrap_or("")
                            ),
                            &hit.symbol,
                            if hit.name.is_empty() {
                                "Name not supplied"
                            } else {
                                &hit.name
                            },
                            "Open",
                            &hit.kind,
                            Some(hit),
                        )
                        .when(index == 0, |r| r.track_focus(&self.browse.first_hit))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if s.browse.lane.generation == expected_generation
                                && kind_for(s.desk.filter) == Some(kind)
                                && s.browse.kind == Some(kind)
                                && s.browse.page.as_ref().is_some_and(|p| {
                                    p.page == current && p.hits.get(index) == Some(&selected)
                                })
                            {
                                s.open_listing(selected.clone(), cx);
                            }
                        }))
                    })),
            );
        if total_pages > 0 {
            frame =
                frame.child(
                    col()
                        .p_2()
                        .gap_1()
                        .flex_shrink_0()
                        .child(
                            row()
                                .gap_1()
                                .justify_between()
                                .child(muted(format!("Page {} of {}", current + 1, total_pages)))
                                .when(!loading && current > 0, |r| {
                                    r.child(button("directory-prev", "Previous", false).on_click(
                                        cx.listener(move |s, _, _, cx| {
                                            s.request_catalog(kind, current - 1, cx)
                                        }),
                                    ))
                                })
                                .when(!loading && current + 1 < total_pages, |r| {
                                    r.child(button("directory-next", "Next", false).on_click(
                                        cx.listener(move |s, _, _, cx| {
                                            s.request_catalog(kind, current + 1, cx)
                                        }),
                                    ))
                                }),
                        )
                        .when(total_pages > 2 && !loading, |r| {
                            r.child(row().gap_1().child(input(&self.browse.jump, w, cx)).child(
                                button("directory-jump", "Go to page", false).on_click(
                                    cx.listener(|s, _, w, cx| s.jump_catalog_page(w, cx)),
                                ),
                            ))
                        }),
                );
        }
        frame
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_numbers_cannot_wrap_or_escape_scope() {
        assert_eq!(page_from_input(" 2 ", 33, 32), Ok(1));
        assert_eq!(page_from_input("1", 1, 32), Ok(0));
        for raw in ["0", "-1", "3", "", "18446744073709551616", "1e2", "1.5"] {
            assert!(page_from_input(raw, 33, 32).is_err());
        }
        assert!(page_from_input("1", 0, 32).is_err());
        assert!(page_from_input("1", 100, 0).is_err());
    }
}
