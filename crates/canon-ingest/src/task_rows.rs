//! Canon's own `tasks.md`/plan checkbox ROW GRAMMAR — the single,
//! dialect-neutral reader + writer for a checkbox row's on-disk shape
//! (s35 `gate-plan-dialect-seam`, design D2: grammar unification).
//!
//! # One grammar, formerly two
//! Before s35 this exact row shape had TWO independent implementations:
//! `canon-gate::checkbox` (the gate crate's own reader/writer, framed
//! as "the checkbox grammar") and a READ-ONLY mirror in this crate (read by
//! the S4 verdict adapter + the s17 plan adapters). s35 collapses them
//! into THIS one module: canon-gate sheds all
//! markdown/dialect knowledge (it keeps only the pure evidence
//! decision, `canon_gate::gate_task`), and the WRITER — the stricter,
//! byte-identical round-tripping [`format_line`]/[`TaskRow::covers_raw`]
//! semantics the gate crate used to own — lands here as the canonical
//! version. There is exactly one `TaskRow`, one [`parse_line`], one
//! [`format_line`], and one join-key derivation ([`task_id_for`]) for
//! every reader/writer in the workspace.
//!
//! # Dialect-neutral: this is canon's row format
//! The row shape (`- [ ] `/`- [x] ` + an optional `**DEFERRED to §<to>**`
//! /`**DROPPED**` annotation immediately after the id token + a checked
//! row's ` — ✅ <evidence>` suffix + an optional trailing `[covers: …]`
//! segment, design s20 Decision 2) is canon's OWN authoritative format,
//! never a best-effort reader of every legacy shape. A dialect
//! (`crate::plan_adapters::change_dir`) owns only WHERE a task's rows live
//! on disk (directory layout, `crate::plan_writeback::PlanWriteBack::
//! locate_task`); the row grammar itself is shared. A row outside this
//! canonical shape is simply not recognized ([`parse_line`] returns
//! `None`) rather than guessed at — "malformed input becomes absence,
//! never a crash or a silent guess".
//!
//! # Round-tripping is byte-identical for any recognized row
//! [`parse_line`]/[`format_line`] round-trip byte-identically for any
//! row [`format_line`] itself could have produced (spec.md "Round-
//! tripping every recognized row shape"). [`TaskRow::covers_raw`]
//! captures a recognized `[covers: …]` segment VERBATIM so a rewrite
//! (the evidence-gated flip, `PlanWriteBack::flip_task`) touches ONLY
//! the checked-state and the evidence suffix — never title/covers
//! content, even when the covers segment mixes a malformed token
//! between well-formed ones (s20 Decision 2 review finding).
//!
//! # Scope: one grammar, several consumers
//! The plan adapters (`plan_adapters::{change_dir,superpowers}`) emit a
//! `Task` candidate for
//! EVERY row regardless of state; the s35 write-back
//! (`plan_writeback::PlanWriteBack::flip_task`) rewrites exactly one
//! row. All read/write the SAME [`parse_line`]/[`format_line`]/
//! [`task_id_for`] below — one grammar, several consumers.
//!
//! # One row is ONE line — the injection boundary
//! Every consumer above addresses a row by its LINE: `parse_line` reads
//! one, `format_line` writes one, and the write-back splits its document
//! on `\n`, rewrites one element, and re-joins. So any line separator
//! inside a row's variable content ([`TaskRow::evidence`], the one
//! segment built from caller-supplied text) does not produce a longer
//! row — it produces a SECOND document line that no longer passes
//! through this grammar at all, and that a reader will happily parse as
//! an independent row. s42 (`close-the-open-loops`) shipped the first
//! writer that feeds this suffix from a CLI flag, and a review of it
//! found exactly that: `--summary $'ok\n- [x] 9.9 Forged'` appended a
//! fully CHECKED row backed by no evidence record. [`ROW_LINE_BREAKS`]
//! and [`first_row_line_break`] are that boundary's single definition,
//! so the authoring command and the write-back reject the identical
//! character set instead of two drifting copies.

use std::collections::BTreeSet;

use canon_model::ids::{ChangeId, ScenarioId, TaskId};

const DROPPED_MARKER: &str = "**DROPPED**";
const DEFERRED_PREFIX: &str = "**DEFERRED to §";
const DEFERRED_SUFFIX: &str = "**";
const EVIDENCE_MARKER: &str = " — ✅ ";
/// The `[covers: <scenario_id>[, <scenario_id>]*]` trailing segment's
/// opening marker (design s20 Decision 2) — deliberately no trailing
/// space in the constant itself so [`extract_covers`] can `rfind` it
/// against text that may have arbitrary internal spacing before the
/// first scenario id token.
const COVERS_PREFIX: &str = "[covers:";

