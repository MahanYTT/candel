# Open Taiwan stock observations

[`twse-observations.json`](twse-observations.json) contains **observations, not a live feed or a full price history**. Candel's public site can render the bundled file without a key or an upstream data call. It includes two specifically verified common stocks on the Taiwan Stock Exchange: 2330 (TSMC) and 1623 (TEWC). These examples do not establish coverage of other tickers, regions or dates.

## Sources and required credit

* **Price, shares and transaction count:** Taiwan Stock Exchange Corporation and the Securities and Futures Bureau, Financial Supervisory Commission, Taiwan, [Daily Trading Information of Listed Stocks, dataset 11549](https://data.gov.tw/en/datasets/11549). The [CSV linked by the government portal](https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data) and the [official STOCK_DAY_ALL API](https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL) documented in the portal's [OpenAPI specification](https://openapi.twse.com.tw/v1/swagger.json) can publish different dated editions. Each observation records exactly which resource supplied it and when. Two current resources can also contain the **same** date: Candel keeps only one matching observation.
* **Registered issuer names, shortenings and listing dates:** [Basic Information of Listed Companies, dataset 18419](https://data.gov.tw/en/datasets/18419), from the [official government-linked registry CSV](https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv). Only selected public issuer fields are included. A company name, code, registry entry, or issue currency alone does **not** prove trading currency or common-stock class.
* Both government datasets are made available under the **[Open Government Data License, version 1.0](https://data.gov.tw/en/license)**. The data file identifies the source organizations and edition year(s). Candel selected two records, translated field names and converted Taiwan calendar dates to ISO dates. Do not remove the dataset, license, reference links and attributions when displaying or redistributing these records. The sources do not endorse Candel.
* **Venue FIGIs** were verified using the [OpenFIGI public mapping API](https://www.openfigi.com/api/documentation) and Taiwan [venue allocation rules](https://www.openfigi.com/about/allocation-rules). [FIGIs may be used and distributed freely](https://www.openfigi.com/about/benefits). Each exact ticker was uniquely mapped as an active XTAI common equity both with a TWD filter and without a currency filter; both results must identify the same trading-venue FIGI. Composite and share-class FIGIs are checked but never used as substitutes. No other OpenFIGI corpus, commercial provider metadata, private API keys, or prices from a vendor's demonstration account are shipped.

## What the fields mean

* `date` is printed on the exchange's row (Asia/Taipei), not inferred from a request or publication timestamp. `retrieved_at` is when that resource was actually read. The separate `issuer_report_date`, `issuer_checked_at`, `reference_checked_at`, and `generated_at` are not stock price timestamps.
* O/H/L/C are unadjusted, exact decimal strings in the verified trading unit, TWD. These are individual observed sessions, not a continuous history. There is no inferred return, adjusted close, prior-day close, holiday calendar, or synthetic value for an unobserved date.
* `volume` measures shares (not board lots or TWD); `transactions` counts trades. Both are decimal integer **strings** so a client does not lose precision. A missing published field is null and must not be interpreted as zero. A close plus corroborating trading activity is mandatory; inconsistent figures stop the update rather than being repaired.
* Only data released by these official current resources are collected. The [agency distinguishes the latest open publication from licensed historical services](https://data.gov.tw/suggests/136936). This script does not use a historical URL, scrape monthly reports, or backfill absent dates. After an operator reruns it, a genuinely new published session can be added; skipped sessions stay missing.

## Maintainers: check or refresh

Requires Python 3.9+ (standard library). From the repository root:

```sh
python scripts/update-open-observations.py --check
python -m unittest discover -s tests/open_data -v
# Explicit network opt-in; reviews actual four public resources:
python scripts/update-open-observations.py --update
```

The check and tests are offline. A refresh reads three fixed government resources plus **one** read-only public OpenFIGI mapping request (four small jobs). There is no credential input, no order endpoint, no retry loop, and no refresh on page load. HTTPS validation remains enabled. Windows defaults to system `curl.exe` and other platforms to Python's validated TLS; use `--transport curl` or `--transport urllib` to choose.

Read and review the resulting source-controlled diff before distributing it. All existing observations are validated first. On error, quota, ambiguous/recycled listing, identity/name change, contradictory same-date revisions, or an unexpected schema the previous file is not replaced. A repeat containing the same existing dates does not alter its bytes. Writes are atomic and serialized by a sibling `.lock` file; after a crash, confirm the originating updater process is no longer active before manually removing that lock. An intentional correction needs separate verification and a reviewed, documented change. The updater does not deploy, rewrite price history on conflict or guarantee tomorrow's publication.

For an independent reconciliation after a refresh, retain the original dated exchange editions outside the repository. This verifier never contacts a provider. Pass every edition needed to cover the credited resource and date of each archived row:

```sh
python scripts/check-twse-observations.py apps/candel-site/open-data/twse-observations.json first-oas.json first-exchange.csv --oas-edition later-oas.json --csv-edition later-exchange.csv
```

It verifies the issuer's published short name, OHLC, shares and trade count, preserves an unknown value rather than treating it as zero, and prints the SHA-256 digest of every input. An absent edition or a conflicting observation is a failure, not an invitation to fill a gap. It does not independently establish a venue FIGI or data license.
