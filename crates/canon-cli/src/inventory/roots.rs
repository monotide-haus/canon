//! The configured spec roots (`canon.yaml` `specs.roots[]`): loading them, the refusals they answer and the project a path
//! belongs to.

use std::path::{Path, PathBuf};

use canon_model::{ProjectId, paths};

use super::InventoryError;

/// The stable literal id BOTH the absent-`specs:` default AND
/// `--spec-root`'s ad hoc override resolve to (design D3) — NEVER the
/// checkout directory name.
const DEFAULT_SPEC_ROOT_ID: &str = "root";
/// Where the default root, and an entry without `root:`, lives (0.17 D1).
const DEFAULT_SPEC_ROOT_DIR: &str = paths::SPECS_DIR;

pub(crate) fn default_root_id() -> ProjectId {
    ProjectId::parse(DEFAULT_SPEC_ROOT_ID)
        .expect("literal default spec-root id is a valid ProjectId")
}

/// One resolved `specs.roots[]` entry (design D3): `id` is a stable,
/// author-declared literal — never derived from a checkout path;
/// `root` is already resolved to an absolute path (relative entries
/// joined against `canon.yaml`'s directory).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecRoot {
    pub id: ProjectId,
    pub root: PathBuf,
}

fn default_root(repo_root: &Path) -> SpecRoot {
    SpecRoot {
        id: default_root_id(),
        root: repo_root.join(DEFAULT_SPEC_ROOT_DIR),
    }
}

/// `canon.yaml`'s `specs.roots[]` (design D3, task 3.1). Reuses ONLY
/// `IngestSourceConfig::load`'s fail-soft/fail-loud SEMANTICS (missing
/// or unreadable `canon.yaml`, or an absent `specs:` key → the single
/// default root; a non-YAML `canon.yaml`, or a PRESENT-but-malformed
/// `specs:` section → fails LOUD) — the named multi-root LIST shape
/// itself is new here, not a copy of ingest's per-source `roots`
/// override.
pub fn load_spec_roots(canon_yaml: &Path) -> Result<Vec<SpecRoot>, InventoryError> {
    Ok(load_spec_roots_with_former(canon_yaml)?
        .into_iter()
        .map(|(root, _)| root)
        .collect())
}

/// [`load_spec_roots`], each root with its `former_roots` resolved the
/// same way as `root` (relative entries joined against `canon.yaml`'s
/// directory).
pub(crate) fn load_spec_roots_with_former(
    canon_yaml: &Path,
) -> Result<Vec<(SpecRoot, Vec<PathBuf>)>, InventoryError> {
    let repo_root = canon_yaml.parent().unwrap_or_else(|| Path::new("."));
    let resolve = |dir: &str| {
        let path = Path::new(dir);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            repo_root.join(path)
        }
    };

    // Missing / unreadable canon.yaml: fail-soft (no config at all is
    // a legitimate first-run / minimal state) — same as
    // `IngestSourceConfig::load`.
    let Ok(text) = canon_store::eio::read_to_string(canon_yaml) else {
        return Ok(vec![(default_root(repo_root), Vec::new())]);
    };
    // A PRESENT but non-YAML canon.yaml fails LOUD: a syntax typo in a
    // canon.yaml meant to set `specs.roots[]` must never silently
    // resolve the default root and sync the wrong corpus.
    let doc: serde_yaml::Value = serde_yaml::from_str(&text).map_err(|e| {
        InventoryError::Config(format!(
            "canon.yaml is not valid YAML (fail-loud so an intended `specs.roots[]` override is never silently dropped to the default root): {e}"
        ))
    })?;
    let Some(specs_val) = doc.get("specs") else {
        return Ok(vec![(default_root(repo_root), Vec::new())]);
    };
    // PRESENT `specs:` — strict from here on (the section type the canon.yaml schema is generated from).
    let specs: canon_model::files::canon_yaml::SpecsSection = serde_yaml::from_value(specs_val.clone())
        .map_err(|e| InventoryError::Config(format!("canon.yaml `specs:` section is malformed (fail-loud — a silent fallback would sync the wrong corpus): {e}")))?;

    // A PRESENT `specs:` section must declare at least one root — an
    // empty `specs.roots[]` (including a `specs: {}` whose `roots`
    // defaults to empty) is a present-but-incomplete config, NOT the
    // absent-key default. Fail loud (exit 2) so an intended-but-
    // mistyped override never silently syncs zero roots and reports a
    // hollow exit-0 success (only an ABSENT `specs:` key -> default).
    if specs.roots.is_empty() {
        return Err(InventoryError::Config(format!(
            "canon.yaml has a `specs:` section but no `specs.roots[]` entries — fail-loud: only an ABSENT `specs:` key resolves the single default root; a present `specs:` must declare at least one root{}",
            crate::served::within("canon.yaml")
        )));
    }

    let mut roots = Vec::with_capacity(specs.roots.len());
    for raw in specs.roots {
        let id = ProjectId::parse(&raw.id).map_err(|e| {
            InventoryError::Config(format!(
                "canon.yaml `specs.roots[]` entry `id: {}` is not a valid ProjectId: {e}",
                raw.id
            ))
        })?;
        let root = resolve(raw.root.as_deref().unwrap_or(DEFAULT_SPEC_ROOT_DIR));
        let former = raw.former_roots.iter().map(|dir| resolve(dir)).collect();
        roots.push((SpecRoot { id, root }, former));
    }
    Ok(roots)
}

