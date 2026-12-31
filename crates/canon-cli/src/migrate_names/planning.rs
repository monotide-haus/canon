//! Computing the renaming: the files to move, the rows to re-key and what refuses it.

use canon_model::EvidenceRecord;
use canon_model::RecordKind;
use canon_model::layout;
use canon_store::git::GitCall;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::RowRekey;
use canon_store::tier::StoredRow;
use serde_json::Value;
use sha2::Sha256;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use super::FileMove;
use super::OldEvidence;
use super::Plan;
use super::RowPlan;
use super::v029;
use sha2::Digest as _;

// ---------------------------------------------------------------- planning

/// The tier roots a 0.29 ledger can sit in, with the ledger first.
pub(crate) fn roots(ledger: &Path) -> Vec<PathBuf> {
    let mut roots = vec![ledger.to_path_buf()];
    roots.extend(canon_store::archive::archive_root_of(ledger));
    roots.push(ledger.join("_staging"));
    roots
}

pub(crate) fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        match entry.file_type() {
            Ok(t) if t.is_dir() && entry.file_name() != "_staging" => {
                files_under(&entry.path(), out);
            }
            Ok(t) if t.is_file() => out.push(entry.path()),
            _ => {}
        }
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The core kind a `kind=<dir>` directory holds, spelled the 0.29 or the 0.30 way.
fn core_kind(dir: &str) -> Option<RecordKind> {
    if dir == "evidence_record" {
        return Some(RecordKind::Evidence);
    }
    RecordKind::ALL.into_iter().find(|k| k.as_str() == dir)
}

/// The plan for `repo` (module doc).
pub fn plan(repo: &Path) -> Result<Plan, String> {
    let ledger = canon_gate::GateCtx::from_repo(repo).ledger_root;
    let mut plan = Plan::default();
    plan_files(repo, &ledger, &mut plan)?;
    plan.gitignore_lines = std::fs::read_to_string(repo.join(".gitignore")).map_or_default(|t| {
        t.lines()
            .enumerate()
            .filter(|(_, l)| {
                !l.trim_start().starts_with('#')
                    && l.contains(canon_store::partition::LEGACY_KIND_DIR)
            })
            .map(|(i, _)| i + 1)
            .collect()
    });
    plan_database(repo, &mut plan)?;
    Ok(plan)
}

/// A record file's new name and, for evidence, its rewritten body.
struct Renamed {
    to: PathBuf,
    bytes: Option<Vec<u8>>,
    evidence: Option<OldEvidence>,
}

fn rename_one(
    root: &Path,
    relative: &Path,
    kind_dir: &str,
    old_bytes: &[u8],
) -> Result<Renamed, String> {
    let shown = relative.display();
    let body: Value = serde_json::from_slice(old_bytes).map_err(|e| {
        format!("`{shown}` is not JSON ({e}); fix or remove it, then run `canon migrate` again")
    })?;
    if let Some(kind) = core_kind(kind_dir) {
        let old_kind = if kind == RecordKind::Evidence {
            v029::EVIDENCE_KIND
        } else {
            kind.as_str()
        };
        if body.get("kind").and_then(Value::as_str) != Some(old_kind) {
            return Err(format!(
                "`{shown}` sits under `kind={kind_dir}/` but its body's `kind` is {:?}; fix or remove it, then run `canon migrate` again",
                body.get("kind")
            ));
        }
        let mut new_body = body.clone();
        let mut evidence = None;
        let mut bytes = None;
        if kind == RecordKind::Evidence {
            new_body["kind"] = Value::String(RecordKind::Evidence.as_str().to_string());
            let typed: EvidenceRecord = serde_json::from_value(new_body.clone()).map_err(|e| format!("`{shown}` is not an evidence record canon can read ({e}); fix or remove it, then run `canon migrate` again"))?;
            evidence = Some(OldEvidence {
                key: v029::evidence_key(&body),
                file_digest: v029::digest12(&body),
                typed_digest: v029::typed_digest12(&typed),
                body_sha256: sha256_hex(old_bytes),
            });
            bytes = Some(serde_json::to_vec_pretty(&new_body).map_err(|e| e.to_string())?);
        }
        let name = canon_store::partition::resolve_name(kind, &new_body)
            .map_err(|e| format!("`{shown}` has no name under the 0.30 rule: {}; fix or remove it, then run `canon migrate` again", e.detail))?;
        return Ok(Renamed {
            to: root.join(name.relative_path(kind.as_str(), "json")),
            bytes,
            evidence,
        });
    }
    // A plugin overlay kind: `kind=<namespace>.<kind>/<join-key values joined by __>__<digest12>.json`.
    let stem = relative
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let Some((key, _)) = stem.rsplit_once("__") else {
        return Err(format!("`{shown}` has no `__<digest12>` suffix"));
    };
    let parts: Vec<String> = key.split("__").map(str::to_string).collect();
    canon_store::partition::overlay_key_matches_body(&parts, &body).map_err(|e| {
        format!(
            "`{shown}`: {}; fix or remove it, then run `canon migrate` again",
            e.detail
        )
    })?;
    let components = canon_store::partition::overlay_components(&parts).map_err(|e| e.detail)?;
    let name = layout::name(&components, &canon_store::partition::content_digest(&body));
    Ok(Renamed {
        to: root.join(name.relative_path(kind_dir, "json")),
        bytes: None,
        evidence: None,
    })
}

