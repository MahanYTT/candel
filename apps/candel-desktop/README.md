# Candel desktop

The native terminal is Rust + GPUI. It does not launch a website, a WebView, a broker, or the legacy HTTP server. On a normal cold start it reads local preferences and saved pins; it does not search for a symbol, request market prices, or contact a model until you choose an action. This is a market-data and chart-analysis workspace, not a way to place trades.

## First run without a market key

The native desktop opens the same [attributed Taiwan archive](../candel-site/open-data/README.md) as the browser. Switch separately verified XTAI common stocks, then inspect each published session in TWD, with its original price, shares, transaction count, date and source edition. These stored observations never make an upstream request, use a credential, imply a previous-day close or fill the gap between dates. Missing fields are shown as not reported. The archive is not the paid history, local CSV, live price, quote, paper-trading or backtest input.

**Browse full exchange report** (or Ctrl+Shift+B with the workspace focused) opens every security in the bundled daily TWSE edition. Search by published code or name, including leading zeros and suffixes; retain blank prices and counts exactly. Use Enter to apply the search, arrows to select a row, Page Up/Down to browse, F to cycle between all, priced and unpriced rows, Ctrl+F to search again, and Esc to return. This distinct board does not infer a trading currency or instrument class, add any pins, or call a provider. The row detail includes the reported prices and quantities. Data and license links open only when explicitly selected.

Use Left/Right for sessions or Up/Down for stocks with the workspace focused. Clicking a mark selects the published session. After opening your own listing or price CSV, **Data > Published Taiwan sessions** explicitly returns to the archive.

## Find the right listing

- Press **Ctrl+K** and type a company, ticker, or `VENUE:TICKER`. A short debounce avoids querying every keystroke. Press Enter to submit a one-character ticker. Inspect the ticker, venue/MIC, security type, and exact currency before opening a result. **GBp** and **GBP** are not the same unit. Arrow keys move between results, Page Up/Down moves farther, Enter opens the selected row, and Escape dismisses the search.
- **Markets > All / Stocks / ETFs** browses source records, not a handpicked list. Use Previous, Next, or jump to a page. Browsing and sorting do not fetch an individual price for every row. The displayed scope, count and warnings matter: a partial, unavailable, stale or filtered directory is not proof that an instrument does not exist.
- **Import listing files** accepts one SEC `company_tickers_exchange.json`, or one/both complementary NasdaqTrader symbol directory TXT files for this session. Select both NasdaqTrader files together to browse both scopes; an invalid pair leaves the active directory unchanged. These are references, not quotes. An unknown issuer name, currency, classification or venue detail stays unknown. **Find priced listing** searches for an independently identifiable market-data record; Candel does not treat the first similarly named result as the same security.
- Pinned instruments keep their source identity, venue, ticker and case-sensitive currency. A pin is not evidence that a security is still listed or entitled. Older pins without reliable provider identity must be resolved again before a paid stock-data request. Pins persist locally under the platform's Candel application-data folder (Windows: `%LOCALAPPDATA%\Candel`), or under `CANDEL_DATA_DIR` when explicitly set. An unreadable or corrupt pin store is not silently replaced.

## Prices: what the app actually knows

| Source | Available action | What it does not mean |
| --- | --- | --- |
| Twelve Data | Search public stock/ETF directories without an API key. On a verified listing, opening it explicitly requests history for that venue and interval. **Details > Request quote** makes a separate request. | Directory coverage does not grant price access. History and quotes need a key with the appropriate plan and venue entitlements, may be delayed, and are not streams. |
| Taiwan Stock Exchange | On independently identified eligible TWD securities, choose **Details > Get published close**. The official dataset, license, local trading-session date and snapshot retrieval time are shown alongside any reported session open/high/low, share or fund-unit volume, and transaction count. Missing fields are labelled. | This is one published close for its stated session. It need not be today's price, supplies no prior close or minute price, and never stands in for missing chart history. |
| Official Taiwan issuers | In **Markets > Taiwan issuers** (Alt+Shift+T), filter by code or published name. Enter applies the filter; Down focuses its first result. The source's report date is distinct from the download time. For an eligible issuer with no security class/currency, **Verify TWD listing & show TWSE close** explicitly checks the venue-specific OpenFIGI identity and requests the official session close. | A listed issuer is not itself proof of a tradeable security. This separate check never assigns a currency to the saved issuer, requests paid history, or fills a chart. Absent verification or a missing official close is reported, not guessed. |
| Coinbase / Binance | Select the exact exchange and product. For example, **Load Coinbase BTC-USD** checks that product and requests its history. | A navigation shortcut is not a market-wide directory. One exchange's symbol, prices or quote currency are never borrowed for another. |
| Local OHLCV CSV | **Ctrl+O** reads reported prices and volume from the file without a market account. | The file's name is not verified listing metadata. It does not establish a trading currency or exchange. |

