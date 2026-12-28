// Bounded, explicitly opened directory browser. No quote requests and no
// hardcoded list pretending to represent the stock universe.
use super::view::{bold, button, col, input, muted, row};
use super::*;
use candel_feed::{BrowseKind, DirectoryPage};
use gpui::Div;
const SIZE: usize = 32;
pub(super) struct BrowseState {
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
        let job = self.runtime.spawn(async move {
            router
                .browse_directory(kind, page, SIZE)
                .await
                .map_err(|e| e.to_string())
        });
        let id = self.browse.lane.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let outcome = job
                .await
                .unwrap_or_else(|_| Err("Directory request interrupted.".into()));
            let _ = entity.update(cx, |s, cx| {
                if !s.browse.lane.finish(id) || s.browse.kind != Some(kind) {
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
        let noun = match kind {
            BrowseKind::All => "stock and ETF",
            BrowseKind::Stocks => "stock",
            BrowseKind::Etfs => "ETF",
        };
        let loading = self.browse.lane.task.is_some();
        let page = self
            .browse
            .page
            .as_ref()
            .filter(|_| self.browse.kind == Some(kind));
        let mut frame = col().min_h_0().flex_1();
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
                    .px_2()
                    .py_1()
                    .gap_1()
                    .child(muted(format!(
                        "{} · {} listing records",
                        page.scope, page.total
                    )))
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
                            muted(format!("No classified {noun} listings in this source.")).p_2(),
                        )
                    })
                    .children(page.hits.iter().map(|hit| {
                        let selected = hit.clone();
                        let expected_generation = self.browse.lane.generation;
                        self.market_row(
                            format!(
                                "directory-row:{expected_generation}:{}:{}",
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
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if s.browse.lane.generation == expected_generation
                                && kind_for(s.desk.filter) == Some(kind)
                                && s.browse.kind == Some(kind)
                                && s.browse.page.as_ref().is_some_and(|p| {
                                    p.page == current && p.hits.iter().any(|h| h == &selected)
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
