# Run a local Candel node

This is a **single-host, loopback-only service**, not a hosted brokerage, public account service, or phone-to-desktop pairing service. Opening the public static site does not sign you in to this node. Access to public listing metadata does not grant price-feed rights.

## Start and verify

- Build the daemon from the checked-out version: `cargo build --locked --release -p candel-daemon`.
- Start `target/release/candel-daemon` (Windows: `target\release\candel-daemon.exe`). Default: `http://127.0.0.1:8787`. Set `CANDEL_DATA_DIR` to an absolute, private, persistent directory **before** starting; otherwise data is relative to the launching directory (`./candel_data`).
- Optionally set `CANDEL_BIND=127.0.0.1:8788` or `CANDEL_PORT=8788`. An explicit bind takes precedence. Do not bind `0.0.0.0`, expose the port through a proxy, or advertise it on a LAN. This version does not provide externally authenticated server hosting. Run only one process per data directory.
- Open `/app/` or `/mobile/` **on this origin**. The second is a mobile-layout browser experience; it does not make the listener reachable from another device. `GET /health` shows app capabilities and whether account, registry and relay storage are available. An "ok" response is **not** a market-hours, exchange connectivity, account-entitlement, or brokerage check.
- No exchange feed starts automatically. Leave `CANDEL_UPSTREAM_SYMBOL` unset unless you *intend* to subscribe to a Binance trading pair. Market data and local analytics do not place orders. The account status endpoint has `null` for unknown balances, positions and alerts; it never creates a portfolio.

Stop a foreground node with Ctrl+C; on Unix a normal systemd/Compose SIGTERM also drains current HTTP requests before exit. Wait for the process to finish before copying its data directory or starting another writer.

### Inspect an offline copy without starting the node

`candel-daemon --help` and `--version` do not start a server, open an account database, or create a data directory. Unknown arguments fail instead of starting the node with unintended defaults.

Run `candel-daemon --check-core-state "<copied directory>"` against a **stopped node or offline backup**. It prints a small JSON report for accounts, workspace relay and package registry, with no email addresses, tokens, private notes or filesystem paths. Each core file is checked separately. Exit 0 means at least one core file was present, all present core files were readable and no workspace or package ownership inconsistency was found. Other files may legitimately be absent on a new node. A missing directory, all three absent, unreadable/future files, unowned legacy records or incomplete workspace/package ownership return nonzero. Originals are never repaired, created, or reset. This does **not** check account pins, market caches, credentials, snapshots' private contents or that a backup is complete. Copy the full stopped node data directory to preserve its file-backed state. Browser-local pins and imported files are separate. Provider keys, SMTP settings and other process environment values are not backed up by copying this directory; configure them separately on the restored host.

## Find the exact listing, then choose a source

Start with `GET /api/v1/search?q=AAPL&limit=30` (1 through 120 results). Treat the returned provider symbol, exchange/MIC, security type and **case-sensitive currency** as the listing identity. A ticker often refers to more than one issuer, venue or currency. Search results describe the available directory snapshot, not global completeness or Yahoo Finance parity. No issuer name is invented for a nameless listing.

For a full page rather than a bounded quick lookup: `GET /api/v1/market/listings?kind=stocks&page=0&page_size=30&q=AAPL`. `kind` is `all`, `stocks` or `etfs`; `page_size` is 1 through 100. The first request can fetch reference directories; later pages share this node's cache. `total` is the exact count **within the selected snapshot, query and filter**, not the number of stocks worldwide. Read the `partial`, `stale`, `sources` and `warning` fields. Keep the opaque `snapshot_id` on subsequent pages of the same view. If it changes (HTTP 409), query page zero again without it. A source may be unavailable, stale or imported; an unverified timestamp/currency stays null. These rows are listings, never proof that prices or trading are available.

### Stock/ETF history

Use your own authorized Twelve Data entitlement. Set `TWELVE_DATA_API_KEY` in the daemon's process environment, not the browser URL, repository or support logs. Pick an exact result from the directory and request:

