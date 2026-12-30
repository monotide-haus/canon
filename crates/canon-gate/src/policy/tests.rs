//! The tests of resolving `policy.yaml`.

use serde_json::json;
use tempfile::TempDir;

use super::*;
use canon_policy::PolicyValue;
use chrono::NaiveDate;
use std::path::PathBuf;

#[test]
fn u32_out_of_range_is_refused_and_keeps_its_cause() {
    let too_big = PolicyValue::UInt(u64::from(u32::MAX) + 1);
    let err = u32::from_policy_value(&too_big).unwrap_err();
    assert!(std::error::Error::source(&err).is_some());
}

fn fixture_record(verdict: &str, at: DateTime<Utc>) -> serde_json::Value {
    json!({
        "schema": 1,
        "kind": "evidence",
        "at": at.to_rfc3339(),
        "actor": {"agent_id": "test-agent"},
        "verdict": verdict,
    })
}

fn write_policy(dir: &TempDir, contents: &str) -> PathBuf {
    let canon_dir = dir.path().join(".canon");
    std::fs::create_dir_all(&canon_dir).unwrap();
    let path = canon_dir.join("policy.yaml");
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn missing_policy_yaml_resolves_to_documented_defaults_with_a_diagnostic() {
    let dir = TempDir::new().unwrap();
    let registry = SchemaRegistry::load();
    let resolution = PolicyResolution::resolve(dir.path(), &registry);

    assert!(!resolution.is_clean());
    assert!(matches!(
        resolution.diagnostics[0],
        PolicyDiagnostic::Missing { .. }
    ));
    assert!(resolution.trust_required.is_empty());
}

#[test]
fn malformed_policy_yaml_resolves_to_defaults_with_a_diagnostic() {
    let dir = TempDir::new().unwrap();
    write_policy(&dir, "trust_required: [this is not a mapping ::");
    let registry = SchemaRegistry::load();
    let resolution = PolicyResolution::resolve(dir.path(), &registry);

    assert!(!resolution.is_clean());
    assert!(matches!(
        resolution.diagnostics[0],
        PolicyDiagnostic::Malformed { .. }
    ));
    assert!(resolution.trust_required.is_empty());
}

#[test]
fn flat_trust_required_resolves_regardless_of_record() {
    let dir = TempDir::new().unwrap();
    write_policy(
        &dir,
        r"
trust_required:
  p1: human
  p2: agent
",
    );
    let registry = SchemaRegistry::load();
    let resolution = PolicyResolution::resolve(dir.path(), &registry);
    assert!(
        resolution.is_clean(),
        "diagnostics: {:?}",
        resolution.diagnostics
    );

    let now = Utc::now();
    let record = fixture_record("divergent", now);
    assert_eq!(
        resolution.trust_required_for("p1", &record, now).unwrap(),
        Some(TrustLevel::Human)
    );
    assert_eq!(
        resolution.trust_required_for("p2", &record, now).unwrap(),
        Some(TrustLevel::Agent)
    );
    assert_eq!(
        resolution.trust_required_for("p3", &record, now).unwrap(),
        None
    );
}

/// The acceptance criterion: a flat-value `trust_required.p1` and
/// an equivalent CEL-predicate `trust_required.p1` agree on the
/// resolved trust level across a small fixture corpus of records
/// (mirroring `canon-policy`'s own S13 equivalence fixture,
/// `crates/canon-policy/tests/equivalence.rs`, applied here through
/// `PolicyResolution::resolve` itself rather than calling
/// `canon-policy` directly).
#[test]
fn flat_and_cel_trust_required_agree_on_the_resolved_required_cell_set() {
    let flat_dir = TempDir::new().unwrap();
    write_policy(
        &flat_dir,
        r"
trust_required:
  p1: human
",
    );
    let cel_dir = TempDir::new().unwrap();
    write_policy(
        &cel_dir,
        r#"
trust_required:
  p1:
    cel: "'human'"
"#,
    );

    let registry = SchemaRegistry::load();
    let flat_resolution = PolicyResolution::resolve(flat_dir.path(), &registry);
    let cel_resolution = PolicyResolution::resolve(cel_dir.path(), &registry);
    assert!(flat_resolution.is_clean());
    assert!(
        cel_resolution.is_clean(),
        "diagnostics: {:?}",
        cel_resolution.diagnostics
    );

    // The flat form is a policy CONSTANT (D7's floor case: no
    // per-artifact judgement at all) — an EQUIVALENT CEL
    // predicate must agree for every record in the corpus, not
    // just one verdict, since the flat policy makes no
    // distinction by verdict at all.
    let now = Utc::now();
    for verdict in ["faithful", "not_applicable", "divergent"] {
        let record = fixture_record(verdict, now);
        let from_flat = flat_resolution
            .trust_required_for("p1", &record, now)
            .unwrap();
        let from_cel = cel_resolution
            .trust_required_for("p1", &record, now)
            .unwrap();
        assert_eq!(
            from_flat,
            Some(TrustLevel::Human),
            "flat form, verdict={verdict}"
        );
        assert_eq!(
            from_cel,
            Some(TrustLevel::Human),
            "cel form, verdict={verdict}"
        );
        assert_eq!(
            from_flat, from_cel,
            "flat/cel disagreement at verdict={verdict}"
        );
    }
}

/// A second equivalence fixture where the CEL form is genuinely
/// conditional (D7's actual "tightening coverage is a policy diff"
/// example: p3 usually needs only agent trust, but a CEL predicate
/// can route stale-looking evidence to human review without any
/// change to the artifact corpus) — verified against a static Rust
/// re-implementation of the identical rule, matching
/// `canon-policy`'s own equivalence-test shape
/// (`crates/canon-policy/tests/equivalence.rs`).
#[test]
fn conditional_cel_trust_required_agrees_with_an_equivalent_static_rule() {
    let dir = TempDir::new().unwrap();
    write_policy(
        &dir,
        r#"
trust_required:
  p3:
    cel: "record.verdict == 'divergent' ? 'human' : 'agent'"
"#,
    );
    let registry = SchemaRegistry::load();
    let resolution = PolicyResolution::resolve(dir.path(), &registry);
    assert!(
        resolution.is_clean(),
        "diagnostics: {:?}",
        resolution.diagnostics
    );

    fn static_rule(verdict: &str) -> TrustLevel {
        if verdict == "divergent" {
            TrustLevel::Human
        } else {
            TrustLevel::Agent
        }
    }

    let now = Utc::now();
    for verdict in ["faithful", "not_applicable", "divergent"] {
        let record = fixture_record(verdict, now);
        let from_cel = resolution.trust_required_for("p3", &record, now).unwrap();
        assert_eq!(from_cel, Some(static_rule(verdict)), "verdict={verdict}");
    }
}

#[test]
fn an_invalid_predicate_is_dropped_with_a_diagnostic_others_still_resolve() {
    let dir = TempDir::new().unwrap();
    write_policy(
        &dir,
        r#"
trust_required:
  p1: human
  p2:
    cel: "record.nonexistent_field == 'x'"
"#,
    );
    let registry = SchemaRegistry::load();
    let resolution = PolicyResolution::resolve(dir.path(), &registry);

    assert!(!resolution.is_clean());
    assert!(
        matches!(&resolution.diagnostics[0], PolicyDiagnostic::InvalidPredicate { field, .. } if field == "trust_required.p2")
    );

    let now = Utc::now();
    let record = fixture_record("faithful", now);
    assert_eq!(
        resolution.trust_required_for("p1", &record, now).unwrap(),
        Some(TrustLevel::Human)
    );
    assert_eq!(
        resolution.trust_required_for("p2", &record, now).unwrap(),
        None
    );
}

#[test]
fn risk_routing_resolves_flat_and_cel() {
    let dir = TempDir::new().unwrap();
    write_policy(
        &dir,
        r#"
risk_routing:
  always_on: true
  divergent_only:
    cel: "record.verdict == 'divergent'"
"#,
    );
    let registry = SchemaRegistry::load();
    let resolution = PolicyResolution::resolve(dir.path(), &registry);
    assert!(
        resolution.is_clean(),
        "diagnostics: {:?}",
        resolution.diagnostics
    );

    let now = Utc::now();
    let faithful = fixture_record("faithful", now);
    let divergent = fixture_record("divergent", now);
    assert_eq!(
        resolution
            .risk_routing_for("always_on", &faithful, now)
            .unwrap(),
        Some(true)
    );
    assert_eq!(
        resolution
            .risk_routing_for("divergent_only", &faithful, now)
            .unwrap(),
        Some(false)
    );
    assert_eq!(
        resolution
            .risk_routing_for("divergent_only", &divergent, now)
            .unwrap(),
        Some(true)
    );
    assert_eq!(
        resolution
            .risk_routing_for("unknown_key", &faithful, now)
            .unwrap(),
        None
    );
}
#[test]
fn risk_tiers_resolve_rank_paths_effects_and_minimum() {
    let (resolution, _dir) = resolve_with(
            "risk_tiers:\n  high:\n    rank: 3\n    paths: [\"src/auth/**\"]\n    effects: [secret-access]\n    min_human_approvals: 1\n",
        );
    assert!(
        resolution.is_clean(),
        "declarative risk tiers must not compile as CEL: {:?}",
        resolution.diagnostics
    );
    assert!(!resolution
        .diagnostics
        .iter()
        .any(|diagnostic| matches!(diagnostic, PolicyDiagnostic::InvalidPredicate { .. })));
    assert_eq!(
        resolution.risk_tiers.get("high"),
        Some(&RiskTierRule {
            rank: 3,
            paths: vec!["src/auth/**".to_string()],
            effects: vec!["secret-access".to_string()],
            min_human_approvals: 1,
        })
    );
}

#[test]
fn malformed_risk_tier_is_diagnosed_and_not_enabled() {
    let (resolution, _dir) = resolve_with(
            "risk_tiers:\n  broken:\n    rank: 0\n    paths: []\n    effects: []\n    min_human_approvals: 1\n",
        );
    assert!(resolution.risk_tiers.is_empty());
    assert!(resolution.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic,
            PolicyDiagnostic::InvalidSection { section: "risk_tiers", detail } if detail.contains("broken")
        )));
}