/// Every character that ends a line for SOME consumer of a plan
/// document, and therefore every character that would split one
/// [`TaskRow`] into two (module doc) — Unicode's MANDATORY-break set,
/// UAX #14 classes BK/CR/LF/NL: `U+000A` LINE FEED, `U+000B` LINE
/// TABULATION, `U+000C` FORM FEED, `U+000D` CARRIAGE RETURN, `U+0085`
/// NEXT LINE, `U+2028` LINE SEPARATOR, `U+2029` PARAGRAPH SEPARATOR.
///
/// Deliberately WIDER than the one separator canon's own writer splits
/// on. `crate::plan_adapters::change_dir`'s `flip` splits on `\n`
/// alone, so `\n` is the only character that forges a row for THAT
/// reader — but a plan document is also read by CommonMark (which ends
/// a line on `\r` alone and on `\r\n`), by editors, and by whatever
/// renders a repo's plans. A refusal set matched to one writer's
/// `split` call would be a refusal set that stops describing the
/// document the moment a second reader looks at it, so this is the
/// standardized mandatory-break set instead of canon's implementation
/// detail.
pub const ROW_LINE_BREAKS: [char; 7] = [
    '\u{000A}', '\u{000B}', '\u{000C}', '\u{000D}', '\u{0085}', '\u{2028}', '\u{2029}',
];

/// The FIRST [`ROW_LINE_BREAKS`] character in `text` — its byte offset
/// and the character itself, so a caller's refusal can name exactly
/// what it rejected and where. `None` means `text` is safe to embed in
/// a single row.
///
/// First-by-byte-offset, not "some match": the scan is over
/// [`str::char_indices`], so the same input always names the same
/// character at the same offset regardless of how many separators it
/// carries — a refusal message is a diff-stable fact, not a set-order
/// artifact.
pub fn first_row_line_break(text: &str) -> Option<(usize, char)> {
    text.char_indices()
        .find(|(_, c)| ROW_LINE_BREAKS.contains(c))
}

/// A row's scheduling annotation, immediately after the row's id token
/// — `**DROPPED**` or `**DEFERRED to §<to>**`. `None` for a plain row
/// with no annotation. An annotated row is exempt from the "must be
/// `[x]`" gate regardless of its own checkbox state (design decision 6,
/// s5) — but THIS module only recognizes the grammar; the enumerator
/// that consumes the exemption lives in a caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Annotation {
    /// `**DEFERRED to §<to>**` — `to` is the target section/task
    /// reference verbatim (e.g. `"4.2"`), never parsed further here.
    Deferred { to: String },
    /// `**DROPPED**` — no rationale field; the row's own `title` text
    /// carries the rationale prose, unmodeled by this grammar.
    Dropped,
}

impl Annotation {
    /// Reconstruct this annotation's canonical on-disk marker text
    /// (`**DEFERRED to §<to>**` / `**DROPPED**`) — the s17 plan adapters
    /// use this to carry the scheduling annotation verbatim into
    /// `Task.evidence_note` when no ` — ✅ ` evidence suffix is present
    /// (design "Dialect -> RecordKind mapping" table). Routed through
    /// the same constants [`parse_annotation`] itself matches against,
    /// so the marker text can never drift from what this module
    /// recognizes. [`format_line`] emits the annotation the same way.
    pub fn marker_text(&self) -> String {
        match self {
            Annotation::Deferred { to } => format!("{DEFERRED_PREFIX}{to}{DEFERRED_SUFFIX}"),
            Annotation::Dropped => DROPPED_MARKER.to_string(),
        }
    }
}

/// One parsed `tasks.md` checkbox row, OWNED (design s35 D2: the single
/// grammar carries the writer, so the row it parses must be mutable +
/// re-emittable, not a borrow of the source line). Distinct from
/// [`canon_model::Task`], the S1 envelope-wrapped record an ingest
/// adapter derives FROM a row like this one — this type is the raw
/// markdown-grammar layer underneath that adapter, not a replacement
/// for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    /// Leading whitespace before `- [`, preserved verbatim for
    /// byte-identical round-tripping of nested/indented rows.
    pub indent: String,
    /// The row's own id token (e.g. `"3.2"`) — the `<n>` half of a
    /// join-spine [`TaskId`] (`<change_id>#<n>`); the change half is
    /// never present in the row text itself, only in which file it
    /// lives under.
    pub id: String,
    /// `true` for `- [x] `, `false` for `- [ ] `.
    pub checked: bool,
    /// The row's scheduling annotation, when present.
    pub annotation: Option<Annotation>,
    /// The row's title text (annotation + covers + evidence stripped).
    pub title: String,
    /// Declared scenario-coverage references parsed from a trailing
    /// `[covers: …]` segment (design s20 Decision 1/2) — empty when no
    /// such segment is present. A malformed individual token is never
    /// represented here; see [`TaskRow::malformed_scenario_refs`].
    pub scenario_refs: Vec<ScenarioId>,
    /// Raw `[covers: …]` tokens that failed [`ScenarioId::parse`],
    /// dropped from [`TaskRow::scenario_refs`] but preserved here so a
    /// caller can surface a NAMED `malformed-scenario-ref` diagnostic
    /// scoped to this row (design s20 Decision 2) — the row's other
    /// well-formed refs, and the row itself, still parse successfully.
    /// [`format_line`] never reconstructs the bracket from THIS list
    /// alone (see [`TaskRow::covers_raw`]) — it exists for a caller's
    /// diagnostic bookkeeping, not for round-tripping.
    pub malformed_scenario_refs: Vec<String>,
    /// The row's ORIGINAL `[covers: …]` bracket text, byte-for-byte
    /// (from `[covers:` through the closing `]`), captured whenever
    /// [`parse_line`] recognized a covers segment — regardless of
    /// whether every token inside parsed cleanly. [`format_line`]
    /// re-emits this verbatim instead of reconstructing the bracket
    /// from [`TaskRow::scenario_refs`] alone, so a malformed token
    /// (design s20 Decision 2) is never silently dropped on rewrite —
    /// the flip's own contract is to touch only checked-state and the
    /// evidence suffix, never title/covers content. `None` when no
    /// covers segment was recognized at all. A `TaskRow` built by hand
    /// rather than via [`parse_line`] can leave this `None` even with
    /// `scenario_refs` populated — [`format_line`] then falls back to
    /// reconstructing the well-formed-only bracket via [`push_covers`].
    pub covers_raw: Option<String>,
    /// The ` — ✅ <evidence>` suffix's content, when present. Only ever
    /// populated when `checked` — [`format_line`] does not gate on this
    /// itself (a caller COULD construct an inconsistent row), but every
    /// row a flip produces keeps the two consistent.
    pub evidence: Option<String>,
}

