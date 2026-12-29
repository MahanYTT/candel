// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! One local daemon owns the state directory for its lifetime. Replace before
//! acknowledging, and never reconstruct unreadable or corrupt state as empty.
use axum::http::StatusCode;
use candel_store::atomic_file;
use serde::{de::DeserializeOwned, Serialize};
use std::{
    io::{self, BufWriter, Write},
    path::Path,
    sync::Mutex,
};

pub(crate) const MAX_BYTES: usize = 16 * 1024 * 1024;
pub(crate) type ApiError = (StatusCode, String);

pub(crate) fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match atomic_file::read_bounded(path, MAX_BYTES)? {
        None => Ok(T::default()),
        Some(raw) => serde_json::from_slice(&raw).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "cannot read {}: {e}; existing file was not changed",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
            )
        }),
    }
}
pub(crate) fn open_component<T: DeserializeOwned + Default>(
    path: &Path,
) -> Option<std::sync::Arc<Mutex<T>>> {
    match load(path) {
        Ok(value) => Some(std::sync::Arc::new(Mutex::new(value))),
        Err(_) => {
            tracing::warn!(component=?path.file_name(),"saved state is unavailable; original retained and this component is disabled until repaired");
            None
        }
    }
}
pub(crate) fn require<T>(
    component: &Option<std::sync::Arc<Mutex<T>>>,
) -> Result<&Mutex<T>, ApiError> {
    component.as_deref().ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        "saved component unavailable; original data was not changed".into(),
    ))
}
pub(crate) fn commit<T: Clone + Serialize, R>(
    state: &Mutex<T>,
    path: &Path,
    change: impl FnOnce(&mut T) -> Result<R, ApiError>,
) -> Result<R, ApiError> {
    let mut existing = state.lock().map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "local state unavailable".into(),
        )
    })?;
    stage_and_save(&mut *existing, path, change)
}

struct BoundedWriter<W> {
    inner: W,
    remaining: usize,
}
impl<W: Write> Write for BoundedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "local state exceeds byte limit",
            ));
        }
        let n = self.inner.write(buf)?;
        self.remaining -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Caller already holds the component mutex. Validate explicit no-ops before
/// staging. For a real change, stream bounded JSON into the private atomic
/// temp file: do not allocate another complete encoded copy of the database.
pub(crate) fn stage_and_save<T: Clone + Serialize, R>(
    existing: &mut T,
    path: &Path,
    change: impl FnOnce(&mut T) -> Result<R, ApiError>,
) -> Result<R, ApiError> {
    let mut staged = existing.clone();
    let result = change(&mut staged)?;
    write_state(path, &staged, MAX_BYTES)?;
    *existing = staged;
    Ok(result)
}
fn write_state<T: Serialize>(path: &Path, value: &T, limit: usize) -> Result<(), ApiError> {
    atomic_file::replace_with(path, |file| {
        let mut out = BoundedWriter {
            inner: BufWriter::new(file),
            remaining: limit,
        };
        serde_json::to_writer(&mut out, value).map_err(|e| {
            io::Error::new(e.io_error_kind().unwrap_or(io::ErrorKind::InvalidData), e)
        })?;
        out.flush()
    })
    .map_err(|e| match e.kind() {
        io::ErrorKind::FileTooLarge => (
            StatusCode::INSUFFICIENT_STORAGE,
            "local state has reached its configured storage limit".into(),
        ),
        io::ErrorKind::InvalidData => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "state encoding failed".into(),
        ),
        _ => (
            StatusCode::INSUFFICIENT_STORAGE,
            "could not save local state; change not acknowledged".into(),
        ),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn streamed_limits_preserve_the_old_file_and_leave_no_temp_on_rejection() {
        let dir = std::env::temp_dir().join(format!("candel-bounded-json-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.json");
        let original = br#"{"known":true}"#;
        std::fs::write(&file, original).unwrap();
        let error = write_state(&file, &vec!["abcdefghij"; 30], 32).unwrap_err();
        assert_eq!(error.0, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        write_state(&file, &vec!["x"], 5).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), br#"["x"]"#);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn failed_save_or_corruption_does_not_publish_a_new_state() {
        let dir = std::env::temp_dir().join(format!(
            "candel-daemon-persistence-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let state = Mutex::new(vec![1u8]);
        // A directory cannot be the target regular file.
        let error = commit(&state, &dir, |v| {
            v.push(2);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.0, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(*state.lock().unwrap(), [1]);
        let path = dir.join("state.json");
        fs::write(&path, b"broken").unwrap();
        assert!(load::<Vec<u8>>(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        commit(&state, &path, |v| {
            v.push(3);
            Ok(())
        })
        .unwrap();
        assert_eq!(load::<Vec<u8>>(&path).unwrap(), [1, 3]);
        fs::remove_dir_all(dir).unwrap();
    }
}