/// The second Important review finding this fix closes:
/// `canon_policy::bindings_for` PANICS when the registry has no
/// schema for `POLICY_BINDING_KIND` (`EvidenceRecord`) — e.g. a
/// fixture `SchemaRegistry::single(...)` keyed to a different
/// kind. `resolve()`'s signature is FROZEN infallible (no
/// `Result`); reaching every assertion below (rather than the
/// test process aborting on an unwind-across-FFI-unsafe panic) is
/// itself part of the proof this never panics.
#[test]
fn resolve_is_infallible_when_registry_lacks_evidence_record_schema() {
    let dir = TempDir::new().unwrap();
    write_policy(
        &dir,
        r#"
trust_required:
  p1: human
  p2:
    cel: "record.verdict == 'divergent' ? 'human' : 'agent'"
"#,
    );

    // A registry keyed to a DIFFERENT `RecordKind` than
    // `POLICY_BINDING_KIND` — exactly `bindings_for`'s documented
    // panic condition.
    let run_schema = canon_model::schema_export::record_schemas()
        .into_iter()
        .find(|(kind, _)| *kind == RecordKind::Run)
        .expect("canon-model exports a Run schema")
        .1;
    let registry = SchemaRegistry::single(RecordKind::Run, run_schema);

    let resolution = PolicyResolution::resolve(dir.path(), &registry);

    assert!(!resolution.is_clean());
    assert!(resolution.diagnostics.iter().any(|d| matches!(d, PolicyDiagnostic::SchemaUnavailable { kind } if *kind == RecordKind::Evidence)));
    // p2's `{cel: ...}` predicate can never compile without
    // bindings — dropped with its OWN diagnostic naming it, same
    // as any other invalid predicate.
    assert!(resolution.diagnostics.iter().any(|d| matches!(d, PolicyDiagnostic::InvalidPredicate { field, .. } if field == "trust_required.p2")));

    let now = Utc::now();
    let record = fixture_record("faithful", now);
    // p1 is a FLAT value — never touches the registry, resolves
    // regardless of the missing schema.
    assert_eq!(
        resolution.trust_required_for("p1", &record, now).unwrap(),
        Some(TrustLevel::Human)
    );
    // p2 never compiled — no entry (`None`), never a crash.
    assert_eq!(
        resolution.trust_required_for("p2", &record, now).unwrap(),
        None
    );
}

