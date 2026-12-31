//! A policy field, written as a value or as a predicate over a record, and how it resolves.

#[cfg(doc)]
use super::POLICY_BINDING_KIND;
use canon_model::files::policy_yaml::TrustLevel;
use canon_policy::{CompiledPolicy, EvalBudget, PolicyValue, evaluate};
use chrono::{DateTime, Utc};

/// Converts a scalar [`PolicyValue`] (what evaluating a compiled CEL
/// predicate produces) into `Self`. A local trait, not
/// `TryFrom<PolicyValue>`, because Rust's orphan rule forbids `impl
/// TryFrom<PolicyValue> for bool` from this crate (both types
/// foreign); implemented here for every concrete type a
/// [`PolicyField`] in this crate uses.
pub trait FromPolicyValue: Sized {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError>;
}

impl FromPolicyValue for bool {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        value
            .as_bool()
            .ok_or_else(|| PolicyResolveError::TypeMismatch {
                expected: "bool",
                got: format!("{value:?}"),
            })
    }
}

impl FromPolicyValue for u32 {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        let out_of_range = |source| PolicyResolveError::OutOfRange {
            expected: "u32",
            got: format!("{value:?}"),
            source,
        };
        match value {
            PolicyValue::UInt(n) => u32::try_from(*n).map_err(out_of_range),
            PolicyValue::Int(n) if *n >= 0 => u32::try_from(*n).map_err(out_of_range),
            _ => Err(PolicyResolveError::TypeMismatch {
                expected: "u32",
                got: format!("{value:?}"),
            }),
        }
    }
}

impl FromPolicyValue for f64 {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        match value {
            PolicyValue::Double(d) => Ok(*d),
            PolicyValue::Int(n) => Ok(*n as f64),
            PolicyValue::UInt(n) => Ok(*n as f64),
            _ => Err(PolicyResolveError::TypeMismatch {
                expected: "f64",
                got: format!("{value:?}"),
            }),
        }
    }
}

impl FromPolicyValue for TrustLevel {
    fn from_policy_value(value: &PolicyValue) -> Result<Self, PolicyResolveError> {
        let mismatch = || PolicyResolveError::TypeMismatch {
            expected: "\"agent\" | \"human\"",
            got: format!("{value:?}"),
        };
        match value {
            PolicyValue::String(s) => TrustLevel::from_str_exact(s).ok_or_else(mismatch),
            _ => Err(mismatch()),
        }
    }
}

/// One `policy.yaml` field's RESOLVED (write-time-validated) form: a
/// flat value, unconditionally, OR a compiled CEL predicate ready to
/// evaluate against a specific record (module doc). `Flat`'s value is
/// returned as-is by [`PolicyField::resolve`] regardless of `record`;
/// `Cel` evaluates.
#[derive(Debug, Clone)]
pub enum PolicyField<T> {
    Flat(T),
    Cel(CompiledPolicy),
}

impl<T> PolicyField<T> {
    /// Whether its value for the same record can be another one later.
    pub fn reads_the_time(&self) -> bool {
        matches!(self, PolicyField::Cel(compiled) if compiled.reads_the_time())
    }
}

impl<T: FromPolicyValue + Clone> PolicyField<T> {
    /// Resolve this field's value for `record` — an `EvidenceRecord`'s
    /// own JSON ([`POLICY_BINDING_KIND`]). `now` is the "current time"
    /// `age_days(...)` (if the predicate uses it) resolves against
    /// (`canon_policy::evaluate`'s own contract: never read from the
    /// wall clock internally).
    pub fn resolve(
        &self,
        record: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<T, PolicyResolveError> {
        match self {
            PolicyField::Flat(value) => Ok(value.clone()),
            PolicyField::Cel(compiled) => {
                let value = evaluate(compiled, record, now, EvalBudget::default())?;
                T::from_policy_value(&value)
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PolicyResolveError {
    #[error("policy CEL evaluation failed: {0}")]
    Eval(#[from] canon_policy::PolicyError),
    #[error(
        "policy predicate resolved to a value not matching the field's expected type `{expected}` (got {got})"
    )]
    TypeMismatch { expected: &'static str, got: String },
    /// A number of the right kind that does not fit `expected`; same message as
    /// [`PolicyResolveError::TypeMismatch`], with the conversion failure as its cause.
    #[error(
        "policy predicate resolved to a value not matching the field's expected type `{expected}` (got {got})"
    )]
    OutOfRange {
        expected: &'static str,
        got: String,
        #[source]
        source: std::num::TryFromIntError,
    },
}
