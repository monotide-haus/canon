//! artifacts.prune.01–13 (0.38) through the real binary: `canon artifacts prune` deletes the blobs no record binds any more. The bare run
//! previews (what goes, what stays and why, one page of the list) and writes nothing; `--commit --plan-digest` deletes exactly that plan.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/step.rs"]
mod step;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

struct Repo {
    dir: tempfile::TempDir,
}

impl Repo {
    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = hermetic::canon();
        command
            .args(args)
            .env("CANON_ACTOR", "canon")
            .current_dir(self.path());
        command
    }

    fn canon(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("spawn canon")
    }

    fn canon_env(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = self.command(args);
        for (key, value) in env {
            command.env(key, value);
        }
        command.output().expect("spawn canon")
    }

    fn ok(&self, args: &[&str]) -> Output {
        let out = self.canon(args);
        assert!(out.status.success(), "canon {args:?}: {}", text(&out));
        out
    }

    /// The preview of `artifacts prune` with `extra` options, as JSON.
    fn preview(&self, extra: &[&str]) -> Value {
        let mut args = vec!["artifacts", "prune"];
        args.extend_from_slice(extra);
        args.push("--json");
        let out = self.canon(&args);
        assert!(out.status.success(), "canon {args:?}: {}", text(&out));
        let body = json(&out);
        assert_eq!(body["data"]["committed"], false, "{body}");
        body
    }

    /// `--commit --plan-digest <D>` of the plan `preview` printed, with `extra` options: the command line `meta.next[0]` gives, run as given.
    fn commit(&self, preview: &Value) -> Output {
        let argv: Vec<String> = step::argv(&preview["meta"]["next"][0]);
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.canon(&args)
    }

    fn blob(&self, bytes: &[u8]) -> PathBuf {
        self.path().join(".canon/artifacts/sha256").join(sha(bytes))
    }

    /// A blob in the local store that no record binds.
    fn orphan(&self, bytes: &[u8]) {
        std::fs::create_dir_all(self.path().join(".canon/artifacts/sha256")).unwrap();
        std::fs::write(self.blob(bytes), bytes).unwrap();
    }

    fn report(&self, bytes: &[u8]) {
        std::fs::create_dir_all(self.path().join("reports")).unwrap();
        std::fs::write(self.path().join("reports/smoke.json"), bytes).unwrap();
    }

    fn attest_args(extra: &[&str]) -> Vec<String> {
        let mut args: Vec<&str> = vec![
            "evidence",
            "add",
            "--scenario",
            "game.run.01",
            "--project",
            "root",
            "--class",
            "test-run",
            "--ref",
            "npm run smoke",
            "--role",
            "implementer",
            "--artifact",
            "reports/smoke.json",
        ];
        args.extend_from_slice(extra);
        args.into_iter().map(str::to_string).collect()
    }

    /// Writes `bytes` as the report and binds it to the scenario's evidence; `promote` makes it the ledger's.
    fn attest(&self, bytes: &[u8], promote: bool) {
        self.report(bytes);
        // `canon init` writes `promote: auto`: `--no-promote` keeps the record staged.
        let args = Self::attest_args(if promote { &[] } else { &["--no-promote"] });
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.ok(&args);
        if promote {
            self.ok(&["gate", "promote"]);
        }
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.file_name().is_some_and(|name| name == ".git") {
                    continue;
                }
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.insert(
                        path.strip_prefix(root).unwrap().display().to_string(),
                        std::fs::read(&path).unwrap_or_default(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(self.path(), self.path(), &mut out);
        out
    }

    fn local_blobs(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path().join(".canon/artifacts/sha256"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", text(output)))
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn commit_all(repo: &Path) {
    for args in [
        &["config", "user.name", "t"][..],
        &["config", "user.email", "t@example.com"],
        &["add", "-A"],
        &["commit", "-q", "-m", "x"],
    ] {
        assert!(Command::new("git")
            .args(args)
            .current_dir(repo)
            .status()
            .unwrap()
            .success());
    }
}

/// `git init` + `canon init --no-policy` + the scenario `game.run.01`, synced.
fn new_repo() -> Repo {
    let repo = Repo {
        dir: tempfile::tempdir().unwrap(),
    };
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(repo.path())
        .status()
        .unwrap()
        .success());
    repo.ok(&["init", "--repo", ".", "--no-policy"]);
    commit_all(repo.path());
    repo.ok(&[
        "scenarios",
        "create",
        "--id",
        "game.run.01",
        "--title",
        "A run ends at zero health",
        "--case",
        "failure",
    ]);
    repo.ok(&["inventory", "sync"]);
    repo
}

const V1: &[u8] = br#"{"at":"2026-10-10T14:00:00Z","checks":16}"#;
const V2: &[u8] = br#"{"at":"2026-10-11T14:00:00Z","checks":17}"#;
const V3: &[u8] = br#"{"at":"2026-10-12T14:00:00Z","checks":18}"#;
const O1: &[u8] = b"an orphan report, first";
const O2: &[u8] = b"an orphan report, second, a little longer";
const O3: &[u8] = b"an orphan report, third";

fn digests(items: &Value) -> Vec<String> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["sha256"].as_str().unwrap().to_string())
        .collect()
}

/// The next step that carries `--commit`: none when there is nothing to delete.
fn commit_steps(body: &Value) -> usize {
    body["meta"]["next"].as_array().map_or(0, |next| {
        next.iter()
            .filter(|step| step::argv(step).iter().any(|word| word == "--commit"))
            .count()
    })
}

/// artifacts.prune.01: a store of three blobs, one the latest evidence binds and two no record binds. The preview says two go and one stays, and
/// why; it exits 0, says `committed: false`, offers the commit as the first next step and changes no file.
#[test]
fn artifacts_prune_01_the_preview_names_what_goes_and_what_stays_and_writes_nothing() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    repo.orphan(O2);
    let before = repo.files();

    let body = repo.preview(&[]);
    let data = &body["data"];
    assert_eq!(
        (
            data["delete"]["blobs"].as_u64(),
            data["delete"]["bytes"].as_u64()
        ),
        (Some(2), Some((O1.len() + O2.len()) as u64)),
        "{body}"
    );
    assert_eq!(
        (
            data["keep"]["blobs"].as_u64(),
            data["keep"]["bytes"].as_u64()
        ),
        (Some(1), Some(V1.len() as u64)),
        "{body}"
    );
    assert_eq!(data["keep"]["reasons"]["latest-evidence"], 1, "{body}");
    assert_eq!(data["keep"]["items"][0]["sha256"], sha(V1));
    assert_eq!(
        data["keep"]["items"][0]["reasons"],
        serde_json::json!(["latest-evidence"])
    );
    let mut gone = vec![sha(O1), sha(O2)];
    gone.sort();
    assert_eq!(digests(&data["blobs"]), gone);
    assert_eq!(data["deleted"]["blobs"], 0);
    assert_eq!(body["meta"]["page"]["total"], 2);

    let first = &body["meta"]["next"][0];
    let argv_words = step::argv(first);
    let argv: Vec<&str> = argv_words.iter().map(String::as_str).collect();
    assert_eq!(&argv[..3], ["artifacts", "prune", "--commit"], "{body}");
    assert!(
        argv.iter()
            .any(|word| *word == format!("--plan-digest={}", data["planDigest"].as_str().unwrap())),
        "{body}"
    );
    assert_eq!(repo.files(), before, "a preview writes nothing");

    let human = repo.canon(&["artifacts", "prune"]);
    assert_eq!(human.status.code(), Some(0), "{}", text(&human));
    let said = text(&human);
    assert!(said.contains("--commit --plan-digest"), "{said}");
    assert_eq!(repo.files(), before);
}

