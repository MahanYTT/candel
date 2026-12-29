// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// Built only with native-qa. The regular app contains no test symbol or generated prices.
// Images are rasterized from the hidden GPUI scene, never from a desktop capture.
use super::*;
use candel_core::{Candle, Price, Quantity};
use candel_feed::{AssetClass, FeedError};
use gpui::{AsyncApp, EntityInputHandler, WindowHandle};
use std::time::Duration;

fn fixture() -> Chart {
    let mut previous = 49.;
    let candles = (0..100)
        .map(|i| {
            let t = i as f64;
            let open = previous;
            let close = 50.
                + 0.08 * t
                + 2.7 * (t / 7.).sin()
                + 0.9 * (t * 2.7).cos()
                + 0.65 * (t * 0.7).sin();
            previous = close;
            Candle {
                timestamp_ns: 1_704_067_200_000_000_000 + i * 86_400_000_000_000,
                open: Price::from_f64(open),
                high: Price::from_f64(open.max(close) + 0.4 + 0.1 * (t * 0.8).cos()),
                low: Price::from_f64(open.min(close) - 0.25 - 0.18 * (t * 1.3).sin()),
                close: Price::from_f64(close),
                volume: Quantity::from_f64(
                    10000. + t * 52. + 3000. * t.cos() + 2000. * (t * 0.62).sin(),
                ),
            }
        })
        .collect();
    Chart::new(
        LoadedSeries {
            symbol: Symbol::new("LOCAL", "QA_FIXTURE"),
            asset_class: AssetClass::Local,
            source_label: "Generated visual test · not market data".to_owned(),
            is_live_source: false,
            candles,
        },
        Timeframe::Days(1),
    )
    .unwrap()
}

pub(super) fn capture(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, name: &str) {
    let dir = if std::env::args_os().any(|a| a == "--compact") {
        "target/native-v3-qa/compact"
    } else {
        "target/native-v3-qa/regular"
    };
    std::fs::create_dir_all(dir).expect("native QA directory");
    cx.update_window(handle.into(), |_, w, cx| {
        w.draw(cx).clear(cx);
        let image = w.render_to_image().expect("offscreen GPUI render");
        assert!(
            image.width() > 400 && image.height() > 300,
            "renderer {:?}, viewport {:?}",
            image.dimensions(),
            w.viewport_size()
        );
        // The native SVG element needs its own text tint. A blank drawing rail
        // or missing Close icon is a regression even if the click targets exist.
        if name == "01-start" && w.scale_factor() == 1. {
            let ink = |x: u32, y: u32| -> bool {
                let p = image.get_pixel(x, y);
                p.0[0] > 110 && p.0[1] > 110 && p.0[2] > 110
            };
            assert!(
                (16..42).any(|x| (67..95).any(|y| ink(x, y))),
                "Blank drawing crosshair"
            );
            assert!(
                (image.width() - 45..image.width() - 9).any(|x| (11..42).any(|y| ink(x, y))),
                "Missing window controls"
            );
        }
        image
            .save(format!("{dir}/{name}.png"))
            .expect("save offscreen app frame");
    })
    .expect("QA window update");
}

