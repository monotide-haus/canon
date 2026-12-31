//! `tier.local.01` to `tier.local.08`, `.11` and `.12` (`storage-local-mode`): a `canon.yaml` that still holds a removed placement key is refused
//! by every command that opens a record store and rewritten by `canon migrate`; a Postgres or S3 setting is dropped with a warning or refused when
//! its records would be left where nothing reads them; a new repository gets the `storage:` block; the removed commands and codes are gone.
//!
//! The tests read exit codes, error codes, reasons, fields, counts and file bytes; they pin no message or hint text.

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Output;

use serde_json::Value;

fn canon(repo: &Path, args: &[&str]) -> (Output, Value) {
    let out = hermetic::canon()
        .args(args)
        .arg("--json")
        .env("CANON_ACTOR", "storage-tests")
        .current_dir(repo)
        .output()
        .expect("spawn canon");
    let doc = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    (out, doc)
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn read(repo: &Path, relative: &str) -> String {
    std::fs::read_to_string(repo.join(relative)).unwrap_or_else(|e| panic!("{relative}: {e}"))
}

fn write(repo: &Path, relative: &str, body: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// Every file of the tree but `.git` and the write lock, with its bytes: the "directory hash" of the acceptance.
fn tree(repo: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().display().to_string();
            if relative == ".git" || relative.ends_with("repo-write.lock") {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(relative, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(repo, repo, &mut out);
    out
}

/// A repository `canon init` made, and its `canon.yaml`.
fn fresh() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let (out, _) = canon(
        dir.path(),
        &[
            "init",
            "--repo",
            ".",
            "--no-harness",
            "--no-agents-md",
            "--no-policy",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let yaml = read(dir.path(), "canon.yaml");
    (dir, yaml)
}

const LOCAL: &str = "  local: { backend: git, root: .canon/ledger }\n";
const HOT_SQLITE: &str = "  hot: { backend: sqlite, path: .canon/hot.db }\n";
const HOT_POSTGRES: &str =
    "  hot: { backend: postgres, dsn_env: CANON_PG_DSN, schema: canon_v1 }\n";
const COLD_S3: &str = "  cold: { backend: s3, bucket_env: CANON_R2_BUCKET, prefix: \"canon/\" }\n";

fn tiers(rungs: &[&str]) -> String {
    format!("tiers:\n{}", rungs.concat())
}

fn preview(repo: &Path) -> (Output, Value) {
    canon(repo, &["migrate"])
}

fn digest_of(doc: &Value) -> String {
    doc["data"]["planDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("a planDigest: {doc}"))
        .to_string()
}

fn commit(repo: &Path, digest: &str) -> (Output, Value) {
    canon(
        repo,
        &["migrate", "--commit", &format!("--plan-digest={digest}")],
    )
}

fn error_of(doc: &Value) -> (Option<&str>, Option<&str>, Option<&str>) {
    (
        doc["error"]["code"].as_str(),
        doc["error"]["reason"].as_str(),
        doc["error"]["field"].as_str(),
    )
}

/// The `STORAGE_ROWS_NOT_CARRIED` warnings, each as the names its message quotes (`` `canon_v1` ``, `` `routing.evidence` ``):
/// a setting is no argument of the request, so the warning has no `field` and names the setting in its message.
fn warning_fields(doc: &Value) -> Vec<Vec<String>> {
    doc["meta"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["code"] == "STORAGE_ROWS_NOT_CARRIED")
        .map(|w| {
            assert!(
                w.get("field").is_none(),
                "a setting is no field of the input: {w}"
            );
            w["message"]
                .as_str()
                .unwrap_or_default()
                .split('`')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        })
        .collect()
}

fn names(doc: &Value, name: &str) -> bool {
    warning_fields(doc)
        .iter()
        .flatten()
        .any(|quoted| quoted == name)
}

/// How many `STORAGE_ROWS_NOT_CARRIED` warnings name the entry: one per entry.
fn warnings_naming(doc: &Value, name: &str) -> usize {
    warning_fields(doc)
        .iter()
        .filter(|quoted| quoted.iter().any(|q| q == name))
        .count()
}

const OLD_BLOCKS: [(&str, &str); 4] = [
    (
        "tiers",
        "tiers:\n  local: { backend: git, root: .canon/ledger }\n  hot: { backend: sqlite, path: .canon/hot.db }\n",
    ),
    ("routing", "routing:\n  change: local\n  task: hot\n"),
    ("aging", "aging: {}\n"),
    ("artifact_store", "artifact_store:\n  backend: local\n"),
];

/// tier.local.01 (F1): each of the four removed keys, added to the default `canon.yaml`, is refused by the commands that open a store and by
/// `init --check`; `canon migrate` previews, applies (only those blocks go), the commands run again, the second run has nothing to do and
/// `--revert` brings the bytes back.
#[test]
fn tier_local_01_a_removed_key_is_refused_and_canon_migrate_rewrites_it() {
    for (key, block) in OLD_BLOCKS {
        let (dir, init_yaml) = fresh();
        let repo = dir.path();
        let old_yaml = format!("{init_yaml}{block}");
        write(repo, "canon.yaml", &old_yaml);
        let before = tree(repo);

        let digest_arg = format!("add-cart=sha256:{}", "0".repeat(64));
        let refused: [Vec<&str>; 7] = [
            vec!["status"],
            vec!["query", "--kind", "evidence"],
            vec!["gate", "check"],
            vec!["init-check"],
            vec![
                "reviews",
                "brief",
                "add-cart",
                "--digest",
                &digest_arg,
                "--actor",
                "reviewer-2",
                "--session",
                "reviewer-session",
                "--round",
                "1",
                "--verdict",
                "approve",
            ],
            vec!["artifacts", "prune"],
            vec![
                "briefs",
                "approve",
                "add-cart",
                "--delegated",
                "--as",
                "orchestrator",
                "--actor",
                "orchestrator-1",
                "--session",
                "orchestrator-session",
            ],
        ];
        for args in &refused {
            let args = args.as_slice();
            let (out, doc) = canon(repo, args);
            assert_eq!(out.status.code(), Some(2), "{key} {args:?}: {}", text(&out));
            assert_eq!(
                error_of(&doc),
                (Some("CONFIG_INVALID"), Some("STORAGE"), None),
                "{key} {args:?}: {doc}"
            );
            assert!(
                doc["error"]["message"]
                    .as_str()
                    .is_some_and(|m| m.contains(key)),
                "{key} {args:?}: the message names the key: {doc}"
            );
            assert_eq!(doc["error"]["retryable"], false, "{key} {args:?}");
            assert_eq!(
                tree(repo),
                before,
                "{key} {args:?}: a refusal writes nothing"
            );
        }

        let (out, doc) = preview(repo);
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        let digest = digest_of(&doc);
        assert_eq!(tree(repo), before, "{key}: a preview writes nothing");

        let (out, _) = commit(repo, &digest);
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        assert_eq!(
            read(repo, "canon.yaml"),
            init_yaml,
            "{key}: only the removed block went"
        );

        let (out, again) = preview(repo);
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        assert!(
            again["data"]["effects"]
                .as_array()
                .is_some_and(Vec::is_empty),
            "{key}: the second run has nothing to do: {again}"
        );

        // The revert comes before any read command: a read writes the access audit, which a revert would discard and so refuses.
        let after = tree(repo);
        let (out, revert) = canon(repo, &["migrate-revert"]);
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        let digest = digest_of(&revert);
        let (out, _) = canon(
            repo,
            &[
                "migrate-revert",
                "--commit",
                &format!("--plan-digest={digest}"),
            ],
        );
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        assert_eq!(
            read(repo, "canon.yaml"),
            old_yaml,
            "{key}: the revert restores the bytes"
        );
        assert_ne!(tree(repo), after, "{key}: the revert changed the tree");

        let (out, doc) = preview(repo);
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        let (out, _) = commit(repo, &digest_of(&doc));
        assert_eq!(out.status.code(), Some(0), "{key}: {}", text(&out));
        assert_eq!(
            read(repo, "canon.yaml"),
            init_yaml,
            "{key}: the migrate again leaves the same file"
        );

        for args in [
            &["status"][..],
            &["query", "--kind", "evidence"],
            &["init-check"],
        ] {
            let (out, doc) = canon(repo, args);
            assert_eq!(
                out.status.code(),
                Some(0),
                "{key} {args:?} after the migrate: {doc}"
            );
        }
        let (out, doc) = canon(repo, &["gate", "check"]);
        assert_ne!(doc["error"]["code"], "CONFIG_INVALID", "{key}: {doc}");
        assert!(
            out.status.code().is_some_and(|code| code != 2)
                || doc["error"]["code"] != "CONFIG_INVALID",
            "{key}"
        );
    }
}

/// tier.local.01: with no `storage:` key the block goes where `tiers:` was, every other line stays, and comments right above a removed key go with it.
#[test]
fn tier_local_01_the_storage_block_takes_the_place_of_tiers() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let old = "# the head\n\n# placement\ntiers:\n  local: { backend: git, root: .canon/ledger }\n  hot: { backend: sqlite, path: .canon/hot.db }\n  # a comment inside\n\n# routing of kinds\nrouting:\n  change: local\n  task: hot\n  trajectory: local\nwrite:\n  promote: auto\naging: {}\nartifact_store: { backend: local }\n";
    write(repo, "canon.yaml", old);
    let (_, doc) = preview(repo);
    let (out, _) = commit(repo, &digest_of(&doc));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(
        read(repo, "canon.yaml"),
        "# the head\n\nstorage:\n  mode: local\n  attachments: git\n\nwrite:\n  promote: auto\n"
    );
    // Without `tiers:` it is written last.
    write(
        repo,
        "canon.yaml",
        "write:\n  promote: auto\nrouting:\n  task: hot\n",
    );
    let (_, doc) = preview(repo);
    commit(repo, &digest_of(&doc));
    assert_eq!(
        read(repo, "canon.yaml"),
        "write:\n  promote: auto\nstorage:\n  mode: local\n  attachments: git\n"
    );
}

/// tier.local.02 (F1 failure): a file changed after the preview is `PLAN_STALE`; a file that cannot be edited safely is refused (exit 2) and stays;
/// `format`, `brief check` and `schema` do not open a store and do not refuse.
#[test]
fn tier_local_02_a_stale_plan_and_an_unsafe_file_write_nothing() {
    let (dir, init_yaml) = fresh();
    let repo = dir.path();
    write(
        repo,
        "canon.yaml",
        &format!("{init_yaml}{}", OLD_BLOCKS[1].1),
    );
    let (_, doc) = preview(repo);
    let digest = digest_of(&doc);
    let edited = format!("{init_yaml}{}# edited after the preview\n", OLD_BLOCKS[1].1);
    write(repo, "canon.yaml", &edited);
    let before = tree(repo);
    let (out, doc) = commit(repo, &digest);
    assert_eq!(
        (out.status.code(), doc["error"]["code"].as_str()),
        (Some(2), Some("PLAN_STALE")),
        "{doc}"
    );
    assert_eq!(tree(repo), before);

    let unsafe_yaml = format!("{init_yaml}routing: &r\n  task: hot\nelsewhere: *r\n");
    write(repo, "canon.yaml", &unsafe_yaml);
    let before = tree(repo);
    for args in [
        &["migrate"][..],
        &[
            "migrate",
            "--commit",
            "--plan-digest=sha256:0000000000000000000000000000000000000000000000000000000000000000",
        ],
    ] {
        let (out, doc) = canon(repo, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {doc}");
        assert_eq!(doc["error"]["code"], "CONFIG_INVALID", "{doc}");
        assert_eq!(
            tree(repo),
            before,
            "{args:?}: an unsafe file stays as it is"
        );
    }

    write(
        repo,
        "canon.yaml",
        &format!("{init_yaml}{}", OLD_BLOCKS[0].1),
    );
    for args in [
        &["schema"][..],
        &["format"],
        &["briefs", "check", "add-login"],
    ] {
        let (out, doc) = canon(repo, args);
        assert_ne!(
            doc["error"]["reason"],
            "STORAGE",
            "{args:?} must not refuse an old key: {}",
            text(&out)
        );
    }
}

/// tier.local.03 (F2): a Postgres hot rung, an S3 cold rung, an entry that points at the cold rung and a `task: hot` on Postgres are applied; the
/// preview and the commit say `STORAGE_ROWS_NOT_CARRIED`, and entries of `trajectory` add no warning of their own.
#[test]
fn tier_local_03_remote_settings_are_applied_with_a_warning_for_the_rows_that_are_not_carried() {
    let starts_empty = |repo: &Path, row: &str| {
        let (out, runs) = canon(repo, &["query", "--kind", "run"]);
        assert!(out.status.success(), "{row}: {}", text(&out));
        assert_eq!(
            runs["data"]["count"], 0,
            "{row}: .canon/progress.db starts empty: {runs}"
        );
    };
    let rows: [(&str, String, &str); 4] = [
        ("postgres hot", tiers(&[LOCAL, HOT_POSTGRES]), "canon_v1"),
        ("s3 cold", tiers(&[LOCAL, COLD_S3]), "CANON_R2_BUCKET"),
        (
            "evidence: cold",
            format!("{}routing:\n  evidence: cold\n", tiers(&[LOCAL, COLD_S3])),
            "routing.evidence",
        ),
        (
            "task: hot on postgres",
            format!("{}routing:\n  task: hot\n", tiers(&[LOCAL, HOT_POSTGRES])),
            "routing.task",
        ),
    ];
    for (row, block, field) in rows {
        let (dir, init_yaml) = fresh();
        let repo = dir.path();
        write(repo, "canon.yaml", &format!("{init_yaml}{block}"));
        let (out, doc) = preview(repo);
        assert_eq!(out.status.code(), Some(0), "{row}: {}", text(&out));
        assert_eq!(
            warnings_naming(&doc, field),
            1,
            "{row}: one warning names the entry: {doc}"
        );
        let (out, doc) = commit(repo, &digest_of(&doc));
        assert_eq!(out.status.code(), Some(0), "{row}: {}", text(&out));
        assert_eq!(
            warnings_naming(&doc, field),
            1,
            "{row}: the commit says it too, once: {doc}"
        );
        assert_eq!(read(repo, "canon.yaml"), init_yaml, "{row}");
        starts_empty(repo, row);
    }

    // `trajectory` is dropped without a word whichever rung it points at; the S3 rung's own warning is the only one.
    let trajectory = |rung: &str| {
        format!(
            "routing:\n  trajectory: {rung}\naging:\n  trajectory: {{ after: 1d, to: {rung} }}\n"
        )
    };
    for rung in ["cold", "hot", "local"] {
        let (dir, init_yaml) = fresh();
        let repo = dir.path();
        let block = format!(
            "{}{}",
            tiers(&[LOCAL, HOT_SQLITE, COLD_S3]),
            trajectory(rung)
        );
        write(repo, "canon.yaml", &format!("{init_yaml}{block}"));
        let (out, doc) = preview(repo);
        assert_eq!(out.status.code(), Some(0), "{rung}: {}", text(&out));
        let only_the_bucket = |doc: &Value| {
            assert!(
                warning_fields(doc).len() == 1 && names(doc, "CANON_R2_BUCKET"),
                "{rung}: trajectory entries are dropped without a warning: {doc}"
            );
        };
        only_the_bucket(&doc);
        let (out, doc) = commit(repo, &digest_of(&doc));
        assert_eq!(out.status.code(), Some(0), "{rung}: {}", text(&out));
        only_the_bucket(&doc);
        assert_eq!(read(repo, "canon.yaml"), init_yaml, "{rung}");
        starts_empty(repo, rung);
    }

    // aging a handoff to the s3 rung warns for that entry; an artifact_store on the local backend is dropped without a word
    for (row, block, warned) in [
        (
            "aging.handoff",
            format!(
                "{}aging:\n  handoff: {{ after: 30d, to: cold }}\n",
                tiers(&[LOCAL, COLD_S3])
            ),
            Some("aging.handoff"),
        ),
        (
            "artifact_store",
            format!("{}artifact_store:\n  backend: local\n", tiers(&[LOCAL])),
            None,
        ),
    ] {
        let (dir, init_yaml) = fresh();
        let repo = dir.path();
        write(repo, "canon.yaml", &format!("{init_yaml}{block}"));
        let (out, doc) = preview(repo);
        assert_eq!(out.status.code(), Some(0), "{row}: {}", text(&out));
        let warns = |doc: &Value| match warned {
            Some(field) => assert_eq!(
                warnings_naming(doc, field),
                1,
                "{row}: one warning names the entry: {doc}"
            ),
            None => assert!(warning_fields(doc).is_empty(), "{row}: no warning: {doc}"),
        };
        warns(&doc);
        let (out, doc) = commit(repo, &digest_of(&doc));
        assert_eq!(out.status.code(), Some(0), "{row}: {}", text(&out));
        warns(&doc);
        assert_eq!(
            read(repo, "canon.yaml"),
            init_yaml,
            "{row}: the storage block"
        );
        starts_empty(repo, row);
    }
}

/// tier.local.04 (F2 failure): a setting whose local records would be left where nothing reads them, and an object-store `artifact_store`, are
/// refused with exit 2, `CONFIG_INVALID`/`STORAGE`, no `field` and the entry in the message; `canon.yaml` is untouched.
#[test]
fn tier_local_04_a_setting_that_would_strand_records_is_refused_with_the_entry_as_the_field() {
    let rows: [(String, &str); 6] = [
        (
            tiers(&["  local: { backend: git, root: records }\n"]),
            "tiers.local.root",
        ),
        (
            tiers(&[LOCAL, "  hot: { backend: sqlite, path: data/hot.db }\n"]),
            "tiers.hot.path",
        ),
        (
            format!("{}routing:\n  evidence: hot\n", tiers(&[LOCAL, HOT_SQLITE])),
            "routing.evidence",
        ),
        (
            format!(
                "{}aging:\n  evidence: {{ after: 90d, to: hot }}\n",
                tiers(&[LOCAL, HOT_SQLITE])
            ),
            "aging.evidence",
        ),
        (
            format!("{}routing:\n  task: local\n", tiers(&[LOCAL, HOT_SQLITE])),
            "routing.task",
        ),
        (
            format!(
                "{}artifact_store:\n  backend: cold\n",
                tiers(&[LOCAL, COLD_S3])
            ),
            "artifact_store",
        ),
    ];
    for (block, field) in rows {
        let (dir, init_yaml) = fresh();
        let repo = dir.path();
        write(repo, "canon.yaml", &format!("{init_yaml}{block}"));
        let before = tree(repo);
        for args in [
            &["migrate"][..],
            &[
                "migrate",
                "--commit",
                "--plan-digest=sha256:0000000000000000000000000000000000000000000000000000000000000000",
            ],
        ] {
            let (out, doc) = canon(repo, args);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{field} {args:?}: {}",
                text(&out)
            );
            assert_eq!(
                error_of(&doc),
                (Some("CONFIG_INVALID"), Some("STORAGE"), None),
                "{args:?}: {doc}"
            );
            assert!(
                doc["error"]["message"]
                    .as_str()
                    .is_some_and(|m| m.contains(field)),
                "{args:?}: the message names the entry: {doc}"
            );
            assert_eq!(tree(repo), before, "{field}: canon.yaml and the rest stay");
        }
    }
}

/// tier.local.05 (F3): `canon init` writes the `storage:` block and none of the removed keys, `init --check` passes, a run lands in
/// `.canon/progress.db` and a ledger record under `.canon/ledger`, and `attachments: lfs` without the filter line fails the check until `canon migrate`
/// writes it.
#[test]
fn tier_local_05_init_writes_the_storage_block_and_the_records_land_where_the_table_says() {
    let (dir, yaml) = fresh();
    let repo = dir.path();
    let doc: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
    assert_eq!(
        (
            doc["storage"]["mode"].as_str(),
            doc["storage"]["attachments"].as_str()
        ),
        (Some("local"), Some("git")),
        "{yaml}"
    );
    for key in ["tiers", "routing", "aging", "artifact_store"] {
        assert!(doc.get(key).is_none(), "{key}");
    }
    assert!(!read(repo, ".gitignore").contains(".canon/r2"));
    let (out, _) = canon(repo, &["init-check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));

    let (out, _) = canon(
        repo,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        repo.join(".canon/ledger/kind=subject").is_dir(),
        "a ledger kind is a file under .canon/ledger"
    );
    assert!(
        !repo.join(".canon/progress.db").exists(),
        "a ledger kind opens no progress store"
    );
    let (out, begun) = canon(
        repo,
        &[
            "runs",
            "create",
            "--role",
            "implementer",
            "--regime",
            "implementer/app/api/abcdef012345",
            "--actor",
            "a",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let run = begun["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a run id: {begun}"))
        .to_string();
    let (out, ended) = canon(repo, &["runs", "end", &run, "--run-outcome", "succeeded"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        (
            ended["data"]["status"].as_str(),
            ended["data"]["progressStore"].as_str()
        ),
        (Some("succeeded"), Some(".canon/progress.db")),
        "{ended}"
    );
    let (out, runs) = canon(repo, &["query", "--kind", "run"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(runs["data"]["count"], 1, "{runs}");
    assert!(
        repo.join(".canon/progress.db").is_file(),
        "the run is a row of the work tree's sqlite file"
    );
    assert!(!repo.join(".canon/ledger/kind=run").exists());

    let (out, doc) = canon(repo, &["init-check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        doc["data"]["sections"]
            .as_array()
            .is_some_and(|sections| sections
                .iter()
                .any(|section| section["section"] == "storage")),
        "init-check lists a storage line: {doc}"
    );

    // evidence is a ledger file
    for args in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=Storage Tests",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-qm",
            "fixture",
        ],
    ] {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
    }
    local_ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "fixture.probe.01",
            "--title",
            "Fixture probe",
        ],
    );
    local_ok(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "fixture.probe.01",
            "--class",
            "test-run",
            "--ref",
            "fixture",
            "--role",
            "implementer",
            "--promote",
        ],
    );
    let evidence: Vec<_> = std::fs::read_dir(repo.join(".canon/ledger/kind=evidence"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(
        evidence.len(),
        1,
        "the evidence file is under .canon/ledger/kind=evidence"
    );
}

/// tier.local.06 (F3 failure): `.canon/progress.db` that is a directory fails the check (exit 1); a `mode` other than `local`, an `attachments` outside
/// `git` and `lfs` and an unknown `storage` key are `CONFIG_INVALID`/`STORAGE` with no `field` and the key in the message, for the check and for a command that
/// opens a store.
#[test]
fn tier_local_06_an_unusable_storage_setting_or_progress_store_is_refused() {
    let (dir, yaml) = fresh();
    let repo = dir.path();
    std::fs::create_dir_all(repo.join(".canon/progress.db")).unwrap();
    let (out, doc) = canon(repo, &["init-check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(doc["error"]["code"], "CONFIG_CHECK_FAILED", "{doc}");
    std::fs::remove_dir(repo.join(".canon/progress.db")).unwrap();

    for (edit, field) in [
        ("mode: hosted", "storage.mode"),
        ("attachments: s3", "storage.attachments"),
        ("attachments: git\n  layout: flat", "storage.layout"),
    ] {
        let broken = if edit.starts_with("mode") {
            yaml.replace("mode: local", edit)
        } else {
            yaml.replace("attachments: git", edit)
        };
        assert_ne!(broken, yaml);
        write(repo, "canon.yaml", &broken);
        for args in [&["init-check"][..], &["status"]] {
            let (out, doc) = canon(repo, args);
            assert_eq!(
                out.status.code(),
                Some(2),
                "{edit} {args:?}: {}",
                text(&out)
            );
            assert_eq!(
                error_of(&doc),
                (Some("CONFIG_INVALID"), Some("STORAGE"), None),
                "{edit} {args:?}: {doc}"
            );
            assert!(
                doc["error"]["message"]
                    .as_str()
                    .is_some_and(|m| m.contains(field)),
                "{edit} {args:?}: the message names the key: {doc}"
            );
        }
    }

    // attachments lfs without the .gitattributes line: the check fails with canon migrate as the fix, which writes the line
    let lfs = yaml.replace("attachments: git", "attachments: lfs");
    write(repo, "canon.yaml", &lfs);
    let (out, doc) = canon(repo, &["init-check"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(doc["error"]["code"], "CONFIG_CHECK_FAILED", "{doc}");
    assert!(
        doc.to_string().contains("canon migrate"),
        "canon migrate is the fix: {doc}"
    );
    let (_, plan) = preview(repo);
    let (out, _) = commit(repo, &digest_of(&plan));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        read(repo, ".canon/artifacts/.gitattributes")
            .contains("sha256/* filter=lfs diff=lfs merge=lfs -text")
    );
    let (out, _) = canon(repo, &["init-check"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

fn local_evidence_repo() -> tempfile::TempDir {
    let (dir, _) = fresh();
    let repo = dir.path();
    for args in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=Storage Tests",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-qm",
            "fixture",
        ],
    ] {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
    }
    local_ok(
        repo,
        &[
            "scenarios",
            "create",
            "--id",
            "fixture.probe.01",
            "--title",
            "Fixture probe",
        ],
    );
    local_ok(
        repo,
        &[
            "evidence",
            "add",
            "--scenario",
            "fixture.probe.01",
            "--class",
            "test-run",
            "--ref",
            "fixture",
            "--role",
            "implementer",
            "--promote",
        ],
    );
    dir
}

fn local_ok(repo: &Path, args: &[&str]) -> Value {
    let (out, doc) = canon(repo, args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {}", text(&out));
    doc["data"].clone()
}

#[test]
fn tier_local_07_local_reads_and_run_purge_use_the_expected_stores() {
    use serde_json::json;

    let dir = local_evidence_repo();
    let repo = dir.path();
    assert_eq!(
        local_ok(repo, &["query", "--kind", "evidence"])["records"][0]["scenario_id"],
        "fixture.probe.01"
    );
    let progress = repo.join(".canon/progress.db");
    assert!(
        !progress.exists(),
        "the ledger-only read must not create a progress database"
    );

    let started = local_ok(
        repo,
        &[
            "runs",
            "create",
            "--role",
            "implementer",
            "--regime",
            "implementer/app/api/abcdef012345",
        ],
    );
    let run = started["id"].as_str().unwrap();
    assert_eq!(
        local_ok(repo, &["query", "--kind", "run"])["records"][0]["run_id"],
        run
    );
    assert_eq!(local_ok(repo, &["gate", "check"])["clean"], true);
    let search = local_ok(repo, &["search", "fixture"]);
    assert!(
        search["hits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["kind"] == "evidence"),
        "{search}"
    );
    let snapshot = local_ok(repo, &["report", "snapshot", "snapshot-out"]);
    assert!(
        snapshot["tables"]
            .as_array()
            .unwrap()
            .iter()
            .any(|table| table["table"] == "mart_run_observability"),
        "{snapshot}"
    );
    let exported = local_ok(repo, &["export", "--kind", "run"]);
    assert_eq!(exported["recordCount"], 1);
    assert_eq!(exported["records"][0]["id"], run.to_ascii_lowercase());
    assert_eq!(
        local_ok(repo, &["runs", "diff"])["counts"]["observed-not-declared"],
        0
    );

    let roots =
        canon_report::roots::Roots::new(repo.join(".canon/ledger"), repo.join(".canon/learn"))
            .with_progress_db(Some(progress));
    let rows = canon_report::query::run_query(&roots, "SELECT kind, source_tier, n FROM mart_records_by_kind WHERE kind IN ('evidence', 'run') ORDER BY kind").unwrap();
    assert_eq!(
        json!(rows),
        json!([{ "kind": "evidence", "source_tier": "git", "n": 1 }, { "kind": "run", "source_tier": "progress", "n": 1 }])
    );

    let args = ["purge", "--kind", "run", "--before", "2099-01-01"];
    let preview = local_ok(repo, &args);
    assert_eq!(
        preview["stores"],
        json!([{ "store": "progress", "matched": 1, "deleted": 0 }])
    );
    assert_eq!(local_ok(repo, &["query", "--kind", "run"])["count"], 1);
    let mut apply = args.to_vec();
    apply.extend([
        "--commit",
        "--plan-digest",
        preview["planDigest"].as_str().unwrap(),
    ]);
    let result = local_ok(repo, &apply);
    assert_eq!(
        result["stores"],
        json!([{ "store": "progress", "matched": 1, "deleted": 1 }])
    );
    assert_eq!(local_ok(repo, &["query", "--kind", "run"])["count"], 0);
    assert_eq!(local_ok(repo, &["query", "--kind", "evidence"])["count"], 1);
}

#[test]
fn tier_local_08_a_corrupt_progress_database_only_stops_queries_that_need_it() {
    let dir = local_evidence_repo();
    let repo = dir.path();
    write(repo, ".canon/progress.db", "this is not a database");
    let evidence = local_ok(repo, &["query", "--kind", "evidence"]);
    assert_eq!(evidence["count"], 1);
    assert_eq!(evidence["records"][0]["scenario_id"], "fixture.probe.01");
    let before = tree(repo);
    let (out, doc) = canon(repo, &["query", "--kind", "task"]);
    assert_eq!(out.status.code(), Some(1), "{doc}");
    assert_eq!(doc["error"]["code"], "QUERY_FAILED", "{doc}");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("progress store") && message.contains("progress.db"),
        "{doc}"
    );
    assert_eq!(tree(repo), before, "the failed query writes nothing");
}

const REMOVED_CODES: [&str; 6] = [
    "TIER_FAILED",
    "TIER_INCOMPLETE",
    "TIER_UNAVAILABLE",
    "ARTIFACTS_MOVE_INCOMPLETE",
    "ARTIFACTS_TIER_INVALID",
    "RETENTION_TIERS_REQUIRED",
];
const REMOVED_WARNINGS: [&str; 4] = [
    "DISPATCH_TIER_NOT_PERSISTED",
    "LEDGER_KIND_ROUTED_AWAY",
    "REPORT_TIER_NOT_READ_DIRECTLY",
    "RETIRED_KIND_KEYS",
];

/// tier.local.11 (F6): `canon tier age` and `canon artifacts move --tier cold` are usage errors (exit 2) and write nothing; `canon schema` has
/// neither.
#[test]
fn tier_local_11_the_removed_commands_are_usage_errors_and_leave_the_schema() {
    let (dir, _) = fresh();
    let repo = dir.path();
    let before = tree(repo);
    // A removed command word is an unknown command (`OPERATION_NOT_FOUND`), a removed option an unexpected argument (`USAGE`): both exit 2.
    for (args, code) in [
        (&["tier", "age"][..], "OPERATION_NOT_FOUND"),
        (
            &["artifacts", "move", "--tier", "cold"][..],
            "OPERATION_NOT_FOUND",
        ),
        (
            &["query", "--kind", "evidence", "--tier", "progress"][..],
            "INPUT_INVALID",
        ),
        (
            &[
                "purge",
                "--kind",
                "run",
                "--before",
                "2030-01-01",
                "--tier",
                "cold",
            ][..],
            "INPUT_INVALID",
        ),
    ] {
        let (out, doc) = canon(repo, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", text(&out));
        assert_eq!(doc["error"]["code"], code, "{args:?}: {doc}");
        assert_eq!(tree(repo), before, "{args:?}");
    }
    let (out, schema) = canon(repo, &["schema"]);
    assert!(out.status.success(), "{}", text(&out));
    let operations: Vec<&str> = schema["data"]["operations"]
        .as_array()
        .unwrap_or_else(|| panic!("the operation list: {schema}"))
        .iter()
        .filter_map(|op| op["operation"].as_str())
        .collect();
    assert!(
        operations.contains(&"runs.create")
            && operations.iter().any(|op| op.starts_with("artifacts.")),
        "the list names operations by their dotted id: {operations:?}"
    );
    let left: Vec<&&str> = operations
        .iter()
        .filter(|op| op.starts_with("tier.") || **op == "artifacts.move")
        .collect();
    assert!(left.is_empty(), "`canon schema` still lists {left:?}");
    let (out, doc) = canon(repo, &["schema", "runs.create"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a live operation's schema answers: {doc}"
    );
    for gone in ["tier.age", "artifacts.move"] {
        let (out, doc) = canon(repo, &["schema", gone]);
        assert_eq!(out.status.code(), Some(2), "{gone}: {doc}");
        assert_eq!(doc["error"]["refused"], true, "{gone}: {doc}");
    }
}

/// tier.local.12 (F6): the error and warning declarations lack the removed codes and carry `STORAGE_ROWS_NOT_CARRIED`, `RETENTION_STORE_*` and the
/// reason `STORAGE`.
#[test]
fn tier_local_12_the_declarations_lack_the_removed_codes() {
    let (dir, _) = fresh();
    let repo = dir.path();
    let (out, _) = canon(repo, &["schema", "--errors"]);
    let errors = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{}", text(&out));
    for code in REMOVED_CODES {
        assert!(
            !errors.contains(&format!("\"{code}\"")),
            "{code} is still declared"
        );
    }
    for code in [
        "RETENTION_STORE_DENIED",
        "RETENTION_STORE_INVALID",
        "RETENTION_STORE_UNAVAILABLE",
        "RETENTION_STORE_CORRUPT",
        "STORAGE",
    ] {
        assert!(
            errors.contains(&format!("\"{code}\"")),
            "{code} is not declared"
        );
    }
    for removed in [
        "RETENTION_TIERS_DENIED",
        "RETENTION_TIERS_INVALID",
        "RETENTION_TIERS_UNAVAILABLE",
        "RETENTION_TIERS_CORRUPT",
        "\"TIERS\"",
        "\"ARTIFACT_STORE\"",
    ] {
        assert!(!errors.contains(removed), "{removed} is still declared");
    }
    let (out, _) = canon(repo, &["schema", "--warnings"]);
    let warnings = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{}", text(&out));
    for code in REMOVED_WARNINGS {
        assert!(
            !warnings.contains(&format!("\"{code}\"")),
            "{code} is still declared"
        );
    }
    assert!(warnings.contains("\"STORAGE_ROWS_NOT_CARRIED\""));
}

/// query.read.82: a read of a progress kind in a repository whose `.canon/progress.db` was never written answers as if it
/// held no records and creates neither the database nor its write-ahead log; the one file `canon query` writes is the
/// read-access audit line its `effectNote` names.
#[test]
fn query_read_82_a_read_that_finds_no_progress_database_answers_empty_and_creates_no_file() {
    use serde_json::json;

    let (dir, _) = fresh();
    let repo = dir.path();
    assert!(!repo.join(".canon/progress.db").exists());
    let before = tree(repo);
    let runs = local_ok(repo, &["query", "--kind", "run"]);
    assert_eq!(runs["count"], 0, "{runs}");
    let tasks = local_ok(repo, &["query", "--kind", "task"]);
    assert_eq!(tasks["count"], 0, "{tasks}");
    let after = tree(repo);
    let changed: Vec<&String> = after
        .keys()
        .filter(|path| before.get(*path) != after.get(*path))
        .chain(before.keys().filter(|path| !after.contains_key(*path)))
        .collect();
    assert_eq!(
        changed,
        [".canon/audit/access.jsonl"],
        "the read-access audit line is the one file written"
    );
    for path in [".canon/progress.db", ".canon/progress.db-wal"] {
        assert!(!repo.join(path).exists(), "{path} was created");
    }
    let diff = local_ok(repo, &["runs", "diff"]);
    assert_eq!(
        (&diff["declared"], &diff["observed"], &diff["edges"]),
        (&json!(0), &json!(0), &json!([])),
        "{diff}"
    );
    assert_eq!(
        diff["counts"],
        json!({ "satisfied": 0, "declared-not-observed": 0, "observed-not-declared": 0 }),
        "{diff}"
    );
    for path in [".canon/progress.db", ".canon/progress.db-wal"] {
        assert!(!repo.join(path).exists(), "runs diff created {path}");
    }
    let (_, schema) = canon(repo, &["schema", "query"]);
    assert!(
        schema.to_string().contains("access.jsonl"),
        "the effectNote names the audit file: {schema}"
    );
}
