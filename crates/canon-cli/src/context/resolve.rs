//! Folding the schema registry and the policy into one [`ContextReport`].

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::{PolicyField, PolicyResolution, RiskTierRule, SpecCoverage};
use canon_model::SubjectStatus;
use canon_policy::SchemaRegistry;
use serde::Serialize;

#[cfg(doc)]
use crate::context::resolve_repo_root;
use crate::context::surface::{
    CelSurface, CommandSurface, ContextReport, EvidenceBindingSurface, FamilySurface, KindSurface,
    PartitionLayout, PolicyFieldSurface, PolicySurface, RequireAuditSurface, RequireCiRunSurface,
    RequireProofSurface, RequireReviewSurface, ReviewRequirementSurface, ReviewSurface,
    ReviewsSurface, RiskTierSurface, SpecCoverageSurface, StalenessSurface, VocabularySurface,
};
use crate::context::{ContextOptions, CURRENT_CAPABILITY_VERSION};

/// Phase 1 (design D1): resolve the project's schema registry + policy
/// exactly as `canon format`/`canon gate` do — [`SchemaRegistry::load`] +
/// [`PolicyResolution::resolve`] and NOTHING else (invariant 2) — then fold
/// the result into one [`ContextReport`] value. Never touches a corpus
/// (no `canon format` walk, no `canon gate` evidence read — invariant 1);
/// infallible, matching `run_context`'s own "parse + fold exactly as
/// `compile` does ... `fold_env` is pure/total" contract (ported from
/// the donor's `run_context`).
///
/// `repo` is used exactly as given — no ancestor walk happens HERE. The
/// nearest-`canon.yaml` discovery (design D7, task 1.4) is
/// [`resolve_repo_root`], one layer up, called by `main.rs`'s
/// `run_context` BEFORE this function ever runs; every other canon-cli
/// root argument (`canon format`'s `root`, `canon gate`'s
/// `GateCtx::from_repo`) is likewise handed an already-resolved path, not
/// a bare CLI flag.
pub fn resolve_surface(repo: &Path, opts: ContextOptions) -> ContextReport {
    // Invariant 2: the one shared registry call every command uses.
    let registry = SchemaRegistry::load();
    // Invariant 2: the one shared policy-resolution call every command
    // uses — never `canon_gate::GateContext::load` (invariant 1: that
    // additionally reads the evidence corpus, which `canon context` must
    // never do).
    let policy = PolicyResolution::resolve(repo, &registry);
    // Invariant 2 (S10 part2, design.md D3): the one shared vocabulary-
    // resolution call `canon-vocab`'s own checker uses — see module doc.
    let (vocab_snapshot, vocab_diagnostics) = canon_vocab::resolve_snapshot(repo, None);

    let kinds = collect_kinds(&registry);
    let review = summarize_review(&policy, &kinds);

    ContextReport {
        capability_version: CURRENT_CAPABILITY_VERSION,
        kinds,
        families: collect_families(),
        commands: collect_commands(opts.role),
        enums: collect_enums(&registry),
        join_keys: collect_join_keys(),
        policy: summarize_policy(&policy),
        vocab: VocabularySurface {
            snapshot: vocab_snapshot,
            diagnostics: vocab_diagnostics
                .into_iter()
                .map(|d| format!("{}: {} ({})", d.code, d.message, d.subject))
                .collect(),
        },
        review,
        cel: collect_cel(&registry),
        policy_warning: crate::status::policy_warning(&policy),
    }
}

/// `review` (issue #2): the finding vocabulary from the parsers that
/// accept it, the review kind's fields from the `kinds` projection, and
/// the resolved `require_review` settings.
fn summarize_review(
    policy: &PolicyResolution,
    kinds: &BTreeMap<String, KindSurface>,
) -> ReviewSurface {
    let require_review = match &policy.spec_coverage {
        Some(SpecCoverage::Active {
            require_review: Some(rr),
            ..
        }) => Some(ReviewRequirementSurface {
            scope: status_slugs(&rr.scope),
            distinct_actor: rr.distinct_actor,
            block_on_findings: rr.block_on_findings,
        }),
        _ => None,
    };
    ReviewSurface {
        finding_severities: crate::finding::SEVERITY_VALUES
            .iter()
            .map(std::string::ToString::to_string)
            .collect(),
        finding_dispositions: crate::finding::DISPOSITION_VALUES
            .iter()
            .map(std::string::ToString::to_string)
            .collect(),
        review_fields: kinds
            .get(canon_model::RecordKind::Review.as_str())
            .map_or_default(|k| k.envelope_fields.clone()),
        require_review,
    }
}

fn status_slugs(statuses: &[SubjectStatus]) -> Vec<String> {
    statuses
        .iter()
        .map(|s| subject_status_slug(*s).to_string())
        .collect()
}

/// The outline's one-line `require_review` summary.
pub(crate) fn require_review_line(
    scope: &[String],
    distinct_actor: bool,
    block_on_findings: bool,
) -> String {
    format!(
        "scope={} distinct_actor={distinct_actor} block_on_findings={block_on_findings}",
        scope_text(scope)
    )
}

/// An outline status list; empty reads as every scenario.
fn scope_text(scope: &[String]) -> String {
    if scope.is_empty() {
        "<every scenario>".to_string()
    } else {
        scope.join(", ")
    }
}

