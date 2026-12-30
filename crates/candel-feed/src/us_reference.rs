// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Optional user-selected official-format US reference metadata. No files are bundled
//! or remotely fetched, no issuance currency is inferred and no price query is authorized.
use crate::validated::malformed;
use crate::{
    search::{
        clean_optional, fold, page_range, ticker_key, Directory as SecDirectory, Query, MAX_MATCHES,
    },
    BrowseKind, DirectoryPage, DirectorySource, DirectorySourceState, FeedError, ReferenceProvider,
    SearchHit, SearchResults,
};
use candel_core::Symbol;
use std::collections::{BTreeMap, HashMap};

const LISTED:&str="Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares";
const OTHER: &str =
    "ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol";
pub(crate) const PREFIX: &str = "Imported NasdaqTrader file";
pub(crate) enum LocalDirectory {
    Sec(SecDirectory),
    Us(UsDirectory),
}
impl std::fmt::Debug for LocalDirectory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalDirectory")
            .field("count", &self.len())
            .finish()
    }
}
impl LocalDirectory {
    pub fn parse(raw: &[u8]) -> Result<Self, FeedError> {
        if raw.len() > 8 * 1024 * 1024 {
            return Err(malformed("local directory file exceeds 8 MiB"));
        }
        let s = std::str::from_utf8(raw)
            .map_err(|_| malformed("expected UTF-8 SEC JSON or NasdaqTrader TXT"))?
            .trim_start_matches('\u{feff}');
        if s.trim_start().starts_with('{') {
            return SecDirectory::parse(s.as_bytes()).map(Self::Sec);
        }
        UsDirectory::parse(s).map(Self::Us)
    }
    pub fn pair(first: Self, second: Self) -> Result<Self, FeedError> {
        match (first, second) {
            (Self::Us(a), Self::Us(b)) => UsDirectory::pair(a, b).map(Self::Us),
            _ => Err(malformed(
                "choose one SEC file, or one Nasdaq-listed and one other-listed US file together",
            )),
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Self::Sec(d) => d.len(),
            Self::Us(d) => d.rows.len(),
        }
    }
    pub fn browse(&self, q: Option<&Query>, k: BrowseKind, p: usize, z: usize) -> DirectoryPage {
        match self {
            Self::Sec(d) => d.browse(q, k, p, z),
            Self::Us(d) => d.browse(q, k, p, z),
        }
    }
    pub fn search(&self, q: &Query) -> SearchResults {
        match self {
            Self::Sec(d) => d.search(q),
            Self::Us(d) => d.search(q),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Class {
    Stock,
    Etf,
    Conditional,
    Unclassified,
}
impl Class {
    fn parse(etf: &str, name: &str) -> Option<Self> {
        match etf {
            "Y" => return Some(Self::Etf),
            "N" => {}
            _ => return None,
        }
        let mut words = String::from(" ");
        let mut compound = false;
        for token in name
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|s| !s.is_empty())
        {
            let s = token.to_ascii_lowercase();
            if matches!(
                s.as_str(),
                "warrant"
                    | "warrants"
                    | "right"
                    | "rights"
                    | "unit"
                    | "units"
                    | "note"
                    | "notes"
                    | "bond"
                    | "bonds"
                    | "debenture"
                    | "debentures"
                    | "preferred"
                    | "preference"
            ) {
                compound = true;
            }
            words.push_str(&s);
            words.push(' ');
        }
        if words.contains(" when issued ") || words.contains(" when distributed ") {
            return Some(Self::Conditional);
        }
        if compound {
            return Some(Self::Unclassified);
        }
        let plain = [
            " common stock ",
            " common stocks ",
            " ordinary share ",
            " ordinary shares ",
            " common share ",
            " common shares ",
            " american depositary share ",
            " american depositary shares ",
            " american depositary receipt ",
            " american depositary receipts ",
            " american depository share ",
            " american depository shares ",
            " american depository receipt ",
            " american depository receipts ",
        ]
        .iter()
        .any(|s| words.contains(s));
        Some(if plain {
            Self::Stock
        } else {
            Self::Unclassified
        })
    }
    fn label(self) -> &'static str {
        match self {
            Self::Stock => "Stock (security name)",
            Self::Etf => "ETF",
            Self::Conditional => "Conditional issue (security name)",
            Self::Unclassified => "Non-ETF issue",
        }
    }
    fn within(self, k: BrowseKind) -> bool {
        k == BrowseKind::All
            || matches!(
                (self, k),
                (Self::Stock, BrowseKind::Stocks) | (Self::Etf, BrowseKind::Etfs)
            )
    }
}
fn venue(listed: bool, code: &str) -> Option<(&'static str, &'static str)> {
    // NasdaqTrader field definitions and DTN2026-10 F=Texas Stock Exchange.
    // TXSE's published exchange MIC is TXSE (not the NYSE Texas venue).
    Some(match (listed, code) {
        (true, "Q") => ("XNGS", "NASDAQ"),
        (true, "G") => ("XNMS", "NASDAQ"),
        (true, "S") => ("XNCM", "NASDAQ"),
        (false, "N") => ("XNYS", "NYSE"),
        (false, "A") => ("XASE", "NYSE American"),
        (false, "P") => ("ARCX", "NYSE Arca"),
        (false, "Z") => ("BATS", "Cboe BZX"),
        (false, "V") => ("IEXG", "Investors Exchange"),
        (false, "F") => ("TXSE", "Texas Stock Exchange"),
        _ => return None,
    })
}
pub(crate) fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s == s.trim()
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.contains("//")
        && s.bytes().any(|c| c.is_ascii_alphanumeric())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".^_ $&@!+/'=-".contains(&c))
}
// Nasdaq's published alternate symbol for a when-issued ACT symbol can
// contain a literal '#'. It is a file lookup spelling, not a quoted asset ID.
pub(crate) fn valid_spelling(s: &str) -> bool {
    if s.contains('#') {
        return s.len() <= 64
            && s.bytes().any(|b| b.is_ascii_alphanumeric())
            && valid_id(&s.replace('#', "_"));
    }
    valid_id(s)
}
#[derive(Debug)]
struct Row {
    hit: SearchHit,
    aliases: Vec<String>,
    class: Class,
    key: String,
    name_key: String,
}
// A CQS alias may differ only by case from another issue's ACT symbol on
// the SAME venue. Keep the published spelling. The folded map finds candidates
// only; it is not the final identity. Indices avoid scanning the whole file.
const AMBIGUOUS: &str = "This US file spelling identifies multiple issues on the same venue. Enter the exact capitalization of its ACT symbol or published alias.";
impl Row {
    fn spelling_priority(&self, query: &str) -> u8 {
        if self.hit.symbol.ticker == query {
            0
        } else if self.aliases.iter().any(|a| a == query) {
            1
        } else {
            2
        }
    }
}
fn spelling_index(rows: &[Row]) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        for name in std::iter::once(&row.hit.symbol.ticker).chain(&row.aliases) {
            let group = index.entry(name.to_ascii_uppercase()).or_default();
            if group.last() != Some(&i) {
                group.push(i);
            }
        }
    }
    index
}
pub(crate) struct UsDirectory {
    rows: Vec<Row>,
    spellings: HashMap<String, Vec<usize>>,
    scope: &'static str,
    reports: Vec<DirectorySource>,
    raw: usize,
}
impl UsDirectory {
    fn parse(text: &str) -> Result<Self, FeedError> {
        let mut lines = text.trim_end().lines();
        let listed=match lines.next(){Some(LISTED)=>true,Some(OTHER)=>false,_=>return Err(malformed("expected SEC JSON or nasdaqlisted.txt / otherlisted.txt with original header and footer"))};
        let footer = lines
            .next_back()
            .ok_or_else(|| malformed("missing NasdaqTrader file creation footer"))?;
        let (reported, end) = footer
            .split_once('|')
            .ok_or_else(|| malformed("truncated NasdaqTrader file creation footer"))?;
        let stamp = reported
            .strip_prefix("File Creation Time:")
            .map(str::trim)
            .filter(|s| {
                s.len() == 13
                    && s.as_bytes()[10] == b':'
                    && s.bytes()
                        .enumerate()
                        .all(|(i, c)| i == 10 || c.is_ascii_digit())
            })
            .ok_or_else(|| malformed("invalid NasdaqTrader file-creation timestamp"))?;
        if end.bytes().any(|c| c != b'|') {
            return Err(malformed("invalid NasdaqTrader file footer"));
        }
        let created = chrono::NaiveDateTime::parse_from_str(stamp, "%m%d%Y%H:%M")
            .map_err(|_| malformed("invalid NasdaqTrader file calendar date"))?;
        if &stamp[4..8] < "1900" {
            return Err(malformed("invalid NasdaqTrader file year"));
        }
        let created = created.format("%Y-%m-%d %H:%M").to_string();
        let (scope, source_id) = if listed {
            ("Imported Nasdaq-listed directory", "nasdaqlisted")
        } else {
            ("Imported other-exchange directory", "otherlisted")
        };
        let mut seen = BTreeMap::<(String, String), Option<Row>>::new();
        let (mut raw, mut tests, mut skipped, mut conflicts) = (0, 0, 0, 0);
        let source=format!("{PREFIX} | {scope} | reported creation {created} (timezone not supplied); not independently verified");
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            raw += 1;
            if raw > 100_000 {
                return Err(malformed(
                    "local US reference directory exceeds 100,000 rows",
                ));
            }
            let mut f = line.split('|');
            let [Some(s), Some(n), Some(ex), Some(f3), Some(f4), Some(_), Some(f6), Some(f7), None] = [
                f.next(),
                f.next(),
                f.next(),
                f.next(),
                f.next(),
                f.next(),
                f.next(),
                f.next(),
                f.next(),
            ] else {
                skipped += 1;
                continue;
            };
            let (s, n) = (s.trim(), n.trim());
            let test = if listed { f3 } else { f6 };
            if test == "Y" {
                tests += 1;
                continue;
            }
            let Some((mic, x)) = venue(listed, ex) else {
                skipped += 1;
                continue;
            };
            let Some(class) = Class::parse(if listed { f6 } else { f4 }, n) else {
                skipped += 1;
                continue;
            };
            if test != "N" || !valid_id(s) || n.is_empty() || !clean_optional(n) {
                skipped += 1;
                continue;
            };
            let mut aliases = Vec::new();
            if !listed {
                for a in [f3, f7] {
                    let a = a.trim();
                    if valid_spelling(a) && a != s {
                        aliases.push(a.to_owned())
                    }
                }
                aliases.sort();
                aliases.dedup();
            }
            let id = (s.to_ascii_uppercase(), mic.to_owned());
            match seen.entry(id) {
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(Some(Row {
                        hit: SearchHit {
                            reference_provider: Some(ReferenceProvider::NasdaqTrader),
                            symbol: Symbol::new(mic, s),
                            name: n.to_owned(),
                            exchange_name: x.to_owned(),
                            kind: class.label().to_owned(),
                            currency: None,
                            source: source.clone(),
                        },
                        aliases,
                        class,
                        key: ticker_key(s),
                        name_key: fold(n),
                    }));
                }
                std::collections::btree_map::Entry::Occupied(mut e) => {
                    if e.get().as_ref().is_some_and(|o| {
                        o.hit.symbol.ticker != s
                            || o.hit.name != n
                            || o.class != class
                            || o.aliases != aliases
                    }) {
                        e.insert(None);
                        conflicts += 1;
                    }
                }
            }
        }
        let rows: Vec<_> = seen.into_values().flatten().collect();
        if rows.is_empty() {
            return Err(malformed("no identifiable non-test listings in this file"));
        }
        let note=format!("User-selected file; publisher-reported creation {created} (timezone not supplied). No prices or currencies in this file. {tests} test issues excluded, {skipped} unmapped rows, {conflicts} conflicting identities withheld.");
        let report = DirectorySource {
            id: source_id,
            label: scope,
            state: DirectorySourceState::Imported,
            // Publisher's local *file creation day*, not trade/session day or UTC retrieval.
            retrieved_unix_ms: None,
            as_of_date: Some(created[..10].to_owned()),
            retry_at_unix_ms: None,
            raw_rows: Some(raw),
            identifiable_rows: Some(rows.len()),
            warning: Some(note),
        };
        let spellings = spelling_index(&rows);
        Ok(Self {
            rows,
            spellings,
            scope,
            reports: vec![report],
            raw,
        })
    }
    fn pair(mut a: Self, mut b: Self) -> Result<Self, FeedError> {
        if a.reports.len() != 1 || b.reports.len() != 1 || a.reports[0].id == b.reports[0].id {
            return Err(malformed("choose one Nasdaq-listed and one other-listed file, not two versions of the same directory"));
        }
        // Each format's supported MIC set is disjoint. Preserve literal identifiers,
        // per-source creation clocks and independent registry notes, with one stable order.
        a.raw += b.raw;
        a.scope = "Imported US listing directories";
        a.rows.append(&mut b.rows);
        a.rows.sort_by(|x, y| {
            x.hit
                .symbol
                .ticker
                .cmp(&y.hit.symbol.ticker)
                .then_with(|| x.hit.symbol.exchange.cmp(&y.hit.symbol.exchange))
        });
        a.spellings = spelling_index(&a.rows);
        a.reports.append(&mut b.reports);
        a.reports.sort_by_key(|r| r.id);
        Ok(a)
    }
    fn note(&self) -> String {
        self.reports
            .iter()
            .map(|r| format!("{}: {}", r.label, r.warning.as_deref().unwrap_or("")))
            .collect::<Vec<_>>()
            .join(" | ")
    }
    fn matches<'a>(&'a self, q: &Query, k: BrowseKind) -> (Vec<(u8, &'a SearchHit)>, bool) {
        let mut rows = Vec::new();
        let mut by_venue: BTreeMap<&str, Vec<(u8, &Row)>> = BTreeMap::new();
        // A selected domestic source file is its own namespace. Preserve its
        // actual ACT literal before interpreting a global suffix like ".V".
        let literal = q
            .local_literal
            .as_deref()
            .filter(|s| self.spellings.contains_key(&s.to_ascii_uppercase()));
        let term = literal.unwrap_or(&q.text);
        if let Some(group) = self.spellings.get(&term.to_ascii_uppercase()) {
            for ix in group {
                let r = &self.rows[*ix];
                if literal.is_some()
                    || q.matches_exchange(&r.hit.exchange_name, &r.hit.symbol.exchange)
                {
                    by_venue
                        .entry(&r.hit.symbol.exchange)
                        .or_default()
                        .push((r.spelling_priority(term), r));
                }
            }
        }
        let mut ambiguous = false;
        if !by_venue.is_empty() {
            for candidates in by_venue.into_values() {
                let best = candidates
                    .iter()
                    .map(|(rank, _)| *rank)
                    .min()
                    .expect("nonempty spelling group");
                let mut winners = candidates.into_iter().filter(|(rank, _)| *rank == best);
                if let Some((_, r)) = winners.next() {
                    if winners.next().is_some() {
                        ambiguous = true;
                    } else if r.class.within(k) {
                        rows.push((0, &r.hit));
                    }
                }
            }
        } else if !q.exact_input() {
            // Free-text discovery still searches company names and ticker prefixes.
            // A qualified lookup never invents punctuation not present in the file.
            rows.extend(
                self.rows
                    .iter()
                    .filter(|r| r.class.within(k))
                    .filter_map(|row| {
                        q.score(&row.hit.symbol.ticker, &row.key, &row.name_key)
                            .map(|score| (score, &row.hit))
                    }),
            );
        }
        rows.sort_by(|(a, x), (b, y)| {
            a.cmp(b)
                .then_with(|| x.symbol.ticker.cmp(&y.symbol.ticker))
                .then_with(|| x.symbol.exchange.cmp(&y.symbol.exchange))
        });
        (rows, ambiguous)
    }
    fn search(&self, q: &Query) -> SearchResults {
        let (matches, ambiguous) = self.matches(q, BrowseKind::All);
        let truncated = matches.len() > MAX_MATCHES;
        SearchResults {
            hits: matches
                .into_iter()
                .take(MAX_MATCHES)
                .map(|(_, h)| h.clone())
                .collect(),
            indexed: self.rows.len(),
            source_rows: self.raw,
            scope: self.scope,
            truncated,
            warning: Some(if ambiguous {
                format!("{AMBIGUOUS} {}", self.note())
            } else {
                self.note()
            }),
        }
    }
    fn browse(&self, q: Option<&Query>, k: BrowseKind, p: usize, z: usize) -> DirectoryPage {
        let mut ambiguous = false;
        let (total, page, hits) = if let Some(query) = q {
            let (m, clash) = self.matches(query, k);
            ambiguous = clash;
            let (p, r) = page_range(m.len(), p, z);
            (m.len(), p, m[r].iter().map(|(_, h)| (*h).clone()).collect())
        } else {
            let n = self.rows.iter().filter(|r| r.class.within(k)).count();
            let (p, r) = page_range(n, p, z);
            (
                n,
                p,
                self.rows
                    .iter()
                    .filter(|row| row.class.within(k))
                    .skip(r.start)
                    .take(r.len())
                    .map(|r| r.hit.clone())
                    .collect(),
            )
        };
        let n = if ambiguous {
            format!("{AMBIGUOUS} {}", self.note())
        } else {
            self.note()
        };
        DirectoryPage {
            hits,
            total,
            page,
            page_size: z,
            scope: self.scope,
            warning: Some(n.clone()),
            partial: false,
            stale: false,
            sources: self.reports.clone(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const O:&str="ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol\nQA$B|QA Holdings Depositary Shares of preferred stock|F|QApB|N|100|N|QA-B\nQA|QA Holdings Common Stock|N|QA|N|100|N|QA\nQETF|QA Index|P|QETF|Y|100|N|QETF\nQQ|Test instrument|N|QQ|N|100|Y|QQ\nFile Creation Time: 1201202610:00||||||\n";
    #[test]
    fn official_aliases_types_times_and_case_sensitive_unit_absence() {
        let d = LocalDirectory::parse(O.as_bytes()).unwrap();
        assert_eq!(d.len(), 3);
        for spelling in ["TXSE:QApB", "TXSE:QA-B", "TXSE:QA$B"] {
            let r = d.search(&Query::parse(spelling).unwrap());
            assert_eq!(r.hits.len(), 1);
            let hit = &r.hits[0];
            assert_eq!(hit.symbol.to_string(), "TXSE:QA$B");
            assert!(hit.currency.is_none() && hit.source.contains("2026-12-01 10:00"));
            assert_eq!(hit.kind, "Non-ETF issue");
            assert_eq!(hit.market_provider_id(), Some("reference"));
        }
        assert_eq!(d.browse(None, BrowseKind::Stocks, 0, 1).total, 1);
        assert_eq!(
            d.browse(None, BrowseKind::Etfs, 20, 1).hits[0]
                .symbol
                .ticker,
            "QETF"
        );
        assert!(d.browse(None, BrowseKind::All, 0, 2).sources[0]
            .retrieved_unix_ms
            .is_none());
    }
    #[tokio::test]
    async fn two_files_browse_search_aliases_and_atomic_failure() {
        let listed = format!("{LISTED}\nQQ|Q Holdings Common Stock|Q|N|N|100|N|N\nQETF|Exchange Fund|S|N|N|100|Y|N\nFile Creation Time: 1202202614:30|||||||\n");
        let d = tempfile::tempdir().unwrap();
        let other = d.path().join("otherlisted.txt");
        let nas = d.path().join("nasdaqlisted.txt");
        let bad = d.path().join("truncated.txt");
        std::fs::write(&other, O).unwrap();
        std::fs::write(&nas, listed).unwrap();
        std::fs::write(&bad, LISTED).unwrap();
        let router = crate::MarketRouter {
            stocks: crate::StocksFeed::with_reference_cache(None),
            ..Default::default()
        };
        let paths = [nas.clone(), other.clone()];
        assert_eq!(router.load_listing_directories(&paths).await.unwrap(), 5);
        let all = router
            .browse_directory(BrowseKind::All, 0, 1)
            .await
            .unwrap();
        assert_eq!(all.total, 5);
        assert_eq!(all.sources.len(), 2);
        assert!(all.sources.iter().all(|s| s.retrieved_unix_ms.is_none()));
        assert_eq!(all.sources[0].as_of_date.as_deref(), Some("2026-12-02"));
        assert_eq!(all.sources[1].as_of_date.as_deref(), Some("2026-12-01"));
        assert_eq!(
            router
                .browse_directory(BrowseKind::Stocks, 0, 1)
                .await
                .unwrap()
                .total,
            2
        );
        assert_eq!(
            router
                .browse_directory(BrowseKind::Etfs, 1, 1)
                .await
                .unwrap()
                .total,
            2
        );
        let alias = router
            .query_directory("TXSE:QApB", BrowseKind::All, 0, 100)
            .await
            .unwrap();
        assert_eq!(alias.total, 1);
        assert_eq!(alias.hits[0].symbol.ticker, "QA$B");
        assert_eq!(alias.hits[0].market_provider_id(), Some("reference"));
        assert_eq!(alias.hits[0].currency, None);
        for bad_pair in [[other.clone(), bad], [nas.clone(), nas.clone()]] {
            assert!(router.load_listing_directories(&bad_pair).await.is_err());
            assert_eq!(
                router
                    .browse_directory(BrowseKind::All, 0, 100)
                    .await
                    .unwrap()
                    .total,
                5
            );
        }
        assert_eq!(router.load_listing_directories(&[other]).await.unwrap(), 3);
        assert_eq!(
            router
                .browse_directory(BrowseKind::All, 0, 100)
                .await
                .unwrap()
                .sources
                .len(),
            1
        );
    }
    #[test]
    fn exact_us_file_spelling_disambiguates_official_aliases_before_type_filtering() {
        let s=format!("{OTHER}\nQPZ|One Common Stock|N|QPZ|N|100|N|QPZ\nQ$Z|Different Preferred Series Z|N|QpZ|N|100|N|Q-Z\nS.ONE|Only declared form|N|S.ONE|N|100|N|S.ONE\nQA.V|When issued|N|QAw|N|100|N|QA#\nFile Creation Time: 1201202610:00|||||||\n");
        let d = LocalDirectory::parse(s.as_bytes()).unwrap();
        for (text, expected) in [
            ("XNYS:QPZ", "QPZ"),
            ("XNYS:QpZ", "Q$Z"),
            ("QPZ", "QPZ"),
            ("QpZ", "Q$Z"),
            ("XNYS:Q-Z", "Q$Z"),
            ("XNYS:QA#", "QA.V"),
        ] {
            let r = d.search(&Query::parse(text).unwrap());
            assert_eq!(r.hits.len(), 1, "{text}");
            assert_eq!(r.hits[0].symbol.ticker, expected);
            assert!(
                r.hits[0].currency.is_none() && r.hits[0].market_provider_id() == Some("reference")
            );
        }
        let ambiguous = Query::parse("XNYS:qpz").unwrap();
        let r = d.browse(Some(&ambiguous), BrowseKind::Stocks, 0, 100);
        assert!(r.hits.is_empty() && r.warning.unwrap().contains("capitalization"));
        assert!(d.search(&ambiguous).hits.is_empty());
        assert_eq!(
            d.browse(
                Some(&Query::parse("XNYS:QpZ").unwrap()),
                BrowseKind::Stocks,
                0,
                100
            )
            .total,
            0
        );
        assert!(
            d.search(&Query::parse("XNYS:S-ONE").unwrap())
                .hits
                .is_empty(),
            "no unpublished punctuation alias"
        );
    }
    #[test]
    fn us_file_literal_precedes_global_suffix_and_conditional_is_not_plain_stock() {
        let s=format!("{OTHER}\nQA.V|One Company Common Stock When-Issued|N|QAw|N|100|N|QA#\nDP|Other Company American Depository Shares|N|DP|N|100|N|DP\nFile Creation Time: 1201202610:00|||||||\n");
        let d = LocalDirectory::parse(s.as_bytes()).unwrap();
        let qual = Query::parse("QA.V").unwrap();
        let r = d.search(&qual);
        assert_eq!(r.hits.len(), 1);
        assert_eq!(r.hits[0].symbol.to_string(), "XNYS:QA.V");
        assert_eq!(r.hits[0].kind, "Conditional issue (security name)");
        assert!(d
            .browse(Some(&qual), BrowseKind::Stocks, 0, 50)
            .hits
            .is_empty());
        assert_eq!(
            d.browse(None, BrowseKind::Stocks, 0, 50).hits[0]
                .symbol
                .ticker,
            "DP"
        );
    }
    #[test]
    fn conflicts_quarantined_partial_files_never_replace_previous_source() {
        let s=O.replace("QA|QA Holdings Common Stock|N|QA|N|100|N|QA","QA|QA Holdings Common Stock|N|QA|N|100|N|QA\nQA|Conflicting ticker Common Stock|N|QA|N|100|N|QA");
        let d = LocalDirectory::parse(s.as_bytes()).unwrap();
        assert_eq!(d.len(), 2);
        assert!(d.search(&Query::parse("XNYS:QA").unwrap()).hits.is_empty());
        for v in [
            O.replace("1201202610:00", "0230202610:00"),
            O.replace("File Creation Time:", "random footer"),
            O.replace("|N|100|N|", "|Y|100|X|")
                .replace("|Y|100|N|", "|Y|100|X|"),
        ] {
            assert!(LocalDirectory::parse(v.as_bytes()).is_err());
        }
        let seq=format!("{LISTED}\nQA|Example Ordinary Shares|G|N|N|100|N|N\nFile Creation Time: 1201202610:00|||||||\n");
        let d = LocalDirectory::parse(seq.as_bytes()).unwrap();
        assert_eq!(
            d.search(&Query::parse("XNMS:QA").unwrap()).hits[0]
                .symbol
                .exchange,
            "XNMS"
        );
    }
}
