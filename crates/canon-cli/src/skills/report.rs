//! The JSON reports of the `skills` commands.

use serde::Serialize;

use super::layout::SkillsLink;

/// One skill the legacy (pre-bundle) install wrote.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSkillEntry<'a> {
    pub name: &'a str,
    pub version: u64,
    pub changed: bool,
}

/// What the legacy install (a source without `SKILL.src.md`) reports.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LegacyInstall<'a> {
    /// True when `--dry-run` previewed the run without writing.
    pub dry_run: bool,
    pub skills: Vec<InstalledSkillEntry<'a>>,
}

/// An orphan the install pruned.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PrunedEntry {
    pub path: String,
    pub provider: &'static str,
    pub reason: &'static str,
}

/// An orphan the install kept, with what to do by hand.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeptEntry {
    pub path: String,
    pub provider: &'static str,
    pub reason: &'static str,
    pub hint: String,
}

/// What the bundle install reports.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BundleInstall {
    /// True when `--dry-run` previewed the run without writing.
    pub dry_run: bool,
    pub providers: Vec<&'static str>,
    pub selection: String,
    pub changed: bool,
    pub config_written: Option<String>,
    pub pruned: Vec<PrunedEntry>,
    pub kept: Vec<KeptEntry>,
    pub owned_paths: Vec<String>,
    /// The selected providers' `skills` directories that link to another provider's (0.52 #181); absent when none does.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<SkillsLink>,
}

/// `canon skills-install`'s report (`SkillsInstallReport`): the bundle install,
/// or the legacy one for a source without `SKILL.src.md`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum SkillsInstallReport<'a> {
    Bundle(BundleInstall),
    Legacy(LegacyInstall<'a>),
}

impl crate::json_out::Report for SkillsInstallReport<'_> {
    // 1.1 (0.52 #181): the optional `links`.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// The state of one installed skill file.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillFileStatus {
    pub path: String,
    pub state: &'static str,
    pub provider: &'static str,
}

/// An orphan `skills-check` found.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrphanEntry {
    pub path: String,
    pub provider: &'static str,
    pub modified: bool,
    pub reason: &'static str,
    pub hint: String,
}

/// An install lock written by another canon version.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutdatedEntry {
    pub path: String,
    pub installed_by: Option<String>,
    pub message: String,
}

/// `canon skills-check`'s report (`SkillsCheckReport`).
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillsCheckReport {
    pub clean: bool,
    pub providers: Vec<&'static str>,
    pub selection: String,
    pub manifest_ok: bool,
    pub statuses: Vec<SkillFileStatus>,
    pub orphans: Vec<OrphanEntry>,
    pub remnants: Vec<String>,
    pub outdated: Option<OutdatedEntry>,
    /// The selected providers' `skills` directories that link to another provider's (0.52 #181); absent when none does.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<SkillsLink>,
}

impl crate::json_out::Report for SkillsCheckReport {
    // 1.1 (0.52 #181): the optional `links`.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon skills-doctor`'s report (`SkillsDoctorReport`).
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillsDoctorReport<'a> {
    pub lines: &'a [String],
}

impl crate::json_out::Report for SkillsDoctorReport<'_> {}

/// `--json` of `canon skills get` (ATIP-0046 1.1): the guide `id` names, as this canon embeds it, in the shape of the contract's
/// `guide.schema.json`, which is this report's schema (referenced by its `$id`).
#[derive(Debug, Serialize)]
pub struct GuideReport {
    /// The guide's id: `canon` or the stem of a reference file.
    pub id: String,
    /// What the guide covers and when to read it.
    pub description: String,
    /// The guide's Markdown, as `canon skills get` prints it.
    pub text: std::borrow::Cow<'static, str>,
    /// Whether `--full` material (every reference after the core guide) is in `text`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub full: bool,
    /// The canon version the guide is embedded in (the contract's schema leaves `x-` members to the tool).
    #[serde(rename = "x-canon")]
    pub x_canon: GuideCanon,
}

/// `x-canon` of [`GuideReport`].
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideCanon {
    pub version: &'static str,
}

impl schemars::JsonSchema for GuideReport {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Guide".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "$ref": "https://atip.chorok.dev/2/guide.schema.json" })
    }
}

/// At the version the crate's row of `skills.get` declares (ATIP-0046 1.1): the report is the contract's, not canon's.
impl crate::json_out::Report for GuideReport {}

/// `--json` of `canon skills list` (ATIP-0046 1.1): one item per guide this build embeds, with `meta.page`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct GuideListReport {
    pub items: Vec<GuideItem>,
}

/// One guide of [`GuideListReport`].
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct GuideItem {
    pub id: String,
    pub description: String,
}

impl crate::json_out::Report for GuideListReport {}