/// The one-line `require_audit` summary `canon context` and `canon
/// status` print.
pub fn require_audit_line(ra: &RequireAuditSurface) -> String {
    format!(
        "rate={} seed=`{}` scope={}",
        ra.rate,
        ra.seed,
        scope_text(&ra.scope)
    )
}

/// The one-line `require_ci_run` summary `canon context` and `canon status` print.
pub fn require_ci_run_line(rc: &RequireCiRunSurface) -> String {
    match rc.min_cases {
        Some(min) => format!("scope={} min_cases={min}", scope_text(&rc.scope)),
        None => format!("scope={}", scope_text(&rc.scope)),
    }
}

/// The one-line `require_proof` summary `canon context` and `canon status` print.
pub fn require_proof_line(rp: &RequireProofSurface) -> String {
    format!("scope={} mode={}", scope_text(&rp.scope), rp.mode)
}

impl SpecCoverageSurface {
    /// The outline's one-line summary.
    pub(crate) fn outline(&self) -> String {
        match self {
            SpecCoverageSurface::Active {
                require_evidence,
                scope,
                exclude_lanes,
                require_cases,
                require_review,
                require_audit,
                require_ci_run,
                require_proof,
            } => {
                let mut summary = format!(
                    "require_evidence={require_evidence} scope={}",
                    scope_text(scope)
                );
                if !exclude_lanes.is_empty() {
                    summary.push_str(&format!(" exclude_lanes={}", exclude_lanes.join(", ")));
                }
                if !require_cases.is_empty() {
                    summary.push_str(&format!(" require_cases={}", require_cases.join(", ")));
                }
                if let Some(rr) = require_review {
                    summary.push_str(&format!(
                        " require_review=({})",
                        require_review_line(&rr.scope, rr.distinct_actor, rr.block_on_findings)
                    ));
                }
                if let Some(ra) = require_audit {
                    summary.push_str(&format!(" require_audit=({})", require_audit_line(ra)));
                }
                if let Some(rc) = require_ci_run {
                    summary.push_str(&format!(" require_ci_run=({})", require_ci_run_line(rc)));
                }
                if let Some(rp) = require_proof {
                    summary.push_str(&format!(" require_proof=({})", require_proof_line(rp)));
                }
                summary
            }
            SpecCoverageSurface::Invalid { invalid } => format!("INVALID — {invalid}"),
        }
    }
}

impl EvidenceBindingSurface {
    /// The outline's one-line summary.
    pub(crate) fn outline(&self) -> String {
        match self {
            EvidenceBindingSurface::Active {
                mode,
                strength,
                case,
                lane,
                scope,
            } => {
                let mut summary = format!("mode={mode} strength={strength}");
                for (field, values) in [("case", case), ("lane", lane), ("scope", scope)] {
                    if !values.is_empty() {
                        summary.push_str(&format!(" {field}={}", values.join(", ")));
                    }
                }
                summary
            }
            EvidenceBindingSurface::Invalid { invalid } => format!("INVALID — {invalid}"),
        }
    }
}

/// `kinds` (design D3/task 2.2): walks whatever kinds `registry` actually
/// holds (`registry.kinds()`, never the closed `RecordKind::ALL` directly)
/// so a fixture registry built with fewer kinds — or a future registry with
/// more — is reflected exactly, matching the design's Non-Goals: "a kind
/// with no registered schema simply does not appear".
fn collect_kinds(registry: &SchemaRegistry) -> BTreeMap<String, KindSurface> {
    let mut kinds = BTreeMap::new();
    for kind in registry.kinds() {
        let Some(schema) = registry.get(kind) else {
            continue;
        };
        let value = schema.as_value();
        let required: std::collections::BTreeSet<&str> = value
            .get("required")
            .and_then(|r| r.as_array())
            .map_or_default(|arr| arr.iter().filter_map(|v| v.as_str()).collect());
        let envelope_fields: BTreeMap<String, bool> = value
            .get("properties")
            .and_then(|p| p.as_object())
            .map_or_default(|props| {
                props
                    .keys()
                    .map(|name| (name.clone(), required.contains(name.as_str())))
                    .collect()
            });
        let partition = PartitionLayout {
            template: kind.partition_template(),
        };
        let schema = format!("{SCHEMA_DIR}/{}.schema.json", kind.as_str());
        let premis = (kind == canon_model::RecordKind::PreservationEvent)
            .then(|| canon_model::kind_registry::build_registry().premis);
        kinds.insert(
            kind.as_str().to_string(),
            KindSurface {
                schema_version: kind.schema_version(),
                envelope_fields,
                partition,
                schema,
                premis,
            },
        );
    }
    kinds
}

/// Where canon's own JSON Schemas live, for the `schema` links.
const SCHEMA_DIR: &str = "crates/canon-model/schemas";

/// `families`: every [`canon_model::family::FamilyKind`], with the record
/// kinds that carry its name (`run`, `review` and `divergence` are both).
fn collect_families() -> Vec<FamilySurface> {
    use canon_model::family::FamilyKind;
    FamilyKind::ALL
        .iter()
        .map(|family| FamilySurface {
            family: family.as_str().to_string(),
            schema: format!("{SCHEMA_DIR}/family-{}.schema.json", family.as_str()),
            record_kinds: canon_model::RecordKind::ALL
                .iter()
                .filter(|k| k.as_str() == family.as_str())
                .map(|k| k.as_str().to_string())
                .collect(),
        })
        .collect()
}

