//! Exception-status (`adopted`, `hotfixed`) and surface-review checks.
//!
//! - [`hotfix_pir_violations`]: emits a blocking violation (`hotfix-pir-overdue`) scoped strictly to
//!   the overdue subject when `hotfix.pir_due_at < ctx.now`.
//! - [`compute_surface_meaning_digest`]: deterministic sha256 digest over the covered subjects'
//!   scenario and brief meaning (independent of git commit count).
//! - [`surface_review_stale_violations`]: warns (or fails if configured `error`) via
//!   `surface-review-stale` when a surface's meaning digest changed or a path in its `code_scopes`
//!   changed since the review's pinned commit. Never uses `max_commits_behind`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::files::lint::Level;
use canon_model::path_glob::{Anchor, Glob};
use canon_model::{Review, SubjectId, SubjectStatus};
use canon_store::git::GitCall;
use sha2::{Digest, Sha256};

use crate::context::GateContext;
use crate::failure_class::{FailureClass, Violation};
use crate::lint::RuleId;
use crate::policy::subject_status_name;
use crate::spec_coverage::{latest_subjects, subject_change_ids, subject_scenarios};

/// Deterministic meaning digest (`sha256:<64 hex>`) for a set of subjects on a surface.
///
/// Covers:
/// 1. Every scenario currently owned by any subject in `subjects`, sorted by `(subject_id, project_id, scenario_id)`,
///    using its `scenario_digest` (or `source_digest`), title, and sorted tags.
/// 2. Every adopted change's brief file (`.canon/changes/<change>/brief.md`), sorted by `change_id`,
///    with approval metadata lines stripped so recording an approval does not alter meaning.
///
/// Deliberately excludes git commit count, timestamps, and unrelated files.
pub fn compute_surface_meaning_digest(
    ctx: &GateContext,
    repo: &Path,
    subjects: &[SubjectId],
) -> String {
    let mut sorted_subjects: Vec<&SubjectId> = subjects.iter().collect();
    sorted_subjects.sort();
    sorted_subjects.dedup();

    let mut hasher = Sha256::new();
    hasher.update(b"surface-meaning-v1\n");

    let latest = latest_subjects(ctx);
    let mut change_ids = BTreeSet::new();

    for subject_id in &sorted_subjects {
        hasher.update(b"subject:");
        hasher.update(subject_id.as_str().as_bytes());
        hasher.update(b"\n");

        let mut owned = subject_scenarios(ctx, subject_id);
        owned.sort_by(|a, b| {
            a.project_id
                .cmp(&b.project_id)
                .then_with(|| a.scenario_id.cmp(&b.scenario_id))
        });
        for scenario in owned {
            hasher.update(b"scenario:");
            hasher.update(scenario.project_id.as_str().as_bytes());
            hasher.update(b":");
            hasher.update(scenario.scenario_id.as_str().as_bytes());
            hasher.update(b":");
            let digest = scenario
                .scenario_digest
                .as_ref()
                .unwrap_or(&scenario.source_digest);
            hasher.update(digest.as_str().as_bytes());
            hasher.update(b":");
            hasher.update(scenario.title.as_bytes());
            if let Some(lane) = &scenario.lane {
                hasher.update(b":lane=");
                hasher.update(lane.as_bytes());
            }
            if let Some(case) = &scenario.case {
                hasher.update(b":case=");
                hasher.update(case.as_bytes());
            }
            if let Some(proof) = &scenario.proof {
                hasher.update(b":proof=");
                hasher.update(proof.as_str().as_bytes());
            }
            hasher.update(b"\n");
        }

        if let Some(subject) = latest.iter().find(|s| &s.subject_id == *subject_id) {
            for change_id in subject_change_ids(ctx, subject) {
                change_ids.insert(change_id);
            }
        }
    }

    for change_id in change_ids {
        let brief_path = repo
            .join(".canon")
            .join("changes")
            .join(change_id.as_str())
            .join("brief.md");
        if let Ok(raw) = canon_store::eio::read_to_string(&brief_path) {
            let normalized = normalize_brief_for_meaning(&raw);
            hasher.update(b"brief:");
            hasher.update(change_id.as_str().as_bytes());
            hasher.update(b":");
            hasher.update(normalized.as_bytes());
            hasher.update(b"\n");
        }
    }

    let bytes = hasher.finalize();
    let mut hex = String::with_capacity(7 + 64);
    hex.push_str("sha256:");
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// `sha256:<hex>` of the whole brief `raw` but the lines an approval writes into it.
pub fn brief_text_digest(raw: &str) -> String {
    canon_model::approval::sha256_digest(normalize_brief_for_meaning(raw))
}

fn normalize_brief_for_meaning(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("Approved:") || trimmed.starts_with("Delegated:") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Latest recorded [`Review`] per surface name among reviews carrying `surface: Some(...)`.
pub fn latest_surface_reviews(ctx: &GateContext) -> BTreeMap<String, &Review> {
    let mut latest: BTreeMap<String, &Review> = BTreeMap::new();
    for review in &ctx.reviews {
        let Some(sr) = review.surface.as_ref() else {
            continue;
        };
        let replace = match latest.get(&sr.surface) {
            None => true,
            Some(prev) => {
                (
                    review.envelope.at,
                    review.envelope.digest.as_deref().unwrap_or(""),
                ) >= (
                    prev.envelope.at,
                    prev.envelope.digest.as_deref().unwrap_or(""),
                )
            }
        };
        if replace {
            latest.insert(sr.surface.clone(), review);
        }
    }
    latest
}

/// Returns whether `review`'s `code_scopes` had any modified path between `review.pin` and the current code commit (`CANON_CODE_COMMIT`, or `HEAD` locally).
pub fn surface_code_scope_changed(repo: &Path, review: &Review) -> bool {
    let Some(sr) = review.surface.as_ref() else {
        return false;
    };
    if sr.code_scopes.is_empty() || review.pin.trim().is_empty() {
        return false;
    }
    let head = canon_store::code_commit::head();
    let range = format!("{}...{head}", review.pin);
    let Ok(output) = GitCall::new(repo)
        .args(["diff", "--name-only", &range, "--"])
        .run()
    else {
        return false;
    };
    let globs: Vec<Glob> = sr
        .code_scopes
        .iter()
        .map(|p| Glob::new(p, Anchor::Anywhere))
        .collect();
    output.stdout_trimmed().lines().any(|line| {
        let path = line.trim();
        !path.is_empty() && globs.iter().any(|g| g.matches(path))
    })
}

/// Checks whether a current, passing (`verdict == pass`, `fidelity == shown`) surface review covers `subject_id`.
pub fn qualifying_surface_review<'a>(
    ctx: &'a GateContext,
    repo: &Path,
    subject_id: &SubjectId,
) -> Option<&'a Review> {
    latest_surface_reviews(ctx).into_values().find(|review| {
        let Some(sr) = review.surface.as_ref() else {
            return false;
        };
        if !sr.passes_for(subject_id) {
            return false;
        }
        let current_digest = compute_surface_meaning_digest(ctx, repo, &sr.subjects);
        current_digest == sr.meaning_digest && !surface_code_scope_changed(repo, review)
    })
}

