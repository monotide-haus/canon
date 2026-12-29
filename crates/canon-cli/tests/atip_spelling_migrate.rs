//! `canon migrate` brings a 0.48 repository to the atip/2 spellings of 0.49 (`canon-0-49-atip-2`, F6): the `AGENTS.md` block, the
//! skill stubs and retrieve hook scripts of the four harnesses, and the hook commands whose command word alone changes; a hook line
//! a word change would not mend is listed and left; `canon migrate-revert` restores every file. The repository is laid out from the
//! files canon 0.48.1 wrote (`tests/fixtures/v0_48/`: `init`, `gate install-hooks` and `skills install` of a new repository).

#[path = "support/hermetic.rs"]
mod hermetic;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use canon_learn::{
    ParquetStrategyStore, StrategyId, StrategyItem, StrategyItemFields, StrategyStore, TrajectoryId,
};
use canon_model::ids::{regime_key, RegimeKey, RoleId};
use chrono::Utc;
use serde_json::Value;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/v0_48");
/// Fixture files that carry a name a tool would read in place: stored with a suffix, written without it.
const RENAMED: [(&str, &str); 3] = [
    ("AGENTS.md.fixture", "AGENTS.md"),
    ("canon.yaml.fixture", "canon.yaml"),
    ("gitignore.fixture", ".gitignore"),
];
const HOOK: &str = ".claude/skills/canon/scripts/canon-retrieve-pre-dispatch.sh";
const MARK_BEGIN: &str = "<!-- canon:begin -->";
const MARK_END: &str = "<!-- canon:end -->";

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ACTOR", "canon")
        .env_remove("CANON_ROLE")
        .env_remove("CANON_SKILLS_SOURCE")
        .output()
        .expect("spawn canon")
}

fn ok(repo: &Path, args: &[&str]) -> Output {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&out.stdout)))
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git on PATH");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn have(cmd: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {cmd}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn copy_fixture(dir: &Path, repo: &Path) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            copy_fixture(&path, &repo.join(&name));
        } else {
            let renamed = RENAMED
                .iter()
                .find(|(from, _)| *from == name)
                .map_or(name.as_str(), |(_, to)| to);
            std::fs::create_dir_all(repo).unwrap();
            std::fs::write(repo.join(renamed), std::fs::read(&path).unwrap()).unwrap();
        }
    }
}

/// The repository canon 0.48.1 left after `init --harness claude --harness codex --harness omp --harness pi`,
/// `gate install-hooks` and `skills install`, committed. `AGENTS.md` carries the owner's text before and after the canon block.
fn repo_048() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    copy_fixture(Path::new(FIXTURE), repo);
    let block = std::fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    std::fs::write(repo.join("AGENTS.md"), format!("# The owner's own heading\n\nRules the owner wrote before the block.\n\n{block}\n## After the block\n\nTrailing rules, kept byte for byte.\n")).unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "a 0.48 repo"]);
    dir
}

