//! The overlay records of a tier: one namespaced kind, one directory, one file for each digest.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use canon_model::FailureClass;
use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};

use super::{GitTier, ScanResult, at_file};
use crate::partition::content_digest;
use crate::tier::StoreError;
#[cfg(doc)]
use crate::tier::{Tier, WriteReceipt};
#[cfg(doc)]
use canon_model::envelope_check::validate_kind_matches_content;

/// A `kind=<x>/` directory [`GitTier::scan_corpus`] found whose `<x>`
/// does not match any of `RecordKind`'s twelve closed core kinds
/// (scenario-spine-layout spec) — skipped wholesale, reported here
/// rather than descended into or folded into `violations`. The
/// forward-compat seam that lets a future s16 plugin kind coexist
/// without breaking an s15 consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignNamespace {
    /// The `kind=<x>/` directory's `<x>` portion.
    pub kind: String,
}

/// [`GitTier::write_namespaced`]'s outcome -- [`WriteReceipt`]'s
/// namespaced-kind analog: same `location`/`digest`/`deduped` shape, but
/// `namespaced_kind: String` in place of `kind: RecordKind` (s16
/// design.md D1: an overlay's on-disk kind is "a plain string, never a
/// `RecordKind` variant", which `WriteReceipt.kind`'s closed
/// `RecordKind` type structurally cannot represent). A distinct type
/// rather than widening `WriteReceipt.kind`'s type: `WriteReceipt` is
/// shared by every `Tier::write` implementation across all three tiers
/// (git/pg/r2) for the twelve CLOSED core kinds -- widening it would
/// touch the frozen typed `Tier::write`/`read` core path this change's
/// own non-goals protect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespacedWriteReceipt {
    pub namespaced_kind: String,
    /// The git-tier-relative location the record was (or already was)
    /// stored at -- `kind={namespaced_kind}/{natural_key}__{digest12}.json`.
    pub location: String,
    pub digest: String,
    /// `true` when this write found the identical digest already
    /// present at the resolved location and performed no new write --
    /// UNLIKE `WriteReceipt`'s own doc comment ("`GitTier::write` never
    /// sets this: a git-tier duplicate-path write is a hard error
    /// instead"), `write_namespaced` DOES dedup on an exact path match:
    /// since the path's own suffix IS the content digest
    /// (`partition.rs` module doc), a path that already exists is, by
    /// construction, byte-identical content (the same reasoning
    /// `R2Tier::write` documents) -- so a repeatable overlay-sync run
    /// (`canon plugins sync`, out of this change's scope) writes zero
    /// new records over an already-synced corpus, never erroring.
    pub deduped: bool,
}

/// F1's store-layer defense-in-depth: the namespaced-kind generalization
/// of [`validate_kind_matches_content`]'s
/// directory/content-kind invariant for the twelve closed core kinds --
/// an overlay body's OWN top-level `kind` field must equal
/// `namespaced_kind`, the `kind=<namespaced_kind>/` directory a caller
/// (`write_namespaced` on write, `scan_namespaced_kind` on scan) already
/// knows this record either belongs to or is about to be written under.
/// A misdeclared/mismatched `kind` is a `layout` violation, exactly the
/// same subject/class core's own check reports for the twelve closed
/// kinds -- an overlay can never live under `kind=<ns>.<kind>/` while
/// its own body claims a different kind, at either half of this
/// primitive.
fn validate_namespaced_kind_matches_content(
    namespaced_kind: &str,
    json: &serde_json::Value,
) -> Result<(), EvidenceViolation> {
    match json.get("kind").and_then(serde_json::Value::as_str) {
        Some(found) if found == namespaced_kind => Ok(()),
        Some(found) => Err(EvidenceViolation::new(
            FailureClass::Malformed,
            "layout",
            format!(
                "directory `kind={namespaced_kind}/` but overlay body's own `kind` is `{found}`"
            ),
        )),
        None => Err(EvidenceViolation::new(
            FailureClass::Malformed,
            "kind",
            "missing or non-string `kind` field",
        )),
    }
}

