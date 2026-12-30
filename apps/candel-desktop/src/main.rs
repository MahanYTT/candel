// Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod appearance;
mod archive;
mod chart;
mod chart_layout;
mod desk;
mod editor;
mod glyphs;
mod inference;
mod market_board;
mod market_browse;
mod market_ui;
mod observation_export;
mod plot;
mod price_history;
#[cfg(feature = "native-qa")]
mod qa;
#[cfg(feature = "native-qa")]
mod qa_layout;
#[cfg(feature = "native-qa")]
mod qa_market;
#[cfg(feature = "native-qa")]
mod qa_twse;
mod view;
mod watchlist;

// Keep original backend regression tests available without booting an HTTP server.
#[cfg(all(test, feature = "legacy-api-tests"))]
mod paper;
#[cfg(all(test, feature = "legacy-api-tests"))]
mod server;
#[cfg(all(test, feature = "legacy-api-tests"))]
mod updater;

use crate::{
    chart::{Action, Chart, WorkspaceKey, Workspaces},
    editor::TextInput,
    inference::Turn,
};
use candel_core::{Symbol, Timeframe};
use candel_feed::{LoadedSeries, MarketRouter, SearchHit};
use gpui::{
    prelude::*, px, size, App, Bounds, Context, Entity, Focusable, PathPromptOptions, ScrollHandle,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use std::{borrow::Cow, path::PathBuf, sync::Arc, time::Instant};
use tokio::{runtime::Handle, sync::mpsc, task::AbortHandle};

// Cancelling work aborts the HTTP task and invalidates any queued completion.
// Search, data and inference have independent generation counters.
#[derive(Default)]
struct Lane {
    generation: u64,
    task: Option<AbortHandle>,
}
impl Lane {
    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.generation = self.generation.wrapping_add(1);
    }
    fn begin(&mut self, task: AbortHandle) -> u64 {
        self.stop();
        self.task = Some(task);
        self.generation
    }
    fn current(&self, id: u64) -> bool {
        self.task.is_some() && self.generation == id
    }
    fn finish(&mut self, id: u64) -> bool {
        if !self.current(id) {
            return false;
        }
        self.task = None;
        true
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryRequest {
    Replace,
    Refresh,
    Import,
}
enum OpenHistory {
    Ohlcv(Box<Chart>),
    Prices(price_history::PriceHistory),
}
struct Terminal {
    runtime: Handle,
    router: Arc<MarketRouter>,
    market_ui: market_ui::MarketUi,
    archive: archive::OpenArchive,
    board: market_board::Board,
    layout_ui: chart_layout::LayoutUi,
    export_ui: observation_export::ExportUi,
    appearance: appearance::AppearanceUi,
    browse: market_browse::BrowseState,
    search: Entity<TextInput>,
    composer: Entity<TextInput>,
    directory: Lane,
    matches: Vec<SearchHit>,
    match_order: MatchOrder,
    match_rows: Vec<usize>,
    imported_directory: bool,
    search_warning: Option<String>,
    active_match: Option<usize>,
    match_page: usize,
    results_scroll: ScrollHandle,
    last_query: String,
    search_note: String,
    results_open: bool,
    watch: Vec<SearchHit>,
    watch_busy: bool,
    listing: Option<SearchHit>,
    local_path: Option<PathBuf>,
    fetch: Lane,
    timeframe: Timeframe,
    chart: Option<Chart>,
    price_history: Option<price_history::PriceHistory>,
    price_jump: Entity<TextInput>,
    data_error: String,
    history_request: HistoryRequest,
    active_workspace: Option<WorkspaceKey>,
    workspaces: Workspaces,
    bar_style: bool,
    desk: desk::Desk,
    root_focus: gpui::FocusHandle,
    modal_focus: gpui::FocusHandle,
    modal_last: gpui::FocusHandle,
    model_lookup: Lane,
    models: Vec<String>,
    model: Option<String>,
    setup: bool,
    model_note: String,
    generation: Lane,
    context: u64,
    turns: Vec<Turn>,
    scroll: ScrollHandle,
    reduced: bool,
    chat_open: bool,
    #[cfg(feature = "native-qa")]
    qa_files: Option<qa::Files>,
    line_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<gpui::Pixels>>>>,
}
impl Terminal {
    fn new(runtime: Handle, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Search company or ticker", cx));
        cx.subscribe(&search, |this, _, _: &editor::TextEdited, cx| {
            this.query_edited(cx);
        })
        .detach();
        let mut this = Self {
            runtime,
            router: Arc::new(MarketRouter::new()),
            market_ui: market_ui::MarketUi::new(cx),
            archive: archive::OpenArchive::new(),
            board: market_board::Board::new(cx),
            layout_ui: chart_layout::LayoutUi::default(),
            export_ui: observation_export::ExportUi::default(),
            appearance: appearance::AppearanceUi::default(),
            browse: market_browse::BrowseState::new(cx),
            search,
            composer: cx.new(|cx| TextInput::new("Ask about the chart…", cx)),
            directory: Lane::default(),
            matches: vec![],
            match_order: MatchOrder::Relevance,
            match_rows: vec![],
            imported_directory: false,
            search_warning: None,
            active_match: None,
            match_page: 0,
            results_scroll: ScrollHandle::new(),
            last_query: String::new(),
            search_note: String::new(),
            results_open: false,
            watch: vec![],
            watch_busy: false,
            listing: None,
            local_path: None,
            fetch: Lane::default(),
            timeframe: Timeframe::Days(1),
            chart: None,
            price_history: None,
            price_jump: cx.new(|cx| TextInput::new("Row #, date, or UTC instant", cx)),
            data_error: String::new(),
            history_request: HistoryRequest::Replace,
            active_workspace: None,
            workspaces: Workspaces::default(),
            bar_style: true,
            desk: desk::Desk::default(),
            root_focus: cx.focus_handle().tab_stop(false),
            modal_focus: cx.focus_handle().tab_stop(false),
            modal_last: cx.focus_handle().tab_index(0).tab_stop(true),
            model_lookup: Lane::default(),
            models: vec![],
            model: None,
            setup: false,
            model_note: String::new(),
            generation: Lane::default(),
            context: 0,
            turns: vec![],
            scroll: ScrollHandle::new(),
            reduced: false,
            chat_open: true,
            #[cfg(feature = "native-qa")]
            qa_files: None,
            line_bounds: Default::default(),
        };
        if let Err(message) = &this.archive.report {
            this.data_error = message.clone();
        }
        this.watch_update(None, cx);
        this
    }

    fn query_edited(&mut self, cx: &mut Context<Self>) {
        let field = self.search.read(cx);
        let query = field.content.trim().to_owned();
        if field.marked_range.is_some() {
            self.directory.stop();
            self.results_open = true;
            self.last_query.clear();
            self.matches.clear();
            self.active_match = None;
            self.match_rows.clear();
            self.search_warning = None;
            self.search_note = "Finish composing to search.".into();
            cx.notify();
            return;
        }
        // Programmatic field updates may have already submitted this exact query.
        if self.results_open
            && self.last_query == query
            && (!query.is_empty() || self.matches.is_empty())
        {
            return;
        }
        self.start_lookup(query, None, true, cx);
    }

    fn lookup(&mut self, query: String, cx: &mut Context<Self>) {
        self.lookup_request(query, None, cx);
    }
    fn lookup_request(&mut self, query: String, exact: Option<Symbol>, cx: &mut Context<Self>) {
        self.start_lookup(query, exact, false, cx);
    }
    fn start_lookup(
        &mut self,
        query: String,
        exact: Option<Symbol>,
        debounce: bool,
        cx: &mut Context<Self>,
    ) {
        if self.chart.as_ref().is_some_and(|c| c.flight.is_some()) {
            self.cancel();
        }
        self.directory.stop();
        self.matches.clear();
        self.match_rows.clear();
        self.search_warning = None;
        self.active_match = None;
        self.match_page = 0;
        self.results_scroll.set_offset(Default::default());
        self.results_open = true;
        cx.notify();
        let query = query.trim().to_owned();
        self.last_query = query.clone();
        if let Some(hint) = search_hint(&query, debounce) {
            self.search_note = hint.into();
            return;
        }
        self.search_note = if debounce {
            "Searching market directories. The first lookup can take a few seconds.".into()
        } else {
            format!("Loading or searching market directories for {query}. The first lookup can take a few seconds.")
        };
        let router = self.router.clone();
        let job = self.runtime.spawn(async move {
            if debounce {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            router.discover(&query).await.map_err(|e| e.to_string())
        });
        let id = self.directory.begin(job.abort_handle());
        cx.spawn(async move |entity, cx| {
            let outcome = job
                .await
                .unwrap_or_else(|_| Err("Directory lookup interrupted.".into()));
            let _ = entity.update(cx, |this, cx| {
                if !this.directory.finish(id)
                    || !this.results_open
                    || this.search.read(cx).marked_range.is_some()
                    || this.search.read(cx).content.trim() != this.last_query
                {
                    return;
                }
                match outcome {
                    Ok(report) => {
                        let hits = report.hits;
                        if let Some(expected) = exact {
                            if hits.len() == 1
                                && hits[0].symbol == expected
                                && hits[0].currency.as_deref() == Some("USD")
                            {
                                this.open_listing(hits[0].clone(), cx);
                            } else {
                                this.search_note =
                                    "Coinbase did not verify BTC-USD. No chart was loaded.".into();
                                cx.notify();
                            }
                            return;
                        }
                        this.match_rows = this.match_order.indices(&hits);
                        this.matches = hits;
                        this.active_match = None;
                        this.search_note = if this.matches.is_empty() {
                            format!(
                                "No matches in {}. Try an exact ticker or EXCHANGE:TICKER.",
                                report.scope
                            )
                        } else {
                            format!(
                                "{} · {} listing records searched. Choose the venue and currency.",
                                report.scope, report.indexed
                            )
                        };
                        let mut warnings = report.warning.into_iter().collect::<Vec<_>>();
                        if report.truncated {
                            warnings.push(
                                "Result limit reached. Refine the name or search an exact venue."
                                    .into(),
                            );
                        }
                        this.search_warning = (!warnings.is_empty()).then(|| warnings.join(" "));
                    }
                    Err(err) => this.search_note = err,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn history_allowed(hit: &SearchHit) -> bool {
        use candel_feed::ReferenceProvider as P;
        hit.market_provider_id() == Some("twelve")
            || matches!(
                (
                    hit.reference_provider.as_ref(),
                    hit.symbol.exchange.as_str()
                ),
                (Some(P::Coinbase), "COINBASE") | (Some(P::Binance), "BINANCE")
            )
    }
    fn twse_allowed(hit: &SearchHit) -> bool {
        matches!(hit.market_provider_id(), Some("twelve" | "twse"))
            && candel_feed::twse_eligibility(hit)
    }
    fn reference_notice(hit: &SearchHit) -> String {
        let currency = hit.currency.as_deref().unwrap_or("not supplied");
        let extra = if Self::twse_allowed(hit) {
            " You can request the Taiwan Stock Exchange published close under Details."
        } else if candel_feed::twse_openfigi_eligible(hit) {
            " Details offers an optional OpenFIGI listing check and an official dated Taiwan Stock Exchange close."
        } else {
            ""
        };
        format!("This directory record identifies {} ({}; currency {}). Its source does not verify a priced chart. No price request was sent. Open a matching market-data listing to check history.{}",hit.symbol,if hit.kind.is_empty(){"classification not supplied"}else{&hit.kind},currency,extra)
    }
    fn open_listing(&mut self, hit: SearchHit, cx: &mut Context<Self>) {
        self.board.active = false;
        if self.listing.as_ref() != Some(&hit) {
            self.market_ui.clear_quote();
        }
        self.listing = Some(hit);
        self.local_path = None;
        self.load(Timeframe::Days(1), cx);
    }
    fn import_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.read_csv(path, HistoryRequest::Import, cx);
    }
    fn read_csv(&mut self, path: PathBuf, kind: HistoryRequest, cx: &mut Context<Self>) {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
        {
            self.desk.notice(
                "Choose a .csv file with dated or time-stamped OHLC prices; volume is optional.",
            );
            cx.notify();
            return;
        }
        let source = path.clone();
        self.history_request = kind;
        if kind == HistoryRequest::Refresh {
            self.data_error.clear();
        }
        let job = self.runtime.spawn(async move {
            tokio::task::spawn_blocking(move || {
                let data =
                    candel_feed::read_observed_ohlcv_csv(&source).map_err(|e| e.to_string())?;
                let basis = match data.time_basis {
                    candel_feed::OhlcvTimeBasis::SessionDate => chart::LocalBasis::SessionDates,
                    candel_feed::OhlcvTimeBasis::UtcInstant => chart::LocalBasis::UtcObservations,
                };
                let view = if data.missing_volumes() == 0 {
                    let data = data.into_complete().map_err(|e| e.to_string())?;
                    OpenHistory::Ohlcv(Box::new(Chart::from_import(data)?))
                } else {
                    OpenHistory::Prices(price_history::PriceHistory::local(data)?)
                };
                Ok::<_, String>((basis, view))
            })
            .await
            .map_err(|_| "CSV import interrupted.".to_string())?
        });
        let generation = self.fetch.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let outcome = job
                .await
                .unwrap_or_else(|_| Err("CSV import interrupted.".into()));
            let _ = entity.update(cx, |this, cx| {
                if !this.fetch.finish(generation) {
                    return;
                }
                match outcome {
                    Ok((basis, view)) => {
                        this.board.active = false;
                        this.invalidate();
                        this.directory.stop();
                        this.results_open = false;
                        this.matches.clear();
                        this.active_match = None;
                        this.desk.reset_tool();
                        this.desk.playing = false;
                        this.desk.recalc = true;
                        if kind != HistoryRequest::Refresh {
                            this.desk.drawer = None;
                        }
                        this.market_ui.clear_quote();
                        this.listing = None;
                        let key = WorkspaceKey::File(path.clone(), basis);
                        this.local_path = Some(path);
                        // Provider timeframe selection is inactive for every local file.
                        this.timeframe = Timeframe::Days(1);
                        match view {
                            OpenHistory::Ohlcv(chart) => this.accept_chart(key, *chart),
                            OpenHistory::Prices(data) => this.accept_price_history(key, data),
                        }
                        this.data_error.clear();
                    }
                    Err(err) => {
                        if (this.chart.is_some() || this.price_history.is_some())
                            && kind == HistoryRequest::Refresh
                        {
                            this.data_error = format!("CSV refresh failed: {err}");
                        } else if this.chart.is_some()
                            || this.price_history.is_some()
                            || this.archive_selected()
                            || this.board_selected()
                        {
                            this.desk.notice(format!("CSV not opened: {err}"));
                        } else {
                            this.data_error = format!("CSV not opened: {err}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn edit_chart(&mut self, action: Action, cx: &mut Context<Self>) {
        self.cancel();
        self.desk.reset_tool();
        self.desk.playing = false;
        self.context = self.context.wrapping_add(1);
        for turn in &mut self.turns {
            turn.offer = None;
        }
        let result = if let Some(c) = &mut self.chart {
            c.clear_preview();
            c.apply(action, false, Instant::now())
        } else {
            Err("Open a chart to edit drawings.".to_string())
        };
        if let Ok(Some(note)) | Err(note) = result {
            self.desk.notice(note);
        }
        cx.notify();
    }
    fn import(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "native-qa")]
        if let Some(path) = self.qa_files.as_ref().map(|f| f.csv.clone()) {
            self.import_path(path, cx);
            return;
        }
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open price CSV (OHLC; volume optional)".into()),
        });
        cx.spawn(async move |entity, cx| match response.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    let _ = entity.update(cx, |this, cx| {
                        this.import_path(path, cx);
                    });
                }
            }
            Ok(Ok(None)) => {}
            _ => {
                let _ = entity.update(cx, |this, cx| {
                    this.results_open = true;
                    this.matches.clear();
                    this.search_note = "The file picker could not open.".into();
                    cx.notify();
                });
            }
        })
        .detach();
    }
    fn forget_displayed_chart(&mut self) {
        self.layout_ui.changed_chart();
        self.price_history = None;
        if let (Some(key), Some(chart)) = (self.active_workspace.take(), self.chart.take()) {
            self.workspaces.remember(key, &chart);
        }
    }
    fn accept_chart(&mut self, key: WorkspaceKey, mut chart: Chart) {
        let missing = if let Some(current) = self
            .chart
            .as_mut()
            .filter(|_| self.active_workspace.as_ref() == Some(&key))
        {
            self.desk.recalc = false;
            current.refresh(chart)
        } else {
            self.forget_displayed_chart();
            let missing = self
                .workspaces
                .take(&key)
                .map(|view| {
                    self.desk.recalc = false;
                    chart.restore_view(view)
                })
                .unwrap_or(0);
            self.chart = Some(chart);
            self.active_workspace = Some(key);
            missing
        };
        if missing > 0 {
            self.desk.notice(format!("{missing} drawing(s) could not be restored: their bars or indicator history are no longer available."));
        }
    }
    fn cancel_history(&mut self) {
        if self.fetch.task.is_none() {
            return;
        }
        self.fetch.stop();
        if self.chart.is_none() && self.price_history.is_none() {
            self.data_error = "Request cancelled.".into();
        } else if self.history_request == HistoryRequest::Refresh {
            self.data_error = "Refresh cancelled.".into();
        } else {
            self.desk
                .notice("Request cancelled. Your chart is unchanged.");
        }
    }
    fn load(&mut self, tf: Timeframe, cx: &mut Context<Self>) {
        let requested = self.listing.clone();
        if let Some(path) = self.local_path.clone() {
            if tf != self.timeframe {
                self.desk.notice(
                    "CSV timestamps are shown as supplied. Import another dataset to change them.",
                );
                cx.notify();
                return;
            }
            self.read_csv(path, HistoryRequest::Refresh, cx);
            return;
        }
        if let Some(hit) = requested.as_ref().filter(|h| !Self::history_allowed(h)) {
            // Listing identity is not a paid-data authorization or a price.
            // No provider task is created for directory-only or legacy records.
            self.fetch.stop();
            self.directory.stop();
            self.results_open = false;
            self.invalidate();
            self.desk.reset_tool();
            self.desk.playing = false;
            self.forget_displayed_chart();
            self.desk.recalc = true;
            self.history_request = HistoryRequest::Replace;
            self.timeframe = tf;
            self.data_error = Self::reference_notice(hit);
            cx.notify();
            return;
        }
        let key = if let Some(hit) = &requested {
            WorkspaceKey::Listing(hit.symbol.clone(), hit.currency.clone(), tf)
        } else {
            return;
        };
        let retaining = self.active_workspace.as_ref() == Some(&key)
            && (self.chart.is_some() || self.price_history.is_some());
        self.history_request = if retaining {
            HistoryRequest::Refresh
        } else {
            HistoryRequest::Replace
        };
        self.directory.stop();
        self.results_open = false;
        self.invalidate();
        self.desk.reset_tool();
        self.desk.playing = false;
        if !retaining {
            self.desk.recalc = true;
            self.desk.drawer = None;
            self.forget_displayed_chart();
        }
        self.timeframe = tf;
        self.data_error.clear();
        let router = self.router.clone();
        let job = self.runtime.spawn(async move {
            let hit = requested.ok_or_else(|| "Select an instrument first.".to_owned())?;
            let result = router
                .fetch_listing_history(&hit, tf, 300)
                .await
                .map_err(|e| e.to_string())?;
            match result {
                candel_feed::ListingHistory::Ohlcv(series)
                    if matches_symbol(&series, &hit.symbol) =>
                {
                    Chart::new(series, tf).map(Box::new).map(OpenHistory::Ohlcv)
                }
                candel_feed::ListingHistory::Ohlcv(_) => {
                    Err("Provider returned a different listing. Chart withheld.".into())
                }
                candel_feed::ListingHistory::PriceOnly(data) => {
                    price_history::PriceHistory::verified(data, &hit, tf).map(OpenHistory::Prices)
                }
            }
        });
        let id = self.fetch.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = job
                .await
                .unwrap_or_else(|_| Err("Series request interrupted.".into()));
            let _ = entity.update(cx, |this, cx| {
                if !this.fetch.finish(id) {
                    return;
                }
                match result {
                    Ok(OpenHistory::Prices(data)) => this.accept_price_history(key, data),
                    Ok(OpenHistory::Ohlcv(chart)) => {
                        this.accept_chart(key, *chart);
                    }
                    Err(err) => {
                        this.data_error = err;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn watch_toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(hit) = self.listing.clone() {
            let pin = !self
                .watch
                .iter()
                .any(|other| watchlist::same_listing(other, &hit));
            self.watch_update(Some((hit, pin)), cx);
        }
    }
    fn watch_update(&mut self, change: Option<(SearchHit, bool)>, cx: &mut Context<Self>) {
        if self.watch_busy {
            self.desk
                .notice("Updating your watchlist. Try again in a moment.");
            cx.notify();
            return;
        }
        let editing = change.is_some();
        self.watch_busy = true;
        let job = self.runtime.spawn_blocking(move || {
            let path = watchlist::path()?;
            match change {
                Some((hit, pin)) => watchlist::set(&path, &hit, pin),
                None => watchlist::load(&path),
            }
        });
        cx.spawn(async move |entity, cx| {
            let result = job
                .await
                .map_err(|_| "watchlist task interrupted".to_owned())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = entity.update(cx, |this, cx| {
                this.watch_busy = false;
                match result {
                    Ok(listings) => this.watch = listings,
                    Err(error) => {
                        let action = if editing { "not saved" } else { "not loaded" };
                        this.desk.notice(format!("Watchlist {action}: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn discover(&mut self, cx: &mut Context<Self>) {
        self.setup = true;
        self.models.clear();
        self.model_note = "Checking 127.0.0.1:11434…".into();
        let job = self.runtime.spawn(inference::models());
        let id = self.model_lookup.begin(job.abort_handle());
        cx.spawn(async move |entity, cx| {
            let result = job
                .await
                .unwrap_or_else(|_| Err("Ollama lookup interrupted.".into()));
            let _ = entity.update(cx, |this, cx| {
                if !this.model_lookup.finish(id) {
                    return;
                }
                match result {
                    Ok(models) => {
                        this.models = models;
                        this.model_note = "Choose a model to start chatting.".into();
                    }
                    Err(err) => this.model_note = err,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn busy(&self) -> bool {
        self.generation.task.is_some() || self.chart.as_ref().is_some_and(|c| c.flight.is_some())
    }
    fn cancel(&mut self) {
        if self.busy() {
            self.generation.stop();
            if let Some(chart) = &mut self.chart {
                chart.cancel();
            }
            if let Some(last) = self.turns.last_mut() {
                last.stop("Stopped");
            }
        }
    }
    fn invalidate(&mut self) {
        self.export_ui.chart_changed();
        self.cancel();
        self.context = self.context.wrapping_add(1);
        for turn in &mut self.turns {
            turn.offer = None;
        }
    }
    fn pan(&mut self, step: isize, count: usize) {
        self.invalidate();
        self.desk.recalc = false;
        self.desk.first = None;
        self.desk.second = None;
        if let Some(chart) = &mut self.chart {
            chart.reposition(step, count);
        }
    }
    fn apply(&mut self, action: Action) {
        if self.chart.is_some() {
            self.directory.stop();
            self.results_open = false;
        }
        if let Some(chart) = &mut self.chart {
            chart.clear_preview();
            chart.settings.hidden = false;
        }
        self.desk.reset_tool();
        self.desk.playing = false;
        let result = if let Some(data) = &self.price_history {
            if action == Action::Summary {
                Ok(Some(data.summary()))
            } else {
                Err("Reported prices are available, but this source did not supply complete volume. Native drawing and research tools require a full OHLCV chart.".into())
            }
        } else {
            self.chart
                .as_mut()
                .ok_or_else(|| "Choose a listing or open a CSV first.".to_owned())
                .and_then(|c| c.apply(action, !self.reduced, Instant::now()))
        };
        if let Some(t) = self.turns.last_mut() {
            match result {
                Ok(Some(detail)) => {
                    t.answer = detail;
                    t.status = "Chart".into();
                }
                Ok(None) => t.status = format!("Drawing · {}", action.label()),
                Err(err) => {
                    t.answer = err;
                    t.stop("No change");
                }
            }
        }
        self.scroll.scroll_to_bottom();
    }
    fn finish_flight(&mut self, now: Instant) {
        if let Some(reply) = self
            .chart
            .as_mut()
            .and_then(|chart| chart.finish(now, self.reduced))
        {
            if let Some(t) = self.turns.last_mut() {
                t.status = "Placed on chart".into();
                t.answer = reply;
            }
            self.scroll.scroll_to_bottom();
        }
    }
    fn draw(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.setup = false;
        self.chat_open = true;
        self.new_turn(action.label());
        self.apply(action);
        cx.notify();
    }
    fn new_turn(&mut self, prompt: String) {
        self.desk.floating = Some((String::new(), Instant::now()));
        if self.turns.len() >= 60 {
            self.turns.remove(0);
        }
        let mut turn = Turn::new(prompt, self.context);
        turn.twelve_chart_data = self.uses_twelve_history();
        self.turns.push(turn);
        self.scroll.scroll_to_bottom();
    }
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.composer.read(cx).marked_range.is_some() {
            return;
        }
        let prompt = self.composer.read(cx).content.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        self.composer
            .update(cx, |input, cx| input.reset(window, cx));
        self.setup = false;
        self.new_turn(prompt.clone());
        cx.notify();
        if let Some(action) = Action::parse(&prompt) {
            self.apply(action);
            return;
        }
        let Some(model) = self.model.clone() else {
            if let Some(last) = self.turns.last_mut() {
                last.status = "Chart commands".into();
                last.answer="Use “mark high and low”, “ema 20”, “sma 50”, “summary” or “undo”. For free-form questions, connect a local Ollama model.".into();
            }
            self.composer.update(cx, |input, cx| {
                use gpui::EntityInputHandler;
                input.replace_text_in_range(None, &prompt, window, cx);
            });
            return;
        };
        let snapshot = self
            .chart
            .as_ref()
            .map(|c| {
                let source = if self.local_path.is_some() {
                    "Imported local OHLCV CSV; observation times as supplied"
                } else {
                    c.series.source_label.as_str()
                };
                let currency = self
                    .listing
                    .as_ref()
                    .and_then(|h| h.currency.as_deref())
                    .unwrap_or("not supplied");
                format!(
                    "{}\nSource: {}\nCurrency: {}\nHistorical bars, not a live quote.",
                    c.model_summary(),
                    source.chars().take(400).collect::<String>(),
                    currency
                )
            })
            .or_else(|| {
                self.price_history.as_ref().map(|p| {
                    format!(
                        "{}\nSource: {}",
                        p.summary(),
                        if p.local_basis().is_some() {
                            "User-selected local CSV, currency not established".to_owned()
                        } else {
                            p.data.source_label()
                        }
                    )
                })
            })
            .unwrap_or_else(|| {
                "No chart is loaded. There are no prices or listings to analyze.".into()
            });
        let history = self
            .turns
            .iter()
            .rev()
            .skip(1)
            .filter(|t| {
                t.context == self.context && !t.error && t.from_model && !t.answer.trim().is_empty()
            })
            .take(6)
            .map(|t| {
                (
                    t.prompt.chars().take(1200).collect(),
                    t.answer.chars().take(2400).collect(),
                )
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if let Some(last) = self.turns.last_mut() {
            last.status = "Waiting for Ollama…".into();
            last.from_model = true;
        }
        let (tx, mut rx) = mpsc::channel(24);
        let job = self
            .runtime
            .spawn(inference::chat(model, snapshot, history, prompt, tx));
        let id = self.generation.begin(job.abort_handle());
        cx.spawn(async move |entity, cx| {
            while let Some(mut chunk) = rx.recv().await {
                while let Ok(next) = rx.try_recv() {
                    chunk.push_str(&next);
                }
                if entity
                    .update(cx, |this, cx| {
                        if !this.generation.current(id) {
                            return false;
                        }
                        let pinned = this.scroll.max_offset().y + this.scroll.offset().y <= px(48.);
                        if let Some(t) = this.turns.last_mut() {
                            t.answer.push_str(&chunk);
                            t.status = "Responding".into();
                        }
                        if pinned {
                            this.scroll.scroll_to_bottom();
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    return;
                }
            }
            let result = job
                .await
                .unwrap_or_else(|_| Err("Model task ended unexpectedly.".into()));
            let _ = entity.update(cx, |this, cx| {
                if !this.generation.finish(id) {
                    return;
                }
                if let Some(t) = this.turns.last_mut() {
                    match result {
                        Ok(()) => t.finish_model(),
                        Err(err) => t.stop(&err),
                    }
                    if this.chart.is_none() {
                        t.offer = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MatchOrder {
    Relevance,
    Ticker,
    Venue,
}
impl MatchOrder {
    fn next(self) -> Self {
        match self {
            Self::Relevance => Self::Ticker,
            Self::Ticker => Self::Venue,
            Self::Venue => Self::Relevance,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Relevance",
            Self::Ticker => "Ticker",
            Self::Venue => "Venue",
        }
    }
    fn indices(self, hits: &[SearchHit]) -> Vec<usize> {
        let mut rows: Vec<_> = (0..hits.len()).collect();
        if self != Self::Relevance {
            rows.sort_by(|&a, &b| {
                let (a, b) = (&hits[a], &hits[b]);
                let primary = match self {
                    Self::Ticker => a.symbol.ticker.cmp(&b.symbol.ticker),
                    Self::Venue => a.symbol.exchange.cmp(&b.symbol.exchange),
                    Self::Relevance => unreachable!(),
                };
                primary
                    .then_with(|| a.symbol.ticker.cmp(&b.symbol.ticker))
                    .then_with(|| a.symbol.exchange.cmp(&b.symbol.exchange))
                    .then_with(|| a.currency.cmp(&b.currency))
                    .then_with(|| a.name.cmp(&b.name))
            });
        }
        rows
    }
}
const SEARCH_PAGE: usize = 20;
fn search_hint(query: &str, automatic: bool) -> Option<&'static str> {
    if query.is_empty() {
        Some("Enter a company name, ticker or EXCHANGE:TICKER.")
    } else if query.len() > 256 || query.chars().any(char::is_control) {
        Some("Enter a company name or ticker up to 256 bytes without control characters.")
    } else if automatic && query.chars().count() < 2 {
        Some("Press Enter for a one-character ticker, or keep typing.")
    } else {
        None
    }
}
/// Absolute indexes into one directory snapshot, never a second paid search.
fn page_bounds(total: usize, page: usize) -> std::ops::Range<usize> {
    let first = page.min(total.saturating_sub(1) / SEARCH_PAGE) * SEARCH_PAGE;
    first..first.saturating_add(SEARCH_PAGE).min(total)
}
fn next_search_match(len: usize, active: Option<usize>, key: &str) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    let active = active.filter(|&i| i < len);
    match key {
        "up" => Some(active.map_or(last, |i| i.saturating_sub(1))),
        "down" => Some(active.map_or(0, |i| (i + 1).min(last))),
        "pageup" => Some(active.unwrap_or(0).saturating_sub(SEARCH_PAGE)),
        "pagedown" => Some(active.unwrap_or(0).saturating_add(SEARCH_PAGE).min(last)),
        _ => None,
    }
}
fn matches_symbol(series: &LoadedSeries, requested: &Symbol) -> bool {
    series.symbol == *requested
}

fn main() {
    let verify = std::env::args_os().any(|arg| arg == "--verify-native");
    #[cfg(feature = "native-qa")]
    let live_market = std::env::args_os().any(|arg| arg == "--live-public-market");
    #[cfg(feature = "native-qa")]
    let live_twse = std::env::args_os().any(|arg| arg == "--live-public-twse");
    #[cfg(feature = "native-qa")]
    let live_figi = std::env::args_os().any(|arg| arg == "--live-public-twse-openfigi");
    #[cfg(feature = "native-qa")]
    if (live_market || live_twse || live_figi)
        && (!verify
            || [live_market, live_twse, live_figi]
                .into_iter()
                .filter(|v| *v)
                .count()
                != 1
            || std::env::var_os("TWELVE_DATA_API_KEY").is_some()
            || std::env::var_os("CANDEL_DATA_DIR")
                .filter(|p| !p.is_empty())
                .is_none())
    {
        eprintln!("Public smoke requires --verify-native, an isolated CANDEL_DATA_DIR, and TWELVE_DATA_API_KEY unset.");
        std::process::exit(2);
    }
    #[cfg(feature = "native-qa")]
    let status = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    #[cfg(feature = "native-qa")]
    let app_status = status.clone();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Tokio runtime");
    let handle = runtime.handle().clone();
    gpui_platform::application().run(move |cx: &mut App| {
        editor::bind(cx);
        let fonts: Vec<Cow<'static, [u8]>> = vec![
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf").as_slice()),
        ];
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("Using system fonts: {e}");
        }
        let mut frame = if verify {
            size(px(1420.), px(860.))
        } else {
            size(px(1500.), px(920.))
        };
        if let Some(display) = cx.primary_display() {
            let bounds = display.bounds();
            frame.width = frame.width.min(bounds.size.width * 0.94);
            frame.height = frame.height.min(bounds.size.height * 0.88);
        }
        #[cfg(feature = "native-qa")]
        if verify && std::env::args_os().any(|a| a == "--compact") {
            frame = size(px(900.), px(590.));
        }
        let bounds = Bounds::centered(None, frame, cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let opening = cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Candel".into()),
                    appears_transparent: cfg!(target_os = "windows"),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(560.))),
                show: !verify,
                focus: !verify,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let app = Terminal::new(handle, cx);
                    if !verify {
                        app.root_focus.focus(window, cx);
                    }
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let handle = opening.await.expect("GPUI window");
            if verify {
                cx.update_window(handle.into(), |_, window, _| window.resize(frame))
                    .expect("Size hidden surface");
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(160))
                    .await;
                cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx))
                    .expect("Native draw");
                #[cfg(feature = "native-qa")]
                {
                    if live_twse || live_figi {
                        app_status.store(
                            qa_twse::run(handle, cx, live_figi).await,
                            std::sync::atomic::Ordering::Release,
                        );
                    } else if live_market {
                        let passed = qa_market::run(handle, cx).await;
                        app_status.store(passed, std::sync::atomic::Ordering::Release);
                    } else if std::env::args_os().any(|a| a == "--flow") {
                        qa::flows(handle, cx).await;
                    } else {
                        qa::exercise(handle, cx);
                    }
                }
                cx.update(|cx| cx.quit());
            } else {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
    runtime.shutdown_background();
    #[cfg(feature = "native-qa")]
    if !status.load(std::sync::atomic::Ordering::Acquire) {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_debounces_but_explicit_one_letter_tickers_work() {
        assert!(search_hint("F", true).is_some());
        assert!(search_hint("F", false).is_none());
        assert!(search_hint("TSX:TD", true).is_none());
        assert!(search_hint("", false).is_some());
        assert!(search_hint("A\nB", false).is_some());
        assert!(search_hint(&"é".repeat(129), false).is_some());
    }
    #[test]
    fn result_sort_preserves_provider_relevance_and_distinct_currencies() {
        let mk = |ex: &str, ticker: &str, ccy: &str| SearchHit {
            reference_provider: None,
            symbol: Symbol::new(ex, ticker),
            exchange_name: ex.into(),
            name: ticker.into(),
            kind: "Stock".into(),
            currency: Some(ccy.into()),
            source: "fixture".into(),
        };
        let rows = [
            mk("XTSE", "ZZ", "CAD"),
            mk("XNYS", "ZZ", "USD"),
            mk("XTSE", "AA", "CAD"),
            mk("XTSE", "AA", "USD"),
        ];
        assert_eq!(MatchOrder::Relevance.indices(&rows), vec![0, 1, 2, 3]);
        assert_eq!(MatchOrder::Ticker.indices(&rows), vec![2, 3, 1, 0]);
        assert_eq!(MatchOrder::Venue.indices(&rows), vec![1, 2, 3, 0]);
    }
    #[test]
    fn keyboard_cursors_never_address_stale_or_offscreen_pages() {
        assert_eq!(next_search_match(0, Some(99), "down"), None);
        assert_eq!(next_search_match(43, None, "down"), Some(0));
        assert_eq!(next_search_match(43, None, "up"), Some(42));
        assert_eq!(next_search_match(43, Some(20), "up"), Some(19));
        assert_eq!(next_search_match(43, Some(19), "down"), Some(20));
        assert_eq!(next_search_match(43, Some(41), "pagedown"), Some(42));
        assert_eq!(next_search_match(43, Some(4), "pageup"), Some(0));
        assert_eq!(next_search_match(3, Some(5), "down"), Some(0));
        assert_eq!(next_search_match(3, Some(1), "left"), None);
    }
    #[test]
    fn search_pages_have_no_holes_or_wraparound() {
        for total in [0usize, 1, 19, 20, 21, 40, 1003] {
            let pages = total.div_ceil(SEARCH_PAGE).max(1);
            let across: Vec<_> = (0..pages).flat_map(|p| page_bounds(total, p)).collect();
            assert_eq!(across, (0..total).collect::<Vec<_>>());
            assert_eq!(
                page_bounds(total, usize::MAX),
                page_bounds(total, pages - 1)
            );
        }
    }
    #[tokio::test]
    async fn stale_cancelled_and_duplicate_completions_are_discarded() {
        let mut lane = Lane::default();
        let a = tokio::spawn(std::future::pending::<()>());
        let b = tokio::spawn(async {});
        let old = lane.begin(a.abort_handle());
        let fresh = lane.begin(b.abort_handle());
        assert!(a.await.unwrap_err().is_cancelled());
        assert!(!lane.finish(old));
        assert!(lane.finish(fresh));
        assert!(!lane.finish(fresh));
        let c = tokio::spawn(async {});
        let pending = lane.begin(c.abort_handle());
        lane.stop();
        assert!(!lane.finish(pending));
    }
}
