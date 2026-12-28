// An explicit local snapshot. No requests, broker orders, keys, or imported paths.
use super::{
    view::{bold, button, col, muted, row},
    *,
};
use chrono::{DateTime, SecondsFormat};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;
const ROW_LIMIT: usize = 50_000;
const BYTE_LIMIT: usize = 8 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    View,
    ThroughEnd,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Output {
    Csv,
    Source,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Preparing,
    Picking,
    Writing,
}
pub(super) struct ExportUi {
    generation: u64,
    stage: Stage,
    prepared: Option<Arc<Prepared>>,
    pub(super) status: String,
    #[cfg(feature = "native-qa")]
    pub(super) qa_path: Option<PathBuf>,
}
impl Default for ExportUi {
    fn default() -> Self {
        Self {
            generation: 0,
            stage: Stage::Idle,
            prepared: None,
            status: String::new(),
            #[cfg(feature = "native-qa")]
            qa_path: None,
        }
    }
}
impl ExportUi {
    pub(super) fn ready(&self) -> bool {
        self.prepared.is_some() && self.stage == Stage::Idle
    }
    pub(super) fn dismiss(&mut self) -> bool {
        if self.stage == Stage::Writing || (self.stage == Stage::Idle && self.prepared.is_none()) {
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.stage = Stage::Idle;
        self.prepared = None;
        self.status.clear();
        true
    }
    pub(super) fn chart_changed(&mut self) {
        if self.stage == Stage::Writing {
            self.prepared = None;
        } else {
            self.dismiss();
            self.status.clear();
        }
    }
}
#[derive(Clone, Copy, Eq, PartialEq, Serialize)]
enum Clock {
    #[serde(rename = "exchange_session_date")]
    SessionDate,
    #[serde(rename = "utc_instant")]
    Instant,
}
impl Clock {
    fn cell(self, time: i64) -> String {
        match self {
            Self::SessionDate => DateTime::from_timestamp_nanos(time)
                .format("%Y-%m-%d")
                .to_string(),
            Self::Instant => time.to_string(),
        }
    }
    fn label(self, time: i64) -> String {
        match self {
            Self::SessionDate => self.cell(time),
            Self::Instant => {
                DateTime::from_timestamp_nanos(time).to_rfc3339_opts(SecondsFormat::AutoSi, true)
            }
        }
    }
}
#[derive(Serialize)]
struct Provenance {
    format: &'static str,
    provider: &'static str,
    attribution: Option<&'static str>,
    source_url: Option<&'static str>,
    venue: Option<String>,
    ticker: Option<String>,
    currency: Option<String>,
    provider_interval: Option<String>,
    time_basis: Clock,
    scope: &'static str,
    retained_snapshot: bool,
    historical_replay: bool,
    finality: &'static str,
}
#[derive(Clone, Copy)]
struct Observation {
    time: i64,
    ohlc: [i64; 4],
    volume: Option<i64>,
}
impl From<&candel_core::Candle> for Observation {
    fn from(c: &candel_core::Candle) -> Self {
        Self {
            time: c.timestamp_ns,
            ohlc: [c.open.raw(), c.high.raw(), c.low.raw(), c.close.raw()],
            volume: Some(c.volume.0),
        }
    }
}
impl From<&candel_feed::ObservedStockBar> for Observation {
    fn from(c: &candel_feed::ObservedStockBar) -> Self {
        Self {
            time: c.timestamp_ns,
            ohlc: [c.open.raw(), c.high.raw(), c.low.raw(), c.close.raw()],
            volume: c.volume.map(|v| v.0),
        }
    }
}
struct Snapshot {
    origin: Provenance,
    rows: Vec<Observation>,
}
struct Prepared {
    csv: Vec<u8>,
    source: Vec<u8>,
    filename: String,
    title: String,
    range: String,
    summary: String,
    missing: usize,
}
fn filename_part(raw: &str) -> String {
    let mut name = String::new();
    for c in raw.chars().take(32) {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
            name.push(c)
        } else if !name.ends_with('-') {
            name.push('-')
        }
    }
    name.trim_matches(&['-', '_', '.'][..]).to_owned()
}
fn market_origin(
    hit: Option<&SearchHit>,
    symbol: &Symbol,
    tf: Timeframe,
) -> Result<(&'static str, &'static str, &'static str, String, Clock), String> {
    let h = hit
        .filter(|h| h.symbol == *symbol && Terminal::history_allowed(h))
        .ok_or_else(|| "A verified source for this listing is not available.".to_owned())?;
    let unit = h
        .currency
        .as_ref()
        .filter(|v| !v.is_empty())
        .ok_or("The source did not establish the listing's trading currency.")?
        .clone();
    use candel_feed::ReferenceProvider as P;
    Ok(match h.reference_provider {
        Some(P::TwelveData) => (
            "Twelve Data",
            "Data provided by Twelve Data",
            "https://twelvedata.com/",
            unit,
            if matches!(
                tf,
                Timeframe::Days(_) | Timeframe::Weeks(_) | Timeframe::Months(_)
            ) {
                Clock::SessionDate
            } else {
                Clock::Instant
            },
        ),
        Some(P::Coinbase) => (
            "Coinbase Exchange",
            "Historical candles from Coinbase Exchange",
            "https://api.exchange.coinbase.com/",
            unit,
            Clock::Instant,
        ),
        Some(P::Binance) => (
            "Binance Spot",
            "Historical candles from Binance Spot",
            "https://api.binance.com/",
            unit,
            Clock::Instant,
        ),
        _ => return Err("Only a verified market observation or local CSV can be exported.".into()),
    })
}
fn provenance(
    hit: Option<&SearchHit>,
    symbol: &Symbol,
    tf: Option<Timeframe>,
    local: Option<chart::LocalBasis>,
    scope: &'static str,
    retained: bool,
    replay: bool,
) -> Result<Provenance, String> {
    let (provider, attribution, url, venue, ticker, currency, interval, clock) =
        if let Some(mode) = local {
            (
                "User-selected local CSV",
                None,
                None,
                None,
                None,
                None,
                None,
                if mode == chart::LocalBasis::SessionDates {
                    Clock::SessionDate
                } else {
                    Clock::Instant
                },
            )
        } else {
            let tf = tf.ok_or("No verified interval was supplied for this market history.")?;
            let (p, a, u, c, b) = market_origin(hit, symbol, tf)?;
            (
                p,
                Some(a),
                Some(u),
                Some(symbol.exchange.clone()),
                Some(symbol.ticker.clone()),
                Some(c),
                Some(tf.label()),
                b,
            )
        };
    Ok(Provenance{format:"candel.observations.source.v1",provider,attribution,source_url:url,venue,ticker,currency,provider_interval:interval,time_basis:clock,scope,retained_snapshot:retained,historical_replay:replay,finality:"Recorded observations only. The latest source bar may be incomplete or revised; finality is not asserted."})
}
impl Snapshot {
    fn prepare(mut self) -> Result<Prepared, String> {
        let rows = &self.rows;
        if self.origin.time_basis == Clock::SessionDate
            && rows
                .iter()
                .any(|r| r.time.rem_euclid(86_400_000_000_000) != 0)
        {
            if self.origin.venue.is_some() {
                self.origin.time_basis = Clock::Instant;
            } else {
                return Err("A local session date carried an unexpected time. A lossy date export was not written.".into());
            }
        }
        if rows.is_empty() || rows.len() > ROW_LIMIT {
            return Err("Select between one and 50,000 observed bars.".into());
        }
        let mut csv = Vec::with_capacity(rows.len() * 70 + 48);
        let date = self.origin.time_basis;
        let millis =
            date == Clock::Instant && rows.iter().all(|r| r.time.rem_euclid(1_000_000) == 0);
        let column = if date == Clock::SessionDate {
            "Date"
        } else if millis {
            "timestamp_ms"
        } else {
            "timestamp_ns"
        };
        csv.extend_from_slice(if date == Clock::SessionDate {
            b"Date,Open,High,Low,Close,Volume\n"
        } else if millis {
            b"timestamp_ms,open,high,low,close,volume\n"
        } else {
            b"timestamp_ns,open,high,low,close,volume\n"
        });
        let mut prior = None;
        let mut missing = 0;
        let mut last_date = None;
        for bar in rows {
            if prior.is_some_and(|p| bar.time <= p) {
                return Err("The observed times are not strictly increasing.".into());
            }
            let [o, h, l, c] = bar.ohlc;
            if l <= 0 || l > o.min(c) || h < o.max(c) || bar.volume.is_some_and(|v| v < 0) {
                return Err("A reported observation is invalid. No file was written.".into());
            }
            let t = if millis {
                (bar.time / 1_000_000).to_string()
            } else {
                date.cell(bar.time)
            };
            if date == Clock::SessionDate {
                if last_date.as_ref() == Some(&t) {
                    return Err("More than one bar shares the same reported session date. A date-only export would lose time information.".into());
                }
                last_date = Some(t.clone());
            }
            if bar.volume.is_none() {
                missing += 1;
            }
            writeln!(
                csv,
                "{},{},{},{},{},{}",
                t,
                chart::exact(o, 0),
                chart::exact(h, 0),
                chart::exact(l, 0),
                chart::exact(c, 0),
                bar.volume.map(|v| chart::exact(v, 0)).unwrap_or_default()
            )
            .map_err(|_| "Could not encode the visible data.")?;
            if csv.len() > BYTE_LIMIT {
                return Err("The selected CSV exceeds 8 MiB. Choose a smaller chart view.".into());
            }
            prior = Some(bar.time);
        }
        let first = date.label(rows.first().unwrap().time);
        let last = date.label(rows.last().unwrap().time);
        let title = self
            .origin
            .ticker
            .as_ref()
            .map(|t| {
                format!(
                    "{}:{} · {}",
                    self.origin.venue.as_deref().unwrap_or(""),
                    t,
                    self.origin
                        .currency
                        .as_deref()
                        .unwrap_or("unit not supplied")
                )
            })
            .unwrap_or_else(|| "Local CSV · currency not established".into());
        let slug = match (
            &self.origin.venue,
            &self.origin.ticker,
            &self.origin.currency,
        ) {
            (Some(v), Some(t), Some(unit)) => format!(
                "{}-{}-{}",
                filename_part(v),
                filename_part(t),
                filename_part(unit)
            ),
            _ => "local-observations".into(),
        };
        let filename = format!("Candel-{slug}-view");
        let range = if rows.len() == 1 {
            first.clone()
        } else {
            format!("{first} to {last}")
        };
        let summary = format!(
            "{} · {} observed row{} · {}",
            self.origin.provider,
            rows.len(),
            if rows.len() == 1 { "" } else { "s" },
            self.origin.scope
        );
        let meta = serde_json::json!({"provenance":self.origin,"csv_time_column":column,"observations":rows.len(),"volume_not_reported_rows":missing,"first_observation":first,"last_observation":last,"csv_sha256":format!("{:x}",Sha256::digest(&csv)),"currency_assignment":"Local CSV imports do not inherit exchange identity or currency from this note.","sharing":"Exporting this snapshot made no market-data request. Consult your data license before redistribution."});
        let mut source =
            serde_json::to_vec_pretty(&meta).map_err(|_| "Could not encode the source note.")?;
        source.push(b'\n');
        Ok(Prepared {
            csv,
            source,
            title,
            range,
            summary,
            filename,
            missing,
        })
    }
}
fn destination(path: &Path, out: Output) -> Result<PathBuf, String> {
    let suffix = if out == Output::Csv { "csv" } else { "json" };
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("Choose a valid file name.")?;
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/')
        })
    {
        return Err("Choose a valid, portable file name.".into());
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
    {
        return Err("Choose a normal file name rather than a reserved device name.".into());
    }
    match path.extension().and_then(|e| e.to_str()) {
        None => Ok(path.with_extension(suffix)),
        Some(v) if v.eq_ignore_ascii_case(suffix) => Ok(path.into()),
        _ => Err(format!(
            "Choose a new .{suffix} file. No other file was changed."
        )),
    }
}
fn write_new(path: &Path, kind: Output, view: &Prepared) -> Result<(), String> {
    let to = destination(path, kind)?;
    let parent = to
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let bytes = if kind == Output::Csv {
        &view.csv
    } else {
        &view.source
    };
    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|_| "Cannot create a temporary file in this folder.")?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "Could not finish saving. There is no partial export at the chosen name.")?;
    tmp.persist_noclobber(&to).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            "A file already uses this name. Choose a new name; the original was not changed."
        } else {
            "Could not publish the complete file. Check access and choose a new name."
        }
    })?;
    Ok(())
}