impl GitTier {
    /// Generalizes [`Tier::write`]'s digest-suffix + append-only
    /// algorithm off an arbitrary namespaced-kind STRING instead of the
    /// closed [`RecordKind`] enum (s16 design.md D4, tasks.md 2.1) --
    /// the storage primitive a plugin-aware writer (`canon-plugin`, out
    /// of this crate) targets for an overlay record whose on-disk kind
    /// (`<namespace>.<kind>`) is a plugin-declared string, never one of
    /// the twelve core kinds. Path:
    /// `kind={namespaced_kind}/{natural_key}__{digest12}.json`.
    ///
    /// `natural_key` is NOT re-derived here (unlike `write`'s
    /// `resolve_partition`, which extracts a record's natural key from
    /// its OWN content via a per-`RecordKind` match arm) -- this
    /// function has no schema for an arbitrary namespaced kind, so the
    /// caller derives it from the validated body's own join-key field
    /// values FIRST (design.md D4: "mirroring canon-store core's
    /// `resolve_partition`, which derives a record's on-disk path FROM
    /// the record's own fields, never from an out-of-band argument").
    /// [`crate::partition::natural_key_matches_body`] is this
    /// function's OWN defense-in-depth check that the supplied
    /// `natural_key` genuinely traces back to `body`'s own content --
    /// generalized WITHOUT requiring the join-key field NAMES this
    /// function (unlike its canon-plugin caller) never receives.
    ///
    /// REJECTS, loud, BEFORE constructing any filesystem path: a
    /// `namespaced_kind` colliding with a core `RecordKind`, a
    /// `namespaced_kind`/`natural_key` failing the path-safety grammar,
    /// a `natural_key` disagreeing with `body`'s own content (tasks.md
    /// 2.3), or `body`'s own top-level `kind` field disagreeing with
    /// `namespaced_kind` itself (F1's store-layer defense in depth,
    /// [`validate_namespaced_kind_matches_content`]).
    ///
    /// An EXISTING resolved path is NOT automatically an error here
    /// (unlike `write`'s "a git-tier duplicate-path write is a hard
    /// error" -- git-tier-layout-enforcement spec): since the path's own
    /// suffix IS the content digest (`partition.rs` module doc), a path
    /// that already exists is EXPECTED to be byte-identical content
    /// (the same reasoning `R2Tier::write` documents), so a genuinely
    /// matching resubmission reports `deduped: true` and performs no new
    /// write -- the idempotence a repeatable overlay-sync run needs
    /// (design.md testing section: "run twice over an unchanged
    /// inventory writes zero new overlay records"). That expectation is
    /// VERIFIED, never assumed: the existing file's own bytes are read
    /// and compared against the incoming `body` before this function
    /// ever reports success over them -- a 12-hex-digest collision or a
    /// hand-tampered file at the SAME path holding DIFFERENT content is
    /// a loud `StoreError::Layout`, never a silent `deduped: true`.
    pub fn write_namespaced(
        &self,
        namespaced_kind: &str,
        key: &[String],
        body: RawRecord,
    ) -> Result<NamespacedWriteReceipt, StoreError> {
        self.write_namespaced_batch(namespaced_kind, &[(key, &body)])
            .pop()
            .expect("one answer for one record")
    }

    /// [`GitTier::write_namespaced`] for many records of one kind, `(natural_key, body)`: one answer for each, in order, a
    /// record that is refused or cannot be written leaving the others as they are. The files are synced together
    /// ([`crate::atomic::write_atomic_all`]), so none is known to be on disk before the call returns.
    pub fn write_namespaced_batch(
        &self,
        namespaced_kind: &str,
        records: &[(&[String], &RawRecord)],
    ) -> Vec<Result<NamespacedWriteReceipt, StoreError>> {
        // what this call is about to write: a second record of one path is a resubmission of the first, or a conflict
        let mut planned: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
        let mut answers: Vec<_> = records
            .iter()
            .map(|(key, body)| {
                let (mut receipt, absolute, canonical) =
                    self.plan_namespaced(namespaced_kind, key, body)?;
                if !receipt.deduped {
                    match planned.entry(absolute) {
                        Entry::Vacant(free) => {
                            free.insert(canonical);
                        }
                        Entry::Occupied(taken) if *taken.get() == canonical => {
                            receipt.deduped = true;
                        }
                        Entry::Occupied(_) => {
                            return Err(StoreError::KeyConflict {
                                location: receipt.location,
                            });
                        }
                    }
                }
                Ok(receipt)
            })
            .collect();
        let files: Vec<(&Path, &[u8])> = planned
            .iter()
            .map(|(path, bytes)| (path.as_path(), bytes.as_slice()))
            .collect();
        let failed: HashMap<&Path, std::io::Error> = files
            .iter()
            .zip(crate::atomic::write_atomic_all(&files))
            .filter_map(|((path, _), written)| written.err().map(|e| (*path, e)))
            .collect();
        if !failed.is_empty() {
            for answer in &mut answers {
                let Ok(receipt) = answer else { continue };
                if let Some(e) = failed.get(self.absolute(Path::new(&receipt.location)).as_path()) {
                    *answer = Err(std::io::Error::new(e.kind(), e.to_string()).into());
                }
            }
        }
        // A record found written may be one whose call ended before its directories were synced.
        let found: BTreeSet<PathBuf> = answers
            .iter()
            .flatten()
            .filter(|receipt| receipt.deduped)
            .flat_map(|receipt| Path::new(&receipt.location).ancestors().skip(1))
            .map(|dir| self.root.join(dir))
            .collect();
        for dir in &found {
            let Err(e) = crate::atomic::sync_dir(dir) else {
                continue;
            };
            for answer in &mut answers {
                if answer.as_ref().is_ok_and(|receipt| {
                    receipt.deduped && self.absolute(Path::new(&receipt.location)).starts_with(dir)
                }) {
                    *answer = Err(std::io::Error::new(e.kind(), e.to_string()).into());
                }
            }
        }
        answers
    }