/// Violations for `hotfixed` subjects whose PIR deadline (`pir_due_at`) has elapsed.
///
/// Each violation is always blocking (`error`) and scoped strictly to the overdue `subject_id`
/// so unrelated PRs are never blocked.
pub fn hotfix_pir_violations(ctx: &GateContext) -> Vec<Violation> {
    let mut violations = Vec::new();
    for subject in latest_subjects(ctx) {
        if subject.status != SubjectStatus::Hotfixed {
            continue;
        }
        let Some(hotfix) = subject.hotfix.as_ref() else {
            violations.push(
                Violation::new(
                    FailureClass::MalformedEvidence,
                    subject.subject_id.as_str(),
                    format!(
                        "subject `{}` is in `hotfixed` status without hotfix PIR metadata",
                        subject.subject_id.as_str()
                    ),
                )
                .with_reason("hotfix-pir-overdue"),
            );
            continue;
        };
        if hotfix.pir_due_at < ctx.now {
            let prior = subject_status_name(hotfix.prior_status);
            violations.push(
                Violation::new(
                    FailureClass::UnreviewedPromotion,
                    subject.subject_id.as_str(),
                    format!(
                        "hotfix PIR for `{}` is overdue (due {}, now {}); complete PIR review and evidence and restore `{prior}` with `canon subjects move {} --to {prior}`",
                        subject.subject_id.as_str(),
                        hotfix.pir_due_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                        ctx.now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                        subject.subject_id.as_str(),
                    ),
                )
                .with_reason("hotfix-pir-overdue"),
            );
        }
    }
    violations
}

