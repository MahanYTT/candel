# Candel

Candel is a charting and market-data research workspace. The desktop is native Rust/GPUI. Its browser desk and mobile companion can also run from a loopback node. None of the production entry points places orders, connects to a brokerage balance, or makes up a quote when a source is missing.

**This checkout is a development candidate, not the previously published v6.1.0 binary.** Check the [release page](https://github.com/MahanYTT/candel/releases) for what has actually been packaged. Do not assume the public site, an installed copy, or an older installer already contains this source.

## Start with the workflow you need

| Surface | Use it for | Start here |
| --- | --- | --- |
| Native desktop | Find an exact listing, inspect observed prices, draw, replay, import a file or save a chart layout. No WebView. | [Desktop guide](apps/candel-desktop/README.md) |
| Browser desk | Search reference data, open local files, inspect bars and export the observations you can see. | Static entry points in [apps/candel-site](apps/candel-site), or open the local node's `/app/`. |
| Local mobile companion | Use the same portable charts and source labels. Optionally install only the offline interface; account/session data is never part of that cache. | Open `/mobile/` on the node. [Operator and account guide](apps/candel-daemon/LOCAL_NODE.md) |
| CLI and stdio MCP | Inspect, validate and backtest your own OHLCV observations. A ticker by itself never supplies prices. | [CLI commands and formats](apps/candel-cli/README.md) |

**First minute, no key:** open the native app to see genuine dated Taiwan sessions. Use Up/Down to switch between the two verified stocks, Left/Right for their published dates, or Ctrl+Shift+B for the full Taiwan exchange report. For other markets use Ctrl+K and check the exact ticker, venue and source. A source may identify a listing without supplying a price. In the browser, try the same exchange report or open your own OHLCV file; no account or external price request is needed for either path.

From the repository root, using an up-to-date Rust toolchain:

```sh
cargo build --locked --release -p candel-cli -p candel-daemon
cargo run --locked --release -p candel-cli -- --help
cargo run --locked --release -p candel-desktop
```

The desktop needs the OS graphics SDKs documented in the [native guide](apps/candel-desktop/README.md) and [CI configuration](.github/workflows/ci.yml). If you start the daemon, set its private data directory first. Its default listener is `127.0.0.1:8787`; it is not an Internet-facing authenticated gateway.

## What a listing means

A result identifies the source, symbol and venue. The same ticker can mean different issuers; a currency's spelling can change its unit (`GBp` is not `GBP`). A directory result is **not** evidence of historical price entitlement, tradability, market-open status, or a connected account.

- **Global reference:** search or page the provider's actual stock and ETF snapshots with their source status. Partial, stale, unavailable and conflicting data remain visible as such. The local node can serve one page at a time instead of requiring a large download on every phone.
- **Taiwan daily report:** the native desktop (Ctrl+Shift+B) and the [browser/mobile desk](apps/candel-site) open the [complete dated exchange edition](apps/candel-site/open-data/README.md#complete-daily-board). Every row can be paged, searched or downloaded without a market key. A missing close stays missing; the report does not assign a per-row currency or security class.
- **Taipei Exchange (TPEx):** the [separate venue report](apps/candel-site/reports/tpex/index.html) offers a four-digit view and the complete published edition, including ETFs and warrants. Every code retains its original spelling. Location or ticker alone does not establish a TWSE listing.
- **Taiwan:** an official exchange issuer registry supplements missing commercial listings. A registry entry is not automatically a confirmed TWD common stock. An optional, separately labeled lookup can verify an exact venue-level identity and then read a published exchange session. The report's trading date and the retrieval time are distinct.
- **United States:** open the original, user-selected NasdaqTrader listed/other-listed files for an independent, local-only reference universe, including original names, symbols, file dates and documented segments. An unreported security class or unit is not inferred. Imported identity does not authorize or automatically request paid prices.
- **Quotes and history:** Twelve Data requires the user's or operator's authorized subscription for the exact venue, instrument and interval. A regular-session quote is separate from the last chart bar. Reported/unreported volume is preserved; no other listing, currency, derivative or exchange fills missing observations.
- **Local observations:** files do not establish quote currency, exchange ownership, feed latency or coverage. Daily session dates and explicitly timestamped intraday observations are not interchangeable. Export and replay honor the cursor rather than disclosing later rows.
- **Accounts and offline use:** account verification and password recovery use the local node's configured mail service. Existing verified accounts can sign in or revoke their current session without sending email. Offline mode never assumes a user is authenticated. A saved history must be explicitly opened, comes with its source/time, and is not labeled live.

See the [source contracts and provider restrictions](crates/candel-feed/README.md), [dated independent coverage audit](docs/qa-reference-coverage.md), and [open production gates](ROADMAP.md). No one data vendor is a guaranteed universe of every world stock, and Candel does not claim Yahoo Finance parity.

## Verify the checked-out source

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
node --test tests/site/*.test.mjs
python3 tests/site/check_static.py
python3 -m unittest discover -s tests/packaging -p 'test_*.py'
```

Browser interaction checks use Python Playwright, a fresh profile and a specified Chromium executable. See [tests/site](tests/site), the [Windows build/verification script](scripts/build-and-check-native.ps1), and [CI](.github/workflows/ci.yml). Some checks intentionally opt into live reference or documented demonstration endpoints; a green fixture run is not proof of market access. Do not put keys, private files, provider caches, user sessions or generated screenshots in Git.

## What's in the tree

- `apps/candel-desktop`: shipping native entry point and gated offscreen QA. The old web UI/backend remains reference material, not the current desktop renderer.
- `apps/candel-site`: actual static HTML/ES modules, mobile shell and public documentation.
- `apps/candel-daemon`: loopback account, reference, history and explicit cache services.
- `apps/candel-cli`: normal local CLI/MCP plus a separately enabled, labeled simulation lab.
- `crates/candel-core`, `candel-feed`, `candel-store`, `candel-compute`, `candel-render`: shared types and analysis. Other experimental crates are not an assertion that every research experiment is a production service.
- `packaging`, `deploy`, `.github/workflows`: build, installation and review. A verified artifact, a signed artifact and a published release are separate events.

[License](LICENSE) · [Notice](NOTICE). Application source licensing does not grant market-data redistribution rights or attest any market, exchange or broker relationship.
