//! Writing the surface out, as JSON or as the outline, and the selftest that holds the two together.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

#[cfg(doc)]
use crate::context::resolve::summarize_field;
use crate::context::resolve::{require_review_line, resolve_surface};
use crate::context::surface::{ContextReport, PolicyFieldSurface, ReviewsSurface};
use crate::context::ContextOptions;

/// Phase 2, JSON mode (design D5): `serde_json::to_string_pretty`, no
/// additional resolution step — matching `run_context`'s own `--json`
/// branch (ported from the donor's `run_context`). Every leaf
/// value that could plausibly fail to serialize is already normalized by
/// [`summarize_field`], so the fallback below is defensive-only.
pub fn render_json(surface: &ContextReport) -> String {
    serde_json::to_string_pretty(surface).unwrap_or_else(|e| {
        format!("{{\"error\": \"failed to serialize authoring surface: {e}\"}}")
    })
}

/// Phase 2, default mode (design D5): a compact, per-section outline — name
/// counts + name lists, then one indented summary line per entry — for
/// prompt injection, never a full schema dump (ported from the donor's
/// `context_outline`). It opens with a short header: a pointer to `canon
/// status` (this outline says what CAN be authored, never where the repo
/// stands) and, when no `spec_coverage` section is in force, the policy
/// warning, then a blank line before `capabilityVersion:`.
pub fn render_outline(surface: &ContextReport, fields: Option<&[String]>) -> String {
    let want = |name: &str| fields.is_none_or(|f| f.iter().any(|x| x == name));
    let mut out = String::new();
    let _ = writeln!(
        out,
        "status: run `canon status` for this repo's subjects, gaps and next commands"
    );
    if let Some(warning) = &surface.policy_warning {
        let _ = writeln!(out, "warning: {warning}");
    }
    let _ = writeln!(out);
    if want("capabilityVersion") {
        let _ = writeln!(out, "capabilityVersion: {}", surface.capability_version);
    }

    if want("kinds") {
        let _ = writeln!(
            out,
            "kinds ({}): {}",
            surface.kinds.len(),
            surface.kinds.keys().cloned().collect::<Vec<_>>().join(", ")
        );
        for (name, kind) in &surface.kinds {
            let _ = writeln!(
                out,
                "  {name}: schema={} fields={} partition={}",
                kind.schema_version,
                kind.envelope_fields.len(),
                kind.partition.template,
            );
        }
    }

    if want("families") {
        let _ = writeln!(out, "families ({}):", surface.families.len());
        for family in &surface.families {
            let _ = writeln!(
                out,
                "  {}: schema={} recordKinds={}",
                family.family,
                family.schema,
                family.record_kinds.join(",")
            );
        }
    }
    if want("commands") {
        let _ = writeln!(out, "commands ({}):", surface.commands.len());
        let width = surface
            .commands
            .iter()
            .map(|c| c.command.len())
            .max()
            .unwrap_or(0);
        for c in &surface.commands {
            let _ = writeln!(
                out,
                "  {:<width$}  {:<11} {}",
                c.command,
                c.effect,
                c.about.as_deref().unwrap_or("")
            );
        }
    }
    if want("enums") {
        let _ = writeln!(
            out,
            "enums ({}): {}",
            surface.enums.len(),
            surface.enums.keys().cloned().collect::<Vec<_>>().join(", ")
        );
        for (name, members) in &surface.enums {
            let _ = writeln!(out, "  {name}: {}", members.join(", "));
        }
    }

    if want("joinKeys") {
        let _ = writeln!(
            out,
            "joinKeys ({}): {}",
            surface.join_keys.len(),
            surface
                .join_keys
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
        for (key, grammar) in &surface.join_keys {
            let _ = writeln!(out, "  {key}: {grammar}");
        }
    }

    if want("policy") {
        let _ = writeln!(out, "policy:");
        write_field_map(&mut out, "trust_required", &surface.policy.trust_required);
        write_field_map(&mut out, "trust_sample", &surface.policy.trust_sample);
        let _ = writeln!(
            out,
            "  staleness: mode={} max_commits_behind={} surface_scoped={}",
            surface.policy.staleness.mode,
            render_field_compact(&surface.policy.staleness.max_commits_behind),
            render_field_compact(&surface.policy.staleness.surface_scoped),
        );
        write_field_map(&mut out, "risk_routing", &surface.policy.risk_routing);
        let _ = writeln!(out, "  risk_tiers ({}):", surface.policy.risk_tiers.len());
        for (name, tier) in &surface.policy.risk_tiers {
            let _ = writeln!(
                out,
                "    {name}: rank={} paths={} effects={} min_human_approvals={}",
                tier.rank,
                tier.paths.join(","),
                tier.effects.join(","),
                tier.min_human_approvals
            );
        }
        let _ = match &surface.policy.spec_coverage {
            Some(section) => writeln!(out, "  spec_coverage: {}", section.outline()),
            // Printed even when absent: "this repo has not opted in" is the
            // fact an author most needs before writing a `.feature` file.
            None => writeln!(
                out,
                "  spec_coverage: <absent — spec-corpus coverage is not enforced here>"
            ),
        };
        if let Some(section) = &surface.policy.evidence_binding {
            let _ = writeln!(
                out,
                "  experimental.evidence_binding: {}",
                section.outline()
            );
        }
        match &surface.policy.reviews {
            Some(ReviewsSurface::Active { max_rounds, since }) => {
                let since = since
                    .as_ref()
                    .map_or_else(String::new, |since| format!(" since={since}"));
                let _ = writeln!(out, "  reviews: max_rounds={max_rounds}{since}");
            }
            Some(ReviewsSurface::Invalid { invalid }) => {
                let _ = writeln!(out, "  reviews: <invalid: {invalid}>");
            }
            // Absent like `experimental.evidence_binding`: no line, and no round is capped.
            None => {}
        }
        let _ = writeln!(out, "  clean: {}", surface.policy.clean);
        let _ = writeln!(out, "  diagnostics ({}):", surface.policy.diagnostics.len());
        for diag in &surface.policy.diagnostics {
            let _ = writeln!(out, "    {diag}");
        }
    }

    if want("review") {
        let _ = writeln!(out, "review:");
        let _ = writeln!(
            out,
            "  findingSeverities: {}",
            surface.review.finding_severities.join(", ")
        );
        let _ = writeln!(
            out,
            "  findingDispositions: {}",
            surface.review.finding_dispositions.join(", ")
        );
        let fields: Vec<String> = surface
            .review
            .review_fields
            .iter()
            .map(|(name, required)| format!("{name}{}", if *required { "*" } else { "" }))
            .collect();
        let _ = writeln!(out, "  reviewFields: {}", fields.join(", "));
        let _ = match &surface.review.require_review {
            Some(rr) => writeln!(out, "  require_review: {}", require_review_line(&rr.scope, rr.distinct_actor, rr.block_on_findings)),
            None => writeln!(out, "  require_review: <absent — review is not required before a subject is claimed done>"),
        };
    }

    if want("vocab") {
        let _ = writeln!(out, "vocab:");
        let _ = writeln!(
            out,
            "  directives ({}): {}",
            surface.vocab.snapshot.directives.len(),
            surface
                .vocab
                .snapshot
                .directives
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
        for (tag, decl) in &surface.vocab.snapshot.directives {
            let attrs: Vec<String> = decl
                .attrs
                .iter()
                .map(|a| format!("{}{}", a.name, if a.required { "*" } else { "" }))
                .collect();
            let _ = writeln!(out, "    ::{tag}: {}", attrs.join(", "));
        }
        let _ = writeln!(
            out,
            "  enums ({}): {}",
            surface.vocab.snapshot.enums.len(),
            surface
                .vocab
                .snapshot
                .enums
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
        for (name, members) in &surface.vocab.snapshot.enums {
            let _ = writeln!(out, "    {name}: {}", members.join(", "));
        }
        let _ = writeln!(
            out,
            "  evidenceKinds ({}): {}",
            surface.vocab.snapshot.evidence_kinds.len(),
            surface.vocab.snapshot.evidence_kinds.join(", ")
        );
        let _ = writeln!(out, "  diagnostics ({}):", surface.vocab.diagnostics.len());
        for diag in &surface.vocab.diagnostics {
            let _ = writeln!(out, "    {diag}");
        }
    }

    if want("cel") {
        let _ = writeln!(out, "cel:");
        for (kind, cel) in &surface.cel {
            let _ = writeln!(out, "  {kind}:");
            let _ = writeln!(
                out,
                "    fields ({}): {}",
                cel.fields.len(),
                cel.fields.keys().cloned().collect::<Vec<_>>().join(", ")
            );
            for (field, ty) in &cel.fields {
                let _ = writeln!(out, "      {field}: {ty}");
            }
            let _ = writeln!(
                out,
                "    functions ({}): {}",
                cel.functions.len(),
                cel.functions.join(", ")
            );
        }
    }

    out
}

fn write_field_map(out: &mut String, label: &str, fields: &BTreeMap<String, PolicyFieldSurface>) {
    let _ = writeln!(out, "  {label} ({}):", fields.len());
    for (key, field) in fields {
        let _ = writeln!(out, "    {key}={}", render_field_compact(field));
    }
}

fn render_field_compact(field: &PolicyFieldSurface) -> String {
    match field {
        PolicyFieldSurface::Flat { value } => value.to_string(),
        PolicyFieldSurface::Cel { expression } => format!("cel({expression})"),
    }
}

/// canon-context's shared-contract selftest entry point (Wave-3 `canon
/// selftest` aggregator, per-crate registration — unblocks S12 7.4).
/// Resolves the authoring surface against a repo path with NO canon
/// state: `SchemaRegistry::load()` is compiled-in, and policy/vocab
/// degrade to empty (`resolve_surface`'s own "never fails on a repo with
/// no canon state" contract), so this needs no on-disk fixture and is
/// side-effect-free against the real repo. Checks the byte-stability +
/// JSON/outline agreement + cel-covers-kinds invariants S12/S13's own
/// unit tests assert.
///
/// `Ok(n)` = checks passed; `Err(_)` = one line per failure, never panics.
pub fn selftest() -> Result<usize, Vec<String>> {
    let repo = Path::new("__canon_context_selftest_no_such_repo__");
    let mut passed = 0;
    let mut failures = Vec::new();

    // 1. `--json` output is byte-identical across repeated resolution.
    let a = render_json(&resolve_surface(repo, ContextOptions::default()));
    let b = render_json(&resolve_surface(repo, ContextOptions::default()));
    if a == b {
        passed += 1;
    } else {
        failures.push(
            "render-json-byte-stable: two resolutions of the same repo produced different JSON"
                .to_string(),
        );
    }

    let surface = resolve_surface(repo, ContextOptions::default());

    // 2. Every kind/enum/join-key name in the JSON also appears in the
    //    outline (and vice-versa by construction).
    match check_json_outline_agreement(&surface) {
        Ok(()) => passed += 1,
        Err(e) => failures.push(format!("json-outline-agreement: {e}")),
    }

    // 3. The CEL section covers exactly the `kinds` set (S13 5.1/D6).
    if surface.cel.keys().collect::<Vec<_>>() == surface.kinds.keys().collect::<Vec<_>>() {
        passed += 1;
    } else {
        failures.push(
            "cel-covers-kinds: the cel section does not cover the same kind set as `kinds`"
                .to_string(),
        );
    }

    if failures.is_empty() {
        Ok(passed)
    } else {
        Err(failures)
    }
}

fn check_json_outline_agreement(surface: &ContextReport) -> Result<(), String> {
    let json: serde_json::Value =
        serde_json::from_str(&render_json(surface)).map_err(|e| e.to_string())?;
    let outline = render_outline(surface, None);
    for name in surface.kinds.keys() {
        if json["kinds"].get(name).is_none() {
            return Err(format!("JSON missing kind `{name}`"));
        }
        if !outline.contains(name.as_str()) {
            return Err(format!("outline missing kind `{name}`"));
        }
    }
    for name in surface.enums.keys() {
        if json["enums"].get(name).is_none() {
            return Err(format!("JSON missing enum `{name}`"));
        }
        if !outline.contains(name.as_str()) {
            return Err(format!("outline missing enum `{name}`"));
        }
    }
    for key in surface.join_keys.keys() {
        if json["joinKeys"].get(key).is_none() {
            return Err(format!("JSON missing join key `{key}`"));
        }
        if !outline.contains(key.as_str()) {
            return Err(format!("outline missing join key `{key}`"));
        }
    }
    Ok(())
}