    /// What [`GitTier::write_namespaced`] would do, without writing: the
    /// same validation and the same refusal, and the receipt it would
    /// return (`deduped` when the identical record is already stored).
    pub fn check_namespaced(
        &self,
        namespaced_kind: &str,
        key: &[String],
        body: &RawRecord,
    ) -> Result<NamespacedWriteReceipt, StoreError> {
        self.plan_namespaced(namespaced_kind, key, body)
            .map(|(receipt, _, _)| receipt)
    }

    fn plan_namespaced(
        &self,
        namespaced_kind: &str,
        key: &[String],
        body: &RawRecord,
    ) -> Result<(NamespacedWriteReceipt, PathBuf, Vec<u8>), StoreError> {
        crate::partition::validate_namespaced_kind(namespaced_kind)?;
        let components = crate::partition::overlay_components(key)?;
        crate::partition::overlay_key_matches_body(key, &body.0)?;
        validate_namespaced_kind_matches_content(namespaced_kind, &body.0)?;

        let digest = content_digest(&body.0);
        let relative =
            canon_model::layout::name(&components, &digest).relative_path(namespaced_kind, "json");
        let absolute = self.absolute(&relative);

        // The canonical bytes this write would produce. `serde_json::Value`
        // is a `BTreeMap` workspace-wide (no `preserve_order` feature), so
        // `to_vec_pretty` is DETERMINISTIC for a given Value -- the same
        // sorted-key form `content_digest` hashes over. Dedup compares and
        // the write emits exactly these bytes, so a genuine idempotent
        // resubmission is always byte-identical while any file at the path
        // that is NOT the canonical serialization (an 8-hex digest collision,
        // or a tampered / hand-edited / non-canonical file) is caught.
        let canonical = serde_json::to_vec_pretty(&body.0)?;

        let deduped = absolute.exists();
        if deduped && std::fs::read(&absolute)? != canonical {
            return Err(StoreError::KeyConflict {
                location: relative.display().to_string(),
            });
        }
        let receipt = NamespacedWriteReceipt {
            namespaced_kind: namespaced_kind.to_string(),
            location: relative.display().to_string(),
            digest,
            deduped,
        };
        Ok((receipt, absolute, canonical))
    }

