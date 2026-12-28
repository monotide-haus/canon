//! Reading whether a brief is approved: its `Approved:` line, the `change_state` record that backs it and how the text stands against it.

use std::path::Path;

use canon_ingest::contract;
use canon_ingest::contract::{ContractChanges, Standing};
use canon_model::ChangeId;
use chrono::{DateTime, NaiveDate, Utc};

/// What a brief's `Approved:` line says about its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Approval {
    /// No `Approved:` line.
    Missing,
    /// The line's digest matches the brief's text.
    Bound { line: String },
    /// A line with no digest (pre-0.19): approved, advisory to re-approve.
    Unbound { line: String },
    /// The brief's contract changed after its approval, and the approval holds (0.62.2, module doc).
    Carried {
        line: String,
        recorded: String,
        current: String,
        /// The sections that differ; `None` when the record cannot say (one of 0.61 whose text is not in the history).
        changes: Option<ContractChanges>,
    },
    /// The brief changed after its approval in what is asked again (module doc), or canon could not read what changed.
    Changed {
        line: String,
        recorded: String,
        current: String,
        /// The sections that differ (0.62); `None` when they cannot be told.
        changes: Option<ContractChanges>,
    },
    /// The line is an approval of the brief's text, but it was written no later than the second of the reopening of
    /// its change (`canon changes reopen`): the approval is void and the human answers again.
    Reopened {
        line: String,
        reopened: DateTime<Utc>,
    },
}

impl Approval {
    /// Whether the brief reads as approved, an edit since that leaves the approval standing included.
    pub fn approved(&self) -> bool {
        self.covers_text() || matches!(self, Approval::Carried { .. })
    }

    /// Whether the approval is of the text as it is, so that a new one would add nothing.
    pub fn covers_text(&self) -> bool {
        matches!(self, Approval::Bound { .. } | Approval::Unbound { .. })
    }

    /// The verdict for a brief that could not be read: no approval holds past an edit nobody can see.
    pub(crate) fn unread(self) -> Self {
        match self {
            Approval::Carried {
                line,
                recorded,
                current,
                changes,
            } => Approval::Changed {
                line,
                recorded,
                current,
                changes,
            },
            other => other,
        }
    }
}

/// The `(brief sha256:<64 hex>)` an `Approved:` line ends with, split off:
/// the line without it and the digest, `None` when the line carries none.
fn split_digest(line: &str) -> Option<(&str, &str)> {
    let inner = line.trim_end().strip_suffix(')')?;
    let (head, digest) = inner.rsplit_once("(brief ")?;
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some((head, digest))
}

/// The digest an `Approved:` line carries: its trailing
/// `(brief sha256:<64 hex>)`.
pub(crate) fn recorded_digest(line: &str) -> Option<&str> {
    split_digest(line).map(|(_, digest)| digest)
}

/// The marker an approval writes for the code tree it saw (0.37):
/// `(code tree <git tree id>)`, between the relay marker and the digest.
pub fn tree_marker(tree: &str) -> String {
    format!("{TREE_OPEN}{tree})")
}

const TREE_OPEN: &str = "(code tree ";

/// `head` (an `Approved:` value without its digest) split at a `(code tree <id>)`
/// marker that ends it: what is before the marker and the tree id. `None` when
/// no such marker closes `head` (a note that quotes one ends in `"`, so it
/// never reads as a marker).
pub fn split_tree_marker(head: &str) -> Option<(&str, &str)> {
    let (before, tree) = head.trim_end().strip_suffix(')')?.rsplit_once(TREE_OPEN)?;
    let valid = matches!(tree.len(), 40 | 64)
        && tree.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    valid.then_some((before.trim_end(), tree))
}

/// The code tree an `Approved:` line recorded when it was written (0.37),
/// `None` for a line written before (or where no git commit existed).
pub fn approval_tree(line: &str) -> Option<&str> {
    split_tree_marker(split_digest(line)?.0).map(|(_, tree)| tree)
}

/// What follows `Approved:` on canon's approval line ([`contract::approval_line`]); any other `Approved:` line is text
/// of the brief.
pub(crate) fn approval_value(text: &str) -> Option<&str> {
    let line = text.lines().nth(contract::approval_line(text)?)?;
    line.trim_start().strip_prefix("Approved:").map(str::trim)
}

