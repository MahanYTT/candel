// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// Declarative local chart layout: opening it never selects a market or CSV,
// obtains a credential, fetches data, or deserializes a price series.
use super::{
    chart::ChartView,
    view::{bold, button, col, muted, row},
    *,
};
use candel_store::atomic_file;
use gpui::{div, Div};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
const FORMAT: &str = "candel_chart_layout";
const SUFFIX: &str = ".candel-layout.json";
const MAX_BYTES: usize = 32 * 1024;
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
enum Identity {
    TwelveData {
        ticker: String,
        mic: String,
        currency: String,
        interval: Timeframe,
    },
    CoinbaseExchange {
        product: String,
        currency: String,
        interval: Timeframe,
    },
    BinanceSpot {
        product: String,
        currency: String,
        interval: Timeframe,
    },
    // No original local path or filename in exported files.
    LocalCsv {
        file_location_id: String,
        basis: crate::chart::LocalBasis,
    },
}
fn field(text: &str) -> bool {
    !text.is_empty() && text.len() <= 160 && !text.chars().any(char::is_control)
}
fn identity(key: &WorkspaceKey) -> Result<Identity, String> {
    match key {
        WorkspaceKey::Listing(symbol, Some(unit), tf) if field(&symbol.ticker) && field(unit) => {
            let code = symbol.exchange.as_str();
            match code{
                "COINBASE"=>Ok(Identity::CoinbaseExchange{product:symbol.ticker.clone(),currency:unit.clone(),interval:*tf}),
                "BINANCE"=>Ok(Identity::BinanceSpot{product:symbol.ticker.clone(),currency:unit.clone(),interval:*tf}),
                _ if code.len()==4 && code.bytes().all(|b|b.is_ascii_uppercase()||b.is_ascii_digit()) && !matches!(code,"NYSE"|"AMEX"|"CBOE")=>Ok(Identity::TwelveData{ticker:symbol.ticker.clone(),mic:code.to_owned(),currency:unit.clone(),interval:*tf}),
                _=>Err("Open the directory listing with its exact venue code and currency before using a stock layout.".into())
            }
        }
        WorkspaceKey::File(path, basis) => {
            let path = std::path::absolute(path)
                .map_err(|_| "Could not identify the open CSV file location.")?;
            let mut hash = Sha256::new();
            hash.update(b"candel native CSV layout location v1:");
            hash.update(path.as_os_str().as_encoded_bytes());
            Ok(Identity::LocalCsv {
                file_location_id: format!("{:x}", hash.finalize()),
                basis: *basis,
            })
        }
        _ => Err(
            "A layout requires an open listing with verified currency and venue, or a local CSV."
                .into(),
        ),
    }
}
impl Identity {
    fn label(&self) -> String {
        match self {
            Self::TwelveData {
                ticker,
                mic,
                currency,
                interval,
            } => format!("{mic}:{ticker} · {currency} · {}", interval.label()),
            Self::CoinbaseExchange {
                product,
                currency,
                interval,
            } => format!("Coinbase:{product} · {currency} · {}", interval.label()),
            Self::BinanceSpot {
                product,
                currency,
                interval,
            } => format!("Binance:{product} · {currency} · {}", interval.label()),
            Self::LocalCsv { basis, .. } => format!("This local CSV · {}", basis.label()),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    version: u16,
    identity: Identity,
    candle_bars: bool,
    view: ChartView,
}
impl Document {
    fn capture(key: &WorkspaceKey, chart: &Chart, candle_bars: bool) -> Result<Self, String> {
        let view = chart.capture_export_view();
        view.validate_layout()?;
        Ok(Self {
            format: FORMAT.into(),
            version: 1,
            identity: identity(key)?,
            candle_bars,
            view,
        })
    }
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err("Layout exceeds the 32 KiB limit.".into());
        }
        let doc: Self = serde_json::from_slice(bytes)
            .map_err(|_| "Not a supported Candel chart layout. Nothing was changed.")?;
        if doc.format != FORMAT || doc.version != 1 {
            return Err("Unrecognized layout format or version. Nothing was changed.".into());
        }
        doc.view.validate_layout()?;
        Ok(doc)
    }
    fn check(&self, current: &Identity) -> Result<(), String> {
        if &self.identity == current {
            Ok(())
        } else {
            Err("This layout belongs to another data source, listing, currency, interval or CSV. The open chart was not changed.".into())
        }
    }
}
fn file_path(path: &Path, saving: bool) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Choose a valid chart layout file name.")?;
    if name.to_ascii_lowercase().ends_with(SUFFIX) && name.len() > SUFFIX.len() {
        return Ok(path.to_owned());
    }
    if saving && path.extension().is_none() {
        let mut f = path.as_os_str().to_owned();
        f.push(SUFFIX);
        return Ok(f.into());
    }
    Err(format!("Choose a file ending in {SUFFIX}."))
}
fn regular(path: &Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && !m.file_type().is_symlink() => Ok(true),
        Ok(_) => Err("Choose a regular chart layout file, not a directory or link.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Cannot inspect the selected file. Check its permissions.".into()),
    }
}
fn read(path: &Path) -> Result<Document, String> {
    let p = file_path(path, false)?;
    if !regular(&p)? {
        return Err("The selected layout no longer exists.".into());
    }
    let bytes = atomic_file::read_bounded(&p, MAX_BYTES)
        .map_err(|_| "Cannot read the layout: check permissions and the 32 KiB limit.")?
        .ok_or("The selected layout no longer exists.")?;
    Document::parse(&bytes)
}
fn write(path: &Path, doc: &Document) -> Result<(), String> {
    let out = file_path(path, true)?;
    let _guard = atomic_file::try_lock(&out).map_err(|_| {
        "Cannot lock this layout. Close other writers or choose another writable folder."
    })?;
    if regular(&out)? {
        // Never overwrite another format, dataset, newer version or broken file.
        let old=read(&out).map_err(|_|"That file is not a valid compatible layout. Choose a new name; the original is unchanged.")?;
        old.check(&doc.identity).map_err(|_| {
            "A layout for a different chart already uses that name. Choose a new name."
        })?;
    }
    let bytes =
        serde_json::to_vec_pretty(doc).map_err(|_| "The chart layout could not be encoded.")?;
    Document::parse(&bytes)?;
    atomic_file::replace(&out, &bytes).map_err(|_| {
        "Could not finish saving the layout. Check permissions or choose another folder.".into()
    })
}
#[derive(Default)]
pub(super) struct LayoutUi {
    generation: u64,
    busy: bool,
    pending: Option<Document>,
    pub(super) status: String,
    #[cfg(feature = "native-qa")]
    pub(super) qa_path: Option<PathBuf>,
}
impl LayoutUi {
    pub(super) fn changed_chart(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.busy = false;
        self.pending = None;
        self.status.clear();
    }
    pub(super) fn dismiss(&mut self) -> bool {
        if self.pending.take().is_none() {
            return false;
        }
        self.status = "Layout not applied. The chart is unchanged.".into();
        true
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_state(&self) -> (bool, bool) {
        (self.busy, self.pending.is_some())
    }
}
impl Terminal {
    fn current_layout_id(&self) -> Result<Identity, String> {
        self.active_workspace
            .as_ref()
            .filter(|_| self.chart.is_some())
            .ok_or_else(|| "Open the matching chart first.".to_owned())
            .and_then(identity)
    }
    fn layout_status(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.layout_ui.status = message.into();
        self.desk.notice(self.layout_ui.status.clone());
        cx.notify();
    }
    pub(super) fn chart_layout_controls(&self, cx: &mut Context<Self>) -> Div {
        let mut controls=col().gap_2().flex_shrink_0().child(bold("Chart layout")).child(muted("Save drawings, indicators and view for this chart. No price history, account data or local file paths are exported."));
        if self.layout_ui.busy {
            controls = controls.child(muted("Waiting for the selected layout file…"));
        } else {
            controls = controls.child(
                row()
                    .gap_2()
                    .child(
                        button("layout-save", "Save layout", false)
                            .on_click(cx.listener(|s, _, w, cx| s.choose_layout(true, w, cx))),
                    )
                    .child(
                        button("layout-open", "Open layout", false)
                            .on_click(cx.listener(|s, _, w, cx| s.choose_layout(false, w, cx))),
                    ),
            );
        }
        if let Some(doc) = &self.layout_ui.pending {
            let existing = self.chart.as_ref().map_or(0, |c| c.overlays.len());
            controls=controls.child(muted(format!("{} · {} saved drawing(s). Applying replaces the current view and {existing} drawing(s).",doc.identity.label(),doc.view.drawing_count())))
                .child(row().gap_2().child(button("apply-chart-layout","Apply layout",true).on_click(cx.listener(|s,_,_,cx|s.apply_layout(cx))))
                    .child(button("cancel-chart-layout","Keep current",false).on_click(cx.listener(|s,_,_,cx|{s.layout_ui.dismiss();cx.notify();}))));
        }
        if !self.layout_ui.status.is_empty() {
            controls = controls.child(
                div()
                    .id("layout-status")
                    .role(gpui::Role::Status)
                    .child(muted(self.layout_ui.status.clone())),
            );
        }
        controls
    }
    pub(super) fn choose_layout(&mut self, saving: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.layout_ui.busy {
            return;
        }
        if self.busy()
            || self.fetch.task.is_some()
            || self.desk.tool.is_some()
            || self.chart.as_ref().is_some_and(|c| c.draft.is_some())
        {
            self.layout_status("Finish the current chart request or drawing first.", cx);
            return;
        }
        let current = match self.current_layout_id() {
            Ok(id) => id,
            Err(msg) => {
                self.layout_status(msg, cx);
                return;
            }
        };
        let snapshot = if saving {
            match Document::capture(
                self.active_workspace.as_ref().unwrap(),
                self.chart.as_ref().unwrap(),
                self.bar_style,
            ) {
                Ok(doc) => Some(doc),
                Err(msg) => {
                    self.layout_status(msg, cx);
                    return;
                }
            }
        } else {
            None
        };
        self.layout_ui.pending = None;
        self.layout_ui.status.clear();
        self.layout_ui.busy = true;
        self.layout_ui.generation = self.layout_ui.generation.wrapping_add(1);
        let seq = self.layout_ui.generation;
        self.desk.playing = false;
        self.presentation(crate::desk::Panel::Objects, w, cx);
        cx.notify();
        #[cfg(feature = "native-qa")]
        if let Some(path) = self.layout_ui.qa_path.clone() {
            self.layout_chosen(seq, current, snapshot, Some(Ok(path)), cx);
            return;
        }
        if saving {
            let directory = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let reply = cx.prompt_for_new_path(&directory, Some("Chart.candel-layout.json"));
            cx.spawn(async move |entity, cx| {
                let result = match reply.await {
                    Ok(Ok(choice)) => choice.map(Ok),
                    _ => Some(Err("The save dialog couldn't open.".into())),
                };
                let _ = entity.update(cx, |s, cx| {
                    s.layout_chosen(seq, current, snapshot, result, cx)
                });
            })
            .detach();
        } else {
            let reply = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Open Candel chart layout".into()),
            });
            cx.spawn(async move |entity, cx| {
                let result = match reply.await {
                    Ok(Ok(choice)) => choice.and_then(|paths| paths.into_iter().next()).map(Ok),
                    _ => Some(Err("The open dialog couldn't open.".into())),
                };
                let _ = entity.update(cx, |s, cx| s.layout_chosen(seq, current, None, result, cx));
            })
            .detach();
        }
    }
    fn layout_chosen(
        &mut self,
        seq: u64,
        current: Identity,
        snapshot: Option<Document>,
        choice: Option<Result<PathBuf, String>>,
        cx: &mut Context<Self>,
    ) {
        if seq != self.layout_ui.generation {
            return;
        }
        let path = match choice {
            Some(Ok(p)) => p,
            other => {
                self.layout_ui.busy = false;
                self.layout_status(
                    other
                        .and_then(Result::err)
                        .unwrap_or_else(|| "Cancelled. No changes were made.".into()),
                    cx,
                );
                return;
            }
        };
        let expected = current.clone();
        let job = self.runtime.spawn_blocking(move || {
            if let Some(doc) = snapshot {
                write(&path, &doc)?;
                Ok(None)
            } else {
                let doc = read(&path)?;
                doc.check(&expected)?;
                Ok::<_, String>(Some(doc))
            }
        });
        cx.spawn(async move |entity, cx| {
            let result = job
                .await
                .unwrap_or_else(|_| Err("The layout operation was interrupted.".into()));
            let _ = entity.update(cx, |s, cx| {
                if seq != s.layout_ui.generation {
                    return;
                }
                s.layout_ui.busy = false;
                if s.current_layout_id().ok().as_ref() != Some(&current) {
                    s.layout_ui.pending = None;
                    s.layout_status("The open chart changed; no layout was applied.", cx);
                    return;
                }
                match result {
                    Ok(None) => s.layout_status("Chart layout saved.", cx),
                    Ok(Some(doc)) => {
                        s.layout_ui.pending = Some(doc);
                        s.layout_status(
                            "Preview ready. Review before replacing this chart layout.",
                            cx,
                        );
                    }
                    Err(msg) => s.layout_status(msg, cx),
                }
            });
        })
        .detach();
    }
    pub(super) fn apply_layout(&mut self, cx: &mut Context<Self>) {
        if self.chart.as_ref().is_some_and(Chart::replay_limited) {
            self.layout_status(
                "Choose Latest before applying a saved layout during replay.",
                cx,
            );
            return;
        }
        if self.busy() || self.fetch.task.is_some() || self.desk.tool.is_some() {
            self.layout_status("Finish the current chart request or drawing first.", cx);
            return;
        }
        let Some(doc) = self.layout_ui.pending.take() else {
            return;
        };
        let result = self
            .current_layout_id()
            .and_then(|current| doc.check(&current))
            .and_then(|_| {
                self.chart
                    .as_mut()
                    .ok_or("The chart was closed.")?
                    .replace_layout(doc.view)
            });
        match result {
            Ok(()) => {
                self.invalidate();
                self.bar_style = doc.candle_bars;
                self.desk.playing = false;
                self.desk.recalc = false;
                self.desk.reset_tool();
                self.layout_status("Chart layout applied to the open data.", cx);
            }
            Err(msg) => self.layout_status(msg, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candel_core::{Candle, Price, Quantity};
    use candel_feed::AssetClass;
    fn chart() -> Chart {
        let candles = (1..=90)
            .map(|i| Candle {
                timestamp_ns: i * 1_000_000_000,
                open: Price::from_f64(100.),
                high: Price::from_f64(102.),
                low: Price::from_f64(98.),
                close: Price::from_f64(101.),
                volume: Quantity(i),
            })
            .collect();
        Chart::new(
            LoadedSeries {
                symbol: Symbol::new("XLON", "QA1"),
                asset_class: AssetClass::Stock,
                source_label: "unit test only".into(),
                candles,
                is_live_source: false,
            },
            Timeframe::Days(1),
        )
        .unwrap()
    }
    fn stock(mic: &str, currency: &str, tf: Timeframe) -> WorkspaceKey {
        WorkspaceKey::Listing(Symbol::new(mic, "QA1"), Some(currency.into()), tf)
    }
    fn path(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("candel-layout-unit-{}-{name}", std::process::id()))
            .join("review.candel-layout.json")
    }
    #[test]
    fn exact_source_price_unit_and_period_are_binding() {
        let key = stock("XLON", "GBp", Timeframe::Days(1));
        let doc = Document::capture(&key, &chart(), true).unwrap();
        assert!(doc.check(&identity(&key).unwrap()).is_ok());
        for other in [
            stock("XLON", "GBP", Timeframe::Days(1)),
            stock("XAMS", "GBp", Timeframe::Days(1)),
            stock("XLON", "GBp", Timeframe::Weeks(1)),
        ] {
            assert!(doc.check(&identity(&other).unwrap()).is_err());
        }
        assert!(identity(&stock("NASDAQ", "USD", Timeframe::Days(1))).is_err());
    }
    #[test]
    fn exported_local_layout_has_no_path_or_provider_prices() {
        let path = path("private-filename");
        let mut c = chart();
        c.apply(Action::High, false, Instant::now()).unwrap();
        let other = path.with_file_name("AnotherSecret.csv");
        let first = WorkspaceKey::File(path, crate::chart::LocalBasis::SessionDates);
        let second = WorkspaceKey::File(other, crate::chart::LocalBasis::SessionDates);
        let doc = Document::capture(&first, &c, true).unwrap();
        let json = serde_json::to_string(&doc).unwrap();
        assert!(
            !json.contains("private-filename")
                && !json.contains("review.candel")
                && !json.contains("unit test only")
                && !json.contains("102.")
                && !json.contains("candles")
                && !json.contains("account")
        );
        assert!(doc.check(&identity(&second).unwrap()).is_err());
        let mark = &serde_json::from_str::<serde_json::Value>(&json).unwrap()["view"]["drawings"]
            [0]["anchors"][0];
        assert!(mark.get("time_ns").is_some() && mark.get("value").is_none());
    }
    #[test]
    fn malformed_or_foreign_layout_is_not_rewritten() {
        let path = path("writer");
        let key = stock("XLON", "GBp", Timeframe::Days(1));
        let doc = Document::capture(&key, &chart(), false).unwrap();
        write(&path, &doc).unwrap();
        let original = std::fs::read(&path).unwrap();
        assert_eq!(read(&path).unwrap().identity, doc.identity);
        let other =
            Document::capture(&stock("XLON", "GBP", Timeframe::Days(1)), &chart(), false).unwrap();
        assert!(write(&path, &other).is_err());
        assert_eq!(original, std::fs::read(&path).unwrap());
        std::fs::write(&path, b"another application").unwrap();
        assert!(write(&path, &doc).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"another application");
        std::fs::write(&path, vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(read(&path).is_err() && write(&path, &doc).is_err());
        assert!(file_path(&path.with_extension("exe"), true).is_err());
        assert!(file_path(&path.with_file_name("New"), true)
            .unwrap()
            .ends_with("New.candel-layout.json"));
        std::fs::remove_file(&path).unwrap();
        let mut lock = path.as_os_str().to_owned();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
        let _ = std::fs::remove_dir(path.parent().unwrap());
    }
    #[test]
    fn corrupt_shape_or_missing_anchor_keeps_current_chart_and_undo() {
        use crate::chart::{Anchor, Guide};
        let key = stock("XLON", "GBp", Timeframe::Days(1));
        let mut saved = chart();
        saved
            .guide(
                Guide::Trend,
                Anchor { at: 4, value: 22. },
                Anchor { at: 6, value: 25. },
                true,
            )
            .unwrap();
        let doc = Document::capture(&key, &saved, false).unwrap();
        let mut j = serde_json::to_value(&doc).unwrap();
        j["view"]["drawings"][0]["anchors"][0]["time_ns"] = 1234.into();
        let modified = Document::parse(&serde_json::to_vec(&j).unwrap()).unwrap();
        let mut target = chart();
        target.apply(Action::Low, false, Instant::now()).unwrap();
        target.reposition(-20, 25);
        let old_range = (target.start, target.end);
        assert!(target.replace_layout(modified.view).is_err());
        assert_eq!((target.start, target.end), old_range);
        assert_eq!(target.overlays[0].action, Action::Low);
        target.apply(Action::Undo, false, Instant::now()).unwrap();
        assert!(target.overlays.is_empty());
        j["view"]["drawings"][0]["action"] = "undo".into();
        assert!(Document::parse(&serde_json::to_vec(&j).unwrap()).is_err());
        let mut j = serde_json::to_value(&doc).unwrap();
        j["view"]["drawings"][0]["unexpected"] = true.into();
        assert!(Document::parse(&serde_json::to_vec(&j).unwrap()).is_err());
        let mut j = serde_json::to_value(&doc).unwrap();
        j["version"] = 2.into();
        assert!(Document::parse(&serde_json::to_vec(&j).unwrap()).is_err());
        assert!(target.replace_layout(doc.view).is_ok());
        assert_eq!(target.overlays[0].levels[1].value, 25.);
    }
}
