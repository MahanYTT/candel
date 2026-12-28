// Optional read-only test of the actual native app and the provider's published
// AAPL demonstration access. Not compiled into production. No broker, no
// inherited credentials and no comparison to a made-up price fixture.
use super::*;
use gpui::{AsyncApp, EntityInputHandler, KeyUpEvent, Keystroke, PlatformInput, WindowHandle};
use serde::Serialize;
use std::time::{Duration, Instant};
type Desk = WindowHandle<Terminal>;
#[derive(Serialize)]
struct Provenance {
    provider: &'static str,
    access: &'static str,
    symbol: String,
    currency: String,
    history_bars: usize,
    history_first: String,
    history_last: String,
    quote_session: String,
    quote_minute_time_supplied: bool,
    quote_and_last_close_match_when_same_session: Option<bool>,
}
pub(super) async fn wait_for(
    handle: Desk,
    cx: &mut AsyncApp,
    seconds: u64,
    predicate: impl Fn(&mut Terminal, &mut Window, &mut Context<Terminal>) -> bool,
    what: &str,
) -> Result<(), String> {
    let stop = Instant::now() + Duration::from_secs(seconds);
    loop {
        cx.update_window(handle.into(), |_, w, cx| w.draw(cx).clear(cx))
            .map_err(|_| "Hidden native window closed.".to_owned())?;
        if handle
            .update(cx, |app, w, cx| predicate(app, w, cx))
            .map_err(|_| "Cannot inspect hidden window.".to_owned())?
        {
            return Ok(());
        }
        if Instant::now() >= stop {
            return Err(format!("Timed out waiting for {what}."));
        }
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
}
async fn exercise(handle: Desk, cx: &mut AsyncApp) -> Result<Provenance, String> {
    // Also guarded before opening a window. Even in the isolated process never
    // use an inherited stock credential, copy from the clipboard or consult a broker.
    if std::env::var_os("TWELVE_DATA_API_KEY").is_some() {
        return Err("Unset TWELVE_DATA_API_KEY for this public-only test.".into());
    }
    // Real startup focuses the terminal root (main.rs). Hidden verification
    // deliberately never focuses the OS window; give its GPUI focus tree the
    // same internal, window-local starting point as the shipping app.
    handle
        .update(cx, |s, w, cx| {
            s.root_focus.focus(w, cx);
            s.router.set_stock_key(None)
        })
        .map_err(|_| "Native surface missing.".to_owned())?
        .map_err(|_| "Could not isolate stock credentials.".to_owned())?;
    qa::key(handle, cx, "ctrl-shift-m");
    handle
        .update(cx, |s, w, cx| {
            if !s.market_ui.access_open
                || !s
                    .market_ui
                    .key_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
            {
                return Err(
                    "The market-access keyboard route did not focus the native credential field."
                        .to_owned(),
                );
            }
            // Public example credential from Twelve Data's own API documentation.
            // Never set the process environment or visit an external sign-in page.
            s.market_ui
                .key_input
                .update(cx, |f, cx| f.replace_text_in_range(None, "demo", w, cx));
            Ok(())
        })
        .map_err(|_| "Cannot fill the native market-access field.".to_owned())??;
    qa::key(handle, cx, "enter");
    let ready = handle
        .update(cx, |s, _, cx| {
            s.market_ui.key_input.read(cx).content.is_empty()
                && matches!(
                    s.router.stock_key_source(),
                    Ok(candel_feed::StockKeySource::Session)
                )
                && s.fetch.task.is_none()
                && s.market_ui.qa_quote().is_none()
        })
        .map_err(|_| "Could not verify session credential state.".to_owned())?;
    if !ready {
        return Err("Session-only market-access form failed; no live request sent.".into());
    }
    qa::key(handle, cx, "escape");
    qa::key(handle, cx, "ctrl-k");
    qa::fill(handle, cx, false, "AAPL");
    qa::key(handle, cx, "enter");
    wait_for(
        handle,
        cx,
        100,
        |s, _, _| s.directory.task.is_none() && s.last_query == "AAPL",
        "public stock directory",
    )
    .await?;
    let (row, expected) = handle
        .update(cx, |s, _, _| {
            let eligible: Vec<_> = s
                .match_rows
                .iter()
                .enumerate()
                .filter_map(|(i, &r)| s.matches.get(r).map(|h| (i, h)))
                .filter(|(_, h)| {
                    h.symbol.ticker == "AAPL"
                        && h.exchange_name.eq_ignore_ascii_case("NASDAQ")
                        && h.currency.as_deref() == Some("USD")
                        && h.kind.eq_ignore_ascii_case("Common Stock")
                })
                .collect();
            if eligible.len() != 1 {
                return Err(format!(
                    "Expected one AAPL NASDAQ USD common stock; got {}. {}",
                    eligible.len(),
                    s.search_note
                ));
            }
            Ok((eligible[0].0, eligible[0].1.clone()))
        })
        .map_err(|_| "Cannot inspect verified search results.".to_owned())??;
    for _ in 0..=row {
        qa::key(handle, cx, "down");
    }
    if !handle
        .update(cx, |s, _, _| s.active_match == Some(row))
        .unwrap_or(false)
    {
        return Err("Keyboard selected another directory row.".into());
    }
    qa::key(handle, cx, "enter");
    wait_for(
        handle,
        cx,
        45,
        |s, _, _| s.fetch.task.is_none() && !s.results_open,
        "published daily history",
    )
    .await?;
    let (bars,first,last,last_close)=handle.update(cx,|s,_,_|{
        let c=s.chart.as_ref().ok_or_else(||format!("Public AAPL history unavailable: {}",s.data_error))?;
        let rows=&c.series.candles;
        if c.series.symbol!=expected.symbol || c.tf!=Timeframe::Days(1) || c.series.is_live_source ||
            rows.is_empty() || rows.len()>300 || rows.windows(2).any(|p|p[0].timestamp_ns>=p[1].timestamp_ns)
            || rows.iter().any(|b|b.close.raw()<=0 || b.low>b.open.min(b.close) || b.high<b.open.max(b.close)) {
            return Err("History did not qualify as ordered, verified daily bars for the selected listing.".to_owned());
        }
        if s.market_ui.qa_quote().is_some() || s.market_ui.qa_quote_status().0 {return Err("The app fetched a quote before it was requested.".to_owned());}
        Ok((rows.len(),chart::stamp(&rows[0],c.tf),chart::stamp(rows.last().unwrap(),c.tf),rows.last().unwrap().close))
    }).map_err(|_|"Cannot inspect public AAPL history.".to_owned())??;
    qa::capture(handle, cx, "public-market-01-history");
    qa::key(handle, cx, "alt-d");
    wait_for(
        handle,
        cx,
        3,
        |s, _, _| s.desk.panel == desk::Panel::Details && !s.desk.moving(),
        "native details panel",
    )
    .await?;
    let mut focused = handle
        .update(cx, |s, w, _| s.market_ui.quote_focus.is_focused(w))
        .unwrap_or(false);
    for _ in 0..180 {
        if focused {
            break;
        }
        qa::key(handle, cx, "tab");
        if handle
            .update(cx, |s, w, _| s.market_ui.quote_focus.is_focused(w))
            .unwrap_or(false)
        {
            focused = true;
            break;
        }
    }
    if !focused {
        return Err(
            "Keyboard traversal did not reach Request quote in the actual Details panel.".into(),
        );
    }
    // GPUI's dispatch_keystroke helper sends a key down but not a key up.
    // The pinned GPUI activates focused button controls on key release.
    qa::key(handle, cx, "enter");
    cx.update_window(handle.into(), |_, w, cx| {
        w.dispatch_event(
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
            }),
            cx,
        );
    })
    .map_err(|_| "Cannot activate native Request quote.".to_owned())?;
    wait_for(
        handle,
        cx,
        35,
        |s, _, _| {
            !s.market_ui.qa_quote_status().0
                && (s.market_ui.qa_quote().is_some() || !s.market_ui.qa_quote_status().1.is_empty())
        },
        "explicit quote response",
    )
    .await?;
    let evidence=handle.update(cx,|s,_,_|{
        let q=s.market_ui.qa_quote().ok_or_else(||format!("Public AAPL quote unavailable: {}",s.market_ui.qa_quote_status().1))?;
        if q.symbol!=expected.symbol||q.currency!="USD"||q.mic_code!=expected.symbol.exchange||q.close.raw()<=0||q.received_at_s<=0 {
            return Err("Quote disagreed with the selected venue, currency, identity or price contract.".to_owned());
        }
        Ok(Provenance {provider:"Twelve Data",access:"published public AAPL demo; one listing only",symbol:q.symbol.to_string(),currency:q.currency.clone(),
            history_bars:bars,history_first:first,history_last:last.clone(),quote_session:q.session_date.clone(),quote_minute_time_supplied:q.last_quote_at_s.is_some(),
            // In an open session two legitimate requests can be different. Record the observation, do not claim parity.
            quote_and_last_close_match_when_same_session:(q.session_date==last).then_some(q.close==last_close)})
    }).map_err(|_|"Cannot inspect public AAPL quote.".to_owned())??;
    qa::capture(handle, cx, "public-market-02-quote");
    Ok(evidence)
}
pub(super) async fn run(handle: Desk, cx: &mut AsyncApp) -> bool {
    let path = std::path::Path::new("target/native-v3-qa/public-market-proof.json");
    // A crash, failed renderer or network timeout must never leave yesterday's
    // green marker looking like proof for this invocation.
    if std::fs::create_dir_all(path.parent().unwrap()).is_err()
        || std::fs::write(path, br#"{"passed":false,"state":"running"}"#).is_err()
    {
        return false;
    }
    let result = exercise(handle, cx).await;
    let passed = result.is_ok();
    let payload = match result {
        Ok(proof) => serde_json::json!({"passed":true,"scope":proof}),
        Err(problem) => serde_json::json!({"passed":false,"stage_error":problem}),
    };
    if std::fs::write(path, serde_json::to_vec_pretty(&payload).unwrap()).is_err() {
        return false;
    }
    eprintln!(
        "Public AAPL native probe: {}",
        if passed {
            "passed"
        } else {
            "not verified; see scoped QA result"
        }
    );
    passed
}
