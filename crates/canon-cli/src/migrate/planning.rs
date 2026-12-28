//! What one run of `canon migrate` would do: the plan and the spec roots it moves.

use canon_model::paths;
use serde_yaml::Value;
use std::fs;
use std::path::Component;
use std::path::Path;

use super::preview::rel;
use super::refusal::preview_refusal;
use super::Plan;
use super::RootConfigEdit;
use super::RootMove;
use super::OLD_DEFAULT_ROOT;
use crate::cli_error::CliError;
use crate::skills;
use crate::skills::ProviderOrigin;

/// The plan for `repo` with `canon.yaml` `text`, or its refusal: `SKILLS_TARGET_INVALID` when the skill stub it installs again
/// meets a link canon does not write through (0.52 #181), else the preview's refusal of what the message names.
pub(crate) fn plan(repo: &Path, text: &str) -> Result<Plan, CliError> {
    let refuse = |message: String| {
        preview_refusal(
            message,
            "fix what the message names, then run `canon migrate` again",
        )
    };
    let doc: Value = serde_yaml::from_str(text)
        .map_err(|e| refuse(format!("canon.yaml is not valid YAML: {e}")))?;
    let mut plan = Plan::default();
    plan_roots(repo, &doc, &mut plan).map_err(refuse)?;
    let selection = skills::select_providers(repo, None).map_err(|e| refuse(e.to_string()))?;
    if selection.origin == ProviderOrigin::Lock {
        plan.providers = Some(selection.providers);
    }
    plan.gitignore = crate::init::missing_gitignore_lines(repo)
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    plan.legacy = crate::legacy::plan(repo).map_err(|e| match &e {
        crate::legacy::LegacyError::PlanStub(cause)
            if crate::run::skills::skills_error(cause).code() == "SKILLS_TARGET_INVALID" =>
        {
            crate::run::skills::skills_error(cause)
        }
        _ => refuse(e.to_string()),
    })?;
    plan.lfs_attributes = canon_store::storage::StorageConfig::from_yaml(text)
        .is_ok_and(|storage| storage.attachments == canon_store::storage::Attachments::Lfs)
        && !canon_gate::artifact_store::has_lfs_attributes(repo).unwrap_or(false);
    plan.record_attributes = crate::init::lacks_record_attributes(repo).map_err(|e| {
        refuse(format!(
            "cannot read `{}`: {e}",
            paths::RECORD_ATTRIBUTES_FILE
        ))
    })?;
    Ok(plan)
}

/// `path` relative to `repo`, `/`-separated, without `./` or a trailing
/// `/`; `None` when it leaves the repo.
fn normalized(repo: &Path, path: &Path) -> Option<String> {
    let path = if path.is_absolute() {
        path.strip_prefix(repo).ok()?
    } else {
        path
    };
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

/// [`RootMove`]s for every configured spec root (module doc).
fn plan_roots(repo: &Path, doc: &Value, plan: &mut Plan) -> Result<(), String> {
    // `(entry index, id, root as written)`; `None` index: no `specs:` key.
    let mut entries: Vec<(Option<usize>, String, Option<String>)> = Vec::new();
    match doc.get("specs") {
        None => entries.push((None, "root".to_string(), None)),
        Some(specs) => {
            let roots = specs
                .get("roots")
                .and_then(Value::as_sequence)
                .ok_or("canon.yaml `specs:` has no `roots:` list")?;
            for (index, entry) in roots.iter().enumerate() {
                let id = entry
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("a canon.yaml `specs.roots[]` entry has no `id`")?;
                let root = entry
                    .get("root")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                entries.push((Some(index), id.to_string(), root));
            }
        }
    }
    for (index, id, written) in entries {
        // What 0.16 resolved this entry to.
        let old = written
            .clone()
            .unwrap_or_else(|| OLD_DEFAULT_ROOT.to_string());
        let old_path = repo.join(&old);
        let Some(old_rel) = normalized(repo, &old_path) else {
            continue;
        };
        let moves_home = old_rel == OLD_DEFAULT_ROOT;
        let new_rel = if moves_home {
            paths::SPECS_DIR.to_string()
        } else {
            old_rel.clone()
        };
        let new_path = repo.join(&new_rel);
        let nested = old_path.join("features").join("kind=feature");
        let to = new_path.join("kind=feature");
        let flat = old_path.join("kind=feature");
        let from = if nested.is_dir() {
            nested
        } else if moves_home && flat.is_dir() {
            flat
        } else {
            // Nothing left to move. The files are at `to` and the entry
            // still names `specs` explicitly: an earlier run moved them and
            // stopped before writing canon.yaml, so only that edit is left.
            // (An entry without `root:` already resolves to `.canon/specs`.)
            if let (true, true, Some(index)) = (moves_home && written.is_some(), to.is_dir(), index)
            {
                let config = Some(RootConfigEdit::Entry {
                    index,
                    new_root: new_rel,
                    former: old_rel,
                    explicit_root: true,
                });
                plan.roots.push(RootMove {
                    id,
                    from: None,
                    to,
                    config,
                    emptied: vec![old_path.join("features"), old_path.clone()],
                });
            }
            continue;
        };
        if fs::canonicalize(&from)
            .ok()
            .zip(fs::canonicalize(&to).ok())
            .is_some_and(|(from, to)| from == to)
        {
            continue;
        }
        if to.exists() {
            return Err(format!(
                "spec root `{id}`: {} would move to {}, which already exists; move what is there out of the way first",
                rel(repo, &from),
                rel(repo, &to)
            ));
        }
        let config = if moves_home {
            match (index, written.is_some()) {
                (Some(index), explicit_root) => Some(RootConfigEdit::Entry {
                    index,
                    new_root: new_rel,
                    former: old_rel,
                    explicit_root,
                }),
                (None, _) => Some(RootConfigEdit::Section {
                    new_root: new_rel,
                    former: old_rel,
                }),
            }
        } else {
            None
        };
        let mut emptied = Vec::new();
        if from.parent() != Some(old_path.as_path()) {
            emptied.push(old_path.join("features"));
        }
        if moves_home {
            emptied.push(old_path);
        }
        plan.moved_paths.push(from.clone());
        plan.roots.push(RootMove {
            id,
            from: Some(from),
            to,
            config,
            emptied,
        });
    }
    Ok(())
}