impl Terminal {
    fn export_snapshot(&self, scope: Scope) -> Result<Snapshot, String> {
        let hit = self.listing.as_ref();
        if self.fetch.task.is_some() {
            return Err(
                "Finish or cancel the current history request before capturing an export.".into(),
            );
        }
        let retained = !self.data_error.is_empty();
        if let Some(c) = &self.chart {
            let lo = if scope == Scope::View { c.start } else { 0 };
            let hi = c.end;
            let source = c
                .series
                .candles
                .get(lo..hi)
                .filter(|v| !v.is_empty() && v.len() <= ROW_LIMIT)
                .ok_or("The requested chart range is empty or too large.")?;
            let origin = provenance(
                hit,
                &c.series.symbol,
                Some(c.tf),
                c.local_basis(),
                if scope == Scope::View {
                    "displayed chart range"
                } else {
                    "oldest loaded observation through displayed bar"
                },
                retained,
                c.replay_limited(),
            )?;
            return Ok(Snapshot {
                origin,
                rows: source.iter().map(Observation::from).collect(),
            });
        }
        if let Some(p) = &self.price_history {
            let range = p.range();
            let lo = if scope == Scope::View { range.start } else { 0 };
            let source = p
                .data
                .bars
                .get(lo..range.end)
                .filter(|v| !v.is_empty() && v.len() <= ROW_LIMIT)
                .ok_or("The requested price page is empty or too large.")?;
            let origin = provenance(
                hit,
                &p.data.symbol,
                p.market_interval(),
                p.local_basis(),
                if scope == Scope::View {
                    "displayed OHLC detail page"
                } else {
                    "oldest loaded observation through displayed price page"
                },
                retained,
                false,
            )?;
            return Ok(Snapshot {
                origin,
                rows: source.iter().map(Observation::from).collect(),
            });
        }
        Err("Open an actual price history or local CSV before exporting.".into())
    }
    pub(super) fn prepare_export(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if matches!(self.export_ui.stage, Stage::Picking | Stage::Writing) {
            return;
        }
        self.desk.drawer = Some(desk::Drawer::Data);
        self.desk.playing = false;
        self.export_ui.prepared = None;
        self.export_ui.status.clear();
        self.export_ui.generation = self.export_ui.generation.wrapping_add(1);
        let id = self.export_ui.generation;
        let snapshot = match self.export_snapshot(scope) {
            Ok(v) => v,
            Err(e) => {
                self.export_ui.status = e;
                self.export_ui.stage = Stage::Idle;
                cx.notify();
                return;
            }
        };
        self.export_ui.stage = Stage::Preparing;
        let job = self.runtime.spawn_blocking(move || snapshot.prepare());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let outcome = job
                .await
                .unwrap_or_else(|_| Err("The export preparation was interrupted.".into()));
            let _ = entity.update(cx, |s, cx| {
                if s.export_ui.generation != id {
                    return;
                }
                s.export_ui.stage = Stage::Idle;
                match outcome {
                    Ok(v) => s.export_ui.prepared = Some(Arc::new(v)),
                    Err(e) => s.export_ui.status = e,
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn save_export(&mut self, kind: Output, cx: &mut Context<Self>) {
        if !self.export_ui.ready() {
            return;
        }
        let Some(view) = self.export_ui.prepared.clone() else {
            return;
        };
        let id = self.export_ui.generation;
        self.export_ui.stage = Stage::Picking;
        self.export_ui.status.clear();
        cx.notify();
        #[cfg(feature = "native-qa")]
        if let Some(path) = self.export_ui.qa_path.clone() {
            self.export_path(id, kind, view, Ok(Some(path)), cx);
            return;
        }
        let directory = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let filename = format!(
            "{}.{}",
            view.filename,
            if kind == Output::Csv {
                "csv"
            } else {
                "source.json"
            }
        );
        let reply = cx.prompt_for_new_path(&directory, Some(&filename));
        cx.spawn(async move |entity, cx| {
            let picked = match reply.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err("The local save dialog could not open.".to_owned()),
            };
            let _ = entity.update(cx, |s, cx| s.export_path(id, kind, view, picked, cx));
        })
        .detach();
    }
    fn export_path(
        &mut self,
        id: u64,
        kind: Output,
        view: Arc<Prepared>,
        picked: Result<Option<PathBuf>, String>,
        cx: &mut Context<Self>,
    ) {
        if id != self.export_ui.generation || self.export_ui.stage != Stage::Picking {
            return;
        }
        let path = match picked {
            Ok(Some(p)) => p,
            other => {
                self.export_ui.stage = Stage::Idle;
                self.export_ui.status = other
                    .err()
                    .unwrap_or_else(|| "Save cancelled. No file was written.".into());
                cx.notify();
                return;
            }
        };
        self.export_ui.stage = Stage::Writing;
        cx.notify();
        let job = self
            .runtime
            .spawn_blocking(move || write_new(&path, kind, &view));
        cx.spawn(async move |entity, cx| {
            let outcome = job.await.unwrap_or_else(|_| {
                Err("The local save was interrupted. Check the chosen folder.".into())
            });
            let _ = entity.update(cx, |s, cx| {
                if s.export_ui.generation != id {
                    return;
                }
                s.export_ui.stage = Stage::Idle;
                s.export_ui.status = match outcome {
                    Ok(()) => if kind == Output::Csv {
                        "CSV saved to the chosen folder."
                    } else {
                        "Source note saved to the chosen folder."
                    }
                    .into(),
                    Err(e) => e,
                };
                if s.desk.drawer != Some(desk::Drawer::Data) {
                    s.desk.notice(s.export_ui.status.clone());
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn export_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut ui = col().gap_1();
        if self.chart.is_some() || self.price_history.is_some() {
            ui = ui
                .child(bold("Export observations"))
                .child(muted("Prepare a local copy. No new prices are fetched."))
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            button(
                                "export-visible",
                                if self.price_history.is_some() {
                                    "Prepare displayed price page"
                                } else {
                                    "Prepare visible bars"
                                },
                                false,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.prepare_export(Scope::View, cx))),
                        )
                        .child(
                            button("export-through", "Prepare through displayed end", false)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.prepare_export(Scope::ThroughEnd, cx)
                                })),
                        ),
                );
        }
        if let Some(v) = &self.export_ui.prepared {
            ui=ui.child(bold(v.title.clone())).child(muted(v.summary.clone())).child(muted(v.range.clone()))
                .child(muted("CSV contains the observations only. The optional JSON source note includes the provider, time basis, verified currency when available, and a checksum matching this exact CSV. No personal file paths."))
                .when(v.missing>0,|p|p.child(muted(format!("Volume is unreported in {} exported row(s) and left empty. Candel can reopen them as OHLC; volume-required tools reject the missing quantities, not substitute zero.",v.missing))))
                .when(self.export_ui.stage==Stage::Idle,|p|p.child(row().gap_2().flex_wrap()
                    .child(button("write-observations","Save CSV",true).on_click(cx.listener(|s,_,_,cx|s.save_export(Output::Csv,cx))))
                    .child(button("write-observation-source","Save source note",false).on_click(cx.listener(|s,_,_,cx|s.save_export(Output::Source,cx))))
                    .child(button("dismiss-observations","Dismiss",false).on_click(cx.listener(|s,_,_,cx|{s.export_ui.dismiss();cx.notify();})))));
        }
        if self.export_ui.stage != Stage::Idle {
            ui = ui.child(muted(match self.export_ui.stage {
                Stage::Preparing => "Preparing the captured observations.",
                Stage::Picking => "Choose a new file name.",
                Stage::Writing => "Writing the selected local file.",
                Stage::Idle => unreachable!(),
            }));
        }
        if !self.export_ui.status.is_empty() {
            ui = ui.child(
                gpui::div()
                    .id("csv-export-status")
                    .role(gpui::Role::Status)
                    .child(muted(self.export_ui.status.clone())),
            );
        }
        ui
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local(basis: chart::LocalBasis, points: &[(i64, Option<i64>)]) -> Snapshot {
        let origin = provenance(
            None,
            &Symbol::new("LOCAL", "private-folder-personal-file"),
            None,
            Some(basis),
            "displayed test slice",
            false,
            false,
        )
        .unwrap();
        let rows = points
            .iter()
            .map(|(time, volume)| Observation {
                time: *time,
                ohlc: [1_000_000_001, 1_000_000_003, 999_999_999, 1_000_000_002],
                volume: *volume,
            })
            .collect();
        Snapshot { origin, rows }
    }
    const DAY: i64 = 86_400_000_000_000;
    const BASE: i64 = 1_704_067_200_000_000_000;
    #[test]
    fn exported_time_and_fixed_prices_roundtrip_without_claiming_private_identity() {
        for (basis, t, step, header) in [
            (chart::LocalBasis::SessionDates, BASE, DAY, "Date"),
            (
                chart::LocalBasis::UtcObservations,
                BASE + 3_000_000,
                1_000_000,
                "timestamp_ms",
            ),
            (
                chart::LocalBasis::UtcObservations,
                BASE + 3,
                17,
                "timestamp_ns",
            ),
        ] {
            let v = local(
                basis,
                &[
                    (t, Some(0)),
                    (t + step, Some(700_000_003)),
                    (t + step * 2, Some(1)),
                ],
            )
            .prepare()
            .unwrap();
            let raw = std::str::from_utf8(&v.csv).unwrap();
            assert!(raw.lines().next().unwrap().starts_with(header));
            let imported = candel_feed::parse_ohlcv_csv("reopened", raw).unwrap();
            assert_eq!(imported.series.candles[1].timestamp_ns, t + step);
            assert_eq!(imported.series.candles[1].close.raw(), 1_000_000_002);
            assert_eq!(imported.series.candles[1].volume.0, 700_000_003);
            assert_eq!(imported.series.candles[0].volume.0, 0);
            let meta: serde_json::Value = serde_json::from_slice(&v.source).unwrap();
            assert_eq!(meta["csv_time_column"], header);
            assert_eq!(
                meta["csv_sha256"].as_str(),
                Some(format!("{:x}", Sha256::digest(v.csv)).as_str())
            );
            assert!(
                meta["provenance"]["currency"].is_null() && meta["provenance"]["ticker"].is_null()
            );
            assert!(
                !String::from_utf8(v.source)
                    .unwrap()
                    .contains("private-folder-personal-file")
                    && !v.filename.contains("private-folder")
            );
        }
    }
    #[test]
    fn explicit_missing_volume_is_blank_not_zero_and_metadata_counts_it() {
        let v = local(
            chart::LocalBasis::SessionDates,
            &[(BASE, None), (BASE + DAY, Some(0))],
        )
        .prepare()
        .unwrap();
        let raw = std::str::from_utf8(&v.csv).unwrap();
        let lines = raw.lines().collect::<Vec<_>>();
        assert!(lines[1].ends_with(',') && lines[2].ends_with(",0"));
        assert_eq!(v.missing, 1);
        assert!(candel_feed::parse_ohlcv_csv("needs-volume", raw).is_err());
    }
    #[test]
    fn publishing_a_new_file_cannot_overwrite_an_original_or_create_partial_data() {
        let d = tempfile::tempdir().unwrap();
        let v = local(chart::LocalBasis::SessionDates, &[(BASE, Some(0))])
            .prepare()
            .unwrap();
        let dest = d.path().join("samples.csv");
        std::fs::write(&dest, b"original input").unwrap();
        assert!(write_new(&dest, Output::Csv, &v).is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"original input");
        let other = d.path().join("another");
        write_new(&other, Output::Csv, &v).unwrap();
        assert_eq!(std::fs::read(other.with_extension("csv")).unwrap(), v.csv);
        assert!(write_new(&d.path().join("wrong.txt"), Output::Csv, &v).is_err());
        for name in [
            "NUL.csv",
            "lpt1.csv",
            "price:table.csv",
            "A?.csv",
            "report.",
        ] {
            assert!(
                destination(&d.path().join(name), Output::Csv).is_err(),
                "{name}"
            );
        }
        assert_eq!(filename_part("X/T:Q"), "X-T-Q");
    }
    #[test]
    fn out_of_order_or_mismatched_candles_never_become_a_successful_export() {
        assert!(local(
            chart::LocalBasis::SessionDates,
            &[(BASE, Some(0)), (BASE, Some(0))]
        )
        .prepare()
        .is_err());
        assert!(
            local(chart::LocalBasis::SessionDates, &[(BASE + 1, Some(1))])
                .prepare()
                .is_err()
        );
        let mut bad = local(chart::LocalBasis::UtcObservations, &[(BASE, Some(0))]);
        bad.rows[0].ohlc[1] = 0;
        assert!(bad.prepare().is_err());
    }
}
#[cfg(feature = "native-qa")]
pub(super) async fn exercise_replay(handle: gpui::WindowHandle<Terminal>, cx: &mut gpui::AsyncApp) {
    let directory =
        PathBuf::from(std::env::var_os("CANDEL_DATA_DIR").expect("isolated native QA data"))
            .join("layout-qa");
    let csv = directory.join(format!("reported-view-{}.csv", std::process::id()));
    let note = directory.join(format!("reported-view-{}.source.json", std::process::id()));
    let (observed, last_time) = handle
        .update(cx, |s, w, cx| {
            let c = s.chart.as_ref().unwrap();
            assert!(c.replay_limited() && c.end == 2 && c.series.candles.len() > 2);
            let got = (c.visible().to_vec(), c.latest().timestamp_ns);
            s.export_ui.qa_path = Some(csv.clone());
            s.root_focus.focus(w, cx);
            got
        })
        .unwrap();
    // Keyboard preparation does not save and does not advance replay.
    qa::key(handle, cx, "ctrl-shift-e");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |s, _, _| s.export_ui.ready(),
        "prepare visible export at replay cutoff",
    )
    .await
    .unwrap();
    assert!(!csv.exists() && !note.exists());
    qa::key(handle, cx, "ctrl-enter");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |s, _, _| s.export_ui.status == "CSV saved to the chosen folder.",
        "atomically save selected visible numeric CSV",
    )
    .await
    .unwrap();
    let result = candel_feed::read_ohlcv_csv(&csv).unwrap();
    assert_eq!(result.series.candles, observed);
    assert_eq!(
        result.series.candles.last().unwrap().timestamp_ns,
        last_time
    );
    handle
        .update(cx, |s, _, _| s.export_ui.qa_path = Some(note.clone()))
        .unwrap();
    qa::key(handle, cx, "ctrl-shift-enter");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |s, _, _| s.export_ui.status == "Source note saved to the chosen folder.",
        "save optional source note",
    )
    .await
    .unwrap();
    let bytes = std::fs::read(&csv).unwrap();
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&note).unwrap()).unwrap();
    assert_eq!(meta["csv_sha256"], format!("{:x}", Sha256::digest(bytes)));
    assert_eq!(meta["observations"], 2);
    assert_eq!(meta["provenance"]["historical_replay"], true);
    assert!(meta["provenance"]["currency"].is_null() && meta["provenance"]["ticker"].is_null());
    qa::capture(handle, cx, "flow-17-exported-replay-prefix");
    handle
        .update(cx, |s, _, _| s.export_ui.qa_path = None)
        .unwrap();
    qa::key(handle, cx, "escape");
    qa::key(handle, cx, "alt-r");
}
