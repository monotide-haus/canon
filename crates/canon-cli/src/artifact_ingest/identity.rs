//! The identity of an event, a regime and a trajectory: the digests idempotence rests on.

use canon_ingest::artifact_adapter::{ArtifactEvent, ArtifactJoinKey};
use canon_ingest::digest::content_digest;
use canon_ingest::verdict::VerdictRow;
use canon_model::ids::{ProjectId, RegimeKey};
use std::path::Path;

/// The `project_id` an event's own adapter recorded in `detail`, if any
/// — the second half of [`ScenarioTitleIndex`](super::scenario_titles::ScenarioTitleIndex)'s join key (s39
/// `joined-evidence-grounding`).
///
/// The native `review`/`divergence-native` adapters emit it explicitly,
/// and the raw `ledger`/`divergence` adapters copy their source JSON
/// verbatim, so it is usually present; `None` when it is not, which
/// [`ScenarioTitleIndex::title_for`](super::scenario_titles::ScenarioTitleIndex::title_for) resolves through its
/// single-project fallback rather than failing. Read from `detail` —
/// artifact-supplied content — is safe here precisely because a wrong
/// value can only ever cost a title lookup a hit: unlike
/// `derive_verdict_for_event`'s `adapter_id` dispatch, nothing routes on
/// it, and no verdict, reward, or trajectory identity depends on it.
pub(crate) fn event_project_id(event: &ArtifactEvent) -> Option<&str> {
    event
        .detail
        .get("project_id")?
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The resolved repo's `regime_key` `<repo>` segment — its directory
/// basename, canonicalized downstream by `canon_model::ids::regime_key`
/// itself (lowercased, whitespace/`/` collapsed to `-`), so this needs
/// no normalization of its own.
pub(crate) fn repo_label(repo: &Path) -> String {
    repo.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo")
        .to_string()
}

/// The token an event identity uses in place of a scenario's
/// `project_id` when the event does not name one, or names one that is
/// not a well-formed [`ProjectId`] (ReviewCore).
///
/// `-` is unreachable as a real project id by grammar, not by
/// convention: `ProjectId` is `[a-z0-9][a-z0-9-]*`, so its FIRST
/// character can never be a hyphen. A missing project therefore cannot
/// silently collide with a real one.
const UNKNOWN_PROJECT: &str = "-";

/// A stable, source-kind-tagged identity string for one
/// [`ArtifactJoinKey`] plus — for a `Scenario` key — the `project_id`
/// of the event that carried it. This is the input to [`regime_hash`]'s
/// digest and the [`AntecedentIndex`](super::regime_evidence::AntecedentIndex)'s bucket key; it is never itself
/// the `regime_key` hash (module doc: two events sharing an identity
/// fold onto the SAME trajectory).
///
/// The project half is REQUIRED for correctness, not enrichment
/// (ReviewCore). A `Scenario`'s identity in canon is the PAIR
/// `(project_id, scenario_id)` — `Review`, `Divergence`, and this
/// index's own two-level key all say so, and this module already
/// supports one scenario id being defined by several projects
/// ([`ScenarioTitleIndex::title_for`](super::scenario_titles::ScenarioTitleIndex::title_for)). Keyed on the bare scenario id,
/// project A's `open` finding attached itself to project B's later
/// `resolved` verdict, and `regime_hash` folded both projects' events
/// onto ONE regime — distilling a claim neither corpus supports.
///
/// Exact forms, and why they cannot be confused with each other:
/// - `scenario:<scenario_id>@<project_id>`
/// - `scenario:<scenario_id>@-` — no project, or one that is not a
///   well-formed [`ProjectId`] ([`UNKNOWN_PROJECT`])
///
/// `project_id` reaches here from adapter-emitted `detail`
/// ([`event_project_id`]), i.e. artifact-supplied text of arbitrary
/// shape, so it is admitted only after [`ProjectId::parse`] accepts it.
/// That is what makes the `@` split total: `ScenarioId`'s grammar
/// (`[a-z0-9-]+\.[a-z0-9-]+\.\d{2,}`) contains no `@`, and a parsed
/// `ProjectId` contains none either, so no pair of distinct
/// `(project, scenario)` inputs can render the same string. A malformed
/// project id reads as UNKNOWN rather than being pasted in verbatim:
/// malformed evidence is no evidence, and the cost of the stricter
/// reading is a missed fold, never a wrong one. (The title lookup keeps
/// the raw string — a wrong title costs prose, a wrong identity costs a
/// join.)
pub(crate) fn join_key_identity(key: &ArtifactJoinKey, project_id: Option<&str>) -> String {
    let ArtifactJoinKey::Scenario(id) = key;
    let parsed = project_id.and_then(|raw| ProjectId::parse(raw).ok());
    let project = parsed.as_ref().map_or(UNKNOWN_PROJECT, ProjectId::as_str);
    format!("scenario:{}@{project}", id.as_str())
}

/// ONE event's [`join_key_identity`] — the single place both the
/// antecedent lookup and [`regime_hash`] resolve an event to its
/// identity string, so the two can never be computed differently
/// (ReviewCore).
pub(crate) fn event_identity(event: &ArtifactEvent) -> String {
    join_key_identity(&event.join_key, event_project_id(event))
}

/// `regime_key`'s `<hash>` component (module doc): reuses S3's
/// `content_digest` primitive over an [`event_identity`] string, never
/// a new hashing scheme.
pub(crate) fn regime_hash(identity: &str) -> String {
    content_digest(&serde_json::json!(identity))
}

/// The generation of [`trajectory_content_digest`]'s input SHAPE.
///
/// `1` was the implicit pre-s38 shape (`regime_key` + ordered verdict
/// rows only). `2` adds the rendered `task`/`context`. Carried in the
/// digest input rather than left implicit so a future change to what
/// "the same trajectory" means is a deliberate, greppable bump that
/// reconverges every stored row exactly once — instead of depending on
/// the new renderer happening to emit different bytes for every corpus.
const TRAJECTORY_IDENTITY_VERSION: u32 = 2;

/// The tag every trajectory THIS driver writes carries, and the marker
/// [`plan_trajectory`](super::convergence::plan_trajectory) uses to scope supersession to rows it is
/// entitled to replace: a trajectory seeded by a fixture, a webhook, or
/// any future writer is never overwritten by an artifact-ingest pass,
/// however closely its verdict rows match.
pub(crate) const ARTIFACT_INGEST_TAG: &str = "artifact-ingest";

/// The ordered `VerdictRow` contents both digests below fold — the only
/// three fields the type carries.
fn verdict_rows_json(verdicts: &[VerdictRow]) -> Vec<serde_json::Value> {
    verdicts.iter().map(|v| serde_json::json!({"role": v.role.as_str(), "polarity": v.polarity.as_str(), "becomes": v.becomes.as_str()})).collect()
}

/// The LOGICAL verdict set a trajectory records: `regime_key` + the
/// ORDERED `VerdictRow` contents. NOT an identity — two trajectories
/// sharing this key are two derivations of the same question, whose
/// answers may differ in TEXT ([`trajectory_content_digest`] is what
/// tells those apart).
///
/// [`plan_trajectory`](super::convergence::plan_trajectory) uses it to find the row a rebuild supersedes.
/// Deliberately UNVERSIONED, and deliberately byte-identical to the
/// pre-s38 digest's input shape: it is computed from a STORED row's own
/// `regime_key`/`verdicts` at read time, and its whole job is to
/// recognize a row written by an older canon. Changing this shape would
/// orphan every trajectory an upgrading user already holds.
pub(crate) fn trajectory_derivation_key(regime_key: &RegimeKey, verdicts: &[VerdictRow]) -> String {
    content_digest(
        &serde_json::json!({"regime_key": regime_key.as_str(), "verdicts": verdict_rows_json(verdicts)}),
    )
}

/// The FULL identity of one regime showed trajectory — the identity
/// shape version, `regime_key`, the ordered `VerdictRow` contents, and
/// the RENDERED `task`/`context` — reusing the SAME [`content_digest`]
/// primitive [`regime_hash`] already uses (not a new hashing scheme).
///
/// The rendered text is in here because it is what a trajectory
/// actually SAYS, and what `canon_learn::distill_trajectory` turns into
/// a retrieved strategy's title and content. An identity that ignored
/// it (the pre-s38 shape) declared a stored row "already persisted"
/// while this pass had derived materially different prose for it —
/// which is exactly how an upgrade silently kept re-distilling
/// pre-s38 ingest-driver text (module doc, ReviewCore).
///
/// [`plan_trajectory`](super::convergence::plan_trajectory) calls this identically for a freshly-derived
/// candidate and for every already-persisted trajectory under the same
/// `regime_key`: an unchanged corpus re-derives the identical identity
/// (write-time idempotence), a changed corpus — or a changed RENDERER —
/// a different one.
pub(crate) fn trajectory_content_digest(
    regime_key: &RegimeKey,
    verdicts: &[VerdictRow],
    task: &str,
    context: &str,
) -> String {
    content_digest(&serde_json::json!({
        "identity_version": TRAJECTORY_IDENTITY_VERSION,
        "regime_key": regime_key.as_str(),
        "verdicts": verdict_rows_json(verdicts),
        "task": task,
        "context": context,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_ingest::tests::regime;
    use crate::artifact_ingest::tests::scenario_key;
    use crate::artifact_ingest::tests::verdict_row;

    #[test]
    fn repo_label_falls_back_to_repo_when_basename_is_unavailable() {
        assert_eq!(repo_label(Path::new("/")), "repo");
        assert_eq!(repo_label(Path::new("/tmp/acme-repo")), "acme-repo");
    }

    /// One scenario-keyed event identity's `regime_key` hash component
    /// — the exact composition [`run`] performs
    /// ([`event_identity`] -> [`regime_hash`]), over a
    /// [`scenario_key`] and the `project_id` the event carried.
    fn identity_hash(id: &str, project: Option<&str>) -> String {
        regime_hash(&join_key_identity(&scenario_key(id), project))
    }

    #[test]
    fn regime_hash_is_a_twelve_char_lowercase_hex_digest_and_is_deterministic() {
        let hash = identity_hash("world.firstbuy-hotdeal.26", Some("world"));
        assert_eq!(hash.len(), 12);
        assert!(
            hash.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(
            hash,
            identity_hash("world.firstbuy-hotdeal.26", Some("world")),
            "the same event identity must always hash to the same regime_key hash component"
        );
    }

    #[test]
    fn regime_hash_differs_across_distinct_join_keys() {
        assert_ne!(
            identity_hash("world.firstbuy-hotdeal.26", Some("world")),
            identity_hash("world.firstbuy-hotdeal.27", Some("world"))
        );
    }

    #[test]
    fn an_event_identity_names_its_project_and_cannot_collide_with_a_missing_one() {
        // ReviewCore: a `Scenario`'s identity is `(project_id,
        // scenario_id)`, and this module already supports one scenario
        // id being defined by several projects. Keyed on the bare id,
        // project A's finding attached to project B's verdict.
        let key = scenario_key("platformer.moving.01");
        assert_eq!(
            join_key_identity(&key, Some("platformer")),
            "scenario:platformer.moving.01@platformer"
        );
        assert_eq!(
            join_key_identity(&key, Some("world")),
            "scenario:platformer.moving.01@world"
        );
        assert_eq!(
            join_key_identity(&key, None),
            "scenario:platformer.moving.01@-"
        );
        // `-` cannot begin a `ProjectId`, so the unknown form is
        // unreachable from any real project — and a project string that
        // is not a well-formed `ProjectId` reads as unknown rather than
        // being pasted in verbatim, which is what keeps the `@` split
        // total.
        assert_eq!(
            join_key_identity(&key, Some("-")),
            join_key_identity(&key, None)
        );
        assert_eq!(
            join_key_identity(&key, Some("Not A Project")),
            join_key_identity(&key, None)
        );
        assert_eq!(
            join_key_identity(&key, Some("a@b")),
            join_key_identity(&key, None)
        );

        assert_ne!(
            identity_hash("platformer.moving.01", Some("platformer")),
            identity_hash("platformer.moving.01", Some("world"))
        );
        assert_ne!(
            identity_hash("platformer.moving.01", Some("platformer")),
            identity_hash("platformer.moving.01", None)
        );
    }

    /// The rendered `(task, context)` pair the digest tests hold
    /// constant while varying the verdict half.
    const TEXT: (&str, &str) = (
        "platformer.moving.01: review attestation",
        "review attestation: 9c93d024b",
    );

    #[test]
    fn trajectory_content_digest_is_deterministic_for_identical_input() {
        let key = regime("world", "abc123");
        let rows = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Failure,
            canon_ingest::verdict::Becomes::GuardrailCandidate,
        )];
        assert_eq!(
            trajectory_content_digest(&key, &rows, TEXT.0, TEXT.1),
            trajectory_content_digest(&key, &rows, TEXT.0, TEXT.1)
        );
    }

    #[test]
    fn trajectory_content_digest_differs_across_distinct_regime_keys() {
        let rows = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Failure,
            canon_ingest::verdict::Becomes::GuardrailCandidate,
        )];
        let a = regime("world", "abc123");
        let b = regime("world", "def456");
        assert_ne!(
            trajectory_content_digest(&a, &rows, TEXT.0, TEXT.1),
            trajectory_content_digest(&b, &rows, TEXT.0, TEXT.1)
        );
    }

    #[test]
    fn trajectory_content_digest_differs_when_verdict_contents_differ() {
        let key = regime("world", "abc123");
        let a = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Failure,
            canon_ingest::verdict::Becomes::GuardrailCandidate,
        )];
        let b = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Success,
            canon_ingest::verdict::Becomes::StrategyCandidate,
        )];
        assert_ne!(
            trajectory_content_digest(&key, &a, TEXT.0, TEXT.1),
            trajectory_content_digest(&key, &b, TEXT.0, TEXT.1)
        );
    }

    #[test]
    fn trajectory_content_digest_is_sensitive_to_verdict_order() {
        let key = regime("world", "abc123");
        let first = verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Failure,
            canon_ingest::verdict::Becomes::GuardrailCandidate,
        );
        let second = verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Success,
            canon_ingest::verdict::Becomes::StrategyCandidate,
        );
        let forward = vec![first.clone(), second.clone()];
        let reversed = vec![second, first];
        assert_ne!(
            trajectory_content_digest(&key, &forward, TEXT.0, TEXT.1),
            trajectory_content_digest(&key, &reversed, TEXT.0, TEXT.1),
            "the digest folds ORDERED verdict contents — module doc's write-time idempotence relies on \
             `scan_dir`'s deterministic file order plus `group_by_regime`'s total sort producing the SAME \
             sequence every pass, so two different orderings must never collide"
        );
    }

    #[test]
    fn trajectory_content_digest_is_sensitive_to_the_rendered_text_it_names() {
        // ReviewCore's BLOCKER: the pre-s38 identity folded only the
        // verdict rows, so a trajectory whose `task`/`context` this
        // release renders differently kept its old digest, was skipped
        // as a duplicate, and re-distilled pre-s38 ingest-driver prose
        // forever.
        let key = regime("world", "abc123");
        let rows = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Failure,
            canon_ingest::verdict::Becomes::GuardrailCandidate,
        )];
        let base = trajectory_content_digest(&key, &rows, TEXT.0, TEXT.1);
        assert_ne!(
            base,
            trajectory_content_digest(
                &key,
                &rows,
                TEXT.0,
                "review attestation: 9c93d024b\npreceded on this artifact by:\n  - open divergence: SHIP-BLOCKER"
            )
        );
        assert_ne!(
            base,
            trajectory_content_digest(
                &key,
                &rows,
                "platformer.moving.01: review attestation — A moving platform carries the standing player",
                TEXT.1
            )
        );
    }

    #[test]
    fn the_derivation_key_names_the_verdict_set_alone_and_ignores_the_text() {
        // The other half of the same fix: the key that FINDS the row a
        // rebuild replaces must be blind to exactly the thing that
        // changed, or supersession could never match anything.
        let key = regime("world", "abc123");
        let rows = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Failure,
            canon_ingest::verdict::Becomes::GuardrailCandidate,
        )];
        let other = vec![verdict_row(
            "dev",
            canon_ingest::verdict::Polarity::Success,
            canon_ingest::verdict::Becomes::StrategyCandidate,
        )];
        assert_eq!(
            trajectory_derivation_key(&key, &rows),
            trajectory_derivation_key(&key, &rows)
        );
        assert_ne!(
            trajectory_derivation_key(&key, &rows),
            trajectory_derivation_key(&key, &other)
        );
        assert_ne!(
            trajectory_derivation_key(&key, &rows),
            trajectory_derivation_key(&regime("world", "def456"), &rows)
        );
    }
}