/// The refusal every write command makes when its `--project` names
/// no spec root configured in `<repo>/canon.yaml` (0.26, #104). A record
/// written under such an id attests nothing the gate counts (a scenario
/// is keyed `(project_id, scenario_id)`), and no command removes one
/// record, so the id is checked before anything is written. The hint
/// names the configured roots, and with one root the exact flag to use.
/// An unreadable `canon.yaml` is `CONFIG_INVALID`, as everywhere else.
/// Read-only queries are not checked: a filter on an id no root carries
/// matches nothing and writes nothing.
pub fn require_spec_root(
    repo: &Path,
    project_id: &ProjectId,
) -> Result<(), crate::cli_error::CliError> {
    let roots = load_spec_roots(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    check_spec_root(&roots, project_id)
}

/// [`require_spec_root`] over roots already loaded.
pub fn check_spec_root(
    roots: &[SpecRoot],
    project_id: &ProjectId,
) -> Result<(), crate::cli_error::CliError> {
    if roots.iter().any(|root| &root.id == project_id) {
        return Ok(());
    }
    let ids: Vec<&str> = roots.iter().map(|root| root.id.as_str()).collect();
    let hint = match ids.as_slice() {
        [one] => {
            format!("the only spec root canon.yaml configures is `{one}`; pass `--project {one}`")
        }
        many => format!(
            "canon.yaml configures the spec roots {}; pass `--project <one of them>`",
            many.iter()
                .map(|id| format!("`{id}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    Err(crate::cli_error::refused(
        "SPEC_ROOT_NOT_FOUND",
        format!("`--project {}` names no spec root configured in canon.yaml (`specs.roots[]`: {}); nothing was written", project_id.as_str(), ids.join(", ")),
    ).hint(atip::Hint::text(hint))
    .field("/project")
    .expected(ids))
}

/// The spec root a leaf writes under when `--project` is optional (D1):
/// the one given, else the only root `canon.yaml` configures. With several
/// roots and none given the leaf refuses with `code`, naming the roots. The
/// id given is not checked here ([`require_spec_root`] does that).
pub fn resolve_project_id(
    repo: &Path,
    given: Option<&ProjectId>,
    code: &'static str,
    command: &str,
    json: bool,
) -> Result<ProjectId, u8> {
    use crate::cli_error::CliErrorExt as _;
    if let Some(id) = given {
        return Ok(id.clone());
    }
    let roots = match load_spec_roots(&repo.join("canon.yaml")) {
        Ok(roots) => roots,
        Err(e) => {
            return Err(crate::read_cause::config_error(e.to_string())
                .hint(atip::Hint::text(format!(
                    "fix {} so it parses{}, then run the command again",
                    crate::served::place("canon.yaml", "canon.yaml"),
                    crate::served::or(" (`canon init-check` reports what is wrong)", "")
                )))
                .emit(command, json));
        }
    };
    match roots.as_slice() {
        [one] => Ok(one.id.clone()),
        many => {
            let ids: Vec<&str> = many.iter().map(|root| root.id.as_str()).collect();
            Err(crate::cli_error::refused(
                code,
                format!(
                    "canon.yaml configures {} spec roots ({}); `--project` names the one to use",
                    ids.len(),
                    ids.join(", ")
                ),
            )
            .hint(atip::Hint::text(format!(
                "pass `--project <one of {}>`",
                ids.join(", ")
            )))
            .field("/project")
            .expected(ids)
            .emit(command, json))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    use crate::inventory::sync::tests::write;

    #[test]
    fn missing_specs_key_resolves_the_default_single_root() {
        let dir = TempDir::new().unwrap();
        write(
            dir.path(),
            "canon.yaml",
            "storage:\n  mode: local\n  attachments: git\n",
        );
        let roots = load_spec_roots(&dir.path().join("canon.yaml")).unwrap();
        assert_eq!(
            roots,
            vec![SpecRoot {
                id: ProjectId::parse("root").unwrap(),
                root: dir.path().join(paths::SPECS_DIR)
            }]
        );
    }

    #[test]
    fn missing_canon_yaml_also_resolves_the_default_single_root() {
        let dir = TempDir::new().unwrap();
        let roots = load_spec_roots(&dir.path().join("canon.yaml")).unwrap();
        assert_eq!(
            roots,
            vec![SpecRoot {
                id: ProjectId::parse("root").unwrap(),
                root: dir.path().join(paths::SPECS_DIR)
            }]
        );
    }

    #[test]
    fn a_malformed_specs_roots_entry_fails_loud_never_defaults() {
        let dir = TempDir::new().unwrap();
        // A `roots` entry missing its required `id` field.
        write(
            dir.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - root: apps/a/specs\n",
        );
        let err = load_spec_roots(&dir.path().join("canon.yaml")).unwrap_err();
        assert!(matches!(err, InventoryError::Config(_)));
    }

    #[test]
    fn roots_not_a_list_fails_loud() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "canon.yaml", "specs:\n  roots: not-a-list\n");
        let err = load_spec_roots(&dir.path().join("canon.yaml")).unwrap_err();
        assert!(matches!(err, InventoryError::Config(_)));
    }

    #[test]
    fn a_present_but_empty_specs_section_fails_loud_never_defaults() {
        // `specs: {}` (or `specs:\n  roots: []`) is a present-but-
        // incomplete config, NOT the absent-key default — it must fail
        // loud rather than silently syncing zero roots at exit 0.
        for yaml in ["specs: {}\n", "specs:\n  roots: []\n"] {
            let dir = TempDir::new().unwrap();
            write(dir.path(), "canon.yaml", yaml);
            let err = load_spec_roots(&dir.path().join("canon.yaml")).unwrap_err();
            assert!(
                matches!(err, InventoryError::Config(_)),
                "present-but-empty `specs:` (`{yaml}`) must fail loud, not default"
            );
        }
    }

    #[test]
    fn a_monorepo_declares_multiple_named_roots() {
        let dir = TempDir::new().unwrap();
        write(
            dir.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: app-a\n      root: apps/a/specs\n    - id: app-b\n      root: apps/b/specs\n",
        );
        let roots = load_spec_roots(&dir.path().join("canon.yaml")).unwrap();
        assert_eq!(
            roots,
            vec![
                SpecRoot {
                    id: ProjectId::parse("app-a").unwrap(),
                    root: dir.path().join("apps/a/specs")
                },
                SpecRoot {
                    id: ProjectId::parse("app-b").unwrap(),
                    root: dir.path().join("apps/b/specs")
                },
            ]
        );
    }

    #[test]
    fn per_entry_root_defaults_to_specs_when_omitted() {
        let dir = TempDir::new().unwrap();
        write(
            dir.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: app-a\n",
        );
        let roots = load_spec_roots(&dir.path().join("canon.yaml")).unwrap();
        assert_eq!(
            roots,
            vec![SpecRoot {
                id: ProjectId::parse("app-a").unwrap(),
                root: dir.path().join(paths::SPECS_DIR)
            }]
        );
    }

    #[test]
    fn id_is_never_derived_from_the_checkout_directory() {
        let clone_one = TempDir::new().unwrap();
        let clone_two = TempDir::new().unwrap();
        let yaml = "specs:\n  roots:\n    - id: app-a\n      root: specs\n";
        write(clone_one.path(), "canon.yaml", yaml);
        write(clone_two.path(), "canon.yaml", yaml);

        let roots_one = load_spec_roots(&clone_one.path().join("canon.yaml")).unwrap();
        let roots_two = load_spec_roots(&clone_two.path().join("canon.yaml")).unwrap();
        assert_eq!(
            roots_one[0].id, roots_two[0].id,
            "the SAME canon.yaml content must resolve the SAME id regardless of checkout path"
        );
        assert_ne!(
            roots_one[0].root, roots_two[0].root,
            "only the resolved directory differs across checkouts, never the id"
        );
    }

    // ---- sync (tasks 3.4/3.5) ----
}
