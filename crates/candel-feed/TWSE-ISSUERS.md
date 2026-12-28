# Official Taiwan issuer discovery

Candel can search the **Taiwan Stock Exchange listed-company registry**, including issuers absent from the commercial reference catalog. It is not the full exchange security master, a listing on Taipei Exchange, a price, or proof of current tradability. A company with common shares and depositary receipts can have an issuer record without a verified security class or trading unit. Neither a four-digit company code nor a par-value/issuance currency proves that its stock trades in TWD.

**Attribution:** Taiwan Stock Exchange Corporation and the Securities and Futures Bureau, [Basic Information of Listed Companies (Taiwan Government Open Data Platform, dataset 18419)](https://data.gov.tw/en/datasets/18419). The reporting year/version comes from the actual row. The open data is made available under the [Open Government Data License, version 1.0](https://data.gov.tw/en/license). The [official JSON resource](https://openapi.twse.com.tw/v1/opendata/t187ap03_L) and [official CSV download](https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv) are reference sources. Native discovery uses the official CSV linked by the government portal as its single designated resource. These are not Candel-generated records or a warranty by the exchange.

- `MarketRouter::twse_issuer_directory(raw, BrowseKind::All, page, size)` explicitly opens the official registry. It searches original company codes, Chinese issuer names, and official Chinese/English short names. An explicitly exchange-qualified query requires the original code. The Stocks/ETFs filters do not invent a class for an issuer association.
- The ordinary search checks the source on an explicitly Taiwan-qualified code that the primary directory did not confirm, unqualified four-to-six digit codes, Chinese names, or after the registry has been loaded. Other exchanges' matches are retained. The All directory includes distinct official-only rows after loading. Existing commercial listings remain selectable under their own identity; the source-specific view always offers the independent official observation.
- An explicit local SEC or Nasdaq file remains local: ordinary lookup of its records does not trigger a Taiwan or commercial reference request.
- Rows retain the as-of date from `出表日期` (ROC calendar converted to an explicit Gregorian date), listing date, the authority's original company name/code, and when the snapshot really arrived. A uniform registry publication date appears in `sources[].as_of_date`, not in `retrieved_unix_ms`. Missing, future, stale and conflicting records do not become priceable entries.
- This module retains only code, public issuer names and dates. It skips unrelated personal/contact/officer fields from the government document. Its compact index is in memory only. Cloned clients share one in-flight request, a three-hour freshness window, and a five-minute failure backoff. An explicitly marked usable saved registry is limited to seven days since retrieval; publication dates older than seven days are marked stale and beyond 31 days are refused.
- `SearchHit.reference_provider = Twse` with `kind = "Listed issuer"`, `currency = None` and `market_provider_id() = "reference"` means no price or Twelve Data history has been verified. A separate verified session-close feature must independently establish any trading unit, security type, venue and as-of date before displaying a price.

## Reproduce the coverage check

Run the independent public-source comparator in `scripts/compare-reference-snapshots.mjs` as documented in `docs/qa-reference-coverage.md`, saving the full missing-code list (not just display examples) as `details.json` alongside the raw snapshots and their `stocks.json`/`etf.json` retrieval records. Set `CANDEL_TWSE_COVERAGE_DIR` to that directory, then run:

```sh
cargo test --locked -p candel-feed --test public_twse_issuers -- --ignored --nocapture
```

This opt-in check compares the actual public/native search and node-facing directory API against every previously unmatched official code. It reads no account credentials, executes no trades, and does not request prices. The observed denominator is specific to the source files and retrieval times; it is not a permanent guarantee about any code or about worldwide coverage.