/// `commands`: the operations of the catalog ([`crate::spec::structure`]), by their command words, so the index can never
/// name a command the parser lacks. `role` keeps only the operations that role's steps use.
fn collect_commands(role: Option<crate::role::Role>) -> Vec<CommandSurface> {
    crate::spec::structure()
        .tree()
        .operations
        .iter()
        .filter(|entry| {
            (!crate::served::served() || canon_model::server::serves(&entry.operation))
                && role.is_none_or(|role| crate::spec::roles_of(&entry.operation).contains(&role))
        })
        .map(|entry| {
            let command = crate::spec::path_of(&entry.operation);
            let example = crate::schema::example_for(&command);
            CommandSurface {
                command,
                effect: entry.effect.as_str(),
                roles: crate::spec::roles_of(&entry.operation).to_vec(),
                about: Some(entry.summary.clone()),
                example,
            }
        })
        .collect()
}

/// `enums` (design D3/task 2.3): every enum-shaped `$defs` entry across
/// every registered kind's own `schemars`-generated schema — the exact JSON
/// Schema fragments the schema registry already carries, never a hand-typed
/// domain list. `RecordKind`'s own `$defs` entry is excluded: it is already
/// the `kinds` map's own key set, and listing the same closed domain twice
/// under two names is exactly the "second list" invariant 2 rules out.
fn collect_enums(registry: &SchemaRegistry) -> BTreeMap<String, Vec<String>> {
    let mut enums: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for kind in registry.kinds() {
        let Some(schema) = registry.get(kind) else {
            continue;
        };
        let Some(defs) = schema.as_value().get("$defs").and_then(|d| d.as_object()) else {
            continue;
        };
        for (name, def) in defs {
            if name == "RecordKind" {
                continue;
            }
            let Some(members) = def.get("enum").and_then(|e| e.as_array()) else {
                continue;
            };
            let mut values: Vec<String> = members
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            values.sort();
            enums.entry(name.clone()).or_insert(values);
        }
    }
    enums
}

/// `cel` (S13 5.1/5.2/5.3, design D6): walks the SAME `registry.kinds()`
/// set `collect_kinds`/`collect_enums` do, deriving each kind's
/// [`CelSurface`] from exactly one `canon_policy::bindings_for(kind,
/// registry)` call — never a second, hand-typed field/function list.
fn collect_cel(registry: &SchemaRegistry) -> BTreeMap<String, CelSurface> {
    let mut cel = BTreeMap::new();
    for kind in registry.kinds() {
        let bindings = canon_policy::bindings_for(kind, registry);
        let fields: BTreeMap<String, String> = bindings
            .field_names()
            .into_iter()
            .map(|name| {
                let ty = bindings
                    .record_fields
                    .get(&name)
                    .expect("field_names() is derived from record_fields' own keys");
                (format!("record.{name}"), ty.to_string())
            })
            .collect();
        let functions: Vec<String> = bindings
            .callable_function_names()
            .into_iter()
            .filter_map(|name| bindings.function(&name).map(ToString::to_string))
            .collect();
        cel.insert(kind.as_str().to_string(), CelSurface { fields, functions });
    }
    cel
}

/// `joinKeys` (design D3/task 2.4): `canon_model::join_spine_doc::rows()` —
/// the exact same `GRAMMAR`/`JOINS` constants that generate the committed
/// `JOIN_SPINE.md`, never a second copy. The combined `sha` / `pr` row's key
/// carries literal backticks (markdown-table styling, `join_spine_doc.rs`'s
/// own `"sha\` / \`pr"` literal) — stripped here so the JSON key is a plain
/// string, not markdown.
fn collect_join_keys() -> BTreeMap<String, String> {
    canon_model::join_spine_doc::rows()
        .into_iter()
        .map(|row| {
            (
                row.key.replace('`', "").trim().to_string(),
                row.grammar.to_string(),
            )
        })
        .collect()
}

/// `policy` (design D3/task 2.5): `PolicyResolution`'s own fields,
/// summarized one-for-one via [`summarize_field`] — never a re-derived
/// requirement shape.
fn summarize_policy(policy: &PolicyResolution) -> PolicySurface {
    PolicySurface {
        trust_required: policy
            .trust_required
            .iter()
            .map(|(k, v)| (k.clone(), summarize_field(v)))
            .collect(),
        trust_sample: policy
            .trust_sample
            .iter()
            .map(|(k, v)| (k.clone(), summarize_field(v)))
            .collect(),
        staleness: StalenessSurface {
            mode: policy.staleness.mode.as_str().to_string(),
            max_commits_behind: summarize_field(&policy.staleness.max_commits_behind),
            surface_scoped: summarize_field(&policy.staleness.surface_scoped),
        },
        risk_routing: policy
            .risk_routing
            .iter()
            .map(|(k, v)| (k.clone(), summarize_field(v)))
            .collect(),
        risk_tiers: policy
            .risk_tiers
            .iter()
            .map(|(name, rule)| (name.clone(), summarize_risk_tier(rule)))
            .collect(),
        spec_coverage: spec_coverage_surface(policy),
        evidence_binding: policy
            .evidence_binding
            .as_ref()
            .map(|binding| match binding {
                canon_gate::EvidenceBinding::Active {
                    mode,
                    strength,
                    cases,
                    lanes,
                    scope,
                } => EvidenceBindingSurface::Active {
                    mode: match mode {
                        canon_gate::BindingMode::Off => "off",
                        canon_gate::BindingMode::Warn => "warn",
                        canon_gate::BindingMode::Require => "require",
                    },
                    strength: strength.as_str(),
                    case: cases.clone(),
                    lane: lanes.clone(),
                    scope: status_slugs(scope),
                },
                canon_gate::EvidenceBinding::Invalid { detail } => {
                    EvidenceBindingSurface::Invalid {
                        invalid: detail.clone(),
                    }
                }
            }),
        reviews: policy.reviews.as_ref().map(|reviews| match reviews {
            canon_gate::ReviewsPolicy::Active(cap) => ReviewsSurface::Active {
                max_rounds: cap.max_rounds,
                since: cap
                    .since
                    .map(|since| since.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)),
            },
            canon_gate::ReviewsPolicy::Invalid { detail } => ReviewsSurface::Invalid {
                invalid: detail.clone(),
            },
        }),
        clean: policy.is_clean(),
        diagnostics: policy.diagnostics.iter().map(ToString::to_string).collect(),
    }
}