pub(super) fn exercise(handle: WindowHandle<Terminal>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, _, cx| {
            app.desk.ready = false;
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "01-start");
    handle
        .update(cx, |app, w, cx| {
            app.chart = Some(fixture());
            app.chart.as_mut().unwrap().settings.ema20 = false;
            app.local_path = Some("QA_FIXTURE.csv".into());
            app.composer.update(cx, |input, cx| {
                input.replace_text_in_range(None, "Mark high and low", w, cx)
            });
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "02-composer");
    handle
        .update(cx, |app, w, cx| {
            app.submit(w, cx);
            app.desk.floating = None;
            let flight = app
                .chart
                .as_mut()
                .unwrap()
                .flight
                .as_mut()
                .expect("action launched");
            flight.started = Instant::now() - Duration::from_millis(570);
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "03-first-level");
    handle
        .update(cx, |app, _, cx| {
            app.chart.as_mut().unwrap().flight.as_mut().unwrap().started =
                Instant::now() - Duration::from_millis(1470);
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "04-second-level");
    handle
        .update(cx, |app, _, cx| {
            app.finish_flight(Instant::now() + Duration::from_secs(3));
            assert_eq!(app.chart.as_ref().unwrap().overlays.len(), 1);
            assert!(app
                .turns
                .last()
                .is_some_and(|t| t.status == "Placed on chart"));
            app.draw(Action::Ema(20), cx);
            app.desk.floating = None;
            app.chart.as_mut().unwrap().flight.as_mut().unwrap().started =
                Instant::now() - Duration::from_millis(1160);
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "05-indicator");
    handle
        .update(cx, |app, _, cx| {
            app.finish_flight(Instant::now() + Duration::from_secs(3));
            assert_eq!(app.chart.as_ref().unwrap().overlays.len(), 2);
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "06-result");
    handle
        .update(cx, |app, _, cx| {
            app.reduced = true;
            app.chat_open = false;
            app.desk.drawer = None;
            app.desk.panel = desk::Panel::Markets;
            app.desk.recalc = true;
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "10-dock-closed");
    handle
        .update(cx, |app, w, cx| {
            app.reduced = false;
            app.chat_open = true;
            app.desk.layout(
                w.viewport_size().width.into(),
                w.viewport_size().height.into(),
                true,
                false,
                Instant::now() - Duration::from_millis(28),
            );
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "11-dock-opening");
    handle
        .update(cx, |app, _, cx| {
            app.reduced = true;
            app.chat_open = false;
            app.desk.panel = desk::Panel::Objects;
            app.desk.objects = Some(0);
            app.desk.drawer = Some(desk::Drawer::Replay);
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "12-objects");
    handle
        .update(cx, |app, _, cx| {
            app.chat_open = true;
            app.desk.panel = desk::Panel::Indicators;
            app.desk.drawer = None;
            app.desk.objects = None;
            app.desk.recalc = true;
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "13-indicators");
    handle
        .update(cx, |app, _, cx| {
            app.desk.panel = desk::Panel::Markets;
            app.reduced = false;
            cx.notify();
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.search.update(cx, |input, cx| {
                input.replace_text_in_range(None, "QA_FIXTURE", w, cx)
            });
            app.chart = None;
            app.local_path = None;
            app.turns.clear();
            app.results_open = true;
            app.search_note = FeedError::SecRestricted.to_string();
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "07-directory-restricted");
    handle
        .update(cx, |app, _, cx| {
            app.results_open = false;
            app.data_error = FeedError::MissingKey.to_string();
            app.listing = Some(SearchHit {
                reference_provider: None,
                symbol: Symbol::new("QA", "FIXTURE"),
                exchange_name: "QA".into(),
                name: "Test listing · not market data".into(),
                kind: "Fixture".into(),
                currency: None,
                source: "Generated test".into(),
            });
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "08-history-missing");
    handle
        .update(cx, |app, _, cx| {
            app.setup = true;
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "09-local-chat");

    handle
        .update(cx, |app, _, cx| {
            app.chart = Some(fixture());
            app.desk = desk::Desk::default();
            app.results_open = false;
            app.chat_open = false;
            app.listing = None;
            app.local_path = Some("QA_FIXTURE.csv".into());
            app.data_error.clear();
            app.setup = false;
            app.reduced = true;
            cx.notify();
        })
        .unwrap();
    capture(handle, cx, "14-parity");
    handle.update(cx,|app,w,_|{
        use candel_compute::{compute_volume_profile,Ema,Rsi};
        let chart=app.chart.as_ref().unwrap();
        let data=&chart.series.candles;
        let mut a=Ema::new(20);
        let mut b=Ema::new(50);
        let bars=data.iter().map(|bar|serde_json::json!({"t_ns":bar.timestamp_ns,"t_ms":bar.timestamp_ns/1_000_000,"o":bar.open.to_f64(),"h":bar.high.to_f64(),"l":bar.low.to_f64(),"c":bar.close.to_f64(),"v":bar.volume.to_f64()})).collect::<Vec<_>>();
        let fixture=serde_json::json!({"bars":bars,"ema20":data.iter().map(|bar|a.update(bar.close.to_f64())).collect::<Vec<_>>(),
             "ema50":data.iter().map(|bar|b.update(bar.close.to_f64())).collect::<Vec<_>>(),"rsi":Rsi::compute_closes(data,14),
             "profile":compute_volume_profile(chart.visible(),40,0.70),"dpi":w.scale_factor(),"visible":chart.count()});
        let mode=if std::env::args_os().any(|a|a=="--compact"){"compact"}else{"regular"};
        std::fs::write(format!("target/native-v3-qa/{mode}/parity-bars.json"),fixture.to_string()).unwrap();
    }).unwrap();
    // Build an app-only regression contact sheet at native pixels. No resizing,
    // desktop capture, model calls, user accounts or market requests are involved.
    if std::env::args_os().any(|a| a == "--compact") {
        let mut sheet = None;
        for (i, key) in [
            "02-composer",
            "05-indicator",
            "06-result",
            "08-history-missing",
        ]
        .iter()
        .enumerate()
        {
            let frame = image::open(format!("target/native-v3-qa/compact/{key}.png"))
                .unwrap()
                .into_rgba8();
            let (w, h) = frame.dimensions();
            let grid = sheet.get_or_insert_with(|| {
                image::RgbaImage::from_pixel(2 * w + 48, 2 * h + 48, image::Rgba([41, 50, 61, 255]))
            });
            image::GenericImage::copy_from(
                grid,
                &frame,
                16 + (i as u32 % 2) * (w + 16),
                16 + (i as u32 / 2) * (h + 16),
            )
            .unwrap();
        }
        sheet
            .unwrap()
            .save("target/native-v3-qa/Candel-native-checks.png")
            .unwrap();
    }
}

pub(super) struct Files {
    pub csv: PathBuf,
    pub sec: PathBuf,
}

pub(super) fn key(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, key: &'static str) {
    cx.update_window(handle.into(), |_, w, cx| {
        w.draw(cx).clear(cx);
        w.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
    })
    .expect("dispatch key");
}
fn point_action(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, x: f32, y: f32, kind: &str) {
    use gpui::{
        point, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
        ScrollDelta, ScrollEvent, TouchPhase,
    };
    let position = point(px(x), px(y));
    let modifiers = Default::default();
    let button = MouseButton::Left;
    let event = match kind {
        "down" => PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        "up" => PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        }),
        "drag" => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(button),
            modifiers,
        }),
        "hover" => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }),
        "zoom" => PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(90.))),
            modifiers,
            touch_phase: TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        }),
        _ => panic!("invalid QA action"),
    };
    cx.update_window(handle.into(), |_, w, cx| {
        w.draw(cx).clear(cx);
        w.dispatch_event(event, cx);
    })
    .expect("dispatch pointer");
}
pub(super) fn click(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, x: f32, y: f32) {
    point_action(handle, cx, x, y, "hover");
    point_action(handle, cx, x, y, "down");
    point_action(handle, cx, x, y, "up");
}
pub(super) fn fill(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, composer: bool, value: &str) {
    handle
        .update(cx, |app, w, cx| {
            let field = if composer { &app.composer } else { &app.search };
            assert!(
                field.read(cx).focus_handle(cx).is_focused(w),
                "field not focused: {value}"
            );
            field.update(cx, |f, cx| {
                f.reset(w, cx);
                f.replace_text_in_range(None, value, w, cx);
            });
        })
        .unwrap();
}
async fn until(
    handle: WindowHandle<Terminal>,
    cx: &mut AsyncApp,
    check: impl Fn(&mut Terminal, &mut Window, &mut Context<Terminal>) -> bool,
    message: &str,
) {
    for _ in 0..110 {
        cx.update_window(handle.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        if handle.update(cx, |app, w, cx| check(app, w, cx)).unwrap() {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    panic!("flow timed out: {message}");
}

pub(super) async fn flows(handle: WindowHandle<Terminal>, cx: &mut AsyncApp) {
    assert!(
        std::env::var_os("TWELVE_DATA_API_KEY").is_none(),
        "run this isolated tests with provider key unset"
    );
    if let Some(phase) =
        std::env::args().find_map(|s| s.strip_prefix("--qa-watch=").map(str::to_owned))
    {
        watch_restart_flow(handle, cx, &phase).await;
        return;
    }
    let dir = PathBuf::from("target/native-v3-qa/inputs");
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("QA_FIXTURE.csv");
    let sec = dir.join("QA_LISTINGS.json");
    let mut source = String::from("Date,Open,High,Low,Close,Volume\n");
    for candle in &fixture().series.candles {
        use std::fmt::Write as _;
        writeln!(
            source,
            "{},{},{},{},{},{}",
            chart::stamp(candle, Timeframe::Days(1)),
            candle.open.to_f64(),
            candle.high.to_f64(),
            candle.low.to_f64(),
            candle.close.to_f64(),
            candle.volume.to_f64()
        )
        .unwrap();
    }
    std::fs::write(&csv, source).unwrap();
    let mut instruments = vec![serde_json::json!([
        456,
        "QA Fixture Testing Corporation",
        "QAFIX",
        "Nasdaq"
    ])];
    for n in 1..=65 {
        instruments.push(serde_json::json!([
            1000 + n,
            format!("Paging Fixture {n:02} Corporation"),
            format!("QASET{n:02}"),
            "Nasdaq"
        ]));
    }
    let index = serde_json::json!({"fields":["cik","name","ticker","exchange"],"data":instruments});
    std::fs::write(&sec, serde_json::to_vec(&index).unwrap()).unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.chart.is_none() && !app.busy() && app.fetch.task.is_none(),
                "unexpected cold-start request"
            );
            app.qa_files = Some(Files { csv, sec });
            app.root_focus.focus(w, cx);
            app.desk.ready = false;
            cx.notify();
        })
        .unwrap();
    // Actual first paint: the public archive is shipped, not fetched at startup.
    // These are observations from the reviewed production asset, not the CSV fixture below.
    let latest = handle
        .update(cx, |app, _, _| {
            assert!(app.archive_selected() && app.listing.is_none() && app.local_path.is_none());
            let (stock, session) = app.archive.selection().unwrap();
            assert_eq!(
                (stock.code.as_str(), stock.figi.as_str()),
                ("2330", "BBG000BN2JD8")
            );
            assert_eq!(session.date, stock.sessions.last().unwrap().date);
            // Independently decode the shipped resource, not a QA-only price table.
            let raw: serde_json::Value = serde_json::from_slice(include_bytes!(
                "../../candel-site/open-data/twse-observations.json"
            ))
            .unwrap();
            let latest = raw["listings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["symbol"] == stock.code)
                .unwrap()["sessions"]
                .as_array()
                .unwrap()
                .last()
                .unwrap();
            assert_eq!(
                latest["date"].as_str(),
                Some(session.date.to_string().as_str())
            );
            assert_eq!(
                latest["close"].as_str(),
                Some(session.close.decimal.as_str())
            );
            assert_eq!(latest["resource_url"].as_str(), Some(session.resource));
            assert_eq!(
                latest["retrieved_at"].as_str(),
                Some(session.retrieved_at.as_str())
            );
            assert_eq!(
                latest["volume"].as_str().and_then(|v| v.parse().ok()),
                session.shares
            );
            assert_eq!(
                latest["transactions"].as_str().and_then(|v| v.parse().ok()),
                session.transactions
            );
            assert!(
                session.shares.is_some()
                    && session.transactions.is_some()
                    && session.close.value.raw() > 0
            );
            session.date
        })
        .unwrap();
    capture(handle, cx, "flow-01-open-archive");
    key(handle, cx, "down");
    assert!(
        handle
            .update(cx, |a, _, _| a
                .archive
                .selection()
                .is_some_and(|(x, _)| x.code == "1623")
                && a.fetch.task.is_none())
            .unwrap(),
        "Archive keyboard listing switch failed"
    );
    key(handle, cx, "end");
    let (x, y) = handle
        .update(cx, |a, _, _| {
            let b = a.line_bounds.get().expect("archive plot was laid out");
            (
                f32::from(b.left()) + 2.,
                f32::from(b.top()) + f32::from(b.size.height) / 2.,
            )
        })
        .unwrap();
    click(handle, cx, x, y);
    assert!(
        handle
            .update(cx, |a, _, _| a
                .archive
                .selection()
                .is_some_and(|(x, s)| s.date < x.sessions.last().unwrap().date))
            .unwrap(),
        "real pointer did not select the earlier archive session"
    );
    capture(handle, cx, "flow-01b-selected-tewc");
    key(handle, cx, "up");
    key(handle, cx, "end");
    assert!(handle
        .update(cx, |a, _, _| a
            .archive
            .selection()
            .is_some_and(|(x, s)| x.code == "2330" && s.date == latest))
        .unwrap());
    crate::market_board::qa(handle, cx);
    key(handle, cx, "ctrl-o");
    until(
        handle,
        cx,
        |a, _, _| a.chart.is_some(),
        "Ctrl+O CSV load through production importer",
    )
    .await;
    handle
        .update(cx, |app, _, _| {
            assert!(
                !app.archive_selected(),
                "manual CSV must replace the archive"
            );
            let c = app.chart.as_ref().unwrap();
            assert_eq!(c.series.symbol, Symbol::new("LOCAL", "QA_FIXTURE"));
            assert_eq!(c.series.candles.len(), 100);
            assert!(
                c.series.source_label.contains("currency unverified") && !c.series.is_live_source
            );
        })
        .unwrap();
    capture(handle, cx, "flow-02-import");
    key(handle, cx, "ctrl-j");
    until(
        handle,
        cx,
        |a, _, _| !a.chat_open && !a.desk.moving(),
        "Ctrl+J close",
    )
    .await;
    let old_left = handle
        .update(cx, |a, _, _| f32::from(a.line_bounds.get().unwrap().left()))
        .unwrap();
    assert!(old_left < 100.);
    key(handle, cx, "ctrl-j");
    until(
        handle,
        cx,
        |a, _, _| a.chat_open && !a.desk.moving(),
        "Ctrl+J open",
    )
    .await;
    let new_left = handle
        .update(cx, |a, _, _| f32::from(a.line_bounds.get().unwrap().left()))
        .unwrap();
    assert!(new_left > old_left + 250.);
    fill(handle, cx, true, "Mark high and low");
    key(handle, cx, "enter");
    assert!(
        handle
            .update(cx, |a, _, _| a.chart.as_ref().unwrap().flight.is_some())
            .unwrap(),
        "chat Enter did not launch"
    );
    key(handle, cx, "escape");
    assert!(
        handle
            .update(cx, |a, _, _| a.chart.as_ref().unwrap().flight.is_none()
                && a.chart.as_ref().unwrap().overlays.is_empty())
            .unwrap(),
        "Esc committed a partial draw"
    );
    key(handle, cx, "ctrl-j");
    key(handle, cx, "ctrl-j");
    until(
        handle,
        cx,
        |a, _, _| a.chat_open && !a.desk.moving(),
        "return chat",
    )
    .await;
    fill(handle, cx, true, "EMA 20");
    key(handle, cx, "enter");
    capture(handle, cx, "flow-03-ema-start");
    until(
        handle,
        cx,
        |a, _, _| a.chart.as_ref().unwrap().overlays.len() == 1,
        "EMA from chat committed only once",
    )
    .await;
    capture(handle, cx, "flow-04-ema-done");
    key(handle, cx, "ctrl-j");
    until(
        handle,
        cx,
        |a, _, _| !a.chat_open && !a.desk.moving(),
        "chart keyboard focus",
    )
    .await;
    key(handle, cx, "ctrl-z");
    assert!(handle
        .update(cx, |a, _, _| !a.chat_open
            && a.chart.as_ref().unwrap().overlays.is_empty())
        .unwrap());
    key(handle, cx, "ctrl-y");
    assert!(handle
        .update(cx, |a, _, _| !a.chat_open
            && a.chart.as_ref().unwrap().overlays.len() == 1)
        .unwrap());
    key(handle, cx, "alt-t");
    let b = handle
        .update(cx, |a, _, _| a.line_bounds.get().unwrap())
        .unwrap();
    let (left, top) = (f32::from(b.left()), f32::from(b.top()));
    let (x1, y1, x2, y2) = (left + 132., top + 211., left + 245., top + 193.);
    click(handle, cx, x1, y1);
    point_action(handle, cx, x2, y2, "hover");
    assert!(
        handle
            .update(cx, |a, _, _| a.chart.as_ref().unwrap().draft.is_some())
            .unwrap(),
        "chart did not show anchor preview"
    );
    click(handle, cx, x2, y2);
    let (old, x, y) = handle
        .update(cx, |a, _, _| {
            let c = a.chart.as_ref().unwrap();
            assert_eq!(c.overlays.len(), 2, "Trend line click failed");
            let p = c.overlays[1].levels[0];
            let (x, y) = plot::anchor_point(b, c, p);
            (p, x, y)
        })
        .unwrap();
    point_action(handle, cx, x, y, "down");
    point_action(handle, cx, x + 30., y + 15., "drag");
    assert!(
        handle
            .update(cx, |a, _, _| a.chart.as_ref().unwrap().editing == Some(1))
            .unwrap(),
        "drag preview was not hit-tested"
    );
    capture(handle, cx, "flow-05-edit");
    point_action(handle, cx, x + 30., y + 15., "up");
    let new = handle
        .update(cx, |a, _, _| {
            a.chart.as_ref().unwrap().overlays[1].levels[0]
        })
        .unwrap();
    assert_ne!(old.at, new.at);
    key(handle, cx, "ctrl-z");
    assert_eq!(
        old.at,
        handle
            .update(cx, |a, _, _| a.chart.as_ref().unwrap().overlays[1].levels
                [0]
            .at)
            .unwrap()
    );
    key(handle, cx, "ctrl-y");
    assert_eq!(
        new.at,
        handle
            .update(cx, |a, _, _| a.chart.as_ref().unwrap().overlays[1].levels
                [0]
            .at)
            .unwrap()
    );
    let invalid = dir.join("QA_INVALID.csv");
    std::fs::write(
        &invalid,
        "Date,Open,High,Low,Close,Volume\nnot-a-date,1,2,1,1,8\n",
    )
    .unwrap();
    let original = handle
        .update(cx, |a, _, _| {
            std::mem::replace(&mut a.qa_files.as_mut().unwrap().csv, invalid)
        })
        .unwrap();
    key(handle, cx, "ctrl-o");
    until(
        handle,
        cx,
        |a, _, _| a.fetch.task.is_none(),
        "invalid CSV completion",
    )
    .await;
    assert!(handle
        .update(cx, |a, _, _| a
            .chart
            .as_ref()
            .is_some_and(|c| c.overlays.len() == 2)
            && a.desk
                .message
                .as_ref()
                .is_some_and(|(m, _)| m.starts_with("CSV not opened")))
        .unwrap());
    handle
        .update(cx, |a, _, _| a.qa_files.as_mut().unwrap().csv = original)
        .unwrap();
    // Pan back in time with a real drag. Zoom stays bounded after many moves.
    let before = handle
        .update(cx, |a, _, _| a.chart.as_ref().unwrap().end)
        .unwrap();
    point_action(handle, cx, x2, y2 + 50., "down");
    point_action(handle, cx, x2 + 72., y2 + 50., "drag");
    point_action(handle, cx, x2 + 72., y2 + 50., "up");
    let zoom_before = handle
        .update(cx, |a, _, _| {
            let c = a.chart.as_ref().unwrap();
            assert!(c.end < before);
            c.count()
        })
        .unwrap();
    point_action(handle, cx, x2, y2 + 50., "zoom");
    assert!(handle
        .update(cx, |a, _, _| a.chart.as_ref().unwrap().count()
            < zoom_before)
        .unwrap());
    key(handle, cx, "ctrl-k");
    capture(handle, cx, "flow-06-search-overlay");
    // Install fixture index by dispatching the real dialog action; only picker result is replaced.
    handle
        .update(cx, |a, _, cx| a.open_directory_file(cx))
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| a.search_note.starts_with("Imported 66"),
        "local index import",
    )
    .await;
    // Stock browsing and search are separate request lanes. Read imported labels only; never
    // request prices, classify SEC issuer associations as ETFs, or use incomplete page counts.
    handle
        .update(cx, |a, _, cx| a.set_market_filter(0, cx))
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| !a.browse.qa_pending() && a.browse.qa_page().is_some(),
        "open 66-row local directory",
    )
    .await;
    handle
        .update(cx, |a, w, cx| {
            let p = a.browse.qa_page().unwrap();
            assert_eq!(
                (p.total, p.page, p.page_size, p.hits.len()),
                (66, 0, 32, 32)
            );
            assert_eq!(p.scope, "your imported SEC directory");
            assert!(
                p.warning.is_none() && a.browse.qa_error().is_empty() && a.fetch.task.is_none()
            );
            a.browse
                .jump
                .update(cx, |box_, cx| box_.replace_text_in_range(None, "3", w, cx));
            a.jump_catalog_page(w, cx);
        })
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| !a.browse.qa_pending() && a.browse.qa_page().is_some_and(|p| p.page == 2),
        "jump directly to last imported page",
    )
    .await;
    handle
        .update(cx, |a, w, cx| {
            let p = a.browse.qa_page().unwrap();
            assert_eq!(p.hits.len(), 2);
            assert!(p.hits.iter().any(|h| h.symbol.ticker == "QASET65"));
            a.browse.jump.update(cx, |field, cx| {
                field.replace_text_in_range(None, "4", w, cx)
            });
            a.jump_catalog_page(w, cx);
            assert!(!a.browse.qa_pending() && a.browse.qa_error().contains("outside"));
            assert_eq!(a.browse.qa_page().unwrap().page, 2);
        })
        .unwrap();
    capture(handle, cx, "flow-11-directory-last-page");
    for filter in [1, 2] {
        handle
            .update(cx, |a, _, cx| a.set_market_filter(filter, cx))
            .unwrap();
        until(
            handle,
            cx,
            |a, _, _| {
                !a.browse.qa_pending()
                    && a.browse.qa_page().is_some_and(|p| {
                        p.total == 0
                            && p.warning
                                .as_deref()
                                .is_some_and(|w| w.contains("does not report instrument types"))
                    })
            },
            "unknown SEC types stay explicitly unknown",
        )
        .await;
    }
    handle
        .update(cx, |a, _, cx| {
            assert!(
                a.chart
                    .as_ref()
                    .is_some_and(|c| c.series.symbol.exchange == "LOCAL")
                    && a.fetch.task.is_none()
            );
            a.set_market_filter(4, cx);
        })
        .unwrap();
    // Use only the local directory. Hold the original result's hitbox through an edit:
    // accepting a vanished row must never change the selected instrument or chart.
    fill(handle, cx, false, "QAFIX");
    until(
        handle,
        cx,
        |a, _, _| a.matches.len() == 1 && a.matches[0].symbol.ticker == "QAFIX",
        "automatic input lookup",
    )
    .await;
    cx.update_window(handle.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    let hit = handle
        .update(cx, |a, _, _| {
            a.results_scroll
                .bounds_for_item(0)
                .expect("first listing is laid out")
        })
        .unwrap();
    let (rx, ry) = (f32::from(hit.left()) + 12., f32::from(hit.top()) + 12.);
    fill(handle, cx, false, "UNKNOWN-FIXTURE");
    click(handle, cx, rx, ry);
    assert!(
        handle
            .update(cx, |a, _, _| a.listing.is_none()
                && a.chart
                    .as_ref()
                    .is_some_and(|c| c.series.symbol.exchange == "LOCAL"))
            .unwrap(),
        "a stale result changed the selected market"
    );
    key(handle, cx, "ctrl-k");
    fill(handle, cx, false, "QAFIX");
    key(handle, cx, "escape");
    cx.background_executor()
        .timer(Duration::from_millis(650))
        .await;
    assert!(
        handle
            .update(cx, |a, _, _| !a.results_open
                && a.matches.is_empty()
                && a.directory.task.is_none())
            .unwrap(),
        "a dismissed typeahead reopened or repopulated the dialog"
    );
    key(handle, cx, "ctrl-k");
    fill(handle, cx, false, "QASET");
    until(
        handle,
        cx,
        |a, _, _| a.matches.len() == 65,
        "all 65 local matches visible to paging",
    )
    .await;
    for _ in 0..23 {
        key(handle, cx, "down");
    }
    assert!(
        handle
            .update(cx, |a, _, _| a.active_match == Some(22)
                && a.match_page == 1)
            .unwrap(),
        "keyboard navigation did not cross the pagination boundary"
    );
    key(handle, cx, "pageup");
    assert!(
        handle
            .update(cx, |a, _, _| a.active_match == Some(2) && a.match_page == 0)
            .unwrap(),
        "page-up did not return to same relative position"
    );
    capture(handle, cx, "flow-09-paged-typeahead");
    fill(handle, cx, false, "UNKNOWN-FIXTURE");
    key(handle, cx, "enter");
    until(
        handle,
        cx,
        |a, _, _| a.search_note.starts_with("No match") && a.matches.is_empty(),
        "no-results search",
    )
    .await;
    fill(handle, cx, false, "QAFIX");
    key(handle, cx, "enter");
    until(
        handle,
        cx,
        |a, _, _| a.matches.len() == 1,
        "verified fixture search",
    )
    .await;
    key(handle, cx, "down");
    key(handle, cx, "enter");
    until(
        handle,
        cx,
        |a, _, _| {
            a.chart.is_none() && a.fetch.task.is_none() && a.data_error.contains("directory record")
        },
        "specific unavailable source, never stale candles",
    )
    .await;
    capture(handle, cx, "flow-07-source-unavailable");
    key(handle, cx, "ctrl-o");
    until(
        handle,
        cx,
        |a, _, _| {
            a.chart
                .as_ref()
                .is_some_and(|c| c.series.symbol.exchange == "LOCAL")
        },
        "recover an offline chart",
    )
    .await;
    if !std::env::args_os().any(|a| a == "--compact") {
        cx.update_window(handle.into(), |_, window, _| {
            window.resize(size(px(900.), px(590.)))
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(175))
            .await;
    }
    key(handle, cx, "ctrl-j");
    until(
        handle,
        cx,
        |a, w, _| a.chat_open && !a.desk.moving() && w.viewport_size().width == px(900.),
        "compact redraw",
    )
    .await;
    let chart_width = handle
        .update(cx, |a, _, _| {
            f32::from(a.line_bounds.get().unwrap().size.width)
        })
        .unwrap();
    assert!(
        chart_width >= 470.,
        "chart clipped at compact size: {chart_width}"
    );
    capture(handle, cx, "flow-08-compact");
    qa_layout::exercise(handle, cx).await;
    // Never touch the real system clipboard during QA. Verify the production input-method
    // API returns only the mask, Escape clears the editor, and saving does not launch history.
    const DUMMY: &str = "QA_TOKEN_IS_NOT_A_PROVIDER_CREDENTIAL";
    handle
        .update(cx, |a, w, cx| {
            a.open_market_access(w, cx);
            a.market_ui.key_input.update(cx, |f, cx| {
                f.replace_text_in_range(None, DUMMY, w, cx);
                let mut range = None;
                let display = f.text_for_range(0..DUMMY.len(), &mut range, w, cx).unwrap();
                assert_eq!(display, "*".repeat(DUMMY.len()));
                assert_eq!(range, Some(0..DUMMY.len()));
            });
        })
        .unwrap();
    capture(handle, cx, "flow-10-session-input-mask");
    key(handle, cx, "escape");
    assert!(handle
        .update(cx, |a, _, cx| !a.market_ui.access_open
            && a.market_ui.key_input.read(cx).content.is_empty()
            && a.router.stock_key_source().unwrap()
                == candel_feed::StockKeySource::NotConfigured)
        .unwrap());
    handle
        .update(cx, |a, w, cx| {
            a.open_market_access(w, cx);
            a.market_ui
                .key_input
                .update(cx, |f, cx| f.replace_text_in_range(None, DUMMY, w, cx));
            a.save_market_key(w, cx);
            assert!(a.market_ui.key_input.read(cx).content.is_empty());
            assert_eq!(
                a.router.stock_key_source().unwrap(),
                candel_feed::StockKeySource::Session
            );
            assert!(a.fetch.task.is_none() && a.directory.task.is_none());
            a.router.set_stock_key(None).unwrap();
            a.close_market_access(w, cx);
        })
        .unwrap();
    // A real canonical export from the browser has timestamp_ms, not trade dates.
    // Keydown opens the native picker; only the picker response is substituted. Reload
    // must keep the original three observations on invalid new bytes, then recover.
    let timed = dir.join("QA_IRREGULAR.csv");
    let source="timestamp_ms,open,high,low,close,volume\n-1,2,3,1,2.1,0\n1001,2,3,1,2.2,3\n10001,2,3,1,2.12345678,4\n";
    std::fs::write(&timed, source).unwrap();
    handle
        .update(cx, |a, w, cx| {
            a.qa_files.as_mut().unwrap().csv = timed.clone();
            a.root_focus.focus(w, cx);
        })
        .unwrap();
    key(handle, cx, "ctrl-o");
    until(
        handle,
        cx,
        |a, _, _| {
            a.chart
                .as_ref()
                .is_some_and(|c| c.local_basis() == Some(chart::LocalBasis::UtcObservations))
        },
        "open genuine timestamp_ms project file as UTC observations",
    )
    .await;
    handle
        .update(cx, |a, _, _| {
            let c = a.chart.as_ref().unwrap();
            assert_eq!(c.interval_label(), "UTC observations");
            assert!(c.clock_detail().contains("No uniform spacing"));
            assert_eq!(c.series.candles[0].timestamp_ns, -1_000_000);
            assert!(c
                .label_stamp(&c.series.candles[0])
                .contains("1969-12-31 23:59:59.999 UTC"));
            assert_eq!(c.series.candles[2].close.raw(), 212_345_678);
            assert!(
                c.series.source_label.contains("currency unverified") && !c.series.is_live_source
            );
        })
        .unwrap();
    capture(handle, cx, "flow-15-utc-observations");
    std::fs::write(
        &timed,
        // Missing volume is valid OHLC. Use a genuinely impossible range for
        // this failure-path test so it cannot hide successful nullable imports.
        "timestamp_ms,open,high,low,close,volume\n10001,2,3,1,4,\n",
    )
    .unwrap();
    handle
        .update(cx, |a, _, cx| a.load(a.timeframe, cx))
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| a.fetch.task.is_none() && !a.data_error.is_empty(),
        "invalid reload preserves prior observed chart",
    )
    .await;
    handle
        .update(cx, |a, _, _| {
            let c = a.chart.as_ref().unwrap();
            assert_eq!(c.series.candles.len(), 3);
            assert_eq!(c.series.candles[2].close.raw(), 212_345_678);
            assert!(
                a.data_error.contains("invalid OHLC price range"),
                "{}",
                a.data_error
            );
        })
        .unwrap();
    std::fs::write(&timed, source.replace("2.12345678,4", "2.12345679,4")).unwrap();
    handle
        .update(cx, |a, _, cx| a.load(a.timeframe, cx))
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| {
            a.fetch.task.is_none()
                && a.data_error.is_empty()
                && a.chart.as_ref().is_some_and(|c| {
                    c.series
                        .candles
                        .last()
                        .is_some_and(|b| b.close.raw() == 212_345_679)
                })
        },
        "same file reload replaces only observed data",
    )
    .await;
    verify_us_pair(handle, cx, &dir).await;
    std::fs::write(dir.join(if std::env::args_os().any(|a|a=="--compact"){"flow-compact-pass.txt"}else{"flow-regular-pass.txt"}),"verified archival XTAI:2330 + XTAI:1623, pointer/keyboard source switching, CSV, keys, drawing/cancel, pan/zoom, overlay, offline directory, no-data recovery, compact, typeahead, stale rows, paging, session credential mask").unwrap();
}