    /// [`GitTier::write_namespaced`]'s read-side twin (s16 tasks.md
    /// 2.2), mirroring [`GitTier::scan_kind_where`]'s walk over an
    /// arbitrary namespaced-kind STRING instead of a closed
    /// [`RecordKind`]. Rejects the SAME `namespaced_kind` collision/
    /// grammar violations `write_namespaced` does (tasks.md 2.3, defense
    /// in depth) before touching disk.
    ///
    /// Unlike `scan_kind_where`, this cannot validate a found record's
    /// full expected relative path (that needs `resolve_partition`'s
    /// per-`RecordKind` natural-key extraction, unavailable for an
    /// arbitrary namespaced kind) -- instead it validates the THREE
    /// things that generalize without a schema, every one of them the
    /// CANONICAL path shape `write_namespaced` itself constructs
    /// (`kind={namespaced_kind}/{natural_key}__{digest12}.json`, no
    /// nested subdirectory): (1) the path is FLAT, exactly one
    /// component below `kind={namespaced_kind}/` -- a nested path (e.g.
    /// an `attic/` subdirectory) is never a record `write_namespaced`
    /// could have produced; (2) the file extension is `.json`; (3) the
    /// filename's own `__{digest12}` suffix is present, exactly 12
    /// lowercase-hex characters, AND agrees with `content_digest` of
    /// the file's OWN parsed content -- the same self-consistency
    /// `write_namespaced` itself just wrote. F1's store-layer defense
    /// in depth ([`validate_namespaced_kind_matches_content`]) also
    /// runs here: a found record whose own body `kind` disagrees with
    /// `namespaced_kind` is excluded too. Any of these failing is
    /// reported as a violation and skipped -- never aborting the rest
    /// of the scan (mirrors `scan_kind_where`'s own skip-not-crash
    /// discipline).
    pub fn scan_namespaced_kind(&self, namespaced_kind: &str) -> Result<ScanResult, StoreError> {
        crate::partition::validate_namespaced_kind(namespaced_kind)?;

        let mut records = Vec::new();
        let mut violations = Vec::new();
        let kind_dir = self.root.join(format!("kind={namespaced_kind}"));
        if !kind_dir.exists() {
            return Ok((records, violations));
        }
        for entry in walkdir::WalkDir::new(&kind_dir)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let absolute = entry.path();
            let relative = absolute
                .strip_prefix(&self.root)
                .expect("walked entries are under root")
                .to_path_buf();

            // F3: the canonical overlay path shape `write_namespaced`
            // writes is FLAT (`kind={namespaced_kind}/{file}.json`, no
            // nested subdirectory below the kind dir) -- a path this
            // shape check rejects can never have come from
            // `write_namespaced` itself, so it is a layout violation,
            // never a candidate record, before its content is even
            // read.
            if relative.components().count() != 2 {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "overlay path is nested under its kind directory -- write_namespaced only ever writes one flat level deep".to_string(),
                ));
                continue;
            }
            if absolute.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "overlay path does not end in `.json`".to_string(),
                ));
                continue;
            }

            let bytes = std::fs::read(absolute)?;
            let json: serde_json::Value = match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    violations.push(EvidenceViolation::new(
                        FailureClass::Malformed,
                        relative.display().to_string(),
                        e.to_string(),
                    ));
                    continue;
                }
            };

            if let Err(violation) = validate_namespaced_kind_matches_content(namespaced_kind, &json)
            {
                violations.push(violation);
                continue;
            }

            let digest = content_digest(&json);
            let stem = absolute
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if crate::partition::is_old_stem(stem) {
                violations.push(crate::partition::old_layout(&relative));
                continue;
            }
            let Some((key, suffix)) = canon_model::layout::split_stem(stem) else {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "filename is not `<key>_<digest8>` (the digest is 8 lowercase-hex characters)"
                        .to_string(),
                ));
                continue;
            };
            if let Err(violation) =
                canon_model::envelope_check::validate_optional_overlay_digest(&json)
            {
                violations.push(at_file(violation, &relative));
                continue;
            }
            if suffix != digest {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    format!("filename digest suffix disagrees with content digest `{digest}`"),
                ));
                continue;
            }
            if !crate::partition::overlay_name_matches_body(key, &json) {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "filename key does not match the join-key field values in the record body"
                        .to_string(),
                ));
                continue;
            }
            records.push((relative, RawRecord(json)));
        }
        Ok((records, violations))
    }

    /// Verify optional JCS `digest` fields across every namespaced overlay kind
    /// directory (`kind=<ns>.<kind>`) without exposing overlay record payloads.
    pub fn verify_overlay_digests(&self) -> Result<Vec<EvidenceViolation>, StoreError> {
        let mut violations = Vec::new();
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(violations),
            Err(source) => {
                return Err(StoreError::Scan {
                    path: self.root.clone(),
                    source,
                });
            }
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(kind_str) = name.strip_prefix("kind=") else {
                continue;
            };
            if RecordKind::ALL.iter().any(|k| k.as_str() == kind_str) {
                continue;
            }
            if let Ok((_, ns_violations)) = self.scan_namespaced_kind(kind_str) {
                for v in ns_violations {
                    if v.class == FailureClass::RecordDigestMismatch {
                        violations.push(v);
                    }
                }
            }
        }
        Ok(violations)
    }
}
