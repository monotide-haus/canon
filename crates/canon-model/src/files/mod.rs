//! The files canon users write or commit beside the ledger (0.57, #237): the brief's frontmatter and sections
//! ([`brief`]), `canon.yaml` ([`canon_yaml`]), `.canon/policy.yaml` ([`policy_yaml`], its `lint` section [`lint`]), the
//! approval files ([`approval`]) and the workflow and scale definitions (0.58, [`workflow`]).
//!
//! Each type here is the one its reader parses the file (or a section of it) with, and the committed
//! `schemas/{brief,canon-yaml,policy-yaml,policy-approval,approval-relay}.schema.json` are generated from it
//! ([`crate::schema_export::file_schemas`]), so the published format and the reader cannot drift apart. A section a
//! reader still parses by hand (`storage:`, `delegation:`, …) has a type here that describes its shape; the hand
//! parser keeps the checks a shape cannot say (an URL's host, a module map's anchor).
//!
//! Every object is closed in the schemas (`additionalProperties: false`): a key canon does not read is refused, never
//! ignored. A reader that is lenient on purpose (the gate diagnoses an unknown policy key itself, the learn readers
//! skip what they do not read) closes only the schema, with `#[schemars(deny_unknown_fields)]`.

pub mod allowed_signers;
pub mod approval;
pub mod brief;
pub mod canon_yaml;
pub mod lint;
pub mod policy_yaml;
pub mod workflow;

/// The `$id` base of the published schemas (STD-SCH-2: a permanent identifier, never fetched).
pub const SCHEMA_ID_BASE: &str =
    "https://github.com/monotide-haus/canon/crates/canon-model/schemas/";

/// `sha256:` and 64 lowercase hex digits: how canon spells a digest it writes (a brief's approval digest, a
/// policy's digest).
pub const DIGEST_PATTERN: &str = "^sha256:[0-9a-f]{64}$";

/// A key that is present deserializes to `Some`, whatever its value, `null` included, which a plain `Option` would
/// read as absent.
fn present_yaml<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_yaml::Value>, D::Error> {
    <serde_yaml::Value as serde::Deserialize>::deserialize(deserializer).map(Some)
}