/// Reads the approval line of the brief `text` alone, with no repository (module doc): bound when its digest is the
/// contract's, or the whole file's as 0.61 wrote it.
pub fn approval_of(text: &str) -> Approval {
    let Some(line) = approval_value(text) else {
        return Approval::Missing;
    };
    let line = line.to_string();
    match recorded_digest(&line) {
        None => Approval::Unbound { line },
        Some(recorded) => {
            let current = contract::digest(&contract::contract(text, &[]));
            if recorded == current || contract::matches_whole_file(text, recorded) {
                Approval::Bound { line }
            } else {
                Approval::Changed {
                    recorded: recorded.to_string(),
                    line,
                    current,
                    changes: None,
                }
            }
        }
    }
}

/// Authoritative 0.58b F4 approval reader: `change` is approved if and only if
/// the unique head of its `change_state` `supersedes` chain (among `states`, the
/// ledger's records) is `approved` and holds for the brief as it is now
/// ([`judged`], which reads `repo`). A hand-added
/// `Approved:` line with no backing `change_state` record counts as unapproved
/// (`Missing`).
pub fn approval_in(
    repo: &Path,
    states: &[canon_model::ChangeState],
    change: &ChangeId,
    text: &str,
) -> Approval {
    let group: Vec<&canon_model::ChangeState> =
        states.iter().filter(|s| &s.change_id == change).collect();
    let Ok(Some(head)) = canon_gate::set_aside::resolve_chain_head(change, &group) else {
        return Approval::Missing;
    };
    let display_line =
        approval_value(text).map_or_else(|| format_record_display_line(head), str::to_string);
    match head.state {
        canon_model::ChangeDecision::Approved => match head.brief_digest.as_deref() {
            Some(recorded) => crate::one_answer::approval(repo, change, &group, text, || {
                judged(repo, change, &group, head, recorded, text, display_line)
            }),
            None if head.legacy_line.is_some() => Approval::Unbound { line: display_line },
            None => Approval::Missing,
        },
        canon_model::ChangeDecision::Reopened => Approval::Reopened {
            line: display_line,
            reopened: head.envelope.at,
        },
        canon_model::ChangeDecision::Deferred | canon_model::ChangeDecision::Dropped => {
            Approval::Missing
        }
    }
}

/// How an approval on record stands for the text of a brief.
struct Compared {
    judge: crate::brief_bind::Judge,
    standing: Standing,
    /// The sections it was judged by.
    required: Vec<String>,
    /// Everything the answer rests on was read: `canon.yaml` for a record of 0.61, and the history when it was needed.
    read: bool,
}

impl Compared {
    /// The approval `state`, which holds the digest `recorded`, against the brief `text`.
    fn new(
        repo: &Path,
        change: &ChangeId,
        state: &canon_model::ChangeState,
        recorded: &str,
        text: &str,
    ) -> Self {
        // A record of 0.62 is judged by the sections it read, so `canon.yaml` is read for the others alone.
        let brief_read = state.brief_read.as_ref();
        let (required, configured) = match brief_read {
            Some(read) => (read.required.clone(), true),
            None => crate::brief_bind::required_now(repo)
                .map_or_else(|_| (Vec::new(), false), |required| (required, true)),
        };
        let judge = crate::brief_bind::Judge::with_required(repo, change, required.clone());
        let standing = judge.standing(recorded, brief_read, text);
        let read = configured && !(standing == Standing::Unrecoverable && judge.unread());
        Self {
            judge,
            standing,
            required,
            read,
        }
    }
}