fn split_first_token(s: &str) -> Option<(&str, &str)> {
    if s.is_empty() {
        return None;
    }
    match s.find(' ') {
        Some(i) => Some((&s[..i], &s[i + 1..])),
        None => Some((s, "")),
    }
}

fn parse_annotation(rest: &str) -> (Option<Annotation>, &str) {
    if let Some(after) = rest.strip_prefix(DROPPED_MARKER) {
        return (
            Some(Annotation::Dropped),
            after.strip_prefix(' ').unwrap_or(after),
        );
    }
    if let Some(after_prefix) = rest.strip_prefix(DEFERRED_PREFIX)
        && let Some(close_idx) = after_prefix.find(DEFERRED_SUFFIX)
    {
        let to = &after_prefix[..close_idx];
        let after = &after_prefix[close_idx + DEFERRED_SUFFIX.len()..];
        if !to.is_empty() {
            return (
                Some(Annotation::Deferred { to: to.to_string() }),
                after.strip_prefix(' ').unwrap_or(after),
            );
        }
    }
    (None, rest)
}

fn push_annotation(s: &mut String, ann: &Annotation) {
    match ann {
        Annotation::Dropped => s.push_str(DROPPED_MARKER),
        Annotation::Deferred { to } => {
            s.push_str(DEFERRED_PREFIX);
            s.push_str(to);
            s.push_str(DEFERRED_SUFFIX);
        }
    }
}

/// Extract a trailing `[covers: <scenario_id>[, <scenario_id>]*]`
/// segment from `text` (title text with any evidence suffix already
/// stripped) — design s20 Decision 2. Returns the remaining title text
/// (unchanged when no segment is recognized), the well-formed
/// `ScenarioId`s found, the raw tokens that failed
/// [`ScenarioId::parse`] (dropped from the first list, never sinking
/// the row), and the ORIGINAL bracket text byte-for-byte (`Some` iff a
/// segment was recognized at all — see [`TaskRow::covers_raw`]). A
/// bracket that is unbalanced, empty, or contains a nested `[`/`]` is
/// NOT recognized at all — left as ordinary title prose, never
/// partially guessed at.
fn extract_covers(text: &str) -> (String, Vec<ScenarioId>, Vec<String>, Option<String>) {
    let trimmed = text.trim_end();
    let unrecognized = || (text.to_string(), Vec::new(), Vec::new(), None);
    if !trimmed.ends_with(']') {
        return unrecognized();
    }
    let Some(start) = trimmed.rfind(COVERS_PREFIX) else {
        return unrecognized();
    };
    let inner = &trimmed[start + COVERS_PREFIX.len()..trimmed.len() - 1];
    if inner.contains('[') || inner.contains(']') {
        return unrecognized();
    }
    let content = inner.trim();
    if content.is_empty() {
        return unrecognized();
    }
    let mut refs = Vec::new();
    let mut malformed = Vec::new();
    for token in content.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        match ScenarioId::parse(token) {
            Ok(id) => refs.push(id),
            Err(_) => malformed.push(token.to_string()),
        }
    }
    let raw = trimmed[start..].to_string();
    (
        trimmed[..start].trim_end().to_string(),
        refs,
        malformed,
        Some(raw),
    )
}

/// Write a `[covers: …]` segment for `refs` — the FALLBACK
/// reconstruction [`format_line`] uses only when a [`TaskRow`] carries
/// no [`TaskRow::covers_raw`] (i.e. was built by hand, never via
/// [`parse_line`]); malformed tokens are never reconstructed here,
/// since a hand-built row has no raw malformed text to reconstruct
/// FROM in the first place.
fn push_covers(s: &mut String, refs: &[ScenarioId]) {
    s.push_str(COVERS_PREFIX);
    s.push(' ');
    for (i, id) in refs.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(id.as_str());
    }
    s.push(']');
}

