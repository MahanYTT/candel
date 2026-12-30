//! Side-effect-free operator commands. Run before starting a Tokio runtime,
//! binding a listener, acquiring a writer lock or creating a data directory.
use super::{persistence, valid_channel_id, DaemonRelayStore};
use candel_auth::AccountManager;
use candel_sync::QuantHubRegistry;
use serde::Serialize;
use std::{ffi::OsString, fs, io, path::Path};

const HELP: &str = r#"Usage:
  candel-daemon                       Start one loopback-only Candel node
  candel-daemon --check-core-state DIR
                                      Read-only check of three database files
  candel-daemon --version | --help

Default: http://127.0.0.1:8787  (use /app/, /mobile/ or /health)
Set CANDEL_DATA_DIR to a private, persistent directory before starting.
CANDEL_BIND accepts a loopback address:port; CANDEL_PORT changes the default port.
No broker, market-data entitlement or verification email is configured by default.

For --check-core-state use a stopped node or offline backup. It never starts a
server or repairs files. It checks core accounts, workspace relay and registry
only, not account pins, candles, data-feed rights or backup completeness."#;

pub(crate) fn handle(
    args: impl IntoIterator<Item = OsString>,
) -> Result<bool, Box<dyn std::error::Error>> {
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(false);
    };
    match command.to_str() {
        Some("--help" | "-h") if args.next().is_none() => println!("{HELP}"),
        Some("--version" | "-V") if args.next().is_none() => {
            println!("candel-daemon {}", env!("CARGO_PKG_VERSION"))
        }
        Some("--check-core-state") => {
            let Some(dir) = args.next().filter(|v| !v.is_empty()) else {
                return Err(
                    "--check-core-state requires an explicit stopped node or backup directory"
                        .into(),
                );
            };
            if args.next().is_some() {
                return Err("unexpected arguments; run candel-daemon --help".into());
            }
            let (report, ok) = check(Path::new(&dir));
            println!("{}", serde_json::to_string(&report)?);
            if !ok {
                return Err(
                    "core state was not fully readable; see the report; no data was changed".into(),
                );
            }
        }
        _ => return Err("unknown arguments; run candel-daemon --help (no server started)".into()),
    }
    Ok(true)
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Finding {
    NotPresent,
    Readable,
    UnreadableOrUnrecognized,
    ChangedDuringCheck,
    LegacyUnowned,
    IncompleteOwnership,
    NotChecked,
}
#[derive(Serialize)]
struct Report {
    scope: &'static str,
    result: &'static str,
    accounts: Finding,
    relay: Finding,
    package_registry: Finding,
}
fn probe(path: &Path, inspect: impl FnOnce(&Path) -> Finding) -> Finding {
    let before = match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Finding::NotPresent,
        _ => return Finding::UnreadableOrUnrecognized,
    };
    let found = inspect(path);
    match fs::symlink_metadata(path) {
        Ok(m)
            if m.is_file()
                && m.len() == before.len()
                && m.modified().ok() == before.modified().ok() =>
        {
            found
        }
        _ => Finding::ChangedDuringCheck,
    }
}
fn check(dir: &Path) -> (Report, bool) {
    use Finding::*;
    let mut r = Report {
        scope: "three_core_databases_only",
        result: "directory_not_readable",
        accounts: NotChecked,
        relay: NotChecked,
        package_registry: NotChecked,
    };
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return (r, false);
    }
    r.accounts = probe(&dir.join("accounts_v1.json"), |p| {
        if AccountManager::server(p).check_storage().is_ok() {
            Readable
        } else {
            UnreadableOrUnrecognized
        }
    });
    r.relay = probe(&dir.join("e2ee_relay_v3.json"), |p| {
        let Ok(store) = persistence::load::<DaemonRelayStore>(p) else {
            return UnreadableOrUnrecognized;
        };
        if store
            .channel_owners
            .keys()
            .any(|k| !store.channels.contains_key(k))
            || store.channels.iter().any(|(id, rows)| {
                !valid_channel_id(id) || rows.iter().any(|row| &row.channel_id != id)
            })
        {
            IncompleteOwnership
        } else if store
            .channels
            .keys()
            .any(|id| !store.channel_owners.contains_key(id))
        {
            LegacyUnowned
        } else {
            Readable
        }
    });
    r.package_registry = probe(
        &dir.join("quant_hub_v3.json"),
        |p| match persistence::load::<QuantHubRegistry>(p).map(|r| r.saved_ownership()) {
            Ok(candel_sync::HubOwnership::Complete) => Readable,
            Ok(candel_sync::HubOwnership::LegacyUnowned) => LegacyUnowned,
            Ok(candel_sync::HubOwnership::Inconsistent) => IncompleteOwnership,
            Err(_) => UnreadableOrUnrecognized,
        },
    );
    let all = [r.accounts, r.relay, r.package_registry];
    let ok = all.contains(&Readable) && all.iter().all(|v| matches!(v, Readable | NotPresent));
    r.result = if all == [NotPresent; 3] {
        "no_core_database_files"
    } else if ok {
        "present_core_files_readable"
    } else {
        "review_required"
    };
    (r, ok)
}
