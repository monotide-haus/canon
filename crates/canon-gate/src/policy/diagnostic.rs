//! What resolving `policy.yaml` found wrong with it.

use std::path::PathBuf;

#[cfg(doc)]
use super::{POLICY_BINDING_KIND, POLICY_YAML_RELATIVE_PATH};
use canon_model::RecordKind;
use canon_model::files::policy_yaml::KNOWN_TOP_LEVEL_KEYS;

use crate::lint::LintProblem;
#[cfg(doc)]
use canon_policy::SchemaRegistry;

/// One problem `resolve()` encountered while loading/compiling
/// `policy.yaml` — recorded, never silently dropped, never a panic or
/// an `Err` (module doc's "fail-soft load, fail-loud diagnostics").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDiagnostic {
    /// `policy.yaml` does not exist at [`POLICY_YAML_RELATIVE_PATH`] —
    /// every field resolves to its documented default (parity.py's own
    /// `_load_policy` precedent, module doc).
    Missing { path: PathBuf },
    /// `policy.yaml` exists but failed to parse as YAML matching this
    /// crate's schema — every field resolves to its documented
    /// default, identical to `Missing`.
    Malformed { path: PathBuf, detail: String },
    /// One field's `{cel: ...}` predicate failed write-time
    /// compilation (`canon_policy::compile`) — that ONE field is
    /// dropped from the resolved policy (its map entry is omitted),
    /// every OTHER field still resolves normally.
    InvalidPredicate {
        field: String,
        source: String,
        errors: Vec<String>,
    },
    /// `registry` (the [`SchemaRegistry`] `resolve()` was called with)
    /// has no schema for [`POLICY_BINDING_KIND`] — e.g. a fixture
    /// registry built with [`SchemaRegistry::single`] and keyed to a
    /// different [`RecordKind`] (`canon_policy::bindings_for`'s own
    /// documented panic condition, which this diagnostic exists to
    /// intercept BEFORE that call — `resolve()`'s frozen signature is
    /// infallible, module doc). No `{cel: ...}` predicate anywhere in
    /// `policy.yaml` can compile without bindings, so EVERY such
    /// predicate degrades to its documented default (each one also
    /// recorded individually as an [`Self::InvalidPredicate`]); every
    /// flat (non-CEL) value is unaffected — it never touches the
    /// registry.
    SchemaUnavailable { kind: RecordKind },
    /// One whole SECTION was present but unusable (s44
    /// `spec-derived-worklist`). Unlike [`Self::InvalidPredicate`],
    /// which drops one field and lets the rest resolve, a section this
    /// diagnostic names resolves to a POISONED value: `resolve()`'s
    /// signature is frozen infallible so it cannot refuse here, and
    /// degrading a present-but-broken section to "absent" would make a
    /// typo silently equivalent to not opting in. The owning check
    /// turns the poison into a violation at CHECK time instead.
    InvalidSection {
        section: &'static str,
        detail: String,
    },
    /// A top-level key no canon reader of `policy.yaml` consumes — most
    /// often a typo (`spec_coverag:`) that would otherwise be silently
    /// ignored, leaving the intended section absent. Every known key
    /// still resolves normally; [`crate::PolicyKeysCheck`] turns this
    /// into a gate violation.
    UnknownKey { key: String },
    /// One entry of `lint:` is wrong: a rule, an option or a level canon does not know, or a level on what always blocks. Or
    /// the policy still has keys the section replaced.
    /// Its rule resolves to the default; [`crate::PolicyKeysCheck`] turns this into a gate violation.
    InvalidLint(LintProblem),
}

impl std::fmt::Display for PolicyDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PolicyDiagnostic::Missing { path } => {
                write!(f, "{}: not found (using defaults)", path.display())
            }
            PolicyDiagnostic::Malformed { path, detail } => {
                write!(f, "{}: {detail} (using defaults)", path.display())
            }
            PolicyDiagnostic::InvalidPredicate {
                field,
                source,
                errors,
            } => {
                write!(
                    f,
                    "{field}: CEL predicate `{source}` rejected at write-time validation: {}",
                    errors.join("; ")
                )
            }
            PolicyDiagnostic::SchemaUnavailable { kind } => {
                write!(
                    f,
                    "SchemaRegistry has no schema for {kind:?} — every {{cel: ...}} predicate falls back to its documented default"
                )
            }
            PolicyDiagnostic::InvalidSection { section, detail } => {
                write!(
                    f,
                    "{section}: section is present but unusable ({detail}) — the owning check refuses rather than treating it as absent"
                )
            }
            PolicyDiagnostic::InvalidLint(LintProblem { entry, detail }) => {
                write!(
                    f,
                    "{entry}: {detail} — the gate refuses rather than guessing what the policy asks"
                )
            }
            PolicyDiagnostic::UnknownKey { key } => {
                write!(
                    f,
                    "{key}: unknown top-level key (known keys: {}) — the gate refuses rather than ignoring it",
                    KNOWN_TOP_LEVEL_KEYS.join(", ")
                )
            }
        }
    }
}
