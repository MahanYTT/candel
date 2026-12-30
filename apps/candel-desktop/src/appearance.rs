// Non-sensitive display preferences only. No account, symbols, filenames, chats,
// market keys, or network activity. Defaults are not implicitly written to disk.
use super::{
    view::{bold, button, col, muted, row},
    *,
};
use candel_store::atomic_file;
use serde::{Deserialize, Serialize};
use std::path::Path;
const FILE: &str = "native-appearance-v1.json";
const MAX: usize = 2048;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Values {
    reduce_motion: Option<bool>,
    candles: Option<bool>,
    chat_width: Option<u16>,
}
impl Values {
    fn with(mut self, new: Self) -> Self {
        if new.reduce_motion.is_some() {
            self.reduce_motion = new.reduce_motion;
        }
        if new.candles.is_some() {
            self.candles = new.candles;
        }
        if new.chat_width.is_some() {
            self.chat_width = new.chat_width;
        }
        self
    }
    fn check(&self) -> Result<(), String> {
        if self.chat_width.is_some_and(|v| !(256..=490).contains(&v)) {
            return Err("Saved sidebar width is outside the supported range.".into());
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    display: Values,
}
#[derive(Clone, Copy)]
pub(super) enum Setting {
    Motion(bool),
    Candles(bool),
    Width(u16),
}
impl Setting {
    fn patch(self) -> Values {
        let mut v = Values::default();
        match self {
            Self::Motion(b) => v.reduce_motion = Some(b),
            Self::Candles(b) => v.candles = Some(b),
            Self::Width(n) => v.chat_width = Some(n.clamp(256, 490)),
        };
        v
    }
}
fn path() -> Result<PathBuf, String> {
    crate::watchlist::path()
        .map(|p| p.with_file_name(FILE))
        .map_err(|_| "A local application data folder is unavailable.".into())
}
fn read(path: &Path) -> Result<Values, String> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() || m.file_type().is_symlink() => {
            return Err("The display preferences path is not a regular file.".into())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Values::default()),
        Err(_) => return Err("Could not inspect saved display preferences.".into()),
        _ => {}
    }
    let Some(bytes) = atomic_file::read_bounded(path, MAX)
        .map_err(|_| "Could not read the small preferences file.")?
    else {
        return Ok(Values::default());
    };
    let d: Document = serde_json::from_slice(&bytes)
        .map_err(|_| "The preferences file is unreadable or has an unsupported format.")?;
    if d.version != 1 {
        return Err("This preferences file has an unsupported version.".into());
    }
    d.display.check()?;
    Ok(d.display)
}
fn merge(path: &Path, change: Values) -> Result<(), String> {
    let _guard = atomic_file::try_lock(path)
        .map_err(|_| "Another writer or the folder permissions prevented a safe save.")?;
    let display = read(path)?.with(change);
    display.check()?;
    let bytes = serde_json::to_vec_pretty(&Document {
        version: 1,
        display,
    })
    .map_err(|_| "Could not encode the display preferences.")?;
    atomic_file::replace(path, &bytes)
        .map_err(|_| "Could not finish saving the display preferences to disk.".into())
}
#[derive(Default)]
pub(super) struct AppearanceUi {
    started: bool,
    loading: bool,
    writing: bool,
    pending: Values,
    last_problem: Option<String>,
}
impl Terminal {
    pub(super) fn start_appearance(&mut self, cx: &mut Context<Self>) {
        if self.appearance.started {
            return;
        }
        self.appearance.started = true;
        self.appearance.loading = true;
        let worker = self
            .runtime
            .spawn_blocking(|| path().and_then(|p| read(&p)));
        cx.spawn(async move |entity, cx| {
            let outcome = worker
                .await
                .unwrap_or_else(|_| Err("Reading display preferences was interrupted.".into()));
            let _ = entity.update(cx, |s, cx| {
                s.appearance.loading = false;
                match outcome {
                    Ok(saved) => {
                        let effective = saved.with(s.appearance.pending);
                        s.apply_appearance(effective, cx);
                        s.appearance.last_problem = None;
                    }
                    Err(err) => {
                        s.appearance.last_problem = Some(format!(
                            "{err} Using session settings; the original file was not replaced."
                        ));
                    }
                }
                if s.appearance.last_problem.is_none() {
                    s.flush_appearance(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn apply_appearance(&mut self, values: Values, cx: &mut Context<Self>) {
        if let Some(b) = values.reduce_motion {
            self.reduced = b;
            cx.set_reduce_motion(b);
            if b {
                self.desk.floating = None;
                self.finish_flight(Instant::now());
            }
        }
        if let Some(b) = values.candles {
            self.bar_style = b;
        }
        if let Some(n) = values.chat_width {
            self.desk.chat_size = f32::from(n);
        }
    }
    pub(super) fn set_appearance(&mut self, value: Setting, cx: &mut Context<Self>) {
        let new = value.patch();
        self.apply_appearance(new, cx);
        self.appearance.pending = self.appearance.pending.with(new);
        self.appearance.last_problem = None;
        if !self.appearance.started {
            self.start_appearance(cx);
        }
        self.flush_appearance(cx);
        cx.notify();
    }
    fn flush_appearance(&mut self, cx: &mut Context<Self>) {
        if self.appearance.loading
            || self.appearance.writing
            || self.appearance.pending == Values::default()
        {
            return;
        }
        let delta = std::mem::take(&mut self.appearance.pending);
        self.appearance.writing = true;
        let worker = self
            .runtime
            .spawn_blocking(move || path().and_then(|p| merge(&p, delta)));
        cx.spawn(async move|entity,cx|{
            let outcome=worker.await.unwrap_or_else(|_|Err("Saving display preferences was interrupted.".into()));
            let _=entity.update(cx,|s,cx|{
                s.appearance.writing=false;
                match outcome{
                    Ok(())=>{s.appearance.last_problem=None;s.flush_appearance(cx);}
                    Err(msg)=>{s.appearance.pending=delta.with(s.appearance.pending);let note=format!("Changed for this session only. {msg} Your existing preferences were not replaced.");
                        s.appearance.last_problem=Some(note.clone());s.desk.notice(note);}
                }cx.notify();
            });
        }).detach();
    }
    pub(super) fn change_dock_width(&mut self, amount: i16, cx: &mut Context<Self>) {
        let value = (self.desk.chat_size.round() as i16 + amount).clamp(256, 490) as u16;
        self.set_appearance(Setting::Width(value), cx);
    }
    pub(super) fn appearance_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut ui=col().gap_1().child(bold("Appearance on this computer"))
            .child(row().gap_2().flex_wrap()
                .child(button("appearance-motion",if self.reduced{"Motion off"}else{"Motion on"},!self.reduced).on_click(cx.listener(|s,_,_,cx|s.set_appearance(Setting::Motion(!s.reduced),cx))))
                .child(button("appearance-candles",if self.bar_style{"Candlesticks"}else{"Close line"},self.bar_style).on_click(cx.listener(|s,_,_,cx|s.set_appearance(Setting::Candles(!s.bar_style),cx)))))
            .child(row().gap_2().flex_wrap().child(muted(format!("Copilot width: {:.0} px",self.desk.chat_size)))
                .when(self.desk.chat_size>256.,|r|r.child(button("appearance-narrower","Narrower",false).on_click(cx.listener(|s,_,_,cx|s.change_dock_width(-24,cx)))))
                .when(self.desk.chat_size<490.,|r|r.child(button("appearance-wider","Wider",false).on_click(cx.listener(|s,_,_,cx|s.change_dock_width(24,cx))))))
            .child(muted("Only changed display settings are saved. No symbol, chat content, credentials, or open file path is included."));
        if let Some(note) = self.appearance.last_problem.as_ref() {
            ui = ui
                .child(
                    gpui::div()
                        .id("appearance-problem")
                        .role(gpui::Role::Status)
                        .child(muted(note.clone())),
                )
                .when(!self.appearance.writing && !self.appearance.loading, |r| {
                    r.child(
                        button("retry-appearance", "Retry saved preferences", false).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.appearance.last_problem = None;
                                if s.appearance.pending == Values::default() {
                                    s.appearance.started = false;
                                    s.start_appearance(cx);
                                } else {
                                    s.flush_appearance(cx);
                                }
                                cx.notify();
                            }),
                        ),
                    )
                });
        } else if self.appearance.writing {
            ui = ui.child(muted("Saving display changes locally."));
        }
        ui
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_file_on_read_then_merge_only_explicit_settings() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(FILE);
        assert_eq!(read(&target).unwrap(), Values::default());
        assert!(!target.exists());
        merge(&target, Setting::Motion(true).patch()).unwrap();
        merge(&target, Setting::Width(372).patch()).unwrap();
        assert_eq!(
            read(&target).unwrap(),
            Values {
                reduce_motion: Some(true),
                candles: None,
                chat_width: Some(372)
            }
        );
        merge(&target, Setting::Candles(false).patch()).unwrap();
        let data = std::fs::read_to_string(&target).unwrap();
        let v: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 2);
        assert_eq!(v["display"].as_object().unwrap().len(), 3);
        assert!(
            !data.contains("symbol")
                && !data.contains("path")
                && !data.contains("credential")
                && !data.contains("prompt")
        );
    }
    #[test]
    fn invalid_unknown_or_future_preferences_never_replaced_by_a_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(FILE);
        for bad in [
            br#"{"version":2,"display":{}}"#.as_slice(),
            br#"{"version":1,"display":{"chat_width":1}}"#.as_slice(),
            br#"{"version":1,"display":{"unexpected":true}}"#.as_slice(),
            b"not JSON".as_slice(),
        ] {
            std::fs::write(&target, bad).unwrap();
            assert!(merge(&target, Setting::Motion(true).patch()).is_err());
            assert_eq!(std::fs::read(&target).unwrap(), bad);
        }
        let huge = vec![b' '; MAX + 1];
        std::fs::write(&target, &huge).unwrap();
        assert!(merge(&target, Setting::Motion(true).patch()).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), huge);
    }
    #[test]
    fn contested_store_failure_preserves_existing_file_then_retry_merges() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(FILE);
        merge(&target, Setting::Candles(false).patch()).unwrap();
        let guard = atomic_file::try_lock(&target).unwrap();
        assert!(merge(&target, Setting::Motion(true).patch()).is_err());
        assert_eq!(read(&target).unwrap().candles, Some(false));
        drop(guard);
        merge(&target, Setting::Motion(true).patch()).unwrap();
        assert_eq!(read(&target).unwrap().candles, Some(false));
        assert_eq!(read(&target).unwrap().reduce_motion, Some(true));
    }
}
#[cfg(feature = "native-qa")]
pub(super) async fn qa_companion(
    handle: gpui::WindowHandle<Terminal>,
    cx: &mut gpui::AsyncApp,
    phase: &str,
) {
    assert!(std::env::var_os("CANDEL_DATA_DIR").is_some());
    qa_market::wait_for(
        handle,
        cx,
        7,
        |s, _, _| s.appearance.started && !s.appearance.loading && !s.appearance.writing,
        "process-local appearance first read",
    )
    .await
    .unwrap();
    let effective = handle
        .update(cx, |s, w, cx| {
            s.root_focus.focus(w, cx);
            (s.reduced, s.bar_style, s.desk.chat_size.round() as u16)
        })
        .unwrap();
    let pre = match phase {
        "seed" => (false, true, 312),
        "remove" => (true, false, 336),
        "clear" => (false, false, 312),
        "empty" => (false, true, 312),
        _ => panic!("Unknown isolated profile phase"),
    };
    assert_eq!(
        effective, pre,
        "display preferences did not open from the previous process"
    );
    match phase {
        "seed" => {
            qa::key(handle, cx, "alt-m");
            qa::key(handle, cx, "alt-c");
            qa::key(handle, cx, "alt-shift-right");
        }
        "remove" => {
            qa::key(handle, cx, "alt-m");
            qa::key(handle, cx, "alt-shift-left");
        }
        "clear" => qa::key(handle, cx, "alt-c"),
        "empty" => {}
        _ => unreachable!(),
    }
    let post = match phase {
        "seed" => (true, false, 336),
        "remove" => (false, false, 312),
        _ => (false, true, 312),
    };
    qa_market::wait_for(
        handle,
        cx,
        7,
        |s, _, _| {
            !s.appearance.loading
                && !s.appearance.writing
                && s.appearance.pending == Values::default()
        },
        "persist only changed native display fields",
    )
    .await
    .unwrap();
    let saved = read(&path().unwrap()).unwrap();
    assert_eq!(
        (saved.reduce_motion, saved.candles, saved.chat_width),
        (Some(post.0), Some(post.1), Some(post.2))
    );
    assert!(handle
        .update(cx, |s, _, _| s.appearance.last_problem.is_none()
            && (s.reduced, s.bar_style, s.desk.chat_size.round() as u16)
                == post)
        .unwrap());
}