/// The verdict of `head`, the approval of `change` that is in force and holds the digest `recorded`, on the brief `text`
/// (module doc). `group` is every state of the change.
pub(crate) fn judged(
    repo: &Path,
    change: &ChangeId,
    group: &[&canon_model::ChangeState],
    head: &canon_model::ChangeState,
    recorded: &str,
    text: &str,
    line: String,
) -> Approval {
    let now = Compared::new(repo, change, head, recorded, text);
    let delegated = delegation_from_record(head, Some(&line));
    let marked = delegated.as_ref().map_or_default(|delegation| {
        crate::delegation::kept_for_a_person(repo, &now.judge, head, delegation, text)
    });
    let mut changes = match now.standing {
        Standing::Stands { .. } if marked.is_empty() => return Approval::Bound { line },
        Standing::Stands { .. } => Some(ContractChanges::default()),
        Standing::Changed(changes) => Some(changes),
        Standing::Unrecoverable => None,
    };
    let current = contract::digest(&contract::contract(text, &now.required));
    let mut asks = !now.read;
    if !marked.is_empty() {
        changes.get_or_insert_default().touches = marked;
        asks = true;
    } else if delegated.is_none() {
        asks |= changes.as_ref().is_some_and(ContractChanges::scope);
    } else if changes.as_ref().is_none_or(ContractChanges::scope) {
        // [`crate::delegation::check`] refuses a delegated approval of a changed scope, so only a record of an older canon
        // can differ from the person's scope where the text still has the scope that record read: it holds.
        match persons_scope(repo, change, group, text) {
            PersonsScope::Kept => {}
            PersonsScope::Changed(since) => {
                changes = Some(since);
                asks = true;
            }
            PersonsScope::Unread => asks = true,
        }
    }
    let recorded = recorded.to_string();
    if asks {
        Approval::Changed {
            line,
            recorded,
            current,
            changes,
        }
    } else {
        Approval::Carried {
            line,
            recorded,
            current,
            changes,
        }
    }
}

/// What became of the scope a person agreed to, in the text of a brief a delegation answers for.
pub(crate) enum PersonsScope {
    /// It is the same, no person approved the change, or what they read cannot be told any more.
    Kept,
    Changed(ContractChanges),
    /// Git or `canon.yaml` could not be read.
    Unread,
}

/// Whether `text` still has the scope the last person agreed to: a delegated approval never stands in for their answer.
/// Read by the verdict on a brief and by the check of a new delegated approval. `group` is every state of the change.
pub(crate) fn persons_scope(
    repo: &Path,
    change: &ChangeId,
    group: &[&canon_model::ChangeState],
    text: &str,
) -> PersonsScope {
    let Some((person, approved)) = persons_approval(group) else {
        return PersonsScope::Kept;
    };
    let person = Compared::new(repo, change, person, approved, text);
    match person.standing {
        _ if !person.read => PersonsScope::Unread,
        Standing::Changed(since) if since.scope() => PersonsScope::Changed(since),
        _ => PersonsScope::Kept,
    }
}

/// The newest approval among `group` that is a person's own answer, one an agent relayed included, given since the change
/// was last reopened, and the digest it holds; `None` too for an approval from before digests, which binds no text.
fn persons_approval<'a>(
    group: &[&'a canon_model::ChangeState],
) -> Option<(&'a canon_model::ChangeState, &'a str)> {
    let reopened = group
        .iter()
        .filter(|state| state.state == canon_model::ChangeDecision::Reopened)
        .map(|state| state.envelope.at)
        .max();
    let person = group
        .iter()
        .copied()
        .filter(|state| {
            state.state == canon_model::ChangeDecision::Approved
                && reopened.is_none_or(|reopened| state.envelope.at > reopened)
                && delegation_from_record(state, None).is_none()
        })
        .max_by_key(|state| state.envelope.at)?;
    Some((person, person.brief_digest.as_deref()?))
}

/// The approval in force of `change` that is a person's own answer, one an agent relayed included, while it holds for the
/// brief `text` (0.68, #416): a delegated approval would take its place and add nothing.
pub(crate) fn persons_standing(
    repo: &Path,
    states: &[canon_model::ChangeState],
    change: &ChangeId,
    text: &str,
) -> Option<canon_model::ChangeState> {
    let head = crate::change_state::approved_head(states, change)?;
    let delegated = delegation_from_record(&head, None).is_some()
        || head
            .legacy_line
            .as_deref()
            .and_then(crate::delegation::parse_marker)
            .is_some();
    (!delegated && approval_in(repo, states, change, text).approved()).then_some(head)
}