/// Every file under the repo except `.git`, the backup and the lock files of `.canon/` (local process state), as path -> bytes.
fn tree(repo: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![repo.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let relative = path
                .strip_prefix(repo)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if relative == ".git" || relative == ".canon/migrate-backup" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if !(relative.starts_with(".canon/") && relative.ends_with(".lock")) {
                out.insert(relative, std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

fn preview(repo: &Path) -> Value {
    json(&ok(repo, &["migrate", "--json"]))
}

fn commit_plan(repo: &Path, preview: &Value) -> Value {
    let digest = preview["data"]["planDigest"].as_str().unwrap().to_string();
    json(&ok(
        repo,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    ))
}

/// The second run plans the move of the old policy keys alone, which a person approves (0.73); it is committed as theirs.
fn move_policy(repo: &Path) {
    let planned = preview(repo);
    let paths: Vec<&str> = planned["data"]["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|effect| effect["path"].as_str())
        .collect();
    assert_eq!(
        paths,
        [".canon/policy.yaml", ".canon/policy.approval.json"],
        "{planned}"
    );
    let digest = planned["data"]["planDigest"].as_str().unwrap();
    ok(
        repo,
        &[
            "migrate",
            "--commit",
            "--plan-digest",
            digest,
            "--approver",
            "owner",
            "--json",
        ],
    );
}

fn steps(report: &Value) -> Vec<String> {
    report["data"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn commands(settings: &Value) -> Vec<String> {
    settings["hooks"]["PreToolUse"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["hooks"].as_array().unwrap())
        .map(|hook| hook["command"].as_str().unwrap().to_string())
        .collect()
}

fn read_json(repo: &Path, path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(repo.join(path)).unwrap()).unwrap()
}

fn area_hash(area: &str) -> String {
    let out = Command::new("sh").arg("-c").arg(format!("printf '%s' '{area}' | sha256sum 2>/dev/null | cut -c1-12 || printf '%s' '{area}' | shasum -a 256 | cut -c1-12")).output().expect("hash");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A strategy the hook finds for a `code-reviewer` dispatch in `repo`.
fn seed_guidance(repo: &Path) {
    let name = repo.file_name().unwrap().to_string_lossy().into_owned();
    let regime = RegimeKey::parse(regime_key(
        "code-reviewer",
        &name,
        "general",
        &area_hash("general"),
    ))
    .unwrap();
    let role = RoleId::parse("code-reviewer").unwrap();
    let store = ParquetStrategyStore::open(repo.join(".canon").join("learn").join("strategies"));
    let item = StrategyItem::new(StrategyItemFields {
        id: StrategyId::new(),
        regime_key: regime,
        role,
        title: "review for null derefs".into(),
        description: "description".into(),
        content: "always check Option before unwrap".into(),
        source_trajectory_ids: vec![TrajectoryId::new()],
        recorded_at: Utc::now(),
    });
    store.append(&item).expect("seed strategy");
}

/// The installed retrieve hook on a `Task` dispatch, the way a harness runs it (hook JSON on stdin).
fn run_hook(repo: &Path) -> Output {
    use std::io::Write;
    let bin_dir = Path::new(env!("CARGO_BIN_EXE_canon"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut child = hermetic::scrub(
        Command::new("sh")
            .arg(repo.join(HOOK))
            .current_dir(repo)
            .env("PATH", path),
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn the hook");
    child.stdin.take().unwrap().write_all(br#"{"tool_name":"Task","tool_input":{"subagent_type":"code-reviewer","description":"review the diff"}}"#).unwrap();
    child.wait_with_output().expect("wait for the hook")
}

/// The text of `AGENTS.md` before the begin marker and after the end marker.
fn outside_markers(text: &str) -> (String, String) {
    let begin = text.find(MARK_BEGIN).expect("begin marker");
    let end = text.find(MARK_END).expect("end marker") + MARK_END.len();
    (text[..begin].to_string(), text[end..].to_string())
}

/// atip.claim20.16: before migrate, `status` puts `migrate` first and warns of the retrieve hook, which exits 0 printing nothing; after the
/// commit the hook prints guidance, `AGENTS.md` outside its markers is byte-identical and a second migrate has nothing to change.
#[test]
fn atip_claim20_16_migrate_moves_a_0_48_repository_and_the_retrieve_hook_speaks_again() {
    let hooks_run = have("jq") && have("git");
    let dir = repo_048();
    let repo = dir.path();
    let status = json(&ok(repo, &["status", "--json"]));
    assert_eq!(
        status["meta"]["next"][0]["operation"], "migrate",
        "{status}"
    );
    let warnings = status["meta"]["warnings"].as_array().unwrap();
    let legacy = warnings
        .iter()
        .find(|w| w["code"] == "LEGACY_STATE_FOUND")
        .unwrap_or_else(|| panic!("{warnings:?}"));
    assert!(
        legacy["message"]
            .as_str()
            .unwrap()
            .contains("retrieve hook script"),
        "{legacy}"
    );
    for command in [&["gate", "check", "--json"][..], &["context", "--json"][..]] {
        let answer = json(&canon(repo, command));
        assert_eq!(
            answer["meta"]["next"][0]["operation"], "migrate",
            "{command:?}: {answer}"
        );
    }
    let before_text = std::fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    let outside = outside_markers(&before_text);
    if hooks_run {
        seed_guidance(repo);
        let silent = run_hook(repo);
        assert!(
            silent.status.success(),
            "the hook never blocks a dispatch: {}",
            String::from_utf8_lossy(&silent.stderr)
        );
        assert!(
            silent.stdout.is_empty(),
            "the old hook calls a refused spelling and prints nothing: {}",
            String::from_utf8_lossy(&silent.stdout)
        );
    }
    let before = tree(repo);
    let planned = preview(repo);
    assert_eq!(tree(repo), before, "the preview writes nothing");
    let listed: Vec<String> = planned["data"]["effects"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["path"].as_str().map(str::to_string))
        .collect();
    for path in [
        "AGENTS.md",
        ".claude/settings.json",
        ".codex/hooks.json",
        ".canon/skills/.install-lock.json",
        HOOK,
        ".pi/skills/canon/SKILL.md",
        ".omp/skills/canon/scripts/canon-retrieve-pre-dispatch.sh",
    ] {
        assert!(
            listed.iter().any(|p| p == path),
            "{path} is in the plan: {listed:?}"
        );
    }
    commit_plan(repo, &planned);
    let after = std::fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    assert_ne!(
        after, before_text,
        "the block between the markers is the 0.49 one"
    );
    assert_eq!(
        outside_markers(&after),
        outside,
        "the lines outside the markers are byte-identical"
    );
    assert!(
        String::from_utf8_lossy(&std::fs::read(repo.join(HOOK)).unwrap())
            .contains("canon regime-show")
    );
    assert_eq!(
        commands(&read_json(repo, ".claude/settings.json")),
        ["canon tasks done"]
    );
    if hooks_run {
        let spoken = run_hook(repo);
        assert!(spoken.status.success());
        let envelope: Value = serde_json::from_slice(&spoken.stdout).unwrap_or_else(|e| {
            panic!(
                "the hook prints one JSON object ({e}): {}",
                String::from_utf8_lossy(&spoken.stdout)
            )
        });
        assert!(
            envelope["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap()
                .contains("review for null derefs"),
            "{envelope}"
        );
    }
    move_policy(repo);
    let again = preview(repo);
    assert!(
        again["data"]["effects"].as_array().unwrap().is_empty(),
        "{again}"
    );
    assert!(
        steps(&again)
            .iter()
            .any(|line| line.contains("nothing to migrate")),
        "{:?}",
        steps(&again)
    );
    let status = json(&ok(repo, &["status", "--json"]));
    assert!(
        status["meta"]["next"]
            .as_array()
            .is_none_or(|next| next.iter().all(|step| step["operation"] != "migrate")),
        "{status}"
    );
    assert!(
        status["meta"]["warnings"]
            .as_array()
            .is_none_or(|w| w.iter().all(|w| w["code"] != "LEGACY_STATE_FOUND")),
        "{status}"
    );
}

/// atip.claim20.17: `canon migrate-revert` after a migrate leaves every file byte-identical to before.
#[test]
fn atip_claim20_17_migrate_revert_restores_every_file_byte_for_byte() {
    let dir = repo_048();
    let repo = dir.path();
    let before = tree(repo);
    commit_plan(repo, &preview(repo));
    assert_ne!(tree(repo), before, "the migrate wrote");
    let planned = json(&ok(repo, &["migrate-revert", "--json"]));
    let digest = planned["data"]["planDigest"].as_str().unwrap().to_string();
    ok(
        repo,
        &[
            "migrate-revert",
            "--commit",
            "--plan-digest",
            &digest,
            "--json",
        ],
    );
    let reverted = tree(repo);
    let changed: Vec<&String> = before
        .keys()
        .chain(reverted.keys())
        .filter(|path| before.get(*path) != reverted.get(*path))
        .collect();
    assert!(
        changed.is_empty(),
        "files that differ after the revert: {changed:?}"
    );
}

/// atip.claim20.18: a hook line holding `canon task done add-login#2` or `canon brief show` without an operand is listed by the preview and
/// left as it was; the hook lines whose command word alone changes carry the new spelling.
#[test]
fn atip_claim20_18_a_hook_line_a_word_change_would_not_mend_is_listed_and_left() {
    let dir = repo_048();
    let repo = dir.path();
    let mut settings = read_json(repo, ".claude/settings.json");
    let left_as_written = [
        "canon task done add-login#2",
        "canon brief show",
        "canon search timeout --limit 3",
    ];
    let planted = left_as_written.into_iter().chain([
        "canon skills install --harness claude",
        "other-cli hook run",
    ]);
    let hooks = settings["hooks"]["PreToolUse"][0]["hooks"]
        .as_array_mut()
        .unwrap();
    for command in planted {
        hooks.push(serde_json::json!({ "type": "command", "command": command, "timeout": 5 }));
    }
    std::fs::write(
        repo.join(".claude/settings.json"),
        format!("{}\n", serde_json::to_string_pretty(&settings).unwrap()),
    )
    .unwrap();
    git(repo, &["commit", "-qam", "plant hook lines"]);
    let planned = preview(repo);
    let lines = steps(&planned);
    for left in left_as_written {
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&format!("`{left}` is left as written"))),
            "{left} is listed: {lines:#?}"
        );
    }
    assert!(
        !lines.iter().any(|line| line.contains("is left as written")
            && (line.contains("other-cli") || line.contains("skills install"))),
        "{lines:#?}"
    );
    commit_plan(repo, &planned);
    let after = commands(&read_json(repo, ".claude/settings.json"));
    assert_eq!(
        after,
        [
            "canon tasks done",
            left_as_written[0],
            left_as_written[1],
            left_as_written[2],
            "canon skills-install --harness claude",
            "other-cli hook run"
        ]
    );
    move_policy(repo);
    let again = preview(repo);
    assert!(
        again["data"]["effects"].as_array().unwrap().is_empty(),
        "the listed lines change nothing, a second run has no effect: {again}"
    );
}

/// atip.claim20.22: a file the preview named changed before the commit: `PLAN_STALE`, and nothing is written.
#[test]
fn atip_claim20_22_a_file_changed_after_the_preview_makes_the_commit_plan_stale() {
    let dir = repo_048();
    let repo = dir.path();
    let planned = preview(repo);
    let digest = planned["data"]["planDigest"].as_str().unwrap().to_string();
    let mut agents = std::fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    agents.push_str("\nA line added after the preview.\n");
    std::fs::write(repo.join("AGENTS.md"), agents).unwrap();
    let before = tree(repo);
    let refused = canon(
        repo,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    assert_eq!(
        refused.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&refused.stdout)
    );
    assert_eq!(json(&refused)["error"]["code"], "PLAN_STALE");
    assert_eq!(tree(repo), before, "nothing is written");
}

/// atip.claim20.23: markers that are not one ordered pair leave the block as it is and the preview says why; the rest still moves.
#[test]
fn atip_claim20_23_markers_that_are_not_one_pair_leave_the_block_and_the_preview_says_why() {
    let dir = repo_048();
    let repo = dir.path();
    let mut agents = std::fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    agents.push_str(&format!("\n{MARK_BEGIN}\n"));
    std::fs::write(repo.join("AGENTS.md"), &agents).unwrap();
    git(repo, &["commit", "-qam", "a second begin marker"]);
    let planned = preview(repo);
    let lines = steps(&planned);
    assert!(
        lines.iter().any(
            |line| line.contains("AGENTS.md: the canon block is left as it is")
                && line.contains("found 2 begin, 1 end")
        ),
        "{lines:#?}"
    );
    commit_plan(repo, &planned);
    assert_eq!(
        std::fs::read_to_string(repo.join("AGENTS.md")).unwrap(),
        agents,
        "the file is as it was"
    );
    assert!(
        String::from_utf8_lossy(&std::fs::read(repo.join(HOOK)).unwrap())
            .contains("canon regime-show"),
        "the rest of the repository moved"
    );
}
