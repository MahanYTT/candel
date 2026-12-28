// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Small file operations shared by persistent local state. Readers see either the
//! previous complete version or the replacement. Writers that merge data must
//! lock the stable sibling file (locking the replaced inode is insufficient).
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_TMP: AtomicU64 = AtomicU64::new(0);

fn sibling(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    let mut name = OsString::from(
        path.file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a file name"))?,
    );
    name.push(suffix);
    Ok(path.with_file_name(name))
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn private_options() -> OpenOptions {
    #[cfg(not(unix))]
    return OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = OpenOptions::new();
        options.mode(0o600);
        options
    }
}

/// Nonblocking interprocess lock. A busy second window can retry without
/// freezing its UI. Dropping the handle (including on process exit) unlocks.
pub fn try_lock(path: &Path) -> io::Result<File> {
    fs::create_dir_all(parent(path))?;
    let file = private_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(sibling(path, ".lock")?)?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

/// Blocking variant for serialized background store transactions.
pub fn lock(path: &Path) -> io::Result<File> {
    fs::create_dir_all(parent(path))?;
    let file = private_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(sibling(path, ".lock")?)?;
    file.lock()?;
    Ok(file)
}

/// NotFound is the only empty-state case. Check the actual bytes read too:
/// metadata can become stale, and not every filesystem has a reliable length.
pub fn read_bounded(path: &Path, max: usize) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let oversized = || io::Error::new(io::ErrorKind::InvalidData, "saved file exceeds size limit");
    if file.metadata()?.len() > max as u64 {
        return Err(oversized());
    }
    let mut bytes = Vec::new();
    file.take((max as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(oversized());
    }
    Ok(Some(bytes))
}

/// On Windows a short-lived reader without FILE_SHARE_DELETE (for example
/// an OS indexer) can temporarily block even an atomic replacement. Retry
/// sharing/lock contention only, with a bounded delay, never truncate/delete
/// the destination or report success for a failed replacement.
fn publish(tmp: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(windows)]
    for ms in [5, 10, 20, 40, 80, 160, 320] {
        match fs::rename(tmp, dest) {
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(ms))
            }
            v => return v,
        }
    }
    fs::rename(tmp, dest)
}

/// Publish only a complete file. Never truncate the previous file and never
/// reuse a named scratch file left by another writer.
pub fn replace_with<F>(path: &Path, write: F) -> io::Result<()>
where
    F: FnOnce(&mut File) -> io::Result<()>,
{
    let dir = parent(path);
    fs::create_dir_all(dir)?;
    let (tmp, mut file) = loop {
        let n = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
        let tmp = sibling(path, &format!(".{}.{}.tmp", std::process::id(), n))?;
        match private_options().write(true).create_new(true).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = write(&mut file).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| publish(&tmp, path)) {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_with(path, |f| f.write_all(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_write_preserves_previous_and_never_uses_another_writers_temp() {
        let dir = std::env::temp_dir().join(format!("candel-atomic-test-{}", std::process::id()));
        let path = dir.join("prefs.json");
        replace(&path, b"before").unwrap();
        let err = replace_with(&path, |f| {
            f.write_all(b"partial")?;
            Err(io::Error::other("test failure"))
        });
        assert!(err.is_err());
        assert_eq!(read_bounded(&path, 6).unwrap().unwrap(), b"before");
        assert!(read_bounded(&path, 5).is_err());
        let guard = try_lock(&path).unwrap();
        assert_eq!(
            try_lock(&path).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(guard);
        let again = try_lock(&path).unwrap();
        drop(again);
        replace(&path, b"after").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"after");
        fs::remove_dir_all(dir).unwrap();
    }
}