fn plan_files(repo: &Path, ledger: &Path, plan: &mut Plan) -> Result<(), String> {
    let mut moves: Vec<FileMove> = Vec::new();
    let mut destinations: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    let mut staged: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut committed_staging_ids: BTreeSet<String> = BTreeSet::new();
    for root in roots(ledger) {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut dirs: Vec<_> = entries
            .flatten()
            .filter(|e| {
                e.file_type().is_ok_and(|t| t.is_dir())
                    && e.file_name().to_string_lossy().starts_with("kind=")
            })
            .collect();
        dirs.sort_by_key(std::fs::DirEntry::file_name);
        let is_staging = root.file_name().is_some_and(|n| n == "_staging");
        for dir in dirs {
            let kind_dir = dir
                .file_name()
                .to_string_lossy()
                .trim_start_matches("kind=")
                .to_string();
            let mut files = Vec::new();
            files_under(&dir.path(), &mut files);
            // The files of a kind canon no longer has are never renamed or refused: nothing reads them.
            if canon_store::tier::is_former_kind(&kind_dir) {
                continue;
            }
            for file in files {
                let relative = file.strip_prefix(&root).unwrap_or(&file).to_path_buf();
                if file.extension().is_none_or(|e| e != "json")
                    || !canon_store::partition::is_029_path(&relative)
                {
                    continue;
                }
                let old_bytes = canon_store::eio::read(&file)
                    .map_err(|e| format!("cannot read `{}`: {e}", rel(repo, &file)))?;
                let renamed = rename_one(&root, &relative, &kind_dir, &old_bytes)?;
                let new_bytes = renamed.bytes.clone().unwrap_or_else(|| old_bytes.clone());
                match destinations.get(&renamed.to) {
                    Some(held) if *held != new_bytes => {
                        return Err(format!(
                            "`{}` and another file would both be named `{}` with different content (an 8-hex digest collision); nothing was moved",
                            rel(repo, &file),
                            rel(repo, &renamed.to)
                        ));
                    }
                    _ => {}
                }
                if renamed.to.exists()
                    && std::fs::read(&renamed.to).ok().as_deref() != Some(new_bytes.as_slice())
                {
                    return Err(format!(
                        "`{}` would move to `{}`, which already exists with other content; nothing was moved",
                        rel(repo, &file),
                        rel(repo, &renamed.to)
                    ));
                }
                destinations.insert(renamed.to.clone(), new_bytes);
                if let Ok(body) = serde_json::from_slice::<Value>(&old_bytes) {
                    if is_staging {
                        staged.push((file.clone(), old_bytes.clone()));
                    } else if let Some(id) = body.get("staging_id").and_then(Value::as_str) {
                        committed_staging_ids.insert(id.to_string());
                    }
                }
                moves.push(FileMove {
                    from: rel(repo, &file),
                    to: rel(repo, &renamed.to),
                    rewritten: renamed.bytes.is_some(),
                    tracked: false,
                    evidence: renamed.evidence,
                    new_bytes: renamed.bytes.unwrap_or_default(),
                });
            }
        }
    }
    // An interrupted promote: a committed record whose `staging_id` is the digest of a staged body.
    for (path, bytes) in staged {
        if let Ok(body) = serde_json::from_slice::<Value>(&bytes) {
            let id = v029::digest12(&body);
            if committed_staging_ids.contains(&id) {
                return Err(format!(
                    "`{}` is staged and a committed record names it as its `staging_id` ({id}): a promote was interrupted. Finish it with the 0.29 `canon gate promote` (or remove the staged copy), then run `canon migrate` again",
                    rel(repo, &path)
                ));
            }
        }
    }
    let tracked = git_tracked(
        repo,
        &moves.iter().map(|m| m.from.clone()).collect::<Vec<_>>(),
    );
    for file in &mut moves {
        file.tracked = tracked.contains(&file.from);
    }
    plan.moves = moves;
    Ok(())
}