/// `policy.spec_coverage`'s surface: the shape `canon context` and
/// `canon status` both print, keyed like `policy.yaml`.
pub fn spec_coverage_surface(policy: &PolicyResolution) -> Option<SpecCoverageSurface> {
    policy.spec_coverage.as_ref().map(|sc| match sc {
        SpecCoverage::Active {
            require_evidence,
            scope,
            exclude_lanes,
            require_cases,
            require_review,
            require_audit,
            require_ci_run,
            require_proof,
            ..
        } => SpecCoverageSurface::Active {
            require_evidence: *require_evidence,
            scope: status_slugs(scope),
            exclude_lanes: exclude_lanes.clone(),
            require_cases: require_cases.clone(),
            require_review: require_review.as_ref().map(|rr| RequireReviewSurface {
                scope: status_slugs(&rr.scope),
                distinct_actor: rr.distinct_actor,
                block_on_findings: rr.block_on_findings,
            }),
            require_audit: require_audit.as_ref().map(|ra| RequireAuditSurface {
                rate: serde_json::Number::from_f64(ra.rate.get())
                    .expect("a resolved audit rate is finite"),
                seed: ra.seed.clone(),
                scope: status_slugs(&ra.scope),
            }),
            require_ci_run: require_ci_run.as_ref().map(|rc| RequireCiRunSurface {
                scope: status_slugs(&rc.scope),
                min_cases: rc.min_cases,
            }),
            require_proof: require_proof.as_ref().map(|rp| {
                Box::new(RequireProofSurface {
                    scope: status_slugs(&rp.scope),
                    mode: rp.mode.as_str(),
                })
            }),
        },
        SpecCoverage::Invalid { detail } => SpecCoverageSurface::Invalid {
            invalid: detail.clone(),
        },
    })
}

fn summarize_risk_tier(rule: &RiskTierRule) -> RiskTierSurface {
    RiskTierSurface {
        rank: rule.rank,
        paths: rule.paths.clone(),
        effects: rule.effects.clone(),
        min_human_approvals: rule.min_human_approvals,
    }
}

/// A [`SubjectStatus`]'s wire spelling — the same vocabulary
/// `canon subjects move` and `canon query --status` accept, so the
/// surface prints values an operator can paste straight back into
/// `policy.yaml`.
fn subject_status_slug(status: SubjectStatus) -> &'static str {
    match status {
        SubjectStatus::Proposed => "proposed",
        SubjectStatus::Specced => "specced",
        SubjectStatus::Building => "building",
        SubjectStatus::Verifying => "verifying",
        SubjectStatus::Shipped => "shipped",
        SubjectStatus::Retired => "retired",
    }
}