Open **Market data access** (Ctrl+Shift+M) to set a Twelve Data key **for this process only**, forget it for this session, or revert to the launch setting. Input is masked. The native terminal never writes the session key into a layout or the watchlist. On restart it checks the launch environment's `TWELVE_DATA_API_KEY`; forgetting a session setting does not revoke a provider key. No credentials or paid permissions are bundled.

Complete reported OHLCV produces the full workspace. If a stock provider or local CSV supplies valid prices but omits volume for any bar, Candel instead shows a separate OHLC chart with exact inspectable prices and the reported quantities that actually exist. **Not reported** differs from an observed **0**. Volume-dependent studies, full OHLCV drawings and replay are not run on this incomplete dataset. A failed refresh never substitutes another instrument's history. A retained same-instrument snapshot is explicitly marked.

Market data rights depend on your provider agreement and the venue. The app links to [Twelve Data](https://twelvedata.com/) beside its results, charts, quotes and chart-context responses; that attribution is not a license to redistribute the data. See [the provider attribution guide](https://support.twelvedata.com/en/articles/12647398-attribution-rules).

## Bring a CSV

Use `Date,Open,High,Low,Close,Volume` for session dates, or `timestamp_ms,open,high,low,close,volume` for Unix milliseconds. The shared reader also supports explicit Unix seconds/microseconds/nanoseconds and RFC 3339 instants with timezone offsets. Numeric times without a unit are not guessed. See the [feed documentation](../../crates/candel-feed/README.md) for accepted forms.

Session dates have no inferred opening time. UTC observations keep their exact timestamps, including subseconds, even if irregular. When at least three observations have equal spacing, that spacing describes only the imported rows; it does not establish an official interval. No time, price, volume or currency is filled in. The import is bounded to 8 MiB / 50,000 rows. Failed imports keep the prior chart.

A five-column OHLC file or a six-column file with some empty volume cells opens as **local reported prices** rather than a zero-filled OHLCV chart. Its filename is only a local label. No exchange, currency, latest quote or nominal interval is assigned. Jump to an observation by row number, recorded date or exact RFC 3339 instant. Up to 300 actual bars are drawn at once; every accepted row remains available. The file's private label is omitted from exported provenance and local-model chart context.

## Remembered appearance

**Data > Appearance** lets you change animation, candlesticks versus a close line, and the Copilot dock width. Alt+M toggles motion, Alt+C toggles candle/line, and Alt+Shift+Left/Right adjusts the width. Finishing a drag of the dock divider saves its chosen width. Changed settings are stored on this computer beside, but separately from, saved pins. A chart layout can override the style for the current view without changing the saved default. No last-opened listing, local-file name, chat text or credentials are saved here. An unreadable, newer-format or unwritable settings file is not replaced; the current window still works, with a retry under Data.

## Export only the observations you see

**Data > Prepare visible bars** (Ctrl+Shift+E) freezes the actual chart view. In an OHLC-only view this captures the displayed raw-price page. **Prepare through displayed end** starts at the oldest loaded bar and stops at the last displayed one. Both options exclude future replay bars. The source may still revise its most recent bar: an export does not certify exchange finality. No prices are fetched and nothing is saved until you choose a file.

**Save CSV** (Ctrl+Enter in the prepared Data drawer) writes the six actual observation columns. Session dates stay dates; UTC instants use explicit milliseconds when exact, otherwise nanoseconds. An unreported volume is blank, not zero. The desktop can reopen that file as an OHLC-only view; strict volume-dependent CLI/backtest tools still refuse it. **Save source note** (Ctrl+Shift+Enter) separately writes matching JSON with the source, verified identifiers and currency when known, time basis, observation count, and checksum of the exact CSV. The note contains no keys or local input paths; no data is sent anywhere. Choose a new name: existing files are never overwritten. An exported local CSV still carries no verified exchange or trading currency.

## Work in a chart

- Drag to pan; use the wheel to zoom. Left/Right moves one bar. **Alt+T** selects a trend line, **Alt+H** a horizontal line. A channel takes three anchors. Dragging a handle and releasing commits a single undo step. **Ctrl+Z / Ctrl+Y** undo/redo with chart focus; Escape cancels an uncommitted placement.
- **Indicators** shows EMA 20/50, RSI 14, reported volume, session VWAP and visible-range volume profile where meaningful. The warm-up and missing-data states are explicit. Session VWAP weights typical bar prices by reported volume and resets at 00:00 UTC; it is not exchange trade-by-trade VWAP. Volume profile is estimated from visible bars, not an order book.
- **Replay (Alt+R)** starts or restarts at the first available observation. In the replay drawer use Left/Right for one bar and Home/End for first/latest. Later-drawn annotations and separate current quotes are withheld while reviewing earlier bars. Existing chat messages are not rewound. This is visual historical replay, not an execution simulation or backtest.
- **Objects > Save layout (Ctrl+S)** saves only source identity, display settings, viewport and drawing definitions. **Open layout (Ctrl+Shift+O)** previews the layout first. Apply explicitly (button or **Ctrl+Enter**) or keep the current layout (Escape). Stock layouts require the same ticker/MIC/case-sensitive unit/interval. A local layout is bound to the same CSV location and time basis without exporting its pathname. Computed levels are recalculated from matching bar times, never stale price caches. An unavailable anchor, mismatched source, unsupported version, or malformed file leaves the current chart intact.
- A layout is a `.candel-layout.json` file with at most six drawings and a 32 KiB limit. It does not contain raw history, account data, API keys or chat. Save a layout explicitly for use across restarts. During one process, up to 16 recently visited source-specific workspaces retain drawings, settings and view. Price or timeframe changes never silently transfer drawings to a different listing.

## Chart assistant

**Ctrl+J** opens the left dock. Built-in commands such as `mark high and low`, `ema 20`, `sma 50`, `summary` and `undo` operate locally. An animated graph pointer previews a drawing, not system-wide input. Narrow windows prioritize the chart; motion can be reduced.

Free-form replies are optional. **Connect local chat** contacts Ollama only on loopback (`127.0.0.1:11434`). Candel checks local model metadata before sending a prompt or chart context and rejects advertised remote models or unverified model metadata. It does not install models, follow redirects, select a remote fallback, or confer trust on an arbitrary local service. Use an Ollama installation you control. The model choice and conversation are session state. Suggestions require an explicit drawing action and cannot place orders.

## Verification

Use a clean checkout, the workspace lockfile and the platform build dependencies. Windows x64 needs an MSVC Rust toolchain, Visual Studio C++ build tools and the Windows SDK shader compiler (`GPUI_FXC_PATH` when it is not discovered automatically). On Linux see the [project build notes](../../README.md). Never distribute an executable built with `native-qa`.

From the repository root in PowerShell, with build/evidence directories **outside** the checkout:

```powershell
$root = (Get-Location).Path
$out = Join-Path $env:TEMP ('candel-verification-' + [guid]::NewGuid().ToString('N'))
$commit = (git rev-parse HEAD).Trim()
cargo +stable-msvc test --locked -p candel-feed -p candel-desktop
.\scripts\build-and-check-native.ps1 -Workspace $root -ExpectedCommit $commit -Toolchain stable-msvc -TargetDir "$out\target" -EvidenceDir "$out\evidence" -Flows
.\scripts\build-and-check-native.ps1 -Workspace $root -ExpectedCommit $commit -Toolchain stable-msvc -TargetDir "$out\target" -EvidenceDir "$out\evidence"
```

The scripts bind the executable to a successful build of the requested clean source revision. Ordinary hidden GPUI flows use isolated local fixtures, inject only file-picker choices, and do not require market accounts or a live model. App-only rendered frames, actual key/pointer steps and separate native processes test different things than a live market entitlement.

Optional online probes use a **QA** executable, an isolated `CANDEL_DATA_DIR` and an **unset** `TWELVE_DATA_API_KEY`. `--verify-native --live-public-market` exercises the documented single-listing AAPL demo, while `--verify-native --live-public-twse` exercises the official Taiwan close on a priced listing; `--verify-native --live-public-twse-openfigi` separately exercises verifying a generic issuer with OpenFIGI and retrieving its official dated close. Run the probes separately. One passing sample is not a claim about every exchange, Yahoo parity, future availability, real-account permissions, a signed installer or a published release.

The old HTTP and legacy desktop UI code are not the current native app. Brokerage execution, account/cloud sync, split-screen charts and the old web-only tools are not implied by this entry point.