// The file chooser is the only substituted OS interaction; all import, paging, keyboard
// selection, source gating and recovery go through the public-facing native controls.
async fn verify_us_pair(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, dir: &std::path::Path) {
    let nas = dir.join("qa-nasdaqlisted.txt");
    let other = dir.join("qa-otherlisted.txt");
    std::fs::write(&nas,"Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares\nQAA|QA Common Stock|Q|N|N|100|N|N\nQAF|QA Index Trust|S|N|N|100|Y|N\nFile Creation Time: 1202202614:30|||||||\n").unwrap();
    std::fs::write(&other,"ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol\nQA$B|QA Holdings Preferred Stock|F|QApB|N|100|N|QA-B\nQQ|QA Ordinary Shares|N|QQ|N|100|N|QQ\nFiledTest|QA Test Issue|N|QQ|N|100|Y|QQ\nFile Creation Time: 1201202610:00||||||\n").unwrap();
    handle
        .update(cx, |a, _, cx| {
            a.import_listing_paths(vec![other.clone(), nas.clone()], cx)
        })
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| {
            a.search_note
                .contains("Imported 4 listing records from 2 files")
        },
        "two-file native picker callback",
    )
    .await;
    handle
        .update(cx, |a, _, cx| a.set_market_filter(0, cx))
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| {
            a.browse
                .qa_page()
                .is_some_and(|p| p.total == 4 && p.sources.len() == 2)
        },
        "actual four-row combined source drawer",
    )
    .await;
    handle
        .update(cx, |a, _, _| {
            let p = a.browse.qa_page().unwrap();
            assert!(p
                .sources
                .iter()
                .all(|s| s.retrieved_unix_ms.is_none() && s.as_of_date.is_some()));
            assert!(p
                .hits
                .iter()
                .all(|h| h.currency.is_none() && h.market_provider_id() == Some("reference")));
        })
        .unwrap();
    capture(handle, cx, "flow-16-us-paired-directory");
    handle
        .update(cx, |a, _, cx| {
            a.import_listing_paths(vec![nas.clone(), nas.clone()], cx)
        })
        .unwrap();
    until(
        handle,
        cx,
        |a, _, _| a.search_note.contains("previous directory is unchanged"),
        "failed conflicting native pair preserves prior index",
    )
    .await;
    // Search by the displayed canonical ACT symbol, not just its vendor-safe alias.
    key(handle, cx, "ctrl-k");
    fill(handle, cx, false, "TXSE:QA$B");
    key(handle, cx, "enter");
    until(
        handle,
        cx,
        |a, _, _| a.matches.len() == 1 && a.matches[0].symbol.ticker == "QA$B",
        "actual qualified US official ticker with dollar",
    )
    .await;
    key(handle, cx, "down");
    key(handle, cx, "enter");
    until(
        handle,
        cx,
        |a, _, _| a.data_error.contains("directory record"),
        "reference-only US record never requests a substituted price",
    )
    .await;
    handle
        .update(cx, |a, _, _| {
            assert!(a.fetch.task.is_none() && a.chart.is_none());
        })
        .unwrap();
}