/// Reconstruct [`crate::delegation::ApprovalDelegation`] from an authoritative `ChangeState`
/// record without depending on the display-only `Approved:` line in `brief.md` (0.58b F4). A record
/// with a delegation's authority and no plan review rests on the approver's own reading (0.61.3).
pub(crate) fn delegation_from_record(
    head: &canon_model::ChangeState,
    fallback_line: Option<&str>,
) -> Option<crate::delegation::ApprovalDelegation> {
    use crate::delegation::Requires;
    let authority = head
        .envelope
        .authority
        .as_deref()
        .and_then(|a| a.strip_prefix("delegation:"))
        .and_then(|rest| rest.split_once('#'));
    let requires = match (&head.review_id, authority) {
        (Some(_), _) => Requires::CleanPlanReview,
        (None, Some(_)) => Requires::ApproverReading,
        (None, None) => return None,
    };
    let (policy_digest, role) = authority.map_or_else(
        || {
            let parsed = fallback_line.and_then(crate::delegation::parse_marker);
            (
                parsed.map_or_default(|d| d.policy_digest),
                head.envelope
                    .actor
                    .role
                    .as_ref()
                    .map_or_else(String::new, |r| r.as_str().to_string()),
            )
        },
        |(digest, role)| (digest.to_string(), role.to_string()),
    );
    Some(crate::delegation::ApprovalDelegation {
        approver: head.approver.clone(),
        role,
        actor: head.envelope.actor.agent_id.clone(),
        session: head
            .envelope
            .actor
            .session_id
            .as_ref()
            .map(ToString::to_string),
        policy_digest,
        requires,
        review_id: head.review_id.as_ref().map(ToString::to_string),
        edits: head.edits_since_review.clone(),
    })
}

pub(crate) fn format_record_display_line(head: &canon_model::ChangeState) -> String {
    let when = head
        .envelope
        .at
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let words = head.words.as_deref().unwrap_or(&head.reason);
    let digest = head.brief_digest.as_deref().unwrap_or("");
    let mut line = format!("{} {when} (approval) — \"{words}\"", head.approver);
    if let Some(relay) = head.relay.as_ref() {
        line.push_str(&format!(
            " (relayed by {} {} via {})",
            relay.role, relay.actor, relay.tool
        ));
    }
    if let Some(tree) = head.code_tree.as_deref() {
        line.push_str(&format!(" (code tree {tree})"));
    }
    line.push_str(&format!(" (brief {digest})"));
    line
}
/// When the human approved: the `<when>` of an `Approved:` line,
/// `<who> <when> [(<meaning>)] — "<words>" (brief sha256:<digest>)`.
/// Strips an optional trailing `(<meaning>)` token from the closed 0.58a set
/// (`approval`, `review`, `authorship`, `responsibility`) before parsing `<when>`.
pub fn approved_at(line: &str) -> Option<DateTime<Utc>> {
    let head = line.split_once(" — ").map_or(line, |(head, _)| head);
    let mut tokens = head.split_whitespace();
    let last = tokens.next_back()?;
    let when = if last
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .is_some_and(|m| canon_model::ApprovalMeaning::parse(m).is_some())
    {
        tokens.next_back()?
    } else {
        last
    };
    DateTime::parse_from_rfc3339(when)
        .map(|at| at.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(when, "%Y-%m-%d")
                .ok()
                .and_then(|day| day.and_hms_opt(0, 0, 0))
                .map(|at| at.and_utc())
        })
}

/// The raw `<when>` token from an `Approved:` line (preserving its exact RFC 3339 spelling
/// for `(digest, approved_at)` lookup in format-2 `approval-relay.json`).
pub fn approved_at_token(line: &str) -> Option<&str> {
    let head = line.split_once(" — ").map_or(line, |(head, _)| head);
    let mut tokens = head.split_whitespace();
    let last = tokens.next_back()?;
    if last
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .is_some_and(|m| canon_model::ApprovalMeaning::parse(m).is_some())
    {
        tokens.next_back()
    } else {
        Some(last)
    }
}

/// Whether `line` carries the 0.58a `(approval)` meaning token before ` — `.
pub fn has_approval_meaning(line: &str) -> bool {
    let head = line.split_once(" — ").map_or(line, |(head, _)| head);
    head.split_whitespace()
        .next_back()
        .and_then(|t| t.strip_prefix('(').and_then(|s| s.strip_suffix(')')))
        .is_some_and(|m| canon_model::ApprovalMeaning::parse(m).is_some())
}

#[cfg(test)]
mod tests {
    use super::approved_at;

    #[test]
    fn the_approval_time_reads_as_a_time_or_a_date_and_never_from_the_note() {
        let at = |line: &str| approved_at(line).map(|t| t.to_rfc3339());
        assert_eq!(
            at("Journey 2026-10-17T05:12:33Z — \"ok\" (brief sha256:ab)").as_deref(),
            Some("2026-10-17T05:12:33+00:00")
        );
        assert_eq!(
            at("Ana Kim 2026-10-12 — \"ship 2026-12-31\"").as_deref(),
            Some("2026-10-12T00:00:00+00:00")
        );
        assert_eq!(at("Journey — \"no time here\""), None);
    }
}
