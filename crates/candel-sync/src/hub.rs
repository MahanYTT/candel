// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Phase 6 (`v2.8`): Content-Addressed Open Quant Hub Registry (`QuantHubPackage`).
//! Every shared Candel Script strategy, Pine v5 script, and reproducible tear sheet
//! carries a canonical SHA-256 content hash over `(id, version, kind, source_code, dataset_tag)`
//! verified before installation.

use crate::xchacha20poly1305::hex_encode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuantHubKind {
    CandelStrategy,
    PineV5Strategy,
    OrderflowSystem,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TearSheetBadge {
    pub oos_sharpe: f64,
    pub oos_return_pct: f64,
    pub max_drawdown_pct: f64,
    pub win_rate_pct: f64,
    pub deflated_sharpe_pct: f64,
    pub dataset_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuantHubPackage {
    pub id: String,
    pub title: String,
    pub author: String,
    pub version: String,
    pub kind: QuantHubKind,
    pub description: String,
    pub tags: Vec<String>,
    pub source_code: String,
    pub tear_sheet: TearSheetBadge,
    pub sha256_hash: String,
    /// Legacy name: this bit only confirms the script manifest checksum.
    pub verified: bool,
    #[serde(default, deserialize_with = "unattested")]
    pub returns_independently_verified: bool,
    #[serde(default, deserialize_with = "unattested")]
    pub publisher_identity_externally_verified: bool,
}

// These are recognized computed fields in older JSON, never attestations
// from a caller. Accept the boolean for round-trip compatibility, then reset it.
fn unattested<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    bool::deserialize(d).map(|_| false)
}

impl QuantHubPackage {
    pub fn compute_canonical_sha256(
        id: &str,
        version: &str,
        kind: QuantHubKind,
        source_code: &str,
        dataset_tag: &str,
    ) -> String {
        let kind_str = match kind {
            QuantHubKind::CandelStrategy => "candel_strategy",
            QuantHubKind::PineV5Strategy => "pine_v5_strategy",
            QuantHubKind::OrderflowSystem => "orderflow_system",
        };
        let mut h = Sha256::new();
        h.update(b"candel-open-quant-hub-v3\n");
        h.update(id.trim().as_bytes());
        h.update(b"\n");
        h.update(version.trim().as_bytes());
        h.update(b"\n");
        h.update(kind_str.as_bytes());
        h.update(b"\n");
        h.update(dataset_tag.trim().as_bytes());
        h.update(b"\n");
        h.update(source_code.trim().as_bytes());
        hex_encode(&h.finalize())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_signed(
        id: impl Into<String>,
        title: impl Into<String>,
        author: impl Into<String>,
        version: impl Into<String>,
        kind: QuantHubKind,
        description: impl Into<String>,
        tags: Vec<String>,
        source_code: impl Into<String>,
        tear_sheet: TearSheetBadge,
    ) -> Self {
        let id = id.into();
        let version = version.into();
        let source_code = source_code.into();
        let sha256_hash = Self::compute_canonical_sha256(
            &id,
            &version,
            kind,
            &source_code,
            &tear_sheet.dataset_tag,
        );
        Self {
            id,
            title: title.into(),
            author: author.into(),
            version,
            kind,
            description: description.into(),
            tags,
            source_code,
            tear_sheet,
            sha256_hash,
            verified: true,
            returns_independently_verified: false,
            publisher_identity_externally_verified: false,
        }
    }

    pub fn verify_integrity(&self) -> bool {
        let expected = Self::compute_canonical_sha256(
            &self.id,
            &self.version,
            self.kind,
            &self.source_code,
            &self.tear_sheet.dataset_tag,
        );
        expected.eq_ignore_ascii_case(&self.sha256_hash)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuantHubRegistry {
    packages: Vec<QuantHubPackage>,
    #[serde(default)]
    owners: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubOwnership {
    Complete,
    LegacyUnowned,
    Inconsistent,
}
impl QuantHubRegistry {
    pub fn saved_ownership(&self) -> HubOwnership {
        let ids = self
            .packages
            .iter()
            .map(|p| p.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        if ids.len() != self.packages.len()
            || self
                .owners
                .iter()
                .any(|(id, owner)| !ids.contains(id.as_str()) || owner.is_empty())
        {
            HubOwnership::Inconsistent
        } else if self
            .packages
            .iter()
            .any(|p| !Self::legacy_example(p) && !self.owners.contains_key(&p.id))
        {
            HubOwnership::LegacyUnowned
        } else {
            HubOwnership::Complete
        }
    }

    /// Compatibility with older callers. A fresh registry has no submitted
    /// strategies, performance metrics, verified authors, or published trades.
    pub fn seeded() -> Self {
        Self::default()
    }
    // Older builds persisted four bundled examples with hardcoded performance
    // and authors. Preserve the file, but never present those exact defaults as
    // user publications. An independently edited/re-issued manifest survives.
    fn legacy_example(p: &QuantHubPackage) -> bool {
        matches!(
            (p.id.as_str(), p.author.as_str(), p.sha256_hash.as_str()),
            (
                "kalman-vwap-regime-v3",
                "candel-quant-core",
                "b5f2517f9319a1dfa3b676293c09ccb452fbfb305cfb24fa7f49b5e131e359c3"
            ) | (
                "ict-liquidity-sweep-fvg",
                "mahanytt-labs",
                "070196b81bc54cb0c8f94db873ac540dfbf6db36f741b8ecf135409ff6c1179b"
            ) | (
                "pine-v5-bollinger-squeeze",
                "open-pine-collective",
                "e859be016b6324300b273cc56fac1d63d210e009ed238c60dcda3d467020568e"
            ) | (
                "asymmetric-turtle-donchian-20-10",
                "candel-quant-core",
                "196129ad0be703adeacdd6288b1f8879a3292be3101fd34da125d572b197dcfb"
            )
        )
    }
    pub fn list(&self) -> Vec<QuantHubPackage> {
        self.packages
            .iter()
            .filter(|p| !Self::legacy_example(p))
            .cloned()
            .map(|mut p| {
                p.verified = p.verify_integrity();
                p
            })
            .collect()
    }

    /// Authenticated daemon updates never take over an existing user's ID
    /// (nor an ownerless file from an older local installation).
    pub fn publish_owned(
        &mut self,
        owner: &str,
        pkg: QuantHubPackage,
    ) -> Result<QuantHubPackage, String> {
        let exists = self.packages.iter().any(|p| p.id == pkg.id);
        // An ownership record that is missing its package after an incomplete
        // restore is not an invitation to assign that identifier again.
        if owner.is_empty()
            || match (exists, self.owners.get(&pkg.id)) {
                (false, None) => false,
                (true, Some(saved)) => saved != owner,
                _ => true,
            }
        {
            return Err("package identifier belongs to another or legacy publisher".into());
        }
        let id = pkg.id.clone();
        let saved = self.publish_validated(pkg)?;
        self.owners.insert(id, owner.to_string());
        Ok(saved)
    }
    pub fn publish(&mut self, pkg: QuantHubPackage) -> Result<QuantHubPackage, String> {
        if self.owners.contains_key(&pkg.id) {
            return Err("verified session required for this package".into());
        }
        self.publish_validated(pkg)
    }
    fn publish_validated(&mut self, mut pkg: QuantHubPackage) -> Result<QuantHubPackage, String> {
        if self.packages.len() >= 1024 && !self.packages.iter().any(|p| p.id == pkg.id) {
            return Err("local package limit reached".into());
        }
        if Self::legacy_example(&pkg) {
            return Err(
                "Older demonstration packages cannot be published as measured results".into(),
            );
        }
        let named = |s: &str, max: usize| {
            !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
        };
        if !named(&pkg.id, 128)
            || !named(&pkg.title, 300)
            || !named(&pkg.author, 160)
            || !named(&pkg.version, 80)
            || !named(&pkg.tear_sheet.dataset_tag, 300)
            || pkg.description.len() > 4_096
            || pkg.source_code.trim().is_empty()
            || pkg.source_code.len() > 256 * 1024
            || pkg.tags.len() > 32
            || !pkg.tags.iter().all(|s| named(s, 128))
            || !pkg.tear_sheet.oos_sharpe.is_finite()
            || !pkg.tear_sheet.oos_return_pct.is_finite()
            || !pkg.tear_sheet.max_drawdown_pct.is_finite()
            || !(0.0..=100.0).contains(&pkg.tear_sheet.win_rate_pct)
            || !(0.0..=100.0).contains(&pkg.tear_sheet.deflated_sharpe_pct)
        {
            return Err("Invalid or incomplete package metadata".into());
        }
        if !pkg.verify_integrity() {
            return Err("SHA-256 manifest verification failed".to_string());
        }
        // This bit denotes checksum verification only, never authorship or measured performance.
        pkg.verified = true;
        self.packages.retain(|p| p.id != pkg.id);
        self.packages.insert(0, pkg.clone());
        Ok(pkg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quant_hub_verifies_sha256_manifests_and_detects_tampered_scripts() {
        let mut reg = QuantHubRegistry::default();
        assert!(reg.list().is_empty());
        assert!(QuantHubRegistry::seeded().list().is_empty());
        let fixture = QuantHubPackage::new_signed(
            "unit",
            "Test package",
            "test",
            "1",
            QuantHubKind::CandelStrategy,
            "Test-only manifest",
            vec![],
            "plot(close)",
            TearSheetBadge {
                oos_sharpe: 0.,
                oos_return_pct: 0.,
                max_drawdown_pct: 0.,
                win_rate_pct: 0.,
                deflated_sharpe_pct: 0.,
                dataset_tag: "unit test".into(),
            },
        );
        let saved = reg.publish(fixture).unwrap();
        assert!(saved.verify_integrity());
        assert_eq!(reg.list().len(), 1);
        let mut tampered = saved;
        tampered.source_code.push_str("\n// injected");
        assert!(!tampered.verify_integrity());
        assert!(reg.publish(tampered).is_err());
    }
}