/// Parse one `tasks.md` LINE (no trailing `\n`) as a checkbox row —
/// `None` when the line does not match this module's canonical shape
/// (module doc: not every historical row shape is recognized, only
/// canon's own; an unrecognized line is text to a caller, never a
/// crash). Preserves the leading indent verbatim so [`format_line`]
/// round-trips a nested/indented row byte-identically.
pub fn parse_line(line: &str) -> Option<TaskRow> {
    let indent_len = line.len() - line.trim_start_matches(' ').len();
    let (indent, after_indent) = line.split_at(indent_len);
    let after_bracket = after_indent.strip_prefix("- [")?;
    let mark = after_bracket.chars().next()?;
    let checked = match mark {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let rest = &after_bracket[mark.len_utf8()..];
    let rest = rest.strip_prefix("] ")?;
    let (id, rest) = split_first_token(rest)?;
    if id.is_empty() {
        return None;
    }
    let (annotation, rest) = parse_annotation(rest);
    let (title_and_covers, evidence) = if checked {
        match rest.find(EVIDENCE_MARKER) {
            Some(i) => (
                &rest[..i],
                Some(rest[i + EVIDENCE_MARKER.len()..].to_string()),
            ),
            None => (rest, None),
        }
    } else {
        (rest, None)
    };
    let (title, scenario_refs, malformed_scenario_refs, covers_raw) =
        extract_covers(title_and_covers);
    Some(TaskRow {
        indent: indent.to_string(),
        id: id.to_string(),
        checked,
        annotation,
        title,
        scenario_refs,
        malformed_scenario_refs,
        covers_raw,
        evidence,
    })
}

/// Write one [`TaskRow`] back to its canonical line — the exact inverse
/// of [`parse_line`] for any row this module recognizes (spec.md
/// "Round-tripping every recognized row shape").
pub fn format_line(row: &TaskRow) -> String {
    let mut s = String::new();
    s.push_str(&row.indent);
    s.push_str("- [");
    s.push(if row.checked { 'x' } else { ' ' });
    s.push_str("] ");
    s.push_str(&row.id);
    let has_covers = row.covers_raw.is_some() || !row.scenario_refs.is_empty();
    if row.annotation.is_some() || !row.title.is_empty() || has_covers || row.evidence.is_some() {
        s.push(' ');
        if let Some(ann) = &row.annotation {
            push_annotation(&mut s, ann);
            if !row.title.is_empty() || has_covers || row.evidence.is_some() {
                s.push(' ');
            }
        }
        s.push_str(&row.title);
        if has_covers {
            if !row.title.is_empty() {
                s.push(' ');
            }
            // `covers_raw` (verbatim, malformed tokens included) wins
            // whenever present — only a hand-built `TaskRow` with no
            // captured raw text falls back to reconstructing a
            // well-formed-only bracket (s20 review: the flip's own
            // contract is to touch only checked-state and the evidence
            // suffix, never title/covers content, so a row read via
            // parse_line must round-trip its covers segment
            // byte-identically even when it mixes malformed tokens with
            // well-formed ones).
            match &row.covers_raw {
                Some(raw) => s.push_str(raw),
                None => push_covers(&mut s, &row.scenario_refs),
            }
        }
        if let Some(evidence) = &row.evidence {
            s.push_str(EVIDENCE_MARKER);
            s.push_str(evidence);
        }
    }
    s
}

/// `<n>` grammar (`TaskId`'s own: one or more dot-separated integers)
/// — validated locally rather than round-tripped through
/// `TaskId::parse` twice; [`task_id_for`] still routes the final
/// `<change_id>#<n>` string through `TaskId::parse` so the S1 grammar
/// stays the single source of truth for the FULL key.
pub fn is_task_number(token: &str) -> bool {
    !token.is_empty()
        && token
            .split('.')
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
}

/// Derive a row's full `task_id` (`<change_id>#<n>`, S1 join spine) —
/// `None` when `row_id` fails the `<n>` grammar ([`is_task_number`]) or
/// the combined `<change_id>#<row_id>` string fails `TaskId::parse`
/// (structurally unreachable once `change_id` is itself a valid
/// [`ChangeId`] and `row_id` passes [`is_task_number`], but the parse
/// still runs so `TaskId`'s grammar stays the single source of truth
/// for the full key rather than being re-derived here). Every
/// consumer's own "row id token isn't even a valid number, or the
/// composed key doesn't parse" malformed-row handling routes through
/// this one function so the readers never drift.
pub fn task_id_for(change_id: &ChangeId, row_id: &str) -> Option<TaskId> {
    if !is_task_number(row_id) {
        return None;
    }
    TaskId::parse(format!("{}#{}", change_id.as_str(), row_id)).ok()
}

/// Resolve one dialect's raw DECLARED dependency reference tokens into
/// join-spine [`TaskId`]s, against the change's OWN complete row-id set
/// (s37 `execution-graph-topology`, subject `flywheel-execution-
/// graph`). Returns `(resolved, unresolvable)`: the well-formed
/// dependencies in first-seen order (deduplicated), plus every raw
/// token that named no row this change actually has — dropped from the
/// first list and handed back so the caller can surface a NAMED
/// per-row diagnostic, exactly as a malformed `[covers: …]` token is
/// handled ([`TaskRow::malformed_scenario_refs`]). A reference is never
/// an import failure: every dialect's dependency expression is PROSE
/// (see `plan_adapters::change_dir::dependency_refs` and
/// `plan_adapters::superpowers::consumes_refs`), so a mis-read
/// candidate is expected and must fail soft.
///
/// `known` holds the `<n>` tokens of the rows the change actually
/// emitted as `Task` records — membership in it IS the validation, and
/// the reason this step can only run once the caller has read the
/// change's whole row set (a reference may point forward). A token
/// naming `self_id`'s own row is dropped SILENTLY, not counted: a row
/// citing its own number is a self-reference, never an operator
/// mistake worth a diagnostic.
///
/// Shared by every plan dialect for the same reason [`task_id_for`]
/// itself is (design s17 D5's "two readers, one join"): the resolution
/// and drop semantics must never drift between dialects, only the
/// per-dialect grammar that produces `refs` may differ.
pub fn resolve_declared_deps(
    change_id: &ChangeId,
    self_id: &TaskId,
    refs: &[String],
    known: &BTreeSet<String>,
) -> (Vec<TaskId>, Vec<String>) {
    let mut resolved: Vec<TaskId> = Vec::new();
    let mut unresolvable: Vec<String> = Vec::new();
    for raw in refs {
        match task_id_for(change_id, raw) {
            Some(dep) if dep == *self_id => {}
            Some(dep) if known.contains(raw.as_str()) => {
                if !resolved.contains(&dep) {
                    resolved.push(dep);
                }
            }
            // Either the token fails the `<n>` grammar outright, or it
            // names a row this change does not have — both are the
            // same drop-and-count outcome for the caller.
            _ => unresolvable.push(raw.clone()),
        }
    }
    (resolved, unresolvable)
}

// ── shared byte-lexer primitives for the dialects' dependency prose ──
//
// s37 `execution-graph-topology`: BOTH plan dialects express a task
// dependency in PROSE, and neither expression is the other's
// (`plan_adapters::change_dir` scans a row's `depends on <n>`/`after <n>`
// marker prose; `plan_adapters::superpowers` scans an
// `- Consumes: … from Task <n>` interface line). What they share is the
// LEXING underneath: word boundaries, whitespace, a `<n>` token, and a
// list separator. Those live here — beside [`task_id_for`], for the
// same "one derivation, several consumers, never a silent drift"
// reason (design s17 D5) — while each dialect keeps only its own
// marker/label vocabulary. `pub(crate)`, never `pub`: this is an
// implementation seam between this module and the dialect adapters,
// not part of canon's row grammar.
//
// Every primitive here works on BYTES of an already-ASCII-lowercased
// haystack, never on `&str` slices: plan prose is full of multi-byte
// characters (`—`, `✅`, `§`) that a byte-indexed `&str` slice would
// panic on mid-character.

/// `true` when `b` continues a word — the boundary test every marker/
/// keyword match below is gated on, so `hereafter` never matches
/// `after` and `tasks` never half-matches `task`.
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `true` when `i` is inside a word (past its first byte) — i.e. a
/// match ENDING at `i` would be a partial word.
pub(crate) fn is_word_byte_at(bytes: &[u8], i: usize) -> bool {
    bytes.get(i).is_some_and(|b| is_word_byte(*b))
}

/// `true` when a word may START at `i` (start of input, or preceded by
/// a non-word byte).
pub(crate) fn word_start_boundary(bytes: &[u8], i: usize) -> bool {
    i == 0 || !is_word_byte(bytes[i - 1])
}

/// The byte length of whichever entry of `words` occurs at `i` followed
/// by a word-END boundary, or `None` when none does. Order matters only
/// for entries that prefix one another, and the end-boundary check
/// resolves those correctly on its own (`task` against `tasks 1.1`
/// fails the boundary, so `tasks` still matches).
pub(crate) fn word_at(bytes: &[u8], i: usize, words: &[&str]) -> Option<usize> {
    words.iter().find_map(|word| {
        (bytes[i..].starts_with(word.as_bytes()) && !is_word_byte_at(bytes, i + word.len()))
            .then_some(word.len())
    })
}

/// Advance past ASCII whitespace from `i`.
pub(crate) fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// The `<n>`-shaped token at `i` plus the byte offset just past it
/// (past any trailing `.`, which is sentence punctuation — "depends on
/// 6.2." — never part of the token). `None` when no digit run starts
/// there or the run fails [`is_task_number`] (`1..2`, `.1`), so a
/// malformed candidate is dropped at the lexer rather than handed on as
/// a token that could never resolve.
pub(crate) fn number_token_at(bytes: &[u8], i: usize) -> Option<(String, usize)> {
    let mut end = i;
    while bytes
        .get(end)
        .is_some_and(|b| b.is_ascii_digit() || *b == b'.')
    {
        end += 1;
    }
    let mut token_end = end;
    while token_end > i && bytes[token_end - 1] == b'.' {
        token_end -= 1;
    }
    if token_end == i {
        return None;
    }
    // ASCII digits and dots only, so this is always valid UTF-8.
    let token = std::str::from_utf8(&bytes[i..token_end]).ok()?;
    is_task_number(token).then(|| (token.to_string(), end))
}

/// The separator between two references in a list — `,`, `/`, `+`, `&`,
/// or the word `and` ("after 4.2/4.3", "depends on tasks 1.1, 1.2 and
/// 1.3", "Consumes: … (Tasks 2, 3 and 4)") — returning the byte offset
/// just past it, or `None` when the list ends here.
pub(crate) fn list_separator(bytes: &[u8], i: usize) -> Option<usize> {
    let start = skip_ws(bytes, i);
    match bytes.get(start).copied() {
        Some(b',' | b'/' | b'+' | b'&') => Some(start + 1),
        _ if bytes[start..].starts_with(b"and") && !is_word_byte_at(bytes, start + 3) => {
            Some(start + 3)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── ROW_LINE_BREAKS / first_row_line_break: the injection boundary ──

    /// The set is the standardized UAX #14 mandatory-break set (its own
    /// doc), pinned by codepoint so a later edit cannot silently narrow
    /// the refusal every consumer of this predicate depends on.
    #[test]
    fn row_line_breaks_is_the_unicode_mandatory_break_set() {
        let codepoints: Vec<u32> = ROW_LINE_BREAKS.iter().copied().map(u32::from).collect();
        assert_eq!(
            codepoints,
            vec![0x000A, 0x000B, 0x000C, 0x000D, 0x0085, 0x2028, 0x2029]
        );
    }

    /// Every member is detected, at the byte offset where it starts —
    /// including the multi-byte `U+2028`/`U+2029`, whose offsets a
    /// char-count-based scan would get wrong.
    #[test]
    fn first_row_line_break_finds_every_member_at_its_byte_offset() {
        for separator in ROW_LINE_BREAKS {
            let text = format!("héllo{separator}forged");
            assert_eq!(
                first_row_line_break(&text),
                Some((6, separator)),
                "separator {separator:?}"
            );
        }
    }

    /// FIRST by byte offset (its own doc), not whichever set member the
    /// scan happens to reach first.
    #[test]
    fn first_row_line_break_reports_the_earliest_separator() {
        assert_eq!(first_row_line_break("a\u{2028}b\nc"), Some((1, '\u{2028}')));
        assert_eq!(first_row_line_break("a\nb\u{2028}c"), Some((1, '\n')));
    }

    /// A row's ordinary content — including the ` — ✅ ` marker, em
    /// dashes, and tabs — is never mistaken for a line break.
    #[test]
    fn first_row_line_break_accepts_ordinary_row_content() {
        assert_eq!(
            first_row_line_break("cargo test -p canon-cli — ✅ 42 passed\tclean"),
            None
        );
        assert_eq!(first_row_line_break(""), None);
    }

    // ── parse_line: base shapes ──

    #[test]
    fn parse_line_reads_a_checked_row_with_evidence() {
        let row = parse_line("- [x] 1.1 Implement the checkbox parser — ✅ https://example.com/org/repo/pull/482 merged").unwrap();
        assert_eq!(row.id, "1.1");
        assert!(row.checked);
        assert_eq!(row.annotation, None);
        assert_eq!(row.title, "Implement the checkbox parser");
        assert_eq!(
            row.evidence.as_deref(),
            Some("https://example.com/org/repo/pull/482 merged")
        );
    }

    #[test]
    fn parse_line_reads_a_checked_row_without_the_evidence_marker() {
        let row = parse_line("- [x] 2.1 Ship the thing").unwrap();
        assert_eq!(row.id, "2.1");
        assert!(row.checked);
        assert_eq!(row.title, "Ship the thing");
        assert_eq!(
            row.evidence, None,
            "no ` — ✅ ` marker present, so no evidence — never a crash"
        );
    }

    #[test]
    fn parse_line_reads_an_untouched_open_row() {
        let row = parse_line("- [ ] 1.5 Not started yet").unwrap();
        assert_eq!(row.id, "1.5");
        assert!(!row.checked);
        assert_eq!(row.annotation, None);
        assert_eq!(row.title, "Not started yet");
        assert_eq!(row.evidence, None);
    }

    #[test]
    fn parse_line_reads_a_deferred_row() {
        let row =
            parse_line("- [ ] 1.3 **DEFERRED to §2.1** Backfill the legacy schema shim (blocked)")
                .unwrap();
        assert_eq!(row.id, "1.3");
        assert!(!row.checked);
        assert_eq!(
            row.annotation,
            Some(Annotation::Deferred {
                to: "2.1".to_string()
            })
        );
        assert_eq!(row.title, "Backfill the legacy schema shim (blocked)");
        assert_eq!(row.evidence, None);
    }

    #[test]
    fn parse_line_reads_a_dropped_row() {
        let row = parse_line("- [ ] 1.4 **DROPPED** Patch the old formatter in place").unwrap();
        assert_eq!(row.id, "1.4");
        assert!(!row.checked);
        assert_eq!(row.annotation, Some(Annotation::Dropped));
        assert_eq!(row.title, "Patch the old formatter in place");
    }

    #[test]
    fn parse_line_returns_none_for_non_checkbox_lines() {
        assert!(parse_line("## 1. A heading").is_none());
        assert!(parse_line("").is_none());
        assert!(parse_line("some prose about the fixture").is_none());
    }

    #[test]
    fn parse_line_returns_none_for_a_malformed_bracket() {
        assert!(parse_line("- [z] 1.1 not a real checkbox state").is_none());
    }

    #[test]
    fn parse_line_returns_none_when_the_id_token_is_missing() {
        assert!(parse_line("- [ ] ").is_none());
        assert!(parse_line("- [ ]").is_none());
    }

    #[test]
    fn parse_line_tolerates_a_non_numeric_id_token() {
        // The base row shape doesn't itself demand a numeric id — that
        // grammar is `is_task_number`'s job, checked by a consumer
        // deriving `task_id`, not by `parse_line` (malformed evidence is
        // no evidence, never a crash at the row-parsing layer).
        let row = parse_line("- [ ] not-a-number Some title").unwrap();
        assert_eq!(row.id, "not-a-number");
    }

    // ── format_line round-trip (spec.md "Round-tripping every recognized row shape") ──

    #[test]
    fn round_trips_an_open_checkbox() {
        let line = "- [ ] 3.1 Implement the checkbox grammar parser + writer";
        let row = parse_line(line).expect("recognized open row");
        assert!(!row.checked);
        assert_eq!(row.id, "3.1");
        assert_eq!(row.annotation, None);
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn round_trips_a_flipped_checkbox_with_evidence_suffix() {
        let line = "- [x] 3.2 Implement canon tasks done — ✅ cargo test -p canon-gate: 40 passed";
        let row = parse_line(line).expect("recognized done row");
        assert!(row.checked);
        assert_eq!(row.title, "Implement canon tasks done");
        assert_eq!(
            row.evidence.as_deref(),
            Some("cargo test -p canon-gate: 40 passed")
        );
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn round_trips_a_deferred_row() {
        let line = "- [ ] 3.5 **DEFERRED to §4.2** Ship the CLI wiring";
        let row = parse_line(line).expect("recognized deferred row");
        assert_eq!(
            row.annotation,
            Some(Annotation::Deferred {
                to: "4.2".to_string()
            })
        );
        assert_eq!(row.title, "Ship the CLI wiring");
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn round_trips_a_dropped_row_with_no_trailing_title() {
        let line = "- [ ] 3.7 **DROPPED**";
        let row = parse_line(line).expect("recognized dropped row with empty title");
        assert_eq!(row.title, "");
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn round_trips_an_indented_row() {
        let line = "  - [ ] 3.1.1 A nested sub-task";
        let row = parse_line(line).expect("recognized indented row");
        assert_eq!(row.indent, "  ");
        assert_eq!(format_line(&row), line);
    }

    // ── covers segment (design s20 Decision 2) ──

    #[test]
    fn round_trips_a_covers_segment_with_evidence() {
        let line = "- [x] 3.2 Implement the widget renderer [covers: wall.render.01, wall.render.02] — ✅ crates/app/src/widget.rs";
        let row = parse_line(line).expect("recognized covers row");
        assert_eq!(row.title, "Implement the widget renderer");
        assert_eq!(
            row.scenario_refs,
            vec![
                ScenarioId::parse("wall.render.01").unwrap(),
                ScenarioId::parse("wall.render.02").unwrap()
            ]
        );
        assert!(row.malformed_scenario_refs.is_empty());
        assert_eq!(row.evidence.as_deref(), Some("crates/app/src/widget.rs"));
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn round_trips_a_covers_and_deferred_row() {
        let line = "- [ ] 4.1 **DEFERRED to §5** Wire the audio bus [covers: wall.audio.03]";
        let row = parse_line(line).expect("recognized deferred+covers row");
        assert_eq!(
            row.annotation,
            Some(Annotation::Deferred {
                to: "5".to_string()
            })
        );
        assert_eq!(row.title, "Wire the audio bus");
        assert_eq!(
            row.scenario_refs,
            vec![ScenarioId::parse("wall.audio.03").unwrap()]
        );
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn a_row_without_a_covers_segment_has_empty_scenario_refs() {
        let row = parse_line("- [ ] 1.5 Not started yet").unwrap();
        assert!(row.scenario_refs.is_empty());
        assert!(row.malformed_scenario_refs.is_empty());
    }

    #[test]
    fn one_malformed_covers_token_is_dropped_but_the_others_and_the_row_survive() {
        let line = "- [ ] 5.1 Cover several scenarios [covers: wall.render.01, not-a-scenario-id, wall.render.02]";
        let row = parse_line(line).expect("recognized covers row despite one malformed token");
        assert_eq!(row.title, "Cover several scenarios");
        assert_eq!(
            row.scenario_refs,
            vec![
                ScenarioId::parse("wall.render.01").unwrap(),
                ScenarioId::parse("wall.render.02").unwrap()
            ]
        );
        assert_eq!(
            row.malformed_scenario_refs,
            vec!["not-a-scenario-id".to_string()]
        );
        // The malformed token, and the original interleaved order, must
        // survive byte-identically on rewrite (s20 Decision 2 review).
        assert_eq!(
            format_line(&row),
            line,
            "format_line must never drop an operator-authored malformed covers token"
        );
    }

    #[test]
    fn format_line_never_drops_a_malformed_covers_token_even_when_only_malformed_tokens_are_present()
     {
        let line = "- [ ] 5.4 Cover nothing real [covers: not-a-scenario-id, also-not-one]";
        let row =
            parse_line(line).expect("recognized covers row despite every token being malformed");
        assert!(row.scenario_refs.is_empty());
        assert_eq!(
            row.malformed_scenario_refs,
            vec!["not-a-scenario-id".to_string(), "also-not-one".to_string()]
        );
        assert_eq!(
            format_line(&row),
            line,
            "an all-malformed covers bracket must still round-trip verbatim"
        );
    }

    #[test]
    fn an_empty_covers_bracket_is_left_as_title_prose() {
        let line = "- [ ] 5.2 Some task [covers: ]";
        let row = parse_line(line).expect("recognized as a plain row, bracket unrecognized");
        assert_eq!(row.title, "Some task [covers: ]");
        assert!(row.scenario_refs.is_empty());
        assert!(row.malformed_scenario_refs.is_empty());
        assert_eq!(format_line(&row), line);
    }

    #[test]
    fn an_unbalanced_covers_bracket_is_left_as_title_prose() {
        let line = "- [ ] 5.3 Some task [covers: wall.render.01";
        let row = parse_line(line).expect("recognized as a plain row, bracket unrecognized");
        assert_eq!(row.title, "Some task [covers: wall.render.01");
        assert!(row.scenario_refs.is_empty());
        assert!(row.malformed_scenario_refs.is_empty());
        assert_eq!(format_line(&row), line);
    }

    // ── is_task_number ──

    #[test]
    fn is_task_number_accepts_plain_and_dotted_integers() {
        assert!(is_task_number("1"));
        assert!(is_task_number("1.1"));
        assert!(is_task_number("6.2.3"));
    }

    #[test]
    fn is_task_number_rejects_non_numeric_or_empty_segments() {
        assert!(!is_task_number(""));
        assert!(!is_task_number("1."));
        assert!(!is_task_number(".1"));
        assert!(!is_task_number("1.a"));
        assert!(!is_task_number("not-a-number"));
    }

    // ── task_id_for ──

    #[test]
    fn task_id_for_derives_the_change_id_hash_n_key() {
        let change_id = ChangeId::parse("add-widget").unwrap();
        let task_id = task_id_for(&change_id, "1.2")
            .expect("valid change_id + numeric row id derives a task_id");
        assert_eq!(task_id.as_str(), "add-widget#1.2");
    }

    #[test]
    fn task_id_for_is_none_when_the_row_id_is_not_a_task_number() {
        let change_id = ChangeId::parse("add-widget").unwrap();
        assert!(task_id_for(&change_id, "not-a-number").is_none());
        assert!(task_id_for(&change_id, "").is_none());
    }

    // ── marker_text ──

    #[test]
    fn marker_text_round_trips_through_parse_annotation() {
        assert_eq!(Annotation::Dropped.marker_text(), "**DROPPED**");
        assert_eq!(
            Annotation::Deferred {
                to: "4.2".to_string()
            }
            .marker_text(),
            "**DEFERRED to §4.2**"
        );
    }

    // ── resolve_declared_deps (s37 execution-graph-topology) ──

    fn known_rows(rows: &[&str]) -> BTreeSet<String> {
        rows.iter().map(std::string::ToString::to_string).collect()
    }

    #[test]
    fn resolve_declared_deps_maps_known_row_tokens_onto_join_spine_task_ids() {
        let change_id = ChangeId::parse("add-widget").unwrap();
        let self_id = task_id_for(&change_id, "6.3").unwrap();
        let known = known_rows(&["6.1", "6.2", "6.3"]);

        let (resolved, unresolvable) = resolve_declared_deps(
            &change_id,
            &self_id,
            &["6.2".to_string(), "6.1".to_string()],
            &known,
        );
        assert_eq!(
            resolved
                .iter()
                .map(canon_model::TaskId::as_str)
                .collect::<Vec<_>>(),
            vec!["add-widget#6.2", "add-widget#6.1"],
            "first-seen order, never re-sorted"
        );
        assert!(unresolvable.is_empty());
    }

    #[test]
    fn resolve_declared_deps_drops_a_token_naming_no_row_this_change_has_and_hands_it_back() {
        let change_id = ChangeId::parse("add-widget").unwrap();
        let self_id = task_id_for(&change_id, "1.1").unwrap();
        let known = known_rows(&["1.1", "1.2"]);

        let (resolved, unresolvable) = resolve_declared_deps(
            &change_id,
            &self_id,
            &["1.2".to_string(), "9.9".to_string()],
            &known,
        );
        assert_eq!(
            resolved
                .iter()
                .map(canon_model::TaskId::as_str)
                .collect::<Vec<_>>(),
            vec!["add-widget#1.2"],
            "the well-formed sibling still resolves"
        );
        assert_eq!(
            unresolvable,
            vec!["9.9".to_string()],
            "the unresolvable token is handed back for a named diagnostic, never silently swallowed"
        );
    }

    #[test]
    fn resolve_declared_deps_drops_a_self_reference_silently_and_deduplicates() {
        let change_id = ChangeId::parse("add-widget").unwrap();
        let self_id = task_id_for(&change_id, "2.1").unwrap();
        let known = known_rows(&["2.1", "2.4"]);

        let (resolved, unresolvable) = resolve_declared_deps(
            &change_id,
            &self_id,
            &["2.1".to_string(), "2.4".to_string(), "2.4".to_string()],
            &known,
        );
        assert_eq!(
            resolved
                .iter()
                .map(canon_model::TaskId::as_str)
                .collect::<Vec<_>>(),
            vec!["add-widget#2.4"],
            "a repeated reference is carried once"
        );
        assert!(
            unresolvable.is_empty(),
            "a row citing its own number is not an operator mistake, so never a diagnostic"
        );
    }

    #[test]
    fn resolve_declared_deps_over_no_refs_is_an_empty_vec_and_no_diagnostic() {
        let change_id = ChangeId::parse("add-widget").unwrap();
        let self_id = task_id_for(&change_id, "1.1").unwrap();
        let (resolved, unresolvable) =
            resolve_declared_deps(&change_id, &self_id, &[], &known_rows(&["1.1"]));
        assert!(resolved.is_empty());
        assert!(unresolvable.is_empty());
    }
}