fn resolve_with(contents: &str) -> (PolicyResolution, TempDir) {
    let dir = TempDir::new().unwrap();
    write_policy(&dir, contents);
    let resolution = PolicyResolution::resolve(dir.path(), &SchemaRegistry::load());
    (resolution, dir)
}

fn unknown_keys(resolution: &PolicyResolution) -> Vec<&str> {
    resolution
        .diagnostics
        .iter()
        .filter_map(|d| match d {
            PolicyDiagnostic::UnknownKey { key } => Some(key.as_str()),
            _ => None,
        })
        .collect()
}

/// An unknown top-level key is a diagnostic naming the key and the
/// known keys; every known key still resolves.
#[test]
fn an_unknown_top_level_key_is_diagnosed_and_known_keys_still_resolve() {
    let (resolution, _dir) =
        resolve_with("trust_required:\n  test-run: agent\nrisk_tier:\n  high: {}\n42: x\n");
    assert_eq!(unknown_keys(&resolution), vec!["risk_tier", "42"]);
    assert!(!resolution.is_clean());
    assert!(resolution.trust_required.contains_key("test-run"));
    assert!(resolution.risk_tiers.is_empty());
    let rendered = resolution
        .diagnostics
        .iter()
        .find(|d| matches!(d, PolicyDiagnostic::UnknownKey { .. }))
        .unwrap()
        .to_string();
    assert_eq!(
            rendered,
            "risk_tier: unknown top-level key (known keys: adapter_capabilities, advisory, allowed_signers, approval, briefs, code_scopes, delegation, hotfix, lint, query, risk_approvals, \
             risk_routing, risk_tiers, schema, trust_required, trust_sample) — the gate refuses rather than ignoring it"
        );
}