/// artifacts.prune.02: a store with nothing to delete. The preview says so, offers no `--commit` command and writes nothing; committing its
/// digest anyway deletes nothing.
#[test]
fn artifacts_prune_02_nothing_to_delete_offers_no_commit() {
    let repo = new_repo();
    repo.attest(V1, true);
    let before = repo.files();

    let body = repo.preview(&[]);
    assert_eq!(body["data"]["delete"]["blobs"], 0, "{body}");
    assert_eq!(body["data"]["effects"], serde_json::json!([]), "{body}");
    assert_eq!(
        commit_steps(&body),
        0,
        "no commit command when nothing goes: {body}"
    );
    let human = text(&repo.canon(&["artifacts", "prune"]));
    assert!(!human.contains("--commit"), "{human}");

    let digest = body["data"]["planDigest"].as_str().unwrap();
    let out = repo.canon(&[
        "artifacts",
        "prune",
        "--commit",
        &format!("--plan-digest={digest}"),
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(json(&out)["data"]["deleted"]["blobs"], 0);
    assert_eq!(repo.local_blobs(), vec![sha(V1)]);
    assert_eq!(repo.files(), before);

    let empty = new_repo();
    let body = empty.preview(&[]);
    assert_eq!(
        (
            body["data"]["delete"]["blobs"].as_u64(),
            body["data"]["keep"]["blobs"].as_u64()
        ),
        (Some(0), Some(0)),
        "{body}"
    );
    assert_eq!(commit_steps(&body), 0);
}

/// artifacts.prune.03: the list of blobs to delete is cut at `--limit` and continues by `meta.page.nextCursor`; the totals count the whole, the
/// first next step carries the page controls but still commits the whole plan; the digest is the same on every page.
#[test]
fn artifacts_prune_03_the_list_is_cut_at_the_limit_and_continues_by_cursor() {
    let repo = new_repo();
    repo.attest(V1, true);
    for orphan in [O1, O2, O3] {
        repo.orphan(orphan);
    }
    let mut all = vec![sha(O1), sha(O2), sha(O3)];
    all.sort();

    let first = repo.preview(&["--limit", "2"]);
    assert_eq!(
        first["data"]["delete"]["blobs"], 3,
        "the totals count the whole list: {first}"
    );
    assert_eq!(
        digests(&first["data"]["blobs"]),
        all[..2].to_vec(),
        "{first}"
    );
    assert_eq!(
        (
            first["meta"]["page"]["returned"].as_u64(),
            first["meta"]["page"]["total"].as_u64()
        ),
        (Some(2), Some(3)),
        "{first}"
    );
    let cursor = first["meta"]["page"]["nextCursor"]
        .as_str()
        .expect("more blobs follow")
        .to_string();
    let commit = &first["meta"]["next"][0]["arguments"];
    assert_eq!(
        commit,
        &serde_json::json!({"commit": true, "limit": 2, "planDigest": first["data"]["planDigest"]})
    );
    assert!(
        step::argv(&first["meta"]["next"][1])
            .iter()
            .any(|word| word.starts_with("--cursor")),
        "{first}"
    );

    let second = repo.preview(&["--limit", "2", "--cursor", &cursor]);
    assert_eq!(
        digests(&second["data"]["blobs"]),
        all[2..].to_vec(),
        "{second}"
    );
    assert!(second["meta"]["page"]["nextCursor"].is_null(), "{second}");
    assert_eq!(second["data"]["planDigest"], first["data"]["planDigest"]);
    let commit = &second["meta"]["next"][0]["arguments"];
    assert_eq!(
        commit,
        &serde_json::json!({"commit": true, "limit": 2, "cursor": cursor, "planDigest": first["data"]["planDigest"]})
    );

    let everything = repo.preview(&["--all"]);
    assert_eq!(digests(&everything["data"]["blobs"]), all);
    assert_eq!(everything["meta"]["next"][0]["arguments"]["all"], true);

    // A stale commit keeps the limit in the step that refreshes the preview and starts it again at the first page: a
    // cursor of the old plan pages a list that has changed.
    let mut stale = second.clone();
    stale["meta"]["next"][0]["arguments"]["planDigest"] =
        serde_json::json!(format!("sha256:{:064x}", 0));
    let refused = json(&repo.commit(&stale));
    assert_eq!(refused["error"]["code"], "PLAN_STALE", "{refused}");
    assert_eq!(
        refused["meta"]["next"][0]["arguments"],
        serde_json::json!({"limit": 2}),
        "{refused}"
    );

    // Replaying the exact commit from the second page still deletes all three blobs.
    let done = repo.commit(&second);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert_eq!(json(&done)["data"]["deleted"]["blobs"], 3);
    assert_eq!(repo.local_blobs(), vec![sha(V1)]);
}

fn state(repo: &Repo) -> (Output, Output) {
    (
        repo.canon(&["artifacts", "verify", "--json"]),
        repo.canon(&["gate", "check", "--json"]),
    )
}

/// artifacts.prune.04: the digest of the preview deletes the blobs no record binds (a superseded record's among them); `artifacts verify` and
/// `gate check` answer as they did, and what was deleted is told in counts and bytes with the git-history note.
#[test]
fn artifacts_prune_04_committing_the_plan_deletes_the_unbound_blobs_and_verify_and_the_gate_answer_as_before(
) {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.attest(V2, true);
    repo.orphan(O1);
    repo.orphan(O2);
    assert_eq!(repo.local_blobs().len(), 4);
    let (verify_before, gate_before) = state(&repo);
    assert_eq!(
        (verify_before.status.code(), gate_before.status.code()),
        (Some(0), Some(0))
    );

    let preview = repo.preview(&[]);
    assert_eq!(
        preview["data"]["delete"]["blobs"], 3,
        "the superseded V1 and the two orphans: {preview}"
    );
    let done = repo.commit(&preview);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    let body = json(&done);
    assert_eq!(body["data"]["committed"], true);
    assert_eq!(
        (
            body["data"]["deleted"]["blobs"].as_u64(),
            body["data"]["deleted"]["bytes"].as_u64()
        ),
        (Some(3), Some((V1.len() + O1.len() + O2.len()) as u64)),
        "{body}"
    );
    assert_eq!(repo.local_blobs(), vec![sha(V2)]);
    assert_eq!(std::fs::read(repo.blob(V2)).unwrap(), V2);

    let (verify_after, gate_after) = state(&repo);
    assert_eq!(verify_after.status.code(), verify_before.status.code());
    assert_eq!(gate_after.status.code(), gate_before.status.code());
    let (b, a) = (json(&verify_before), json(&verify_after));
    assert_eq!(
        (
            &a["data"]["bound"],
            &a["data"]["stored"],
            &a["data"]["problems"]
        ),
        (
            &b["data"]["bound"],
            &b["data"]["stored"],
            &b["data"]["problems"]
        )
    );
    assert_eq!(
        json(&gate_after)["data"]["violations"],
        json(&gate_before)["data"]["violations"]
    );
    let full = repo.canon(&["artifacts", "verify", "--json"]);
    assert_eq!(full.status.code(), Some(0), "{}", text(&full));

    let human = repo.canon(&[
        "artifacts",
        "prune",
        "--commit",
        "--plan-digest",
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
    ]);
    assert_eq!(
        human.status.code(),
        Some(2),
        "a stale digest is refused: {}",
        text(&human)
    );
    let again = repo.preview(&[]);
    assert_eq!(again["data"]["delete"]["blobs"], 0, "{again}");
}

/// artifacts.prune.05: a ledger or a staging area that cannot be read in full is no keep list: the preview and the commit refuse with exit 2
/// and nothing is deleted.
#[test]
fn artifacts_prune_05_records_that_cannot_be_read_delete_nothing_and_are_refused() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    let preview = repo.preview(&[]);
    let before = repo.local_blobs();

    // A committed evidence record that is not where its own content puts it.
    let dir = repo.path().join(".canon/ledger/kind=evidence");
    let record = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let moved = dir.join("root_scenario_game.run.01_00000000.json");
    std::fs::rename(&record, &moved).unwrap();
    let out = repo.canon(&["artifacts", "prune", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let out = repo.commit(&preview);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(
        repo.local_blobs(),
        before,
        "nothing is deleted when the keep list is not known"
    );
    std::fs::rename(&moved, &record).unwrap();
    assert_eq!(
        repo.preview(&[])["data"]["delete"]["blobs"],
        1,
        "the repo reads again once the record is back"
    );

    // A staged record that is no record.
    let staging = repo.path().join(".canon/ledger/_staging/kind=evidence");
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(
        staging.join("root_scenario_game.run.01_deadbeef.json"),
        b"{ not json",
    )
    .unwrap();
    let out = repo.canon(&["artifacts", "prune", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(repo.local_blobs(), before);
}

/// artifacts.prune.06: a staged (not yet promoted) record's blob stays, a superseded record's blob goes, and a blob that the latest evidence and
/// a current review both bind names both reasons.
#[test]
fn artifacts_prune_06_each_kept_blob_names_every_reason_that_holds() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.attest(V2, true);
    // A review of the scenario that looked at the same report the latest evidence binds.
    repo.ok(&[
        "reviews",
        "scenario",
        "game.run.01",
        "--project",
        "root",
        "--original-spec-ref",
        "specs/run.feature",
        "--actor",
        "reviewer-1",
        "--session",
        "sess-reviewer-1",
        "--role",
        "reviewer",
        "--artifact",
        "reports/smoke.json",
    ]);
    // A third report, attested but not promoted yet.
    repo.attest(V3, false);

    let body = repo.preview(&[]);
    let kept: BTreeMap<String, Vec<String>> = body["data"]["keep"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["sha256"].as_str().unwrap().to_string(),
                item["reasons"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|reason| reason.as_str().unwrap().to_string())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        kept.get(&sha(V2)),
        Some(&vec![
            "latest-evidence".to_string(),
            "current-review".to_string()
        ]),
        "{body}"
    );
    assert_eq!(
        kept.get(&sha(V3)),
        Some(&vec!["staged".to_string()]),
        "{body}"
    );
    assert!(
        !kept.contains_key(&sha(V1)),
        "the superseded record's blob is not kept: {body}"
    );
    assert_eq!(digests(&body["data"]["blobs"]), vec![sha(V1)], "{body}");
    assert_eq!(
        (
            body["data"]["keep"]["reasons"]["latest-evidence"].as_u64(),
            body["data"]["keep"]["reasons"]["current-review"].as_u64(),
            body["data"]["keep"]["reasons"]["staged"].as_u64()
        ),
        (Some(1), Some(1), Some(1))
    );

    let done = repo.commit(&body);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert_eq!(repo.local_blobs(), {
        let mut kept = vec![sha(V2), sha(V3)];
        kept.sort();
        kept
    });
    // Promoting the staged record afterwards still finds its blob.
    repo.ok(&["gate", "promote"]);
    let full = repo.canon(&["artifacts", "verify", "--json"]);
    assert_eq!(full.status.code(), Some(0), "{}", text(&full));
    assert_eq!(
        repo.canon(&["gate", "check", "--json"]).status.code(),
        Some(0)
    );
}

/// artifacts.prune.07: a commit that stops after it deleted some blobs says what it deleted (`ARTIFACTS_PRUNE_INCOMPLETE`, exit 1, the state read
/// first); a new preview lists what remains and its commit finishes, and no blob a record binds was touched.
#[test]
fn artifacts_prune_07_a_delete_that_stops_part_way_says_what_was_deleted_and_the_rest_finishes() {
    let repo = new_repo();
    repo.attest(V1, true);
    for orphan in [O1, O2, O3] {
        repo.orphan(orphan);
    }
    let preview = repo.preview(&[]);
    let argv: Vec<String> = step::argv(&preview["meta"]["next"][0]);
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let stopped = repo.canon_env(
        &args,
        &[("CANON_TEST_STOP_AT", "artifacts-prune-after-delete")],
    );
    assert_eq!(stopped.status.code(), Some(1), "{}", text(&stopped));
    let body = json(&stopped);
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str(),
            body["error"]["retryable"].as_bool()
        ),
        (
            Some("ARTIFACTS_PRUNE_INCOMPLETE"),
            Some("WRITE_FAILED"),
            Some(false)
        ),
        "{body}"
    );
    assert_eq!(body["data"]["deleted"]["blobs"], 1, "{body}");
    assert_eq!(
        step::argv(&body["meta"]["next"][0])[0],
        "artifacts",
        "the state is read first: {body}"
    );
    assert_eq!(
        step::argv(&body["meta"]["next"][0])[1],
        "verify",
        "the state is read first: {body}"
    );
    assert_eq!(
        repo.local_blobs().len(),
        3,
        "the bound blob and two orphans remain"
    );
    assert!(repo.blob(V1).exists());

    let again = repo.preview(&[]);
    assert_eq!(again["data"]["delete"]["blobs"], 2, "{again}");
    let stale = repo.canon(&args);
    assert_eq!(
        stale.status.code(),
        Some(2),
        "the old digest is stale now: {}",
        text(&stale)
    );
    let done = repo.commit(&again);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert_eq!(repo.local_blobs(), vec![sha(V1)]);
    assert_eq!(repo.canon(&["artifacts", "verify",]).status.code(), Some(0));
}

/// Rewrites the evidence record at `path` to say it was written `days` ago and bound `digest`, under the file name its new content resolves to, in
/// the archive (a superseded version: only its time can keep its blob).
fn aged_copy(repo: &Repo, days: i64, digest: &str) {
    let archive = repo.path().join(".canon/archive/kind=evidence");
    let source = std::fs::read_dir(&archive)
        .unwrap()
        .flatten()
        .next()
        .expect("an archived (superseded) record")
        .path();
    let mut record: Value = serde_json::from_slice(&std::fs::read(&source).unwrap()).unwrap();
    record["at"] = Value::String(
        (chrono::Utc::now() - chrono::Duration::days(days))
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    );
    record["attachments"][0]["sha256"] = Value::String(digest.to_string());
    canon_store::seal_record(canon_model::RecordKind::Evidence, &mut record)
        .expect("re-seal aged evidence record");
    let relative =
        canon_store::partition::expected_relative_path(canon_model::RecordKind::Evidence, &record)
            .expect("the aged record has a layout name");
    let target = repo.path().join(".canon/archive").join(relative);
    std::fs::write(&target, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// artifacts.prune.08: `--keep-days` keeps the blobs the records written in that many days bind (a superseded record's among them) and deletes the
/// older ones; without it only the gate's set stays; the commit command of the preview carries the option.
#[test]
fn artifacts_prune_08_keep_days_keeps_the_blobs_of_recent_records() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.attest(V2, true);
    repo.orphan(O1);
    // A superseded record from 90 days ago that bound O1.
    aged_copy(&repo, 90, &sha(O1));

    let plain = repo.preview(&[]);
    let mut doomed = vec![sha(V1), sha(O1)];
    doomed.sort();
    assert_eq!(
        digests(&plain["data"]["blobs"]),
        doomed,
        "without the option only the latest evidence stays: {plain}"
    );
    assert!(plain["data"].get("keepDays").is_none());

    let recent = repo.preview(&["--keep-days", "30"]);
    assert_eq!(recent["data"]["keepDays"], 30);
    assert_eq!(
        digests(&recent["data"]["blobs"]),
        vec![sha(O1)],
        "the 90-day-old record's blob goes, the 3-minute-old superseded record's stays: {recent}"
    );
    let reasons = |digest: &str| -> Vec<String> {
        recent["data"]["keep"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["sha256"] == digest)
            .unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|reason| reason.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(reasons(&sha(V1)), vec!["within-keep-days"], "{recent}");
    assert_eq!(
        reasons(&sha(V2)),
        vec!["latest-evidence", "within-keep-days"],
        "{recent}"
    );
    assert_eq!(
        recent["meta"]["next"][0]["arguments"]["keepDays"], 30,
        "the commit carries the option it was planned with: {recent}"
    );

    let long = repo.preview(&["--keep-days", "120"]);
    assert_eq!(long["data"]["delete"]["blobs"], 0, "{long}");
    assert_eq!(commit_steps(&long), 0);

    let done = repo.commit(&recent);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    let mut kept = vec![sha(V1), sha(V2)];
    kept.sort();
    assert_eq!(repo.local_blobs(), kept);
    // A commit planned without the option is not the plan with it.
    let stale = repo.canon(&[
        "artifacts",
        "prune",
        "--keep-days",
        "30",
        "--commit",
        "--plan-digest",
        plain["data"]["planDigest"].as_str().unwrap(),
    ]);
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
}

/// artifacts.prune.09: `--keep-days` is a whole number of 1 or more: 0, a negative number, a fraction and a word are refused with exit 2 and
/// nothing is deleted.
#[test]
fn artifacts_prune_09_keep_days_below_one_is_refused() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    let before = repo.files();
    for value in ["0", "-1", "1.5", "many", ""] {
        let args = [
            "artifacts",
            "prune",
            &format!("--keep-days={value}"),
            "--json",
        ];
        let out = repo.canon(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "--keep-days={value}: {}",
            text(&out)
        );
        let body = json(&out);
        assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
        assert_eq!(body["error"]["field"], "/keepDays", "{body}");
    }
    let out = repo.canon(&[
        "artifacts",
        "prune",
        "--keep-days",
        "-1",
        "--commit",
        "--plan-digest",
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(repo.files(), before);
}

/// artifacts.prune.12: evidence bound after the preview changes the plan: the old digest is `PLAN_STALE` (exit 2) and no blob is deleted; the
/// new preview has a digest that commits.
#[test]
fn artifacts_prune_12_a_plan_whose_records_changed_since_its_preview_is_refused() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    repo.orphan(O2);
    let preview = repo.preview(&[]);
    let blobs = repo.local_blobs();

    // New evidence binds an orphan: the plan's list and the records it read both changed.
    repo.report(O1);
    let args = Repo::attest_args(&[]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    repo.ok(&args);
    repo.ok(&["gate", "promote"]);
    let before = repo.files();
    let stale = repo.commit(&preview);
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    let body = json(&stale);
    assert_eq!(body["error"]["code"], "PLAN_STALE", "{body}");
    assert_eq!(repo.files(), before, "a stale plan deletes nothing");
    assert_eq!(repo.local_blobs(), blobs);

    let fresh = repo.preview(&[]);
    assert_ne!(fresh["data"]["planDigest"], preview["data"]["planDigest"]);
    let mut expected = vec![sha(V1), sha(O2)];
    expected.sort();
    assert_eq!(
        digests(&fresh["data"]["blobs"]),
        expected,
        "the blob the new evidence binds is kept now: {fresh}"
    );
    let done = repo.commit(&fresh);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert_eq!(repo.local_blobs(), vec![sha(O1)]);

    // A record that is only staged changes the plan too.
    let again = new_repo();
    again.attest(V1, true);
    again.orphan(O1);
    let preview = again.preview(&[]);
    again.attest(V2, false);
    let stale = again.commit(&preview);
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    assert_eq!(json(&stale)["error"]["code"], "PLAN_STALE");
    assert!(again.blob(O1).exists());
}

/// artifacts.prune.13: `--commit` takes its plan digest, and the digest its `--commit`: either alone is refused with exit 2 and nothing is deleted.
#[test]
fn artifacts_prune_13_commit_without_a_plan_digest_is_refused() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    let before = repo.files();
    let out = repo.canon(&["artifacts", "prune", "--commit", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    let body = json(&out);
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
    assert_eq!(body["error"]["field"], "/planDigest", "{body}");
    let digest = repo.preview(&[])["data"]["planDigest"]
        .as_str()
        .unwrap()
        .to_string();
    let out = repo.canon(&["artifacts", "prune", "--plan-digest", &digest, "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert_eq!(repo.files(), before);
}

// ---- 0.39 `canon-0-39-prune-temps`: the stale `.tmp-` files a killed blob write left ----

const MINUTE: Duration = Duration::from_secs(60);

impl Repo {
    /// A staging temp file of the shape a blob write gives it, `.tmp-<sha256 of bytes>-<tag>-<tag>`, last modified `age` ago (`None`: an hour from
    /// now, a clock that ran ahead).
    fn temp(&self, tag: u32, bytes: &[u8], age: Option<Duration>) -> PathBuf {
        std::fs::create_dir_all(self.path().join(".canon/artifacts/sha256")).unwrap();
        let path = self
            .path()
            .join(".canon/artifacts/sha256")
            .join(format!(".tmp-{}-{tag}-{tag}", sha(bytes)));
        std::fs::write(&path, bytes).unwrap();
        let time = match age {
            Some(age) => SystemTime::now() - age,
            None => SystemTime::now() + Duration::from_secs(3600),
        };
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
        path
    }

    fn verify(&self, extra: &[&str]) -> (Output, Value) {
        let mut args = vec!["artifacts", "verify"];
        args.extend_from_slice(extra);
        args.push("--json");
        let out = self.canon(&args);
        let body = json(&out);
        (out, body)
    }
}

fn temp_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// artifacts.prune.16 (F1): a temp file written 6 minutes ago is in the preview's `staleTemps` with its bytes and the preview changes no file; a
/// name that is not the staging shape (`.tmp-x`) and a directory of the shape are not listed.
#[test]
fn artifacts_prune_16_the_preview_lists_a_stale_temp_file_and_leaves_it() {
    let repo = new_repo();
    let old = repo.temp(1, b"half a report", Some(6 * MINUTE));
    std::fs::write(repo.path().join(".canon/artifacts/sha256/.tmp-x"), b"mine").unwrap();
    std::fs::create_dir(
        repo.path()
            .join(format!(".canon/artifacts/sha256/.tmp-{}-2-2", sha(b"dir"))),
    )
    .unwrap();
    let before = repo.files();

    let body = repo.preview(&[]);
    let temps = &body["data"]["staleTemps"];
    assert_eq!(
        (temps["files"].as_u64(), temps["bytes"].as_u64()),
        (Some(1), Some(13)),
        "{body}"
    );
    assert_eq!(
        temps["items"],
        serde_json::json!([{"name": temp_name(&old), "bytes": 13}]),
        "{body}"
    );
    assert_eq!(
        body["data"]["delete"]["blobs"], 0,
        "a temp file is no blob: {body}"
    );
    assert_eq!(body["data"]["blobs"], serde_json::json!([]), "{body}");
    assert_eq!(
        commit_steps(&body),
        1,
        "temp files and no blob to delete still offer the commit: {body}"
    );
    assert_eq!(repo.files(), before, "a preview writes nothing");

    let said = text(&repo.canon(&["artifacts", "prune"]));
    assert!(
        said.contains(&temp_name(&old)) && said.contains("--commit --plan-digest"),
        "{said}"
    );
    assert_eq!(repo.files(), before);
}

/// artifacts.prune.28 (F1, failure): a name that is not the staging shape (`.tmp-x`), a directory of the shape and a young temp file are not listed;
/// a store with neither a blob nor a stale temp file offers no commit.
#[test]
fn artifacts_prune_28_what_is_no_stale_temp_file_is_not_listed_and_offers_no_commit() {
    let repo = new_repo();
    std::fs::create_dir_all(repo.path().join(".canon/artifacts/sha256")).unwrap();
    let mine = repo.path().join(".canon/artifacts/sha256/.tmp-x");
    std::fs::write(&mine, b"mine").unwrap();
    let dir = repo
        .path()
        .join(format!(".canon/artifacts/sha256/.tmp-{}-2-2", sha(b"dir")));
    std::fs::create_dir(&dir).unwrap();
    repo.temp(1, b"young", Some(MINUTE));
    let before = repo.files();
    let body = repo.preview(&[]);
    assert_eq!(body["data"]["staleTemps"]["files"], 0, "{body}");
    assert_eq!(
        body["data"]["staleTemps"]["items"],
        serde_json::json!([]),
        "{body}"
    );
    assert_eq!(commit_steps(&body), 0, "{body}");
    assert!(mine.exists() && dir.is_dir());
    assert_eq!(repo.files(), before);
}

/// artifacts.prune.17 (F2): the digest of the preview deletes the listed temp file with the blobs and counts it apart; the kept blob,
/// `artifacts verify` and `gate check` answer as before. A repo with only a temp file is cleaned too, and what is not a staging name stays.
#[test]
fn artifacts_prune_17_the_commit_deletes_the_listed_temp_files_with_the_blobs() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    let old = repo.temp(1, b"half a report", Some(6 * MINUTE));
    let mine = repo.path().join(".canon/artifacts/sha256/.tmp-x");
    std::fs::write(&mine, b"mine").unwrap();
    let (verify_before, gate_before) = state(&repo);
    assert_eq!(
        (verify_before.status.code(), gate_before.status.code()),
        (Some(0), Some(0))
    );

    let preview = repo.preview(&[]);
    let done = repo.commit(&preview);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    let body = json(&done);
    assert_eq!(
        (
            body["data"]["deleted"]["blobs"].as_u64(),
            body["data"]["deleted"]["staleTemps"]["files"].as_u64(),
            body["data"]["deleted"]["staleTemps"]["bytes"].as_u64()
        ),
        (Some(1), Some(1), Some(13)),
        "{body}"
    );
    assert_eq!(
        body["data"]["deleted"]["bytes"],
        O1.len(),
        "the temp bytes are not in the blob bytes: {body}"
    );
    assert!(
        !old.exists() && mine.exists(),
        "only the listed stale temp file goes"
    );
    assert_eq!(repo.local_blobs(), vec![".tmp-x".to_string(), sha(V1)]);
    let (verify_after, gate_after) = state(&repo);
    assert_eq!(
        (verify_after.status.code(), gate_after.status.code()),
        (Some(0), Some(0))
    );
    assert_eq!(
        json(&verify_after)["data"]["problems"],
        json(&verify_before)["data"]["problems"]
    );
    assert_eq!(json(&verify_after)["data"]["staleTemps"]["files"], 0);
    let again = repo.preview(&[]);
    assert_eq!(
        commit_steps(&again),
        0,
        "a second run finds nothing: {again}"
    );

    // Only a temp file: still a plan, and the commit deletes it.
    let only = new_repo();
    let old = only.temp(7, b"a killed upload", Some(6 * MINUTE));
    let preview = only.preview(&[]);
    assert_eq!(preview["data"]["staleTemps"]["files"], 1, "{preview}");
    let done = only.commit(&preview);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert!(!old.exists());
    assert_eq!(json(&done)["data"]["deleted"]["staleTemps"]["files"], 1);
}

/// artifacts.prune.18 (F2, failure): a store directory that cannot be written is refused before the temp file is touched.
#[test]
fn artifacts_prune_18_an_unwritable_store_directory_refuses_the_commit_and_keeps_the_temp_files() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = new_repo();
    let old = repo.temp(1, b"half a report", Some(6 * MINUTE));
    let preview = repo.preview(&[]);
    let dir = repo.path().join(".canon/artifacts/sha256");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let refused = repo.commit(&preview);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    let body = json(&refused);
    assert!(
        body["error"]["code"]
            .as_str()
            .unwrap()
            .starts_with("WRITE_"),
        "{body}"
    );
    assert!(old.exists(), "nothing was deleted");
    let done = repo.commit(&preview);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert!(!old.exists());
}

/// artifacts.prune.19 (F3): a temp file written a minute ago may be a live write: it is not in the preview and stays after a commit that deletes an
/// older one; a temp file stamped in the future stays too.
#[test]
fn artifacts_prune_19_a_young_or_future_temp_file_is_never_listed_or_deleted() {
    let repo = new_repo();
    let young = repo.temp(1, b"young", Some(MINUTE));
    let edge = repo.temp(
        2,
        b"just under the floor",
        Some(4 * MINUTE + Duration::from_secs(30)),
    );
    let future = repo.temp(3, b"future", None);
    let old = repo.temp(4, b"old", Some(6 * MINUTE));

    let preview = repo.preview(&[]);
    assert_eq!(
        preview["data"]["staleTemps"]["items"],
        serde_json::json!([{"name": temp_name(&old), "bytes": 3}]),
        "{preview}"
    );
    let done = repo.commit(&preview);
    assert_eq!(done.status.code(), Some(0), "{}", text(&done));
    assert!(!old.exists());
    assert!(
        young.exists() && edge.exists() && future.exists(),
        "only the stale file goes"
    );
    let again = repo.preview(&[]);
    assert_eq!(again["data"]["staleTemps"]["files"], 0, "{again}");
    assert_eq!(commit_steps(&again), 0);
}

/// artifacts.prune.29 (F3, failure): a temp file stamped in the future, and one just under the five-minute floor, are no stale files: the preview
/// lists none and offers no commit, and nothing changes.
#[test]
fn artifacts_prune_29_a_future_or_just_young_temp_file_is_no_stale_file() {
    let repo = new_repo();
    let future = repo.temp(1, b"future", None);
    let edge = repo.temp(
        2,
        b"just under the floor",
        Some(4 * MINUTE + Duration::from_secs(30)),
    );
    let before = repo.files();
    let body = repo.preview(&[]);
    assert_eq!(body["data"]["staleTemps"]["files"], 0, "{body}");
    assert_eq!(commit_steps(&body), 0, "{body}");
    assert!(future.exists() && edge.exists());
    assert_eq!(repo.files(), before);
}

/// artifacts.prune.20 (F4): `artifacts verify` counts the stale temp file, names `canon artifacts prune`, exits 0 and leaves it; without temp
/// files `staleTemps` is 0 and the human output has no such line.
#[test]
fn artifacts_prune_20_verify_counts_the_stale_temp_files_and_deletes_nothing() {
    let repo = new_repo();
    repo.attest(V1, true);
    let (clean, body) = repo.verify(&[]);
    assert_eq!(clean.status.code(), Some(0));
    assert_eq!(
        (
            body["data"]["staleTemps"]["files"].as_u64(),
            body["data"]["staleTemps"]["bytes"].as_u64()
        ),
        (Some(0), Some(0)),
        "{body}"
    );

    let old = repo.temp(1, b"half a report", Some(6 * MINUTE));
    let young = repo.temp(2, b"young", Some(MINUTE));
    let before = repo.files();
    let (out, body) = repo.verify(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(
        (
            body["data"]["staleTemps"]["files"].as_u64(),
            body["data"]["staleTemps"]["bytes"].as_u64()
        ),
        (Some(1), Some(13)),
        "{body}"
    );
    assert_eq!(body["data"]["problems"], serde_json::json!([]), "{body}");
    let human = repo.canon(&["artifacts", "verify"]);
    assert_eq!(human.status.code(), Some(0));
    let said = text(&human);
    assert!(said.contains("canon artifacts prune"), "{said}");
    assert!(old.exists() && young.exists());
    assert_eq!(repo.files(), before, "verify deletes nothing");
}

/// artifacts.prune.21 (F4, failure): a store directory that cannot be read, or is no directory, leaves the count unknown: the line says it
/// could not be read and the JSON has no count (never 0); the bound files' result is unchanged.
#[test]
fn artifacts_prune_21_an_unreadable_store_directory_is_not_a_zero_count() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = new_repo();
    repo.temp(1, b"half a report", Some(6 * MINUTE));
    let dir = repo.path().join(".canon/artifacts/sha256");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    let (out, body) = repo.verify(&[]);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "no bound file is in question: {}",
        text(&out)
    );
    assert!(
        body["data"]["staleTemps"].get("files").is_none()
            && body["data"]["staleTemps"]["unreadable"].is_string(),
        "{body}"
    );

    // A regular file where the directory belongs.
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, b"not a directory").unwrap();
    let (out, body) = repo.verify(&[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        body["data"]["staleTemps"].get("files").is_none()
            && body["data"]["staleTemps"]["unreadable"].is_string(),
        "{body}"
    );
}

/// artifacts.prune.22 (F5): a temp file deleted, or one more written, after the preview makes the plan stale: exit 2 `PLAN_STALE` and every file
/// stays. A commit without the digest is refused and deletes nothing.
#[test]
fn artifacts_prune_22_a_temp_file_that_changed_since_the_preview_makes_the_plan_stale() {
    let repo = new_repo();
    let first = repo.temp(1, b"one", Some(6 * MINUTE));
    let second = repo.temp(2, b"two", Some(6 * MINUTE));
    let preview = repo.preview(&[]);

    std::fs::remove_file(&second).unwrap();
    let before = repo.files();
    let stale = repo.commit(&preview);
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    let body = json(&stale);
    assert_eq!(body["error"]["code"], "PLAN_STALE", "{body}");
    assert_eq!(repo.files(), before);

    let preview = repo.preview(&[]);
    let third = repo.temp(3, b"three", Some(6 * MINUTE));
    let before = repo.files();
    let stale = repo.commit(&preview);
    assert_eq!(stale.status.code(), Some(2), "{}", text(&stale));
    assert_eq!(json(&stale)["error"]["code"], "PLAN_STALE");
    assert_eq!(repo.files(), before);
    assert!(first.exists() && third.exists());

    // A commit with no digest takes the digest of the last preview, which the new temp file made stale.
    let none = repo.canon(&["artifacts", "prune", "--commit", "--json"]);
    assert_eq!(none.status.code(), Some(2), "{}", text(&none));
    assert_eq!(json(&none)["error"]["code"], "PLAN_STALE");
    assert_eq!(repo.files(), before);

    let fresh = repo.preview(&[]);
    assert_eq!(repo.commit(&fresh).status.code(), Some(0));
    assert!(!first.exists() && !third.exists());
}

/// artifacts.prune.23 (F2, failure): a temp file that cannot be deleted stops the run like a blob does: after some were deleted it is
/// `ARTIFACTS_PRUNE_INCOMPLETE` (`WRITE_FAILED`, the state read first) with what went in `data.deleted.staleTemps`; a new preview lists what remains
/// and its commit finishes.
#[test]
fn artifacts_prune_23_a_temp_file_delete_that_stops_part_way_says_what_was_deleted() {
    let repo = new_repo();
    repo.temp(1, b"one", Some(6 * MINUTE));
    repo.temp(2, b"two", Some(6 * MINUTE));
    let preview = repo.preview(&[]);
    let argv: Vec<String> = step::argv(&preview["meta"]["next"][0]);
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let stopped = repo.canon_env(
        &args,
        &[("CANON_TEST_STOP_AT", "artifacts-prune-temp-after-delete")],
    );
    assert_eq!(stopped.status.code(), Some(1), "{}", text(&stopped));
    let body = json(&stopped);
    assert_eq!(
        (
            body["error"]["code"].as_str(),
            body["error"]["reason"].as_str()
        ),
        (Some("ARTIFACTS_PRUNE_INCOMPLETE"), Some("WRITE_FAILED")),
        "{body}"
    );
    assert_eq!(
        (
            body["data"]["deleted"]["staleTemps"]["files"].as_u64(),
            body["data"]["deleted"]["blobs"].as_u64()
        ),
        (Some(1), Some(0)),
        "{body}"
    );
    assert_eq!(
        step::argv(&body["meta"]["next"][0])[1],
        "verify",
        "the state is read first: {body}"
    );
    let rest = repo.preview(&[]);
    assert_eq!(rest["data"]["staleTemps"]["files"], 1, "{rest}");
    assert_eq!(repo.commit(&rest).status.code(), Some(0));
    assert_eq!(repo.local_blobs(), Vec::<String>::new());
}

/// artifacts.prune.25 (F1, edge): the preview names at most 50 temp files; `files` and `bytes` count them all.
#[test]
fn artifacts_prune_25_the_listed_names_are_cut_but_the_totals_count_every_temp_file() {
    let repo = new_repo();
    for tag in 0..52u32 {
        repo.temp(tag, format!("temp {tag}").as_bytes(), Some(6 * MINUTE));
    }
    let preview = repo.preview(&[]);
    assert_eq!(
        (
            preview["data"]["staleTemps"]["files"].as_u64(),
            preview["data"]["staleTemps"]["items"]
                .as_array()
                .map(Vec::len)
        ),
        (Some(52), Some(50)),
        "{preview}"
    );
    let done = repo.commit(&preview);
    assert_eq!(json(&done)["data"]["deleted"]["staleTemps"]["files"], 52);
    assert_eq!(repo.local_blobs(), Vec::<String>::new());
}

/// artifacts.prune.30: with the local store `evidence add`, `artifacts store` and `prune` write and keep the plain blob and never a `.zst`; prune
/// deletes only the blob no record binds.
#[test]
fn artifacts_prune_30_the_local_store_writes_and_keeps_plain_blobs_and_never_a_zst() {
    let repo = new_repo();
    repo.attest(V1, true);
    repo.orphan(O1);
    repo.ok(&["artifacts", "store"]);
    assert_eq!(
        std::fs::read(repo.blob(V1)).unwrap(),
        V1,
        "the blob is the plain bytes"
    );
    assert!(
        repo.local_blobs()
            .iter()
            .all(|name| !name.ends_with(".zst")),
        "{:?}",
        repo.local_blobs()
    );
    let preview = repo.preview(&[]);
    assert_eq!(preview["data"]["delete"]["blobs"], 1, "{preview}");
    assert_eq!(repo.commit(&preview).status.code(), Some(0));
    assert_eq!(repo.local_blobs(), vec![sha(V1)]);
}

/// artifacts.prune.31: a `<digest>.zst` in the blob directory is no blob: the store reads the digest as missing, `verify` does not count it and
/// `prune` does not delete it.
#[test]
fn artifacts_prune_31_a_zst_file_in_the_blob_directory_is_not_a_blob() {
    let repo = new_repo();
    repo.attest(V1, true);
    let stray = repo
        .path()
        .join(".canon/artifacts/sha256")
        .join(format!("{}.zst", sha(O1)));
    std::fs::write(&stray, O1).unwrap();
    let verify = repo.canon(&["artifacts", "verify", "--json"]);
    assert!(
        verify.status.success()
            && json(&verify)["data"]["problems"]
                .as_array()
                .map_or(0, Vec::len)
                == 0,
        "{}",
        text(&verify)
    );
    let prune = repo.preview(&[]);
    assert_eq!(prune["data"]["delete"]["blobs"], 0, "{prune}");
    assert_eq!(commit_steps(&prune), 0, "nothing to delete: {prune}");
    assert!(stray.exists());
    // A record bound to V1 whose only local trace is `<digest>.zst` reads as missing.
    std::fs::remove_file(repo.blob(V1)).unwrap();
    std::fs::remove_file(repo.path().join("reports/smoke.json")).unwrap();
    std::fs::write(
        repo.path()
            .join(".canon/artifacts/sha256")
            .join(format!("{}.zst", sha(V1))),
        V1,
    )
    .unwrap();
    let gate = repo.canon(&["gate", "check", "--json"]);
    assert_eq!(gate.status.code(), Some(1), "{}", text(&gate));
    let classes: Vec<String> = json(&gate)["data"]["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["class"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(classes, vec!["stale-evidence"], "{}", text(&gate));
}

/// The order of a paged destructive preview's steps (ATIP-0041 1.1): `meta.next[0]` commits the whole plan the preview
/// printed, `meta.next[1]` reads the next page.
fn commit_step_leads(answer: &Value) -> Result<(), String> {
    let next = answer["meta"]["next"]
        .as_array()
        .ok_or("the answer has no meta.next")?;
    let [lead, page, ..] = next.as_slice() else {
        return Err(format!(
            "meta.next holds {} steps, not the commit and the next page",
            next.len()
        ));
    };
    let commits = lead["operation"] == "artifacts.prune"
        && lead["arguments"]["commit"] == true
        && lead["arguments"]["planDigest"] == answer["data"]["planDigest"];
    if !commits {
        return Err(format!(
            "meta.next[0] is not the commit step of the plan: {lead}"
        ));
    }
    let pages = page["operation"] == "artifacts.prune"
        && page["arguments"]["cursor"] == answer["meta"]["page"]["nextCursor"]
        && page["arguments"]["limit"] == 1;
    if !pages {
        return Err(format!("meta.next[1] is not the next page: {page}"));
    }
    Ok(())
}

#[test]
fn atip_claim20_21_a_paged_preview_puts_the_commit_step_first_and_the_next_page_second() {
    let repo = new_repo();
    for orphan in [O1, O2, O3] {
        repo.orphan(orphan);
    }
    let preview = repo.preview(&["--limit", "1"]);
    assert_eq!(commit_step_leads(&preview), Ok(()), "{preview}");

    let mut swapped = preview;
    swapped["meta"]["next"]
        .as_array_mut()
        .expect("steps")
        .swap(0, 1);
    let failure = commit_step_leads(&swapped)
        .expect_err("the order test fails an answer whose first step is the next page");
    assert!(failure.starts_with("meta.next[0]"), "{failure}");
}