```text
GET /api/v1/market/history?exchange=<returned-MIC>&ticker=<returned-symbol>&currency=<returned-currency>&tf=1D&limit=250
```

URL-encode each parameter. `limit` is 1 through 2000, not a promise that the provider supplies that many bars. Selected intervals: 1/5/15/30/45 minutes, 1/2/4/8 hours, 1 day, 1 week, 1 month. Availability varies by listing and plan. `1m` is one minute; `1M` is one month. Prefer this endpoint over the legacy bare candle array: the typed response carries its provider, actual venue/currency/type, interval, timezone, last observation time, and exact decimal strings. An unreported volume is JSON null, not zero; a reported zero is the exact decimal string. Optional parameter `type` further restricts the expected instrument class. Large quantities must not be coerced through JavaScript binary floats. A daily session date is not a last-trade timestamp. Bars may be delayed; they do not prove a live quote.

Normal requests ask the provider; they **never** silently fall back to older values. For a deliberately saved history, repeat the same query with `source=cache`. A successful cache response says `source: local_cache` and returns both `saved_at_ms` and the actual last-bar timestamp `as_of_ms`. Case-sensitive quote units, e.g. `GBP` vs `GBp`, are distinct. At most 2000 distinct observations per listing/unit/interval are retained. The absence of `saved_at_ms` on a provider response means no durable cache write was confirmed. A missing cache yields 404. Before serving a saved stock history, the node rechecks the original exact listing, provider interval, exchange timezone, session dates and OHLC(V) values against its save time. An unreadable or impossible stored series yields 503 and the file is preserved.

Compatibility clients of `/api/v1/candles`, scripts, backtests, AI and MCP must send the provider ticker exactly as published, including any lowercase share-class suffix. Only the named Binance and Coinbase spot adapters normalize their product codes. Legacy cached spot responses remain available via `source=cache`; a local CSV cannot be retrieved or relabelled as verified provider history through this endpoint.

Analysis requests do not silently substitute a different number of bars. For an explicit `limit`, the permitted ranges are: scripts 20-2000, backtests 30-2000, AI analysis 30-1000, council 40-1000 and HTTP strategy lab 60-2000. The MCP strategy lab accepts an integer from 60 through 1500. Omit a setting for its documented default. Invalid windows, malformed MCP timeframes, and empty script/backtest sources are rejected before contacting a data provider.

### Official TWSE last published close (no data key)

For numerically identified Taiwan Stock Exchange TWD common stocks and ETFs, an explicitly chosen *separate* source provides a published **session close**, not intraday prices, change, quotes, history, horizons, or another data provider's entitlements:

```text
GET /api/v1/market/close?provider=twse&mic=XTAI&ticker=2330&currency=TWD&type=Common%20Stock
```

