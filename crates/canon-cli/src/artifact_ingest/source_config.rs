//! The `artifacts:` section of `canon.yaml`: where each adapter reads from.

use super::ArtifactIngestError;
use canon_model::files::canon_yaml::ArtifactSourceConfig;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Default, Deserialize)]
struct ArtifactsSectionManifest {
    #[serde(default)]
    artifacts: ArtifactSourceConfig,
}

/// Parse `canon.yaml`'s `artifacts:` top-level section into an
/// [`ArtifactSourceConfig`] — the CLI-local wiring
/// `crate::artifact_adapter`'s own doc comment names as the future step
/// ("a future `serde_yaml::from_str::<ArtifactSourceConfig>` ... needs
/// no bespoke parser"); this IS that wiring. A missing `artifacts:` section, or
/// an unreadable/unparseable `canon.yaml`, degrades to
/// `ArtifactSourceConfig::default()` (every field `None`, no source
/// scanned) rather than an error — matches every field's own "an
/// unconfigured source is never scanned" contract, and
/// `crate::retrieve::open_strategy_store`'s identical degrade-to-
/// default posture for this same file. Every configured path is
/// resolved relative to `repo` (never the process CWD).
pub(crate) fn load_artifact_source_config(
    repo: &Path,
    canon_yaml_text: &str,
) -> ArtifactSourceConfig {
    let parsed = serde_yaml::from_str::<ArtifactsSectionManifest>(canon_yaml_text)
        .map_or_default(|m| m.artifacts);
    ArtifactSourceConfig {
        ledger_root: parsed.ledger_root.map(|p| repo.join(p)),
        divergences_root: parsed.divergences_root.map(|p| repo.join(p)),
        native_records: parsed.native_records,
    }
}

/// A key canon removed from the `artifacts:` section of `canon.yaml`,
/// refused where it is found. The section does not reject unknown keys,
/// so without this a removed key would read as absent and the source it
/// named would silently stop being scanned.
const REMOVED_ARTIFACT_KEYS: &[&str] = &["openspec_root"];

/// The removed key `canon_yaml_text` still sets under `artifacts:`, if
/// any. An unparseable file or a missing section holds none.
pub fn removed_artifact_key(canon_yaml_text: &str) -> Option<&'static str> {
    let doc = serde_yaml::from_str::<serde_yaml::Value>(canon_yaml_text).ok()?;
    let artifacts = doc.get("artifacts")?.as_mapping()?;
    REMOVED_ARTIFACT_KEYS
        .iter()
        .copied()
        .find(|key| artifacts.contains_key(*key))
}

/// The design D7 XOR: `native_records: true` together with ANY
/// raw-artifact path field is rejected BEFORE any adapter read runs
/// (spec `native-record-flywheel` Requirement 3 — the raw and native
/// paths' verdict rows differ slightly, so
/// [`trajectory_content_digestNone`](super::identity::trajectory_content_digest) would not dedupe them, silently
/// double-counting the same underlying evidence). [`runNone`](super::run) calls this
/// immediately after [`load_artifact_source_config`], before touching
/// any adapter.
pub(crate) fn validate_artifact_source_config(
    config: &ArtifactSourceConfig,
) -> Result<(), ArtifactIngestError> {
    if config.native_records && (config.ledger_root.is_some() || config.divergences_root.is_some())
    {
        return Err(ArtifactIngestError::ConfigXor(
            "artifacts.native_records: true is XOR-exclusive with ledger_root/divergences_root — set at most one of them".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_artifact_source_config_resolves_configured_paths_against_repo_and_leaves_others_unconfigured(
    ) {
        let repo = Path::new("/tmp/some-repo");
        let yaml = "artifacts:\n  ledger_root: fixtures/ledger\n";
        let config = load_artifact_source_config(repo, yaml);
        assert_eq!(config.ledger_root, Some(repo.join("fixtures/ledger")));
        assert_eq!(config.divergences_root, None);
        assert!(!config.native_records);
    }

    /// artifacts.release054.openspec-root: the removed key is found, so
    /// the caller can refuse it instead of reading it as absent.
    #[test]
    fn a_removed_artifacts_key_is_found_and_an_absent_one_is_not() {
        assert_eq!(
            removed_artifact_key("artifacts:\n  openspec_root: openspec/changes\n"),
            Some("openspec_root")
        );
        assert_eq!(
            removed_artifact_key("artifacts:\n  ledger_root: fixtures/ledger\n"),
            None
        );
        assert_eq!(removed_artifact_key("project: demo\n"), None);
        assert_eq!(removed_artifact_key(": : not yaml ["), None);
    }

    #[test]
    fn load_artifact_source_config_degrades_to_default_when_artifacts_section_is_absent() {
        let repo = Path::new("/tmp/some-repo");
        let config = load_artifact_source_config(repo, "project: demo\n");
        assert_eq!(config, ArtifactSourceConfig::default());
    }
}
