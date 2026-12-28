//! `canon subjects create`: the domain vocabulary check and the new subject it records.

use super::report::report_subject;
use super::status::status_str;
use super::{find_subject, Actor};
use crate::cli_error::CliErrorExt as _;
use crate::context::{resolve_canon_yaml, resolve_repo_root};
use canon_model::{Envelope, RecordKind, RoleId, Subject, SubjectId, SubjectStatus};
use chrono::Utc;
use std::path::Path;

/// The `domain` enum name `canon.core` declares and a consumer repo
/// extends — the SAME key `canon context` renders under `vocab.enums`.
const DOMAIN_ENUM: &str = "domain";

/// Is `value` a member of this repo's ACTIVATED `enum_name` vocabulary?
/// `None` = acceptable (including when no such enum is declared),
/// `Some(message)` = the operator-facing refusal. Shared by `subject
/// new --domain` (`domain`) and `scenarios create --lane` (`lane`, s49) —
/// one write-time membership rule, one refusal grammar.
///
/// # Why this exists
/// `canon.core`'s `enums.yaml` has always declared the `domain` set, and
/// its own comment said it was "surfaced by `canon context` so an author
/// can see the activated domain set before writing a Subject" — surfaced,
/// never checked. No `Type::Domain` attr referenced it and this command
/// did not read it, so `domain` was the one declared enum in the
/// vocabulary that nothing enforced: a typo silently minted a new
/// category, and every `--domain`-filtered read
/// (`canon query --kind subject --domain …`, `canon report`'s Subjects
/// panel) then disagreed about how many categories the repo has.
/// `task-status` is checked through `Type::Domain`; this closes the
/// other case at its single write point, and `lane` reuses the closure.
///
/// # Why it stays dynamic
/// The member set is resolved from the vocabulary, never hardcoded here
/// — a team extends it in its own `.canon/vocab/<id>/enums.yaml` with no
/// canon-model or canon-cli change, exactly as
/// `canon_model::records::deserialize_domain_slug`'s doc promises
/// ("canon-model deliberately does NOT encode which domains a repo
/// activates"). A repo cutting categories by feature, by discipline, or
/// by anything else declares its own set and gets it enforced.
///
/// # Fail-soft when nothing is declared
/// A repo with no vocabulary plugin, or one whose plugins declare no
/// such enum, resolves to no constraint and every kebab slug is
/// accepted. `canon init` scaffolds no `.canon/vocab`, so the alternative
/// would make a freshly-inited repo unable to author its first Subject
/// or lane. This mirrors the empty-`risk_routing`-derives-zero-cells
/// default canon-gate already uses for policy.
///
/// This is a WRITE-time check at the one place a value is ever set, so
/// an already-persisted record whose value predates its vocabulary is
/// untouched and still reads back — the check tightens authoring, never
/// invalidates history.
pub fn enum_membership_violation(repo: &Path, enum_name: &str, value: &str) -> Option<String> {
    let (snapshot, _diags) = canon_vocab::resolve_snapshot(repo, None);
    enum_membership_in(&snapshot.enums, enum_name, value)
}

/// [`enum_membership_violation`] against enums already resolved, for a
/// caller that checks many values and resolves the snapshot once.
pub fn enum_membership_in(
    enums: &std::collections::BTreeMap<String, Vec<String>>,
    enum_name: &str,
    value: &str,
) -> Option<String> {
    let members = enums.get(enum_name)?;
    if members.is_empty() || members.iter().any(|m| m == value) {
        return None;
    }
    Some(format!(
        "`{value}` is not a valid value for `{enum_name}` (expected one of: {})",
        members.join(", ")
    ))
}

/// Is `domain` a member of this repo's ACTIVATED domain vocabulary?
/// `None` = acceptable, `Some(message)` = the operator-facing refusal.
fn domain_membership_violation(repo: &Path, domain: &str) -> Option<String> {
    enum_membership_violation(repo, DOMAIN_ENUM, domain)
}

/// The fields of a new subject ([`run_new`]).
#[derive(Debug, Clone, Copy)]
pub struct NewSubject<'a> {
    pub subject_id: &'a SubjectId,
    pub domain: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub owner_role: &'a RoleId,
}

