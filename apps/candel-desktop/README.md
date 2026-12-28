# Candel desktop: native GPUI candidate

The production entry point is Rust + GPUI, not a local web server. The legacy ui directory is reference material. The old server, paper and updater modules are gated behind tests and a separate legacy-api-tests feature. This candidate is an analysis workspace, not a brokerage terminal.

## Open a chart

1. Launch candel-desktop.exe. Startup does not search for symbols, call a model or load a market feed.
2. Choose **Load Coinbase BTC-USD** for an explicit Coinbase pair check and daily price request, **Open daily CSV** for offline data or **Ctrl K** for a directory search. Select the exact instrument, exchange and currency. Search stays above the current chart. Arrow keys select a result; Enter opens it; Esc closes. A bad CSV leaves the current chart intact. Market shortcuts initiate lookups; they are not current quote claims.
3. Global listings and stock history use TWELVE_DATA_API_KEY from the app environment, subject to your provider permissions. Without that key, US discovery can use the SEC directory or an explicit local company_tickers_exchange.json import from **Data**. That is metadata only. For Binance or Coinbase use the exact exchange:pair. See the [provider notes](../../crates/candel-feed/README.md).
4. The chart is a historical snapshot, not a live stream. Source or validation failures do not synthesize candles or guess an exchange. Nothing here guarantees universal market coverage.

## Working in the chart

- Ctrl J shows or hides the left Copilot dock. Resize it using the divider. Narrow windows prioritize the chart and switch between side panels. Motion can be disabled at the composer.
- Commands such as "mark high and low", "ema 20", "sma 50", "summary", and "undo" operate on the loaded chart with no model. An animated pointer shows placement in the chart only. Esc cancels an active placement.
- For free-form replies, choose Model and explicitly connect to a locally managed Ollama service on 127.0.0.1:11434. Messages and chart context are sent to that endpoint; choose a genuinely local model for local-only inference. The client does not install models. Suggestions require an explicit Draw action and cannot place orders.
- Drag to pan, scroll to zoom, use left/right to shift one bar. Alt T and Alt H select trend and horizontal lines. A parallel channel takes three anchors. Objects supports selecting, recoloring and removing drawings. Drag chart drawing handles to move one anchor. Releasing commits one undo step; Esc discards a preview. Undo/redo is Ctrl Z / Ctrl Y with chart focus and does not reopen Copilot.
- Indicators: EMA 20/50, volume, RSI 14, intraday UTC-day VWAP and visible-range volume profile estimated from bars. Replay walks historical bars. It is not a backtest; existing drawings can reference later data.
- Pins, chart objects, model choice and conversation are session state. Changing instrument or interval replaces the active chart. Advanced scripting, splits, WebGL-only tools, live DOM, multi-provider AI, account/cloud sync, execution and order entry have not been ported.

## Windows x64 verification

Use a current stable Rust MSVC toolchain, Visual Studio C++ build tools and the Windows SDK. The lockfile pins GPUI 0.3.0. From the workspace root, with the locked dependencies already cached and the Windows SDK fxc.exe path adjusted as needed:

~~~powershell
$env:GPUI_FXC_PATH='C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\fxc.exe'
$env:CARGO_PROFILE_RELEASE_LTO='false'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$env:CARGO_BUILD_JOBS='4'
$env:CARGO_TARGET_DIR=(Join-Path $PWD 'target/desktop-v3')
cargo +stable-msvc test --locked --offline --release -p candel-feed -p candel-desktop
cargo +stable-msvc build --locked --offline --release -p candel-desktop
Start-Process -FilePath "$env:CARGO_TARGET_DIR\release\candel-desktop.exe" -ArgumentList '--verify-native' -Wait -WindowStyle Hidden
~~~

For synthetic offscreen raster tests only, use a separate QA output directory. Never distribute a native-qa build.

~~~powershell
$env:CARGO_TARGET_DIR=(Join-Path $PWD 'target/qa-build')
cargo +stable-msvc build --locked --offline --release -p candel-desktop --features native-qa
foreach ($mode in @('--regular','--compact')) {
    $job=Start-Process -FilePath "$env:CARGO_TARGET_DIR\release\candel-desktop.exe" -ArgumentList @('--verify-native','--flow',$mode) -WindowStyle Hidden -Wait -PassThru
    if ($job.ExitCode -ne 0) { throw "QA failed: $mode" }
}
~~~

The synthetic workflow saves app-only frames under target/native-v3-qa. It dispatches native keyboard and pointer events through both window layouts. The file picker selection is injected in tests; the same production CSV and SEC readers run. It verifies load and recovery, chart drawing/cancel, draggable anchors, undo/redo, pan and zoom, modal search, no match and no stock history without a key. No network is needed; unset TWELVE_DATA_API_KEY for the test process. Omit --flow for separate prearranged chart/app-only raster snapshots. The production flag only draws a hidden cold-start scene and exits. No real account, production data subscription, live model or broker was tested. The desktop entry point is not intended to match every legacy screen yet.
