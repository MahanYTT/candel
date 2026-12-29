# Candel market-data sources

**Finding a security, accessing its prices and having permission to display those prices are three different things.** Pick the listing by source, ticker, exchange/segment MIC, instrument type and trading unit. A watchlist entry or a matching company name is not an entitlement. The feed never draws a stand-in chart if a source fails.

## Which source should I use?

| What you need | Source and action | Limit |
| --- | --- | --- |
| Find a stock or ETF by name, ticker or exchange | Search/browse the public [Twelve Data stock and ETF directories](https://support.twelvedata.com/en/articles/5620513-how-to-find-all-available-symbols-at-twelve-data). No key. | Their catalog is not a census of world securities or a promise of price access. |
| Read stock/ETF history or the current regular-session snapshot | Choose the exact Twelve Data listing and use your own entitled key. History and **Request quote** are separate calls. | An interval, exchange, symbol or live feed can be unavailable on your plan. The last candle is not a live quote. |
| Find a US security from an official file | Import a user-selected [SEC issuer/exchange JSON](https://www.sec.gov/files/company_tickers_exchange.json) or [NasdaqTrader symbol directory](https://www.nasdaqtrader.com/trader.aspx?id=symboldirdefs). | Reference-only. No implicit US dollar price, verified price vendor or silent conversion to a different segment. |
| Check a published Taiwan close without an equity-history key | Select the official Taiwan source for an eligible listing, or explicitly verify an official issuer using OpenFIGI as described below. | One dated session, not a series, trading clock, current executable price or previous close. |
| Inspect crypto history | Choose an exact, currently active [Coinbase Exchange spot product](https://docs.cdp.coinbase.com/api-reference/exchange-api/rest-api/products/get-single-product) or [Binance spot pair](https://developers.binance.com/docs/binance-spot-api-docs/rest-api/general-endpoints). No account key. | Coverage, access by region and intervals depend on that venue. USD, USDT and any other quote units stay distinct. |
| Use your own observed data offline | Open an OHLCV CSV. | Its filename doesn't verify a ticker, exchange or currency. Imported data stays identified as local. |

These are capabilities of this source checkout, not a claim about a previously published build. See the [desktop guide](../../apps/candel-desktop/README.md) for the controls. The standalone browser desk and the loopback daemon have separate storage and permissions; a native session key is not shared with a browser.

### Search and source scope

Search terms can be case-insensitive. Price requests use the published code, including leading zeros, punctuation and mixed-case venue suffixes. Try `ASML.AS`, `0700.HK`, `XNGS:AAPL`, or an exact exchange code when a dot also forms part of a share class. `GBp` and `GBP` are different units. An issuer name never hardcodes a symbol: a token, related fund or another company's warrant is not a substitute for the issuer's stock.

The full stock and ETF files are indexed independently. A broad typeahead result can be capped; use paged search/browse to inspect the rest. Missing names stay missing. Duplicates, uncertain identity, unsupported instrument types and unavailable sources do not become invented listings. Read the source status alongside an empty result. It means “not found in the references searched,” not “the business is private.”

Native global reference snapshots refresh after three hours. After a refresh failure, a validated snapshot up to seven days old can be used *for reference only*, with its original fetch time and a warning. A missing or failed independent catalog is reported separately. During a running session Candel honors provider Retry-After deadlines (including HTTP dates and multi-day waits): a 418/429 cools both anonymous reference routes; a 503 cools only its affected route. The source metadata exposes its earliest retry separately from its original data retrieval time. No cached data is served past the seven-day limit. The per-user OS cache (`Candel/market-directory-v1`) contains public reference material, not search terms, credentials or market prices. Imported SEC/Nasdaq data is a separate, explicitly chosen local source; it does not start paid requests.

### Stock prices and clocks

- Set `TWELVE_DATA_API_KEY` in the launch environment or use the native **Market data access** dialog for a masked, process-only override. Forgetting the override is not revoking a provider key. Changing settings invalidates in-flight results from the prior credentials. No key is bundled, logged, saved in the reference cache or sent to another provider.
- [Time series](https://twelvedata.com/docs/market-data/time-series): response identity must match ticker, exchange, MIC, case-sensitive currency, instrument type and interval. The native feed requests 1–5,000 unadjusted bars and eight decimal places to match its fixed-point price/quantity format. It rejects numeric overflow, nonrepresentable precision, conflicting dates and impossible OHLC, not silently rounding an out-of-range value to a different price.
- A [calendar bar](https://support.twelvedata.com/en/articles/5745849-timezones) retains the source's exchange-local date. It is not a midnight execution. An intraday bar has a UTC **opening time**. No artificial observations are inserted on a holiday, overnight or during an exchange gap. The latest bar can be incomplete or delayed.
- If OHLC is sound but volume was omitted, `MarketRouter::fetch_listing_history` returns the price observations and the quantity for each row that actually had one. Blank or null volume does **not** become zero. Volume-dependent indicators, replay and any strictly OHLCV consumer require complete reported volume. If the source really reports zero, it remains zero.
- [Daily quote](https://twelvedata.com/docs/market-data/quote): a separate explicit request, not the last chart candle. The last minute-bar timestamp, session date and local *checked at* clock are distinct. Change is calculated only with a positive reported previous close. A provider-reported session state expires after 60 seconds; absent time, state or previous close is not guessed.
- Price calls have fixed HTTPS destinations, a 15-second deadline, bounded response bodies and at most two concurrent requests per shared price router. They do not automatically retry with another key/host. Authentication, missing data, restrictions, transport failure, bad identity and throttling are separate outcomes. Actual seconds or HTTP dates in relevant `Retry-After` responses are respected across clones, even when longer than a day.

### Taiwan: an exchange publication, not a commercial fallback

The [TWSE session dataset (11549)](https://data.gov.tw/en/datasets/11549) supplies code, name, trading date and reported session figures, **not** per-row trading currency or security class. All unambiguous named, dated entries are available via `twse_published_directory`. The [official listed-company registry (18419)](https://data.gov.tw/en/datasets/18419) is a separate issuer reference: par or issue currency isn't proof of trading currency. No commercial data request is triggered by an official-only selection.

There are two distinct, user-selected ways to show the official close:

1. **Independently verify an eligible numeric TWSE/XTAI listing.** The keyless exact Twelve Data stock or ETF reference must confirm the same ticker, exchange, MIC, TWD trading unit and class. Then match the actual official exchange row.
2. **Verify a reference-only common stock with OpenFIGI.** Candel only attempts this for a four-digit, nonzero-leading exact TWSE code observed in a recent official session. A single keyless [OpenFIGI read-only mapping request](https://www.openfigi.com/api/documentation) must return the *same unique active venue-level identifier* both with a TWD filter and without a currency filter. The returned ticker, named Taiwan Stock Exchange venue, equity sector and both common-stock type fields must match. A composite FIGI, share-class FIGI, OTC venue, ambiguous, delisted or non-TWD match cannot stand in. See the [provider's Taiwan allocation rules](https://www.openfigi.com/about/allocation-rules) and [identifier use terms](https://www.openfigi.com/about/benefits). This sets no entitlement and never changes the original bookmark's unknown currency.

The optional anonymous exact-listing verifier honors upstream rate limits even when the vendor encodes the error inside HTTP 200: 418/429 cool both its stock and ETF lookups across router clones; 503 with Retry-After cools only the affected endpoint. There are no credential switches or paid fallback requests.

Trading dates come from the row (ROC calendar, Asia/Taipei), never today's date or an HTTP header. The cash/ETF closing value must be positive with evidence of activity. Reported opening/high/low prices, traded shares or fund units (not board lots) and transaction count are separate, optional fields. Contradictions or an absent close do not become an observation. Neither a change from the previous day, an adjusted price nor multi-day history is derived. The government-linked [CSV](https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data) and official [OpenAPI](https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL) editions may publish different dates. One user-initiated refresh checks both; if either fails, the newest published session cannot be established. For each code the newest valid, uniquely named edition is selected with its own source URL and original retrieval time. Conflicting same-date figures, a newer zero-trade row, or a code missing from the newer edition do not silently reuse an older price. The merged publication is held in memory for 30 minutes. Explicit OpenFIGI checks are single-flight, at most 15 requests/minute per shared verifier; cached identities keep their original check time for up to 15 minutes. A current mapping is not joined to an official session more than 14 days old.

Attribution: Taiwan Stock Exchange Corporation, Daily Trading Information of Listed Stocks / Basic Information of Listed Companies, Taiwan Government Open Data Platform, datasets 11549 and 18419. [Open Government Data License v1.0](https://data.gov.tw/en/license). Optional venue identifier by OpenFIGI; the **price** is from TWSE.

### Spot data

Each native crypto chart verifies the active exchange product and its reported quote unit before fetching candles. [Coinbase historical candles](https://docs.cdp.coinbase.com/api-reference/exchange-api/rest-api/products/get-product-candles) are requested in bounded windows of up to 300 intervals; earlier padding is excluded and untraded intervals remain missing. [Binance spot klines](https://developers.binance.com/docs/binance-spot-api-docs/rest-api/market-data-endpoints) use up to 1,000 per page, validated UTC boundaries and no fill. Use `supports_timeframe` for current native interval capability. A [feed stream](../candel-stream) execution, ticker and book snapshot are different observations: none is promoted to another type or counted twice on initial subscription.

### Files, saved data and display rights

An OHLCV file must be UTF-8, at most 8 MiB / 50,000 rows. Use `Date,Open,High,Low,Close,Volume` for civil dates; a Yahoo-style additional `Adj Close` column is accepted, but raw `Close` is used. For exact instants, use `timestamp_s`, `timestamp_ms`, `timestamp_us` or `timestamp_ns`, followed by `open,high,low,close,volume`; `timestamp` / `datetime` also accept RFC 3339 with an explicit UTC offset. Numeric timestamps of unknown units, missing measured volume and malformed/duplicate rows are rejected by the strict OHLCV importer. There is no implicit USD, exchange, official interval or request to Yahoo.

A self-hosted node can explicitly open a previously saved, identity-checked stock-history snapshot and show its source/last-bar and save times. An unsuccessful provider call does not silently select offline data. The local daemon is not an authenticated public market-data redistribution service.

A successful request shows technical access, not distribution rights. Use your own authorized account and approved datasets. Before making a display or downloads public, check [Twelve Data terms](https://twelvedata.com/terms), [usage guidance](https://support.twelvedata.com/en/articles/18932660-how-you-can-use-the-data), [attribution requirements](https://support.twelvedata.com/en/articles/12647398-attribution-rules), exchange terms and your own agreement. No test below establishes licensing, universal coverage or parity with Yahoo Finance.

## Verification

Ordinary tests use deterministic, explicitly marked fixtures and local loopback services; they do not call a live provider:

```sh
cargo test --locked -p candel-feed -p candel-stream
cargo clippy --locked -p candel-feed -p candel-stream --all-targets --no-deps -- -D warnings
```

These individually opted-in checks do contact the named source. They use no personal account. The AAPL test uses the vendor's publicly documented demonstration access in the test binary only, never as application fallback:

```sh
cargo run --locked -p candel-feed --example catalog_check -- --cache-dir ./target/directory-check ASML.AS 0700.HK NYSE:BRK-B
cargo test --locked -p candel-feed --test public_price_smoke -- --ignored --nocapture
cargo test --locked -p candel-feed --test public_spot_smoke -- --ignored --nocapture
cargo test --locked -p candel-feed --test public_twse_close -- --ignored --nocapture
cargo test --locked -p candel-feed --test public_twse_openfigi actual_official_only -- --ignored --nocapture
```

The optional `public_twse_openfigi` coverage test reads up to 50 explicit codes from `CANDEL_TWSE_COVERAGE_CODES`, runs sequentially under the published rate limit, and reports verified, ambiguous and no-data outcomes separately. References and prices change: re-run against a dated source rather than treating a passing historical sample as a guarantee.
