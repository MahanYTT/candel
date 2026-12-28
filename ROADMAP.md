# Release readiness

This is a release checklist for the current source, not a feature-completion percentage. Historical design notes do not establish that a broker, data license, public deployment or institutional integration is present.

## What is available in this checkout

- Native GPUI charting and browser/mobile analysis with observed data, source-specific limitations, real import/export and explicit recovery actions.
- Exchange-qualified directory discovery (including dated native and local-file supplements). Price eligibility is checked separately.
- Verified regular-session and exchange close paths where a configured source can establish the selected identity. Missing bars, quantities, units, prior closes and quote permissions are not manufactured.
- Loopback-only operations with persisted owner state, optional explicitly opened price cache, session verification/revocation, source-scoped reference snapshots and operator-visible failure states.
- Locked native, CLI, node, WASM-library, web and packaging build/test definitions. Runtime checks and publication are distinct.

## Blocking a public production claim

1. **Market coverage and licensing.** Review the [independent dated coverage measurements](docs/qa-reference-coverage.md). Keep a count of unavailable sources/venues and show it in the product. Arrange the operator's required display/redistribution rights for each commercial feed before enabling it for third parties. No shared key is included.
2. **Qualify the exact candidate.** Rebuild desktop, CLI and node from the same commit, verify clean production binaries, and run the [native](apps/candel-desktop/README.md), [node](apps/candel-daemon/LOCAL_NODE.md), [file interop](tests/interop), and [browser](tests/site) journeys. Recheck session, delay, rate-limit and offline behavior with operator-authorized data and infrastructure.
3. **Platform matrix.** Qualify native runtime, upgrade/install/uninstall and hardware rendering on supported operating systems. Cross-compilation, virtual rendering, static package verification and headless tests do not replace testing the actual target device.
4. **Operations and accounts.** This service is loopback-only by design. Production email delivery, domain reputation, account recovery and operator backups require the operator's own environment to be tested. No external-broker controls or remote-deployment guarantees.
5. **Distribution.** Select an actual stable version/tag, configure authorized signing/notarization and independent review, verify checksums/artifacts, then decide when to publish. The release workflow cannot automatically replace the current public release. The site, archives and installed apps must not be described as updated until individually verified.

## Next engineering work

- Compare named reference sources regularly and report missing **exact identities** rather than counting a nearby ticker, wrong share class, or another venue as a match.
- Expand legitimate price sources or raw file compatibility only where provenance, venue, class, quote currency, unit, calendar and usage rights can be proved.
- Measure startup, peak memory, directory search/paging, file imports and disconnections on real devices, including low-memory clients. Keep any published benchmark tied to its exact platform/dataset.
- Qualify provider-licensed contexts separately from personal/self-hosted use; never make a public example out of an unlicensed market-data response.

The previous public release, tags and historical roadmap can be inspected in [repository history](https://github.com/MahanYTT/candel/commits/main/ROADMAP.md). They are not certification for this checkout.