/// The repo-relative paths among `paths` that git tracks (none outside a work tree).
fn git_tracked(repo: &Path, dirs_or_files: &[String]) -> BTreeSet<String> {
    if dirs_or_files.is_empty() {
        return BTreeSet::new();
    }
    let kind_dirs: BTreeSet<String> = dirs_or_files
        .iter()
        .filter_map(|p| {
            p.find("/kind=")
                .map(|i| p[..i + 1 + p[i + 1..].find('/').unwrap_or(p.len() - i - 1)].to_string())
        })
        .collect();
    let Ok(out) = GitCall::new(repo)
        .args(["ls-files", "-z", "--"])
        .args(&kind_dirs)
        .tree_listing()
        .run()
    else {
        return BTreeSet::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// The new key and body of one progress-store row, or why it has none.
fn rekey_row(row: &StoredRow) -> Result<Option<RowRekey>, String> {
    let (kind, mut body) = (row.kind.clone(), row.body.clone());
    let new_kind = if kind == v029::EVIDENCE_KIND {
        RecordKind::Evidence.as_str().to_string()
    } else {
        kind.clone()
    };
    if kind == v029::EVIDENCE_KIND {
        body["kind"] = Value::String(new_kind.clone());
    }
    let Some(record_kind) = RecordKind::ALL.into_iter().find(|k| k.as_str() == new_kind) else {
        return Ok(None);
    };
    let name = canon_store::partition::resolve_name(record_kind, &body).map_err(|e| {
        format!(
            "row {}:{}:{} has no name under the 0.30 rule: {}",
            row.kind, row.id, row.digest, e.detail
        )
    })?;
    let to = (new_kind, name.key, name.digest);
    let from = (row.kind.clone(), row.id.clone(), row.digest.clone());
    Ok((from != to || body != row.body).then_some(RowRekey { from, to, body }))
}

fn plan_rows(rows: Vec<StoredRow>) -> Result<Option<RowPlan>, String> {
    let mut plan = RowPlan::default();
    let mut taken: BTreeMap<(String, String, String), Value> = rows
        .iter()
        .map(|r| {
            (
                (r.kind.clone(), r.id.clone(), r.digest.clone()),
                r.body.clone(),
            )
        })
        .collect();
    for row in &rows {
        let Some(rekey) = rekey_row(row)? else {
            continue;
        };
        if rekey.from != rekey.to {
            if let Some(held) = taken.get(&rekey.to)
                && *held != rekey.body
            {
                return Err(format!(
                    "row {}:{}:{} would take the key of another row with different content",
                    row.kind, row.id, row.digest
                ));
            }
            taken.remove(&rekey.from);
            taken.insert(rekey.to.clone(), rekey.body.clone());
        }
        plan.old_bodies.push(row.body.clone());
        plan.rekeys.push(rekey);
    }
    Ok((!plan.rekeys.is_empty()).then_some(plan))
}

/// Step 5: the rows of the progress database, read where it is before the progress step moves it.
fn plan_database(repo: &Path, plan: &mut Plan) -> Result<(), String> {
    let path = crate::migrate_progress::db_for_plan(repo);
    if !path.is_file() {
        return Ok(());
    }
    let tier = SqliteTier::connect_read_only(&path)
        .map_err(|e| format!("cannot open {}: {e}", rel(repo, &path)))?;
    let rows = tier.all_rows().map_err(|e| e.to_string())?;
    if let Some(rows) = plan_rows(rows)? {
        plan.sqlite = Some(rows);
    }
    Ok(())
}
