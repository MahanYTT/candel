# Verify listing coverage independently

These are checks of source records, not a promise of universal market coverage.

Use the same candidate checkout as the app and public reference files from the same observation window. Do not redistribute provider files, add them to the repository, send requests per quote, or use a private account.

| Save as | Authoritative source |
| --- | --- |
| stocks.wire | https://api.twelvedata.com/stocks?format=CSV |
| etf.wire | https://api.twelvedata.com/etf?format=CSV |
| nasdaq.wire | https://www.nasdaqtrader.com/dynamic/SymDir/nasdaqlisted.txt |
| nasdaq-other.wire | https://www.nasdaqtrader.com/dynamic/SymDir/otherlisted.txt |
| taiwan.wire | https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL |

Run: **node scripts/compare-reference-snapshots.mjs . /path/to/observations**

The comparator uses the candidate's actual browsable catalog module and iterates through all selectable pages, not just provider text matches. It compares eligible official Nasdaq, NYSE/American/Arca securities and one Taiwan exchange trading-session file to the selected source's listing identity. The JSON reports exact matching segment and quote currency, aggregate-only/other-venue matches, mismatches, absences and source fingerprints. Missing includes genuine omissions, spelling differences or time differences between sources; do not conclude the security is nonexistent. A session file excludes instruments without a reported close that day. ETF coverage and stock-name heuristics are not a worldwide official census, nor a guarantee that history or intraday/real-time data is entitled. Reference membership and rights to prices are separate.

See [Nasdaq's field definitions](https://www.nasdaqtrader.com/trader.aspx?id=symboldirdefs) and [TWSE's API schema](https://openapi.twse.com.tw/).