#[test]
fn known_top_level_keys_are_sorted_and_none_is_diagnosed() {
    assert!(KNOWN_TOP_LEVEL_KEYS.windows(2).all(|w| w[0] < w[1]));
    let contents: String = KNOWN_TOP_LEVEL_KEYS
        .iter()
        .map(|key| format!("{key}: {}\n", if *key == "schema" { "1" } else { "{}" }))
        .collect();
    let (resolution, _dir) = resolve_with(&contents);
    assert_eq!(
        unknown_keys(&resolution),
        Vec::<&str>::new(),
        "{:?}",
        resolution.diagnostics
    );
}

/// gate.advisory.04: a section that is no advisory is diagnosed, whatever is wrong with it; a well-formed one is read.
#[test]
fn gate_advisory_04_a_malformed_section_is_diagnosed_and_never_read_as_absent() {
    for broken in [
        "advisory:\n",
        "advisory: {}\n",
        "advisory: [until]\n",
        "advisory: { until: 2027-01-15 }\n",
        "advisory: { reason: why }\n",
        "advisory: { until: 2027-01-15, reason: why, level: low }\n",
        "advisory: { until: 2027-01-15, reason: \"  \" }\n",
        "advisory: { until: 2027-01-15, reason: \"one\\ntwo\" }\n",
        "advisory: { until: soon, reason: why }\n",
        "advisory: { until: 2027-02-30, reason: why }\n",
        "advisory: { until: \"2027-01-15T10:00:00Z\", reason: why }\n",
        "advisory: { until: 20270115, reason: why }\n",
        "advisory: { until: 2027-01-15, reason: why }\nrisk_routing:\n  low: false\n  low: false\n",
    ] {
        assert!(matches!(advisory_in(broken), Some(Err(_))), "{broken}");
        let (resolution, _dir) = resolve_with(broken);
        assert!(
            resolution.diagnostics.iter().any(|d| matches!(
                d,
                PolicyDiagnostic::InvalidSection {
                    section: "advisory",
                    ..
                }
            )),
            "{broken}: {:?}",
            resolution.diagnostics
        );
    }
    assert_eq!(advisory_in("lint: {}\n"), None);
    let read = advisory_in("advisory: { until: 2027-01-15, reason: \" record only \" }\n");
    assert_eq!(
        read,
        Some(Ok(Advisory {
            until: NaiveDate::from_ymd_opt(2027, 1, 15).unwrap(),
            reason: "record only".to_string(),
        }))
    );
}

/// Canon's own policy and every conformance fixture policy use only
/// known keys, so the strict check breaks none of them — except the
/// case that pins the unknown-key refusal itself.
#[test]
fn canon_and_conformance_policies_carry_no_unknown_key() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut repos = vec![root.clone()];
    for case in std::fs::read_dir(root.join("conformance/cases")).unwrap() {
        let case = case.unwrap().path();
        let repo = case.join("repo");
        if case
            .file_name()
            .is_some_and(|name| name != "gate-check-unknown-policy-key")
            && repo.join(POLICY_YAML_RELATIVE_PATH).is_file()
        {
            repos.push(repo);
        }
    }
    assert!(
        repos.len() > 1,
        "conformance fixtures with a policy.yaml must be found"
    );
    for repo in repos {
        let resolution = PolicyResolution::resolve(&repo, &SchemaRegistry::load());
        assert_eq!(
            unknown_keys(&resolution),
            Vec::<&str>::new(),
            "{}",
            repo.display()
        );
    }
}
