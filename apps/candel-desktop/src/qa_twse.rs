// Explicit, read-only TWSE integration check. Never a shipping startup action.
use super::*;
use gpui::{AsyncApp, EntityInputHandler, KeyUpEvent, Keystroke, PlatformInput, WindowHandle};
use serde_json::{json, Value};
type WindowId = WindowHandle<Terminal>;
fn activate(handle: WindowId, cx: &mut AsyncApp) -> Result<(), String> {
    qa::key(handle, cx, "enter");
    cx.update_window(handle.into(), |_, w, cx| {
        w.dispatch_event(
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
            }),
            cx,
        );
    })
    .map_err(|_| "Could not activate the focused native control.".to_owned())
}
async fn issuer_row(handle: WindowId, cx: &mut AsyncApp) -> Result<SearchHit, String> {
    qa::key(handle, cx, "alt-shift-t");
    let focused = handle
        .update(cx, |s, w, cx| {
            s.browse
                .issuer_query
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        })
        .unwrap_or(false);
    if !focused {
        return Err("The Taiwan issuer keyboard route did not focus the native field.".into());
    }
    handle
        .update(cx, |s, w, cx| {
            s.browse.issuer_query.update(cx, |field, cx| {
                field.replace_text_in_range(None, "1623", w, cx)
            })
        })
        .map_err(|_| "No issuer search field.")?;
    qa::key(handle, cx, "enter");
    qa_market::wait_for(
        handle,
        cx,
        70,
        |s, _, _| {
            !s.browse.qa_pending()
                && (s.browse.qa_page().is_some() || !s.browse.qa_error().is_empty())
        },
        "the official issuer index filtered to 1623",
    )
    .await?;
    let expected=handle.update(cx,|s,_,_|{
        let p=s.browse.qa_page().ok_or_else(||format!("TWSE official directory: {}",s.browse.qa_error()))?;
        if p.total!=1 || p.hits.len()!=1 || p.hits[0].symbol!=Symbol::new("XTAI","1623") || !candel_feed::twse_openfigi_eligible(&p.hits[0]) ||
            p.sources.iter().all(|v|v.as_of_date.is_none()) {return Err("Expected one dated official XTAI:1623 issuer, with no established type or currency.".to_owned());}
        Ok(p.hits[0].clone())
    }).map_err(|_|"No issuer result.")??;
    qa::key(handle, cx, "down");
    if !handle
        .update(cx, |s, w, _| s.browse.first_hit.is_focused(w))
        .unwrap_or(false)
    {
        return Err("Down did not focus the filtered issuer.".into());
    }
    activate(handle, cx)?;
    Ok(expected)
}
async fn exercise(handle: WindowId, cx: &mut AsyncApp, verify: bool) -> Result<Value, String> {
    if std::env::var_os("TWELVE_DATA_API_KEY").is_some() {
        return Err("Unset all personal stock credentials.".into());
    }
    handle
        .update(cx, |s, w, cx| {
            s.root_focus.focus(w, cx);
            s.router.set_stock_key(None)
        })
        .map_err(|_| "No verification window.")?
        .map_err(|_| "Could not isolate stock credentials.")?;
    let expected = if verify {
        issuer_row(handle, cx).await?
    } else {
        qa::key(handle, cx, "ctrl-k");
        qa::fill(handle, cx, false, "XTAI:2330");
        qa::key(handle, cx, "enter");
        qa_market::wait_for(
            handle,
            cx,
            100,
            |s, _, _| s.directory.task.is_none() && s.last_query == "XTAI:2330",
            "the public Taiwan listing",
        )
        .await?;
        let (index, expected) = handle
            .update(cx, |s, _, _| {
                let targets: Vec<_> = s
                    .match_rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, r)| s.matches.get(*r).map(|h| (i, h)))
                    .filter(|(_, h)| {
                        h.symbol == Symbol::new("XTAI", "2330")
                            && h.kind == "Common Stock"
                            && candel_feed::twse_eligibility(h)
                    })
                    .collect();
                if targets.len() != 1 {
                    return Err(format!(
                        "Expected one eligible TWD common stock: found {}. {}",
                        targets.len(),
                        s.search_note
                    ));
                }
                Ok((targets[0].0, targets[0].1.clone()))
            })
            .map_err(|_| "No symbol result.")??;
        for _ in 0..=index {
            qa::key(handle, cx, "down");
        }
        qa::key(handle, cx, "enter");
        expected
    };
    qa_market::wait_for(
        handle,
        cx,
        20,
        |s, _, _| s.fetch.task.is_none() && !s.results_open,
        "the no-key historical-data state",
    )
    .await?;
    let no_history = handle
        .update(cx, |s, _, _| {
            s.chart.is_none()
                && s.price_history.is_none()
                && s.listing.as_ref() == Some(&expected)
                && s.market_ui.qa_twse().1.is_none()
                && s.market_ui.qa_twse_reference().is_none()
                && s.router.stock_key_source().ok()
                    == Some(candel_feed::StockKeySource::NotConfigured)
                && (s.data_error == candel_feed::FeedError::MissingKey.to_string()
                    || s.data_error.contains("directory record"))
        })
        .unwrap_or(false);
    if !no_history {
        return Err(
            "No-key history did not remain explicitly unavailable. Close verification withheld."
                .into(),
        );
    }
    qa::key(handle, cx, "alt-d");
    qa_market::wait_for(
        handle,
        cx,
        4,
        |s, _, _| s.desk.panel == desk::Panel::Details && !s.desk.moving(),
        "the actual market details panel",
    )
    .await?;
    let mut found = handle
        .update(cx, |s, w, _| s.market_ui.twse_focus.is_focused(w))
        .unwrap_or(false);
    for _ in 0..180 {
        if found {
            break;
        }
        qa::key(handle, cx, "tab");
        if handle
            .update(cx, |s, w, _| s.market_ui.twse_focus.is_focused(w))
            .unwrap_or(false)
        {
            found = true;
            break;
        }
    }
    if !found {
        qa::capture(handle, cx, "public-twse-focus-failure");
        let labels = handle
            .update(cx, |s, w, _| {
                format!(
                    "details={}, issuer={}, quote_form={}, root_focused={}, width={:.0}",
                    s.desk.panel == desk::Panel::Details,
                    s.equity_listing()
                        .is_some_and(candel_feed::twse_openfigi_eligible),
                    s.equity_listing().is_some(),
                    s.root_focus.is_focused(w),
                    f32::from(w.viewport_size().width)
                )
            })
            .unwrap_or_default();
        return Err(format!(
            "The market details keyboard path did not reach the published close action. {labels}"
        ));
    }
    activate(handle, cx)?;
    qa_market::wait_for(
        handle,
        cx,
        55,
        |s, _, _| {
            let (pending, close, err) = s.market_ui.qa_twse();
            !pending && (close.is_some() || !err.is_empty())
        },
        "the exchange's public published close",
    )
    .await?;
    let evidence=handle.update(cx,|s,_,_|{
        let (_,entry,err)=s.market_ui.qa_twse();
        let q=entry.ok_or_else(||format!("TWSE official close unavailable: {err}"))?;
        if q.symbol!=expected.symbol||q.currency!="TWD"||q.mic_code!="XTAI"||q.close.raw()<=0||q.received_at_s<=0||q.reference_checked_at_s<=0||s.chart.is_some()||s.market_ui.qa_quote().is_some(){
            return Err("The official close disagrees with the verified listing or the app substituted it for missing chart data.".to_owned());}
        let reference=match (verify,s.market_ui.qa_twse_reference()) {
            (true,Some(r)) if r.reference_provider=="OpenFIGI" && !r.venue_figi.is_empty() && !r.reference_name.is_empty() && !r.official_name.is_empty() &&
                s.listing.as_ref()==Some(&expected) && expected.currency.is_none() && q.instrument_type=="Common Stock" => Some(json!({"source":r.reference_provider,"venue_figi":r.venue_figi,"reference_name":r.reference_name,"exchange_reported_name":r.official_name,"original_directory_currency_still_unknown":true})),
            (false,None)=>None,
            _=>return Err("Listing verification provenance or original record is inconsistent.".to_owned()),
        };
        Ok(json!({"listing_verification":reference,"provider":"Taiwan Stock Exchange","dataset":candel_feed::TWSE_DATASET_URL,"access":"keyless public published close, one verified XTAI listing","listing":q.symbol.to_string(),"currency":q.currency,"session_date":q.session_date,"source_close":q.close_decimal,"session_open":q.session.open_decimal,"session_high":q.session.high_decimal,"session_low":q.session.low_decimal,"reported_volume":q.session.volume,"volume_unit":q.volume_unit(),"transactions":q.session.transactions,"snapshot_received_at_s":q.received_at_s,"reference_checked_at_s":q.reference_checked_at_s,"historical_chart_loaded":false,"live_quote":false}))
    }).map_err(|_|"Could not verify exchange close.")??;
    qa::capture(
        handle,
        cx,
        if verify {
            "public-twse-openfigi-close"
        } else {
            "public-twse-close"
        },
    );
    Ok(evidence)
}
pub(super) async fn run(handle: WindowId, cx: &mut AsyncApp, verify: bool) -> bool {
    let path = std::path::Path::new(if verify {
        "target/native-v3-qa/public-twse-openfigi-proof.json"
    } else {
        "target/native-v3-qa/public-twse-proof.json"
    });
    if std::fs::create_dir_all(path.parent().unwrap()).is_err()
        || std::fs::write(path, br#"{"passed":false,"state":"running"}"#).is_err()
    {
        return false;
    }
    let result = exercise(handle, cx, verify).await;
    let passed = result.is_ok();
    let proof = match result {
        Ok(scope) => json!({"passed":true,"scope":scope}),
        Err(stage_error) => json!({"passed":false,"stage_error":stage_error}),
    };
    std::fs::write(path, serde_json::to_vec_pretty(&proof).unwrap()).is_ok() && passed
}
