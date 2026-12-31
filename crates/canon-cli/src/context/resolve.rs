//! Folding the schema registry and the policy into one [`ContextReport`].

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::lint::{At, Options, RULES, RuleId, Scope};
use canon_gate::{PolicyField, PolicyResolution, RiskTierRule};
use canon_model::SubjectStatus;
use canon_policy::SchemaRegistry;
use serde::Serialize;

#[cfg(doc)]
use crate::context::resolve_repo_root;
use crate::context::surface::{
    CelSurface, CommandSurface, ContextReport, FamilySurface, KindSurface, LintSurface,
    PartitionLayout, PolicyFieldSurface, PolicySurface, ReviewRequirementSurface, ReviewSurface,
    RiskTierSurface, VocabularySurface,
};
use crate::context::{CURRENT_CAPABILITY_VERSION, ContextOptions};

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
/// what the rule `review-missing` asks for.
fn summarize_review(
    policy: &PolicyResolution,
    kinds: &BTreeMap<String, KindSurface>,
) -> ReviewSurface {
    let review = policy.lint.now(RuleId::REVIEW_MISSING);
    let require_review = match &review.options {
        Options::ReviewMissing {
            scope,
            distinct_actor,
        } if review.level.blocks() => Some(ReviewRequirementSurface {
            scope: match scope {
                Scope::All => Vec::new(),
                Scope::Statuses(statuses) => status_slugs(statuses),
            },
            distinct_actor: *distinct_actor,
            block_on_findings: policy.lint.now(RuleId::OPEN_BLOCKER).level.blocks(),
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
        lint: LintSurface {
            exclude_lanes: policy.lint.settings_at(At::Now).exclude_lanes().to_vec(),
            rules: crate::lint_view::rules(&policy.lint),
            set: RULES
                .iter()
                .filter(|spec| policy.lint.is_written(spec.id))
                .map(|spec| spec.id.as_str())
                .collect(),
        },
        clean: policy.is_clean(),
        diagnostics: policy.diagnostics.iter().map(ToString::to_string).collect(),
    }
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
        SubjectStatus::Adopted => "adopted",
        SubjectStatus::Hotfixed => "hotfixed",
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

    /// [`fixture_repo`] whose lint rules were approved before every record.
    fn approved_repo(policy_yaml: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        canon_gate::selftest::write_policy_always_in_force(dir.path(), policy_yaml);
        dir
    }

    /// Invariant 3: two resolutions of the identical, unchanged repo
    /// produce byte-identical `render_json` output.
    #[test]
    fn render_json_is_byte_stable_across_repeated_resolution() {
        let dir = fixture_repo(Some(
            "trust_required:\n  p1: human\n  p2: agent\nrisk_routing:\n  needs-design-review:\n    cel: \"record.verdict == 'divergent'\"\n",
        ));
        let first = render_json(&resolve_surface(dir.path(), ContextOptions::default()));
        let second = render_json(&resolve_surface(dir.path(), ContextOptions::default()));
        assert_eq!(
            first, second,
            "canon context --json must be byte-identical across repeated runs over an unchanged repo"
        );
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

    /// A wrong rule must be named in the surface an author consults, never read as "not enforced here"; and a well-formed
    /// section names every rule it writes, so a required case is visible before writing a `.feature` file.
    #[test]
    fn a_wrong_lint_rule_is_named_and_a_valid_section_lists_its_rules() {
        let broken = fixture_repo(Some(
            "lint: { rules: { review-missing: error, case-missing: { level: error, options: { cases: [Not-A-Case] } } } }\n",
        ));
        let surface = resolve_surface(broken.path(), ContextOptions::default());
        assert!(
            !surface.policy.clean,
            "a wrong rule makes the policy unclean"
        );
        let outline = render_outline(&surface, None);
        assert!(outline.contains("Not-A-Case"), "{outline}");
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let said = json["policy"]["diagnostics"].to_string();
        assert!(
            said.contains("lint.rules.case-missing.options.cases"),
            "{said}"
        );

        let valid = approved_repo(
            "lint:\n  exclude_lanes: [process]\n  rules:\n    evidence-missing: { level: error, options: { scope: all } }\n    case-missing: { level: error, options: { cases: [failure] } }\n",
        );
        let surface = resolve_surface(valid.path(), ContextOptions::default());
        let outline = render_outline(&surface, None);
        for line in [
            "\n    exclude_lanes: process\n",
            "\n    evidence-missing: error (scope: all), from the beginning\n",
            "\n    case-missing: error (cases: [\"failure\"], scope: all), from the beginning\n",
        ] {
            assert!(outline.contains(line), "missing {line:?} in:\n{outline}");
        }
    }

    /// D4: the rules and `review.requireReview` are typed JSON (levels, booleans, arrays). The outline names the rules written.
    #[test]
    fn the_lint_rules_are_typed_json_and_the_outline_names_those_written() {
        let dir = approved_repo(
            "lint:\n  exclude_lanes: [process]\n  rules:\n    review-missing: error\n    open-blocker: error\n    evidence-missing: { level: error, options: { scope: [building, verifying] } }\n    evidence-binding: { level: warn, options: { strength: report, cases: [failure], lanes: [e2e, unit], scope: [verifying] } }\n",
        );
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        assert!(surface.policy.clean, "{:?}", surface.policy.diagnostics);
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        assert_eq!(json["capabilityVersion"], 7);
        let lint = &json["policy"]["lint"];
        assert_eq!(lint["exclude_lanes"], serde_json::json!(["process"]));
        let binding = lint["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|line| line["rule"] == "evidence-binding")
            .unwrap();
        assert_eq!(binding["level"], "warn");
        assert_eq!(
            binding["options"],
            serde_json::json!({"strength": "report", "cases": ["failure"], "lanes": ["e2e", "unit"], "scope": ["verifying"]})
        );
        assert_eq!(
            json["review"]["requireReview"],
            serde_json::json!({"scope": ["verifying", "shipped"], "distinctActor": true, "blockOnFindings": true})
        );

        let outline = render_outline(&surface, None);
        for line in [
            "    evidence-missing: error (scope: [\"building\",\"verifying\"]), from the beginning\n",
            "    open-blocker: error (scope: [\"verifying\",\"shipped\"]), default off, from the beginning\n",
            "    evidence-binding: warn (cases: [\"failure\"], lanes: [\"e2e\",\"unit\"], scope: [\"verifying\"], strength: report), default off, from the beginning\n",
            "  require_review: scope=verifying, shipped distinct_actor=true block_on_findings=true\n",
        ] {
            assert!(outline.contains(line), "missing {line:?} in:\n{outline}");
        }

        let every = fixture_repo(Some(
            "lint: { rules: { review-missing: { level: error, options: { scope: all } } } }\n",
        ));
        let surface = resolve_surface(every.path(), ContextOptions::default());
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        assert_eq!(
            json["review"]["requireReview"]["scope"],
            serde_json::json!([])
        );
        let outline = render_outline(&surface, None);
        assert!(!outline.contains("\n    evidence-missing: "), "{outline}");
    }

    /// migrate.lint.02: an old key is said with the way out, and asks for nothing.
    #[test]
    fn an_old_key_is_said_and_asks_for_no_review() {
        let dir = fixture_repo(Some("spec_coverage: { require_review: {} }\n"));
        let surface = resolve_surface(dir.path(), ContextOptions::default());
        assert!(!surface.policy.clean);
        let json: serde_json::Value = serde_json::from_str(&render_json(&surface)).unwrap();
        let said = json["policy"]["diagnostics"].to_string();
        assert!(
            said.contains("spec_coverage") && said.contains("canon migrate"),
            "{said}"
        );
        assert!(json["review"]["requireReview"].is_null(), "{json}");
    }
}