/// Meaning-based staleness violations for recorded surface reviews (`surface-review-stale`).
///
/// A surface review becomes stale only when:
/// - its covered subjects' scenario/brief meaning digest changed, OR
/// - a file matching its recorded `code_scopes` changed since its pinned commit.
///
/// Commit count (`max_commits_behind`) is never consulted.
pub fn surface_review_stale_violations(repo: &Path, ctx: &GateContext) -> Vec<Violation> {
    let level = ctx.policy.lint.now(RuleId::SURFACE_REVIEW_STALE).level;
    if level == Level::Off {
        return Vec::new();
    }
    let mut violations = Vec::new();
    for (surface, review) in latest_surface_reviews(ctx) {
        let Some(sr) = review.surface.as_ref() else {
            continue;
        };
        let current_digest = compute_surface_meaning_digest(ctx, repo, &sr.subjects);
        let meaning_changed = current_digest != sr.meaning_digest;
        let scope_changed = surface_code_scope_changed(repo, review);
        if !meaning_changed && !scope_changed {
            continue;
        }
        let reason_detail = match (meaning_changed, scope_changed) {
            (true, true) => "covered scenarios/briefs and surface code_scopes changed since review",
            (true, false) => "covered scenarios or briefs changed since review",
            (false, true) => "files matching surface code_scopes changed since review",
            (false, false) => unreachable!(),
        };
        violations.push(
            Violation::new(
                FailureClass::StaleEvidence,
                surface.clone(),
                format!(
                    "surface review for `{surface}` is stale ({reason_detail}); re-review with `canon reviews surface {surface}`"
                ),
            )
            .with_reason("surface-review-stale")
            .lint(RuleId::SURFACE_REVIEW_STALE, level),
        );
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_model::{Actor, Envelope, HotfixInfo, RecordKind, RoleId, Subject};
    use chrono::Duration;

    fn sample_subject(id: &str, status: SubjectStatus, hotfix: Option<HotfixInfo>) -> Subject {
        let mut s = Subject::new(
            Envelope::current(
                RecordKind::Subject,
                chrono::Utc::now(),
                Actor::new("tester", RoleId::parse("implementer").unwrap()),
            ),
            SubjectId::parse(id).unwrap(),
            id,
            "summary",
            "dev",
            status,
            RoleId::parse("implementer").unwrap(),
        );
        s.hotfix = hotfix;
        s
    }

    #[test]
    fn hotfix_pir_overdue_blocks_only_the_overdue_subject() {
        let dir = tempfile::TempDir::new().unwrap();
        let now = chrono::Utc::now();
        let overdue = sample_subject(
            "checkout",
            SubjectStatus::Hotfixed,
            Some(HotfixInfo {
                prior_status: SubjectStatus::Shipped,
                change_id: None,
                pir_due_at: now - Duration::hours(2),
                reason: "prod fix".into(),
                actor: Actor::new_unattributed("oncall"),
            }),
        );
        let active = sample_subject(
            "search",
            SubjectStatus::Hotfixed,
            Some(HotfixInfo {
                prior_status: SubjectStatus::Verifying,
                change_id: None,
                pir_due_at: now + Duration::days(3),
                reason: "within window".into(),
                actor: Actor::new_unattributed("oncall"),
            }),
        );
        let mut ctx = GateContext::load(
            crate::context::GateCtx::from_fixture(dir.path()),
            &canon_policy::SchemaRegistry::load(),
            now,
        )
        .unwrap();
        ctx.subjects = vec![overdue, active];
        let violations = hotfix_pir_violations(&ctx);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].subject, "checkout");
        assert_eq!(violations[0].reason.as_deref(), Some("hotfix-pir-overdue"));
        assert!(violations[0].blocks());
    }
}
