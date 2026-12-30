// Native-only integration check. Uses a locally generated CSV and a temporary
// explicit picker answer; all Save/Open/Apply/Cancel paths run through the
// shipping key dispatcher, validation, storage and chart state.
use super::*;
use gpui::{AsyncApp, WindowHandle};
pub(super) async fn exercise(handle: WindowHandle<Terminal>, cx: &mut AsyncApp) {
    let directory =
        std::env::var_os("CANDEL_DATA_DIR").expect("isolated QA data directory required");
    let dir = PathBuf::from(directory).join("layout-qa");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("saved-{}.candel-layout.json", std::process::id()));
    let bad = dir.join(format!("foreign-{}.candel-layout.json", std::process::id()));
    let missing = dir.join(format!("missing-{}.candel-layout.json", std::process::id()));
    if handle.update(cx, |a, _, _| a.chat_open).unwrap() {
        qa::key(handle, cx, "ctrl-j");
    }
    handle
        .update(cx, |a, w, cx| {
            assert!(a
                .active_workspace
                .as_ref()
                .is_some_and(|k| matches!(k, WorkspaceKey::File(_, _))));
            a.layout_ui.qa_path = Some(path.clone());
            a.root_focus.focus(w, cx);
            a.edit_chart(Action::Clear, cx);
            a.edit_chart(Action::High, cx);
            assert_eq!(a.chart.as_ref().unwrap().overlays.len(), 1);
        })
        .unwrap();
    qa::key(handle, cx, "ctrl-s");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |a, _, _| a.layout_ui.status == "Chart layout saved.",
        "atomic local layout write",
    )
    .await
    .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let val: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(val["identity"]["source"], "local_csv");
    assert_eq!(val["view"]["drawings"][0]["action"], "high");
    assert!(val["view"]["drawings"][0]["anchors"][0]
        .get("value")
        .is_none());
    assert!(
        val.get("candles").is_none() && !String::from_utf8_lossy(&bytes).contains("QA_FIXTURE")
    );
    handle
        .update(cx, |s, _, cx| {
            s.edit_chart(Action::Clear, cx);
            s.edit_chart(Action::Low, cx);
            assert_eq!(s.chart.as_ref().unwrap().overlays[0].action, Action::Low);
        })
        .unwrap();
    qa::key(handle, cx, "ctrl-shift-o");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |a, _, _| a.layout_ui.qa_state() == (false, true),
        "review matching layout",
    )
    .await
    .unwrap();
    assert!(handle
        .update(cx, |a, _, _| a.chart.as_ref().unwrap().overlays[0].action
            == Action::Low)
        .unwrap());
    qa::capture(handle, cx, "flow-13-layout-preview");
    qa::key(handle, cx, "escape");
    assert!(handle
        .update(cx, |a, _, _| a.layout_ui.qa_state() == (false, false)
            && a.chart.as_ref().unwrap().overlays[0].action == Action::Low)
        .unwrap());
    qa::key(handle, cx, "ctrl-shift-o");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |a, _, _| a.layout_ui.qa_state() == (false, true),
        "second matching layout preview",
    )
    .await
    .unwrap();
    qa::key(handle, cx, "ctrl-enter");
    assert!(handle
        .update(cx, |a, _, _| a.layout_ui.qa_state() == (false, false)
            && a.layout_ui.status.contains("applied to the open data")
            && a.chart.as_ref().unwrap().overlays[0].action == Action::High)
        .unwrap());
    let mut other = val.clone();
    other["identity"]["file_location_id"] = "another-source".into();
    std::fs::write(&bad, serde_json::to_vec(&other).unwrap()).unwrap();
    handle
        .update(cx, |s, _, _| s.layout_ui.qa_path = Some(bad.clone()))
        .unwrap();
    qa::key(handle, cx, "ctrl-shift-o");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |a, _, _| {
            a.layout_ui.qa_state() == (false, false)
                && a.layout_ui.status.contains("another data source")
        },
        "reject foreign-source layout",
    )
    .await
    .unwrap();
    let mut other = val;
    other["view"]["drawings"][0]["anchors"][0]["time_ns"] = 17.into();
    std::fs::write(&missing, serde_json::to_vec(&other).unwrap()).unwrap();
    handle
        .update(cx, |s, _, _| s.layout_ui.qa_path = Some(missing.clone()))
        .unwrap();
    qa::key(handle, cx, "ctrl-shift-o");
    qa_market::wait_for(
        handle,
        cx,
        7,
        |a, _, _| a.layout_ui.qa_state() == (false, true),
        "same-source layout pending bar verification",
    )
    .await
    .unwrap();
    qa::key(handle, cx, "ctrl-enter");
    handle
        .update(cx, |s, _, _| {
            assert!(s.layout_ui.status.contains("No changes were made"));
            assert!(
                s.fetch.task.is_none()
                    && s.chart.as_ref().unwrap().overlays[0].action == Action::High
            );
            s.layout_ui.qa_path = None;
        })
        .unwrap();

    // Continue from the restored full-chart high into historical replay. It
    // must not appear on the past chart, even through zoom or a one-bar step.
    qa::key(handle, cx, "alt-r");
    qa::key(handle, cx, "home");
    assert!(handle
        .update(cx, |s, _, _| {
            let c = s.chart.as_ref().unwrap();
            s.desk.drawer == Some(desk::Drawer::Replay)
                && c.start == 0
                && c.end == 1
                && c.replay_limited()
                && c.overlays.iter().all(|item| !c.permits(item))
        })
        .unwrap());
    qa::key(handle, cx, "right");
    assert!(handle
        .update(cx, |s, _, _| s.chart.as_ref().unwrap().end == 2)
        .unwrap());
    qa::capture(handle, cx, "flow-14-historical-replay");
    crate::observation_export::exercise_replay(handle, cx).await;
    qa::key(handle, cx, "left");
    assert!(handle
        .update(cx, |s, _, _| s.chart.as_ref().unwrap().end == 1)
        .unwrap());
    qa::key(handle, cx, "end");
    assert!(handle
        .update(cx, |s, _, _| {
            let c = s.chart.as_ref().unwrap();
            c.end == c.series.candles.len()
                && !c.replay_limited()
                && c.overlays.iter().all(|item| c.permits(item))
        })
        .unwrap());
    qa::key(handle, cx, "alt-r");
    crate::price_history::exercise(handle, cx).await;
}