// This QA-only driver keeps the same isolated data directory across four *different native
// processes*. A single in-memory read/write check cannot prove the desktop actually reopens a pin.
async fn watch_restart_flow(handle: WindowHandle<Terminal>, cx: &mut AsyncApp, phase: &str) {
    let path = std::env::var_os("CANDEL_DATA_DIR")
        .map(PathBuf::from)
        .expect("a QA data directory is required");
    assert!(
        path.is_absolute() && path.file_name().is_some_and(|n| n == "qa-watch-restarts"),
        "refuse non-QA watch storage"
    );
    let fixtures: Vec<_> = [("XLON", "GBp"), ("XLON", "GBP"), ("XETR", "EUR")]
        .into_iter()
        .map(|(venue, unit)| SearchHit {
            reference_provider: None,
            symbol: Symbol::new(venue, "QA_FIXTURE"),
            name: "Synthetic watch-restart identity, no price".into(),
            exchange_name: venue.into(),
            kind: "QA fixture".into(),
            currency: Some(unit.into()),
            source: "Disposable offline restart regression only".into(),
        })
        .collect();
    let expected: &[usize] = match phase {
        "seed" | "empty" => &[],
        "remove" => &[0, 1, 2],
        "clear" => &[0, 2],
        _ => panic!("unknown QA watch phase"),
    };
    until(
        handle,
        cx,
        |a, _, _| !a.watch_busy,
        "load watchlist in a new native process",
    )
    .await;
    handle
        .update(cx, |a, _, _| {
            assert!(
                a.chart.is_none() && a.fetch.task.is_none(),
                "reopening a pin must not request or invent prices"
            );
            assert_eq!(
                a.watch.len(),
                expected.len(),
                "unexpected persistent watchlist length"
            );
            for i in expected {
                assert!(
                    a.watch
                        .iter()
                        .any(|x| watchlist::same_listing(x, &fixtures[*i])),
                    "missing exact venue/currency after restart"
                );
            }
        })
        .unwrap();
    let actions: &[usize] = match phase {
        "seed" => &[0, 1, 2],
        "remove" => &[1],
        "clear" => &[0, 2],
        _ => &[],
    };
    for i in actions {
        handle
            .update(cx, |a, _, cx| {
                a.listing = Some(fixtures[*i].clone());
                a.watch_toggle(cx);
            })
            .unwrap();
        until(
            handle,
            cx,
            |a, _, _| !a.watch_busy,
            "persist exact native pin via real watch path",
        )
        .await;
    }
    let final_set: &[usize] = match phase {
        "seed" => &[0, 1, 2],
        "remove" => &[0, 2],
        _ => &[],
    };
    handle
        .update(cx, |a, _, cx| {
            a.set_market_filter(4, cx);
            assert!(a.chart.is_none() && a.fetch.task.is_none() && !a.browse.qa_pending());
            assert_eq!(a.watch.len(), final_set.len(), "failed native watch update");
            for i in final_set {
                assert!(a
                    .watch
                    .iter()
                    .any(|x| watchlist::same_listing(x, &fixtures[*i])));
            }
        })
        .unwrap();
    crate::appearance::qa_companion(handle, cx, phase).await;
    let evidence = PathBuf::from("target/native-v3-qa");
    std::fs::create_dir_all(&evidence).unwrap();
    std::fs::write(
        evidence.join(format!("watch-{phase}-pass.txt")),
        format!(
            "separate native process; {phase}; {} exact identities; no quote or history request",
            final_set.len()
        ),
    )
    .unwrap();
}