/// One `PolicyField<T>` → its authoring-surface shape. `Flat`'s value is
/// serialized as-is; a serialization failure (only reachable for a
/// malformed `trust_sample` fraction — a YAML `.nan`/`.inf` literal, which
/// `serde_json` refuses to represent) degrades to `Null` rather than
/// failing the whole surface, mirroring `authoring_surface`'s own
/// "infallible for these concrete shapes; a defensive ... fallback keeps
/// the surface total" discipline (ported from the donor's
/// `authoring_surface`).
pub(crate) fn summarize_field<T: Serialize>(field: &PolicyField<T>) -> PolicyFieldSurface {
    match field {
        PolicyField::Flat(value) => PolicyFieldSurface::Flat {
            value: serde_json::to_value(value).unwrap_or(serde_json::Value::Null),
        },
        PolicyField::Cel(compiled) => PolicyFieldSurface::Cel {
            expression: compiled.source().to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::outline::{render_json, render_outline};

    fn fixture_repo(policy_yaml: Option<&str>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        if let Some(yaml) = policy_yaml {
            std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
            std::fs::write(dir.path().join(".canon/policy.yaml"), yaml).unwrap();
        }
        dir
    }

    /// Invariant 3: two resolutions of the identical, unchanged repo
    /// produce byte-identical `render_json` output.
    #[test]
    fn render_json_is_byte_stable_across_repeated_resolution() {
        let dir = fixture_repo(Some("trust_required:\n  p1: human\n  p2: agent\nrisk_routing:\n  needs-design-review:\n    cel: \"record.verdict == 'divergent'\"\n"));
        let first = render_json(&resolve_surface(dir.path(), ContextOptions::default()));
        let second = render_json(&resolve_surface(dir.path(), ContextOptions::default()));
        assert_eq!(first, second, "canon context --json must be byte-identical across repeated runs over an unchanged repo");
    }

    /// Invariant 1: `resolve_surface` never touches a corpus at all — a
    /// repo with no `.canon/policy.yaml`, no ledger, and no `canon.yaml`
    /// still resolves a full surface (every kind, every enum, every join
    /// key), only `policy` degrading to documented defaults + a `Missing`
    /// diagnostic.
    #[test]
    fn resolve_surface_never_fails_on_a_repo_with_no_canon_state_at_all() {
        let dir = fixture_repo(None);
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        assert_eq!(
            surface.kinds.len(),
            canon_model::envelope::RecordKind::ALL.len(),
            "every registered kind must still appear"
        );
        assert!(
            !surface.enums.is_empty(),
            "enum domains must still be populated with no corpus present"
        );
        assert!(
            !surface.join_keys.is_empty(),
            "join-spine keys must still be populated with no corpus present"
        );
        assert!(
            !surface.policy.clean,
            "a missing policy.yaml is recorded as a diagnostic, never a panic/failure"
        );
        assert!(!surface.policy.diagnostics.is_empty());
    }

    /// Design D5: `--json` and the outline render from the identical
    /// resolved value — every kind/enum/join-key name in the JSON output
    /// must also appear (by name) in the outline.
    #[test]
    fn json_and_outline_agree_on_every_kind_enum_and_join_key_name() {
        let dir = fixture_repo(Some("trust_sample:\n  p1: 0.2\n"));
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let outline = render_outline(&surface, None);

        for name in surface.kinds.keys() {
            assert!(
                json["kinds"].get(name).is_some(),
                "JSON missing kind `{name}`"
            );
            assert!(
                outline.contains(name.as_str()),
                "outline missing kind `{name}`"
            );
        }
        for name in surface.enums.keys() {
            assert!(
                json["enums"].get(name).is_some(),
                "JSON missing enum `{name}`"
            );
            assert!(
                outline.contains(name.as_str()),
                "outline missing enum `{name}`"
            );
        }
        for key in surface.join_keys.keys() {
            assert!(
                json["joinKeys"].get(key).is_some(),
                "JSON missing join key `{key}`"
            );
            assert!(
                outline.contains(key.as_str()),
                "outline missing join key `{key}`"
            );
        }
    }

    /// Invariant 2, verified at the canon-cli boundary: `resolve_surface`'s
    /// `kinds`/`enums` are byte-identical to a FRESH, independent
    /// introspection of `SchemaRegistry::load()` done here in the test —
    /// proving `resolve_surface` derives everything from that one call
    /// rather than hand-maintaining a second copy. (`resolve_surface`'s own
    /// signature — `(repo, opts)`, no injectable registry — is itself part
    /// of invariant 2: there is no seam through which a caller could hand
    /// it a different registry than `SchemaRegistry::load()` produces.)
    #[test]
    fn kinds_and_enums_match_a_fresh_independent_schema_registry_walk() {
        let dir = fixture_repo(None);
        let surface = resolve_surface(dir.path(), ContextOptions::default());

        let registry = SchemaRegistry::load();
        let expected_kinds = collect_kinds(&registry);
        let expected_enums = collect_enums(&registry);

        assert_eq!(
            surface.kinds.keys().collect::<Vec<_>>(),
            expected_kinds.keys().collect::<Vec<_>>()
        );
        for (name, kind) in &surface.kinds {
            let expected = &expected_kinds[name];
            assert_eq!(
                kind.envelope_fields, expected.envelope_fields,
                "kind `{name}` fields diverged from a fresh registry walk"
            );
            assert_eq!(kind.partition.template, expected.partition.template);
        }
        assert_eq!(
            surface.enums, expected_enums,
            "enums must be byte-identical to a fresh SchemaRegistry::load() walk"
        );
        assert!(
            surface.enums.len() >= 2,
            "fixture expectation: at least two enum domains registered"
        );
        assert!(
            surface.kinds.len() >= 2,
            "fixture expectation: at least two kinds registered"
        );
    }

    /// S13 5.3 (design D6): `resolve_surface`'s `cel[kind]` is
    /// byte-identical to a FRESH, independent `canon_policy::bindings_for`
    /// call over the same repo's `SchemaRegistry::load()` — proving
    /// `canon context`'s CEL section can never diverge from what
    /// `canon-policy`'s own write-time validator checks a `policy.yaml`
    /// CEL expression against (invariant 2, extended to the CEL surface;
    /// mirrors `kinds_and_enums_match_a_fresh_independent_schema_registry_walk`).
    #[test]
    fn cel_surface_matches_a_fresh_independent_bindings_for_walk() {
        let dir = fixture_repo(None);
        let surface = resolve_surface(dir.path(), ContextOptions::default());

        let registry = SchemaRegistry::load();
        assert_eq!(
            surface.cel.keys().collect::<Vec<_>>(),
            surface.kinds.keys().collect::<Vec<_>>(),
            "cel must cover the SAME kind set as `kinds`"
        );
        for kind in registry.kinds() {
            let expected = canon_policy::bindings_for(kind, &registry);
            let actual = &surface.cel[kind.as_str()];

            let expected_fields: BTreeMap<String, String> = expected
                .field_names()
                .into_iter()
                .map(|name| {
                    let ty = expected.record_fields.get(&name).unwrap();
                    (format!("record.{name}"), ty.to_string())
                })
                .collect();
            assert_eq!(
                actual.fields,
                expected_fields,
                "cel fields for kind `{}` diverged from a fresh bindings_for walk",
                kind.as_str()
            );

            let expected_functions: Vec<String> = expected
                .callable_function_names()
                .into_iter()
                .filter_map(|name| expected.function(&name).map(ToString::to_string))
                .collect();
            assert_eq!(
                actual.functions,
                expected_functions,
                "cel functions for kind `{}` diverged from a fresh bindings_for walk",
                kind.as_str()
            );
        }
        assert!(
            !surface.cel.is_empty(),
            "fixture expectation: at least one kind's cel surface resolved"
        );
    }

    /// Design D5, extended to the CEL section: `--json` and the outline
    /// render from the identical resolved value — every cel kind/field/
    /// function name in the JSON output must also appear in the outline.
    #[test]
    fn json_and_outline_agree_on_the_cel_section() {
        let dir = fixture_repo(None);
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let outline = render_outline(&surface, None);

        assert!(
            !surface.cel.is_empty(),
            "fixture expectation: at least one kind's cel surface resolved"
        );
        for (kind, cel) in &surface.cel {
            assert!(
                json["cel"].get(kind).is_some(),
                "JSON missing cel section for kind `{kind}`"
            );
            assert!(
                outline.contains(kind.as_str()),
                "outline missing cel kind `{kind}`"
            );
            for (field, ty) in &cel.fields {
                assert!(
                    json["cel"][kind]["fields"][field] == *ty,
                    "JSON cel field `{field}` for kind `{kind}` missing or wrong type"
                );
                assert!(
                    outline.contains(field.as_str()),
                    "outline missing cel field `{field}` for kind `{kind}`"
                );
            }
            for function in &cel.functions {
                assert!(
                    json["cel"][kind]["functions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v == function),
                    "JSON cel functions for kind `{kind}` missing `{function}`"
                );
                assert!(
                    outline.contains(function.as_str()),
                    "outline missing cel function `{function}` for kind `{kind}`"
                );
            }
        }
    }

    #[test]
    fn flat_and_cel_policy_fields_render_distinctly() {
        let dir = fixture_repo(Some(
            "trust_required:\n  p1: human\n  p2:\n    cel: \"record.verdict == 'divergent' ? 'human' : 'agent'\"\n",
        ));
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        match &surface.policy.trust_required["p1"] {
            PolicyFieldSurface::Flat { value } => assert_eq!(value, "human"),
            other @ PolicyFieldSurface::Cel { .. } => {
                panic!("expected a flat value, got {other:?}")
            }
        }
        match &surface.policy.trust_required["p2"] {
            PolicyFieldSurface::Cel { expression } => assert_eq!(
                expression,
                "record.verdict == 'divergent' ? 'human' : 'agent'"
            ),
            other @ PolicyFieldSurface::Flat { .. } => {
                panic!("expected a cel expression, got {other:?}")
            }
        }
    }

    /// A minimal, self-contained vocabulary plugin tree scoped to one
    /// directive + one enum — S10 part2's OWN fixture, independent of this
    /// repo's real checked-in `.canon/vocab/canon.core/`, so this test suite
    /// never depends on that content changing (mirrors `canon-vocab`'s own
    /// `canon_core_selftest.rs` "seed a tempdir" pattern, just smaller).
    fn seed_vocab(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".canon/vocab/canon.core/directives")).unwrap();
        std::fs::write(
            dir.join(".canon/vocab/canon.core/plugin.yaml"),
            "id: canon.core\nversion: \"0.1.0\"\nkind: core\nexports:\n  directives: directives/\n  enums: enums.yaml\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".canon/vocab/canon.core/directives/task.yaml"),
            "directives:\n  - name: task\n    attrs:\n      - name: desc\n        type: string\n        required: true\n      - name: status\n        type: { domain: task-status }\n        required: true\n      - name: evidence\n        type: evidence\n        required: true\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".canon/vocab/canon.core/enums.yaml"),
            "enums:\n  task-status:\n    - open\n    - done\n",
        )
        .unwrap();
    }

    /// Design.md D3, S10 part2 task 6.1: `resolve_surface`'s `vocab.snapshot`
    /// is byte-identical to a FRESH, independent `canon_vocab::resolve_snapshot`
    /// call over the same repo — proving `canon context` never computes its
    /// own partial vocabulary view (invariant 2, extended).
    #[test]
    fn vocab_surface_matches_a_fresh_independent_resolve_snapshot_call() {
        let dir = fixture_repo(Some("trust_required:\n  test-run: agent\n"));
        seed_vocab(dir.path());

        let surface = resolve_surface(dir.path(), ContextOptions::default());
        let (expected_snapshot, expected_diags) = canon_vocab::resolve_snapshot(dir.path(), None);

        assert_eq!(
            surface.vocab.snapshot.directives.keys().collect::<Vec<_>>(),
            expected_snapshot.directives.keys().collect::<Vec<_>>()
        );
        assert!(
            surface.vocab.snapshot.directives.contains_key("task"),
            "the seeded `task` directive must appear"
        );
        assert_eq!(
            surface.vocab.snapshot.enums, expected_snapshot.enums,
            "vocab enums must be byte-identical to a fresh resolve_snapshot walk"
        );
        assert_eq!(
            surface.vocab.snapshot.evidence_kinds,
            expected_snapshot.evidence_kinds
        );
        assert_eq!(
            surface.vocab.snapshot.evidence_kinds,
            vec!["test-run".to_string()]
        );
        assert_eq!(surface.vocab.diagnostics.len(), expected_diags.len());
    }

    /// Invariant 3, extended: two resolutions of the identical repo — now
    /// including a seeded vocabulary — still produce byte-identical
    /// `render_json` output.
    #[test]
    fn render_json_is_byte_stable_with_a_vocabulary_present() {
        let dir = fixture_repo(Some("trust_required:\n  test-run: agent\n"));
        seed_vocab(dir.path());
        let first = render_json(&resolve_surface(dir.path(), ContextOptions::default()));
        let second = render_json(&resolve_surface(dir.path(), ContextOptions::default()));
        assert_eq!(
            first, second,
            "canon context --json must stay byte-identical with a vocabulary present"
        );
    }

    /// Design D5: the vocab section's directive tags, enum names, and
    /// evidence kinds all appear in both JSON and outline renders of the
    /// SAME resolved surface.
    #[test]
    fn json_and_outline_agree_on_the_vocab_section() {
        let dir = fixture_repo(Some("trust_required:\n  test-run: agent\n"));
        seed_vocab(dir.path());
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let outline = render_outline(&surface, None);

        for tag in surface.vocab.snapshot.directives.keys() {
            assert!(
                json["vocab"]["snapshot"]["directives"].get(tag).is_some(),
                "JSON missing vocab directive `{tag}`"
            );
            assert!(
                outline.contains(&format!("::{tag}")),
                "outline missing vocab directive `::{tag}`"
            );
        }
        for name in surface.vocab.snapshot.enums.keys() {
            assert!(
                json["vocab"]["snapshot"]["enums"].get(name).is_some(),
                "JSON missing vocab enum `{name}`"
            );
            assert!(
                outline.contains(name.as_str()),
                "outline missing vocab enum `{name}`"
            );
        }
        for kind in &surface.vocab.snapshot.evidence_kinds {
            assert!(
                outline.contains(kind.as_str()),
                "outline missing evidence kind `{kind}`"
            );
        }
    }

    /// Invariant 1, extended: a repo with NO `.canon/vocab/` directory at
    /// all still resolves a full surface — `vocab.snapshot` degrades to the
    /// empty-but-valid snapshot `canon_vocab::resolve_snapshot` itself
    /// documents for a missing vocab dir, never a panic.
    #[test]
    fn resolve_surface_never_fails_with_no_vocab_directory_at_all() {
        let dir = fixture_repo(None);
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        assert!(surface.vocab.snapshot.directives.is_empty());
        assert!(surface.vocab.snapshot.evidence_kinds.is_empty());
    }
    #[test]
    fn risk_tiers_are_projected_to_json_and_outline() {
        let dir = fixture_repo(Some(
            "risk_tiers:\n  high:\n    rank: 3\n    paths: [\"src/auth/**\"]\n    effects: [secret-access]\n    min_human_approvals: 1\n",
        ));
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        assert_eq!(json["policy"]["risk_tiers"]["high"]["rank"], 3);
        assert_eq!(
            json["policy"]["risk_tiers"]["high"]["paths"][0],
            "src/auth/**"
        );
        assert_eq!(
            json["policy"]["risk_tiers"]["high"]["effects"][0],
            "secret-access"
        );
        assert_eq!(
            json["policy"]["risk_tiers"]["high"]["min_human_approvals"],
            1
        );
        let outline = render_outline(&surface, None);
        assert!(outline.contains("risk_tiers (1):"));
        assert!(outline.contains("high: rank=3"));

        let absent = fixture_repo(None);
        let absent_surface = resolve_surface(absent.path(), ContextOptions::default());
        let absent_json: serde_json::Value =
            serde_json::from_str(&render_json(&absent_surface)).unwrap();
        assert_eq!(absent_json["policy"]["risk_tiers"], serde_json::json!({}));
        assert!(render_outline(&absent_surface, None).contains("risk_tiers (0):"));
    }

    /// A broken `spec_coverage` section must read as INVALID in the
    /// surface an author consults, never as the "not enforced here"
    /// absent state — and a well-formed one names every cut it applies,
    /// so `require_cases` is visible before writing a `.feature` file.
    #[test]
    fn a_malformed_spec_coverage_surfaces_as_invalid_and_a_valid_one_names_its_cases() {
        let broken = fixture_repo(Some(
            "spec_coverage:\n  require_evidence: true\n  require_cases: [Not-A-Case]\n",
        ));
        let surface = resolve_surface(broken.path(), ContextOptions::default());
        let section = surface
            .policy
            .spec_coverage
            .as_ref()
            .expect("a present section is never reported absent");
        assert!(
            matches!(section, SpecCoverageSurface::Invalid { invalid } if invalid.contains("Not-A-Case")),
            "{section:?}"
        );
        assert!(
            !surface.policy.clean,
            "a poisoned section makes the policy unclean"
        );
        assert!(render_outline(&surface, None).contains("spec_coverage: INVALID — "));
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let invalid = json["policy"]["spec_coverage"]
            .as_object()
            .expect("an invalid section is an object");
        assert_eq!(invalid.keys().collect::<Vec<_>>(), ["invalid"]);
        assert!(invalid["invalid"].as_str().unwrap().contains("Not-A-Case"));
        assert!(
            json["review"]["requireReview"].is_null(),
            "an invalid spec_coverage requires no review"
        );

        let valid = fixture_repo(Some("spec_coverage:\n  require_evidence: true\n  exclude_lanes: [process]\n  require_cases: [failure]\n"));
        let surface = resolve_surface(valid.path(), ContextOptions::default());
        assert!(render_outline(&surface, None).contains("\n  spec_coverage: require_evidence=true scope=<every scenario> exclude_lanes=process require_cases=failure\n"));
    }

    /// D4: `spec_coverage`, `evidence_binding`, and `review.requireReview`
    /// are typed JSON objects (booleans, arrays), keyed like their
    /// surrounding section, while the outline lines stay the 0.12 ones.
    #[test]
    fn policy_sections_are_typed_json_and_the_outline_is_unchanged() {
        let dir = fixture_repo(Some(
            "spec_coverage:\n  require_evidence: true\n  scope: [building, verifying]\n  exclude_lanes: [process]\n  require_cases: [failure]\n  require_review:\n    distinct_actor: true\n    block_on_findings: true\nexperimental:\n  evidence_binding:\n    mode: warn\n    strength: report\n    case: [failure]\n    lane: [e2e, unit]\n    scope: [verifying]\n",
        ));
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        assert!(surface.policy.clean, "{:?}", surface.policy.diagnostics);
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        assert_eq!(json["capabilityVersion"], 6);
        assert_eq!(
            json["policy"]["spec_coverage"],
            serde_json::json!({
                "require_evidence": true,
                "scope": ["building", "verifying"],
                "exclude_lanes": ["process"],
                "require_cases": ["failure"],
                "require_review": {"scope": ["verifying", "shipped"], "distinct_actor": true, "block_on_findings": true},
            })
        );
        assert_eq!(
            json["policy"]["evidence_binding"],
            serde_json::json!({"mode": "warn", "strength": "report", "case": ["failure"], "lane": ["e2e", "unit"], "scope": ["verifying"]})
        );
        assert_eq!(
            json["review"]["requireReview"],
            serde_json::json!({"scope": ["verifying", "shipped"], "distinctActor": true, "blockOnFindings": true})
        );

        let outline = render_outline(&surface, None);
        for line in [
            "  spec_coverage: require_evidence=true scope=building, verifying exclude_lanes=process require_cases=failure require_review=(scope=verifying, shipped distinct_actor=true block_on_findings=true)\n",
            "  experimental.evidence_binding: mode=warn strength=report case=failure lane=e2e, unit scope=verifying\n",
            "  require_review: scope=verifying, shipped distinct_actor=true block_on_findings=true\n",
        ] {
            assert!(outline.contains(line), "missing {line:?} in:\n{outline}");
        }

        let defaults = fixture_repo(Some("spec_coverage:\n  require_evidence: false\n  require_review:\n    scope: []\nexperimental:\n  evidence_binding: {}\n"));
        let surface = resolve_surface(defaults.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        assert_eq!(
            json["policy"]["spec_coverage"],
            serde_json::json!({
                "require_evidence": false,
                "scope": [],
                "exclude_lanes": [],
                "require_cases": [],
                "require_review": {"scope": [], "distinct_actor": true, "block_on_findings": true},
            })
        );
        assert_eq!(
            json["policy"]["evidence_binding"],
            serde_json::json!({"mode": "off", "strength": "artifact", "case": [], "lane": [], "scope": []})
        );
        let outline = render_outline(&surface, None);
        assert!(outline.contains("\n  spec_coverage: require_evidence=false scope=<every scenario> require_review=(scope=<every scenario> distinct_actor=true block_on_findings=true)\n"), "{outline}");
        assert!(
            outline.contains("\n  experimental.evidence_binding: mode=off strength=artifact\n"),
            "{outline}"
        );
    }

    #[test]
    fn an_invalid_evidence_binding_is_an_invalid_object_and_absent_sections_stay_null_or_omitted() {
        let dir = fixture_repo(Some(
            "experimental:\n  evidence_binding:\n    mode: strict\n",
        ));
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let invalid = json["policy"]["evidence_binding"]["invalid"]
            .as_str()
            .expect("an invalid section is {\"invalid\": ...}");
        assert!(invalid.contains("`strict`"), "{invalid}");
        assert_eq!(
            json["policy"]["evidence_binding"]
                .as_object()
                .unwrap()
                .len(),
            1
        );
        assert!(render_outline(&surface, None).contains(&format!(
            "\n  experimental.evidence_binding: INVALID — {invalid}\n"
        )));
        assert!(json["policy"]["spec_coverage"].is_null());

        let absent = fixture_repo(Some("trust_required:\n  p1: human\n"));
        let json: serde_json::Value = serde_json::from_str(&render_json(&resolve_surface(
            absent.path(),
            ContextOptions::default(),
        )))
        .unwrap();
        assert!(json["policy"]["spec_coverage"].is_null());
        assert!(
            json["policy"].get("evidence_binding").is_none(),
            "an absent evidence_binding is omitted"
        );
        assert!(json["review"]["requireReview"].is_null());
    }
}