`type=ETF` selects eligible ETFs. Eligibility alone does not establish a price. The node rechecks the exact reference listing and reads its uniquely matching official dated exchange row. Preserve `session_date` (Asia/Taipei), `close` in its published decimal precision, `received_at_ms`, attribution, and both links. Do not show the retrieval date as the trading date. See the [official dataset](https://data.gov.tw/en/datasets/11549) and [Taiwan Open Government Data License](https://data.gov.tw/en/license).

### Responses worth distinguishing

- **400:** unrecognized source, malformed query, invalid window or unsupported interval.
- **401:** missing, expired or revoked *Candel account* session. Not a public market-feed status.
- **404:** the chosen source has no observation or a requested saved history does not exist.
- **422 / 502:** source identity or response validation failed; do not plot a substitute.
- **429:** rate limit or bounded in-flight work limit. Wait before requesting again.
- **503:** unavailable provider/entitlement, unconfigured verification mail, or unavailable local storage. Read the message, not just the code. A 503 is never a zero price or an empty account.
- **501:** a control/analytics feature cannot truthfully perform the requested action. The mobile broker kill switch is not an implemented trading connection.

## Optional accounts and verification email

Market reading requires no Candel account. A local account is for the node's owner-scoped relay and package publishing. Configure outbound SMTP only when actual recipients should receive verification mail. An absent configuration must fail registration without issuing/displaying an OTP.

| Variable | Purpose |
| --- | --- |
| `CANDEL_MAILCOW_HOST`, `CANDEL_MAILCOW_PORT` | Explicit submission server and port; default port 465. |
| `CANDEL_MAILCOW_TLS_MODE` | `implicit_tls`, `start_tls`, or `plain`. If omitted, 587 uses STARTTLS, 25/2525 use loopback-only plain mode, other ports use implicit TLS. |
| `CANDEL_MAILCOW_FROM` | Sender mailbox you control. If not set, a valid SMTP login email can supply the sender. A node never invents a candel.app sender. |
| `CANDEL_MAILCOW_USER`, `CANDEL_MAILCOW_PASS` | Configure both or neither for an explicitly trusted relay. Plain mode is accepted only when the configured and connected peer is loopback. |

Browser clients use `X-Candel-Session: cookie`, same-origin fetch, and JSON registration/login/verification. The cookie is host-only, HttpOnly, SameSite=Strict, scoped to `/api/v1`, with a maximum age of 30 days. JavaScript does not receive a bearer. Browser mutations require a matching Origin. Native callers can receive an independent bearer on login and send it as an Authorization header; logout revokes that individual session, not somebody else's. The node does not log or return verification codes. SMTP acceptance confirms server acceptance, **not** inbox delivery.

Current routes: `POST /api/v1/auth/register` (email, display_name, password), `/verify` (email, code), `/resend` (email), `/login` (email, password), `GET /api/v1/auth/session`, `POST /api/v1/auth/logout`. Use a private, trusted OS account even with a loopback listener. The OS owns access to node files and operator SMTP settings. File-backed legacy desktop credentials are not an encrypted OS keychain.

**Forgotten password:** `POST /api/v1/auth/recovery/request` with `email`. A configured, functioning node returns the same 202 acceptance for known and unknown addresses; **acceptance does not confirm membership or delivery**. A verified account can receive a separate eight-digit code by email. For the verified address, enter `email`, `code` and `new_password` at `POST /api/v1/auth/recovery/confirm`. Codes expire after ten minutes, have a bounded number of attempts, and cannot be used for registration or login. Completion returns 204 and atomically revokes **all** that user's prior sessions without touching another account. Sign in again. There is no email-less recovery override.

## Offline and saved state

The browser's explicit **Save interface** action saves same-origin UI assets only, not sessions, account responses, market requests, provider credentials or online availability. Offline account actions are disabled. Reconnecting checks the node again. Browser watchlists belong to this browser profile; native pins live separately under `CANDEL_DATA_DIR/native-watchlist-v1.json` or the native OS data directory. They are not promised to sync automatically.

Keep a backup before moving existing profiles. Stop the node and copy the **whole** private directory, not just one JSON file. Restart the same software version with `CANDEL_DATA_DIR` pointing to the restored copy. Do not send the directory to a public report. Historical unowned relay/registry records are preserved but cannot be claimed by an unrelated new user. Unversioned raw candle files that can confuse two listings are preserved but not reused; explicitly retrieve verified data. Unrecognized account, package or workspace fields from a newer schema are not silently discarded during a write. Incomplete package ownership disables only that registry, rather than freeing the identifier for another publisher. Corrupt account, hub or relay data is never replaced with an empty state by default; repair an affected component from a trusted backup. Password verification of a migrated account is possible; old nonexpiring sessions require sign-in again.

## Repeatable checks

`cargo test --locked -p candel-daemon --test http_contracts` starts the actual executable with fresh data and loopback verification mail. Extra public-data tests are explicitly ignored by default; run them one at a time with the specific test name and `-- --ignored`. They use the vendor's public demonstration or official TWSE resources, not inherited personal keys. The Python Playwright check in [tests/browser_account_smoke.py](tests/browser_account_smoke.py) exercises registration, offlining, restart and sign-out in a fresh headless browser. No real email, account, brokerage, or trade is needed to run the default checks.

### Independent reference for Taiwan ordinary shares

`GET /api/v1/market/close?provider=twse&reference=openfigi&mic=XTAI&ticker=1623` explicitly requests an unauthenticated public identifier lookup from OpenFIGI and an official Taiwan Stock Exchange published session close. Only the public listing code and market filters are sent, never node accounts or keys. No alternate source is queried automatically. The response separately names the listed issuer, venue-level FIGI, identity source, actual exchange closing session and both attribution links. Unverified currencies, stock types, alternative markets, ETFs and ambiguous mappings are refused in this mode. This is not a last trade, streaming price, order, or price from OpenFIGI.

### Official issuer directory

`GET /api/v1/market/listings?reference=twse&kind=all&q=XTAI%3A1623` limits the search to the published Taiwan Stock Exchange issuer registry. The source report date is separate from the node retrieval timestamp. A registered issuer is not automatically a verified common stock, an ETF, TWD-denominated, currently trading or entitled to a quote. Use All to find unclassified issuers; those rows return null type/currency and a reference-only market provider. The default omits this parameter for the combined node directory. Pagination tokens belong to the same source, filter, search and snapshot.

### Per-listing session quote

`GET /api/v1/market/quote?exchange=XNGS&ticker=AAPL&currency=USD&type=Common%20Stock` is a separate, explicit Twelve Data request. Copy the four identifiers from the node directory. The ASCII market code is case-insensitive; do not change the case of the provider ticker or quote unit. A known conflict between a claimed TWSE (XTAI) listing and the paired, dated TPEx (ROCO) publication is rejected before pricing or cache access, including for non-four-digit identifiers. The [complete dated TPEx edition](/reports/tpex/?scope=all) includes non-four-digit issues; the default four-digit view is only a subset. Its underlying official dataset is also linked there. A venue record alone does not establish a quote, currency, instrument class or price entitlement. Availability and entitlements still belong to the configured key. The date is the provider regular session, not a last-trade timestamp. A reported minute time, previous close, and actual market-open flag may each be null. Market state applies at receipt and ages out after 60 seconds; even a new response may reflect delayed data. No quote is cached or replaced by chart history. The instrument class is verified by the named reference directory before the request.

Historical stock records now use `market-history-v2/` with case-preserving provider ticker keys. Earlier v1 files remain untouched and are read only when the embedded original listing, case, unit and timeframe match. No chart is substituted for another stock whose symbol differs only by capitalization.

When the original TWSE row supplies them, session_observations includes decimal opening/high/low prices, traded shares or fund units and transaction count. Missing fields are null. These observations refer to the displayed exchange session and are never presented as a stream, multiple days of history or an inferred previous close.

### Public WebSocket and private chart actions

/api/v1/ws is a read-only public market subscriber. Connecting to a node is not evidence that a provider or broker is connected. If the owner explicitly configures a Binance spot symbol, the node starts one shared provider connection on the first subscriber and releases it after the last disconnects; a subscriber that misses events gets a gap notice. AI chart plans are returned only to the requesting HTTP client. A shared broadcast is not supported. The stream normalizer transforms caller-supplied data and does not attest that it came from an exchange or is live.

### Workspace snapshots and mobile status

The relay stores opaque device snapshots for the signed-in owner. An exact retry is idempotent (`stored: true`, `changed: false`) and does not rewrite the database. A different snapshot at an equal or older revision yields 409; pull and reconcile before saving a newer revision. The relay cannot inspect private snapshot contents. Keep the same envelope for transport retries. A successful pull distinguishes a not-yet-created channel (`exists: false`) from a stored one; inconsistent saved ownership or missing data is not reported as a successful empty workspace.

`GET /api/v1/mobile/status` has no broker connection. Emergency-lock fields are null, not an assurance of protection; older private lock text is not published. Anonymous callers see relay availability but not a channel count; a verified session can see only its own stored channel count. Other users' channels are not counted. Corrupt relay storage is reported as unavailable independently of brokerage status. If a restored ownership record has no corresponding channel data, the owner sees an incomplete count, not a misleading zero.

### Optional account pins on one node

`GET /api/v1/account/pins` is an authenticated preview for the verified session owner. Revision 0 with exists=false means this account has never stored pins; it does not replace browser-local work. `PUT /api/v1/account/pins` requires the previously previewed owner_id, expected_revision and mode (merge or remove), plus 1–200 distinct named public listing identities. Merge is additive and removes nothing; remove affects only the supplied identities. A saved empty list after explicit removal differs from never having saved. A changed owner/revision returns 409 and requires another preview. Every transfer is opt-in. A pin is a bookmark, not evidence of price access, ownership or trading eligibility. No chart data, credentials, names, private file paths/labels, imported CSVs or orders are supported. Signed-out, unrecognized, future-schema or corrupt states never become successful empty reads. Files are owner-specific under account-pins-v1. Back up the node data directory if the pins must survive loss of the machine.

### Historical multi-asset portfolio scenarios

`POST /api/v1/cluster/portfolio` accepts caller-supplied positive-price OHLC observations. It does not import holdings, convert foreign currencies or send orders. Every asset needs at least 50 chronological, distinct observations on exactly shared timestamps. The first third (at least 25 observations) calibrates weights and correlations; none of those bars enter the reported out-of-sample equity curve. The response names both time ranges and the count excluded per series can be computed from original_bars_per_asset and common_timestamp_bars. Zero denominators are null. Per-observation risk ratios do not pretend to be annualized: set a justified periods_per_year explicitly if annual risk ratios/volatility targeting are required. The concentration-equivalent number of positions is not a count of statistically independent bets.

The optional `config.spread_bps` models an adverse fill adjustment **on each side**, not a quoted full bid/ask width. Omitting it preserves the historical 1 bp per-side setting; use 0 for no modeled spread. Commission, slippage and spread are finite nonnegative basis points, each at most 10,000. Combined slippage and spread must be strictly below 10,000 bps so execution prices stay positive. New reports return the applied values in `execution_assumptions` with `cost_basis: "per_side_basis_points"`; older reports with no assumptions do not establish their costs.

### Research metrics and limits

A single-series historical test uses only supplied or independently qualified candles. Realized cash, fees, gap-triggered stops and the final close are reconciled on the reported equity curve. Per-observation Sharpe and Sortino do not invent an annual frequency. Set `config.periods_per_year` only when justified; unavailable annual ratios, a profit factor with no gross losses, and no-trade statistics are null. A trade bootstrap is omitted when it cannot be computed and is never a forecast.

A parameter grid is an in-sample comparison, not independent validation. The maximum is 24 distinct values per axis; an invalid request is rejected rather than silently truncated. Unqualified cells contain null metrics. No DSR confidence, CPCV outcome or probability of overfitting is estimated; compatibility fields are null. The predefined strategy comparison chooses using training return minus training drawdown, then reports its separate test window without using it to choose the winner.

### Benchmarks from supplied observations, not executions

`POST /api/v1/research/bar-benchmarks` accepts `{"symbol":"optional caller label","candles":[...]}`. Each candle uses signed integer `timestamp_ns` and integer `open/high/low/close/volume` scaled by 100,000,000. It reports exact first open, last close, high, low, summed volume and timestamps as strings; the volume-weighted **bar close** is rounded to eight decimals and is not trade-by-trade VWAP. Zero total volume or numeric overflow leaves it unavailable. The route accepts up to 50,000 bars and a 12 MiB JSON body. No provider, currency, venue or fill is inferred.

The former production execution simulation and experimental 3D grid return 501 with alternatives. Candles cannot reveal a named venue's bid/ask, queue, maker fees or fills; the prototype cube's assumed frequency and capped scores do not establish risk. The historical 2D grid, portfolio scenarios, and locally supplied bar benchmarks remain available.

Historical tests validate their assumptions before requesting provider data. The fixed-script comparison requires an explicit-valid 50-85% training split, at least 25 training observations, and 15 held-out observations; it never stretches a requested split to fit.
