// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! One local daemon owns the state directory for its lifetime. Replace before
//! acknowledging, and never reconstruct unreadable or corrupt state as empty.
use axum::http::StatusCode;
use candel_store::atomic_file;
use serde::{de::DeserializeOwned, Serialize};
use std::{io, path::Path, sync::Mutex};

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
    let mut staged = existing.clone();
    let result = change(&mut staged)?;
    let bytes = serde_json::to_vec(&staged).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "state encoding failed".into(),
        )
    })?;
    if bytes.len() > MAX_BYTES {
        return Err((
            StatusCode::INSUFFICIENT_STORAGE,
            "local state has reached its configured storage limit".into(),
        ));
    }
    atomic_file::replace(path, &bytes).map_err(|_| {
        (
            StatusCode::INSUFFICIENT_STORAGE,
            "could not save local state; change not acknowledged".into(),
        )
    })?;
    *existing = staged;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