/// `canon subjects create --id <id> --domain <d> --title <t> [--summary <s>]
/// [--owner-role <r>]` (module doc): author a fresh [`Subject`] at
/// status `proposed`. The envelope is attributed to `actor_id` (default
/// `canon`, the same source `canon reviews scenario` uses) in the role
/// `owner_role`. `domain` is validated in two independent steps: SHAPE
/// here (kebab slug, the SAME grammar the model's
/// `deserialize_domain_slug` enforces — reused via `SubjectId`'s
/// identical grammar so the CLI never panics on the model's
/// debug-assert), then MEMBERSHIP against the repo's activated `domain`
/// enum ([`domain_membership_violation`]). A `subject_id` already
/// present in the store is a loud refusal (exit `2`), never a silent
/// second append.
pub fn run_new(repo: &Path, new: &NewSubject, actor: Actor, json: bool) -> u8 {
    let NewSubject {
        subject_id,
        domain,
        title,
        summary,
        owner_role,
    } = *new;
    let Actor {
        id: actor_id,
        session,
    } = actor;
    // `domain` shares `SubjectId`'s kebab-slug grammar (design D2: the
    // model validates the SAME shape via `is_kebab_slug`); validate it
    // BEFORE `Subject::new` so a malformed value is a clean refusal
    // here, never the model's debug-assert panic.
    if SubjectId::parse(domain).is_err() {
        return crate::cli_error::refused(
            "SUBJECT_ARGUMENT_INVALID",
            format!("domain `{domain}` is not a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)"),
        )
        .hint(atip::Hint::text(
            "`canon schema subjects.create` lists the accepted arguments and their forms",
        ))
        .field("/domain")
        .emit("canon subjects create", json);
    }

    // Membership is a SEPARATE question from shape, and needs the
    // resolved repo root to find the vocabulary — so it runs after
    // `resolve_repo_root` below, not here.

    let repo = resolve_repo_root(repo);
    if let Some(violation) = domain_membership_violation(&repo, domain) {
        return crate::cli_error::refused("SUBJECT_ARGUMENT_INVALID", violation)
            .hint(atip::Hint::text(
                "`canon schema subjects.create` lists the accepted arguments and their forms",
            ))
            .emit("canon subjects create", json);
    }
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = match crate::stores::open_store(&canon_yaml_path) {
        Ok(r) => r,
        Err(e) => {
            return crate::read_cause::store_cli_error(&e).emit("canon subjects create", json);
        }
    };

    match find_subject(&registry, subject_id) {
        Ok(Some(_)) => {
            return crate::cli_error::refused("SUBJECT_EXISTS", format!("subject `{}` already exists", subject_id.as_str())).field("/id").hint(atip::Hint::text("pick another id for a new subject, or look at this one with `canon subjects move <id>`")).emit("canon subjects create", json);
        }
        Ok(None) => {}
        Err(e) => {
            return crate::read_cause::repo_error(e).emit("canon subjects create", json);
        }
    }

    // The routed store must take the record before it is built: a refusal here changes nothing.
    if let Some(code) = crate::write_mode::refuse_unwritable_kinds(
        &canon_yaml_path,
        &[RecordKind::Subject],
        "canon subjects create",
        json,
    ) {
        return code;
    }

    let envelope = Envelope::current(
        RecordKind::Subject,
        Utc::now(),
        crate::role::attributed(actor_id, Some(owner_role), session),
    )
    .with_authority(crate::authority::for_policy(&repo));
    let subject = Subject::new(
        envelope,
        subject_id.clone(),
        title,
        summary,
        domain,
        SubjectStatus::Proposed,
        owner_role.clone(),
    );

    match registry.persist(&subject) {
        Ok(_) => {
            let human = format!(
                "canon subjects create: {} ({}, {}) — {}",
                subject.subject_id.as_str(),
                subject.domain,
                status_str(subject.status),
                crate::write_mode::DIRECT
            );
            report_subject(&repo, &subject, "create", Some(true), json, &human);
            0
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon subjects create", json),
    }
}
