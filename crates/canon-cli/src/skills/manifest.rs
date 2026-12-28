//! The install lock of the canonical projection.

use canon_store::git::GitCall;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use super::bundle::bundle_hash;
use super::bundle::BundleFile;
use super::disk::content_hash;
use super::disk::read_to_string;
use super::error::SkillsError;
use super::layout::provider_bundle_root;
use super::layout::Layout;
use super::layout::SkillsLink;
use super::provider::Provider;
use super::CANON_VERSION;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct CanonicalManifest {
    pub(crate) version: u64,
    /// The canon that wrote the lock (0.16, #9). Absent in a lock written
    /// before 0.16.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) canon_version: Option<String>,
    /// `HEAD` of the git checkout the source was in when the projection
    /// was last written; absent when the source is not in one.
    /// Provenance only: never compared, so a new commit that leaves the
    /// bundle unchanged does not rewrite the lock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_commit: Option<String>,
    pub(crate) source_hash: String,
    pub(crate) providers: Vec<String>,
    /// The selected providers' `skills` directories that link to another provider's (0.52 #181); left out when none does,
    /// so a lock without a link is the bytes 0.51 wrote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) links: Vec<SkillsLink>,
    pub(crate) files: BTreeMap<String, String>,
    /// Files of providers an explicit `--harness` install did not select
    /// (0.25): their projections are untouched, so the lock keeps what it
    /// recorded for them, and a later install for that provider still
    /// prunes what its bundle dropped. Never part of the projection.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) retained_files: BTreeMap<String, String>,
}

impl CanonicalManifest {
    /// Whether both record the same projection: the same bundle, providers,
    /// links and file hashes, whichever canon wrote them.
    pub(crate) fn same_projection(&self, other: &Self) -> bool {
        self.version == other.version
            && self.source_hash == other.source_hash
            && self.providers == other.providers
            && self.links == other.links
            && self.files == other.files
    }
}

/// `HEAD` of the git checkout the override `source` is in, if it is in one;
/// `None` for the embedded text.
pub(crate) fn source_commit(source: Option<&Path>) -> Option<String> {
    let source_dir = source?;
    let output = GitCall::new(source_dir)
        .args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
        .run()
        .ok()?;
    let commit = String::from_utf8(output.stdout).ok()?;
    let commit = commit.trim();
    (!commit.is_empty()).then(|| commit.to_string())
}

/// The install lock, relative to the target.
pub(crate) const INSTALL_LOCK_FILE: &str = ".canon/skills/.install-lock.json";

pub(crate) fn manifest_path(target_dir: &Path) -> PathBuf {
    target_dir.join(INSTALL_LOCK_FILE)
}

pub(crate) fn load_manifest(target_dir: &Path) -> Result<Option<CanonicalManifest>, SkillsError> {
    let path = manifest_path(target_dir);
    if !path.is_file() {
        return Ok(None);
    }
    let raw = read_to_string(&path)?;
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|source| SkillsError::ManifestParse { path, source })
}

/// Where a bundle file lands inside `<root>/skills/canon/`.
fn projected_relative(relative: &Path) -> PathBuf {
    if relative == Path::new("SKILL.src.md") {
        PathBuf::from("SKILL.md")
    } else {
        relative.to_path_buf()
    }
}

/// The lock a fresh install of `files` for `selected` writes: the files keyed by the real path, under each directory of
/// `layout` once (0.52 #181).
pub(crate) fn manifest_for(
    files: &[BundleFile],
    selected: &[Provider],
    layout: &Layout,
) -> CanonicalManifest {
    let source_hash = bundle_hash(files);
    let mut hashes = BTreeMap::new();
    for root in layout.roots() {
        for file in files {
            let path = Path::new(root.descriptor().root)
                .join("skills/canon")
                .join(projected_relative(&file.relative));
            hashes.insert(
                path.to_string_lossy().into_owned(),
                content_hash(&file.bytes),
            );
        }
    }
    CanonicalManifest {
        version: 1,
        canon_version: Some(CANON_VERSION.to_string()),
        source_commit: None,
        source_hash,
        providers: selected.iter().map(|p| p.as_str().into()).collect(),
        links: layout.links.clone(),
        files: hashes,
        retained_files: BTreeMap::new(),
    }
}

pub(crate) fn project_path(target_dir: &Path, provider: Provider, relative: &Path) -> PathBuf {
    provider_bundle_root(target_dir, provider).join(projected_relative(relative))
}
