# Exchange wire observations

The stateless decoder accepts documented exchange frames, not a Candel tick marked as if it were exchange data. An application-provided message is **not** authenticated or necessarily live. Check the source subscription and freshness separately.

| Output kind | Meaning |
| --- | --- |
| `trade` | Reported execution with instrument, execution timestamp, price, quantity and documented side. |
| `ticker_snapshot` | Last trade/price or initial snapshot, not another execution. There is no cumulative volume delta. |
| `book_snapshot` | Top of a reported book snapshot. No trade price, quantity or aggressor side. A one-sided book has no derived microprice or imbalance. |

Absent fields serialize to JSON `null`; there are no zero-time, zero-price or default buy events. `source_decimals` preserves the exchange's exact prices and sizes as strings. Legacy numeric fields and weighted book metrics are approximate plotting values. Ordered book deltas need a sequenced book and cannot be decoded into complete quotes by this function. A snapshot lacking a source time is marked untimed. The reported venue identifies the recognized wire convention, not a live transport attestation. Bounds: 512 KiB per frame, 1,024 trades per batch, 5,000 levels on either side.

Wire references: [Binance Spot](https://developers.binance.com/docs/binance-spot-api-docs/web-socket-streams), [Coinbase Exchange](https://docs.cdp.coinbase.com/exchange/websocket-feed/channels), [Bybit trades](https://bybit-exchange.github.io/docs/v5/websocket/public/trade), [Bybit order books](https://bybit-exchange.github.io/docs/v5/websocket/public/orderbook), and [Hyperliquid subscriptions](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions).
