//! `canon-0-47-storage-local-mode` F9, scenarios `authoring.init.103` and `.104`: the canon block of `AGENTS.md` names the standing delegation
//! (`canon brief approve <slug> --delegated`), whether `canon init` or `canon migrate` wrote it. The tests look for the tokens only.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

const TOKENS: [&str; 5] = [
    "canon briefs approve",
    "--delegated",
    "canon reviews brief",
    "delegation:",
    "blocker",
];
const OLD_BLOCK: &str =
    "<!-- canon:begin -->\n## Canon\n\nold words of an older canon\n<!-- canon:end -->";

fn canon(dir: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(dir)
        .env("CANON_ACTOR", "canon")
        .output()
        .expect("spawn canon")
}

fn git_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    dir
}

fn block_of(text: &str) -> &str {
    let start = text.find("<!-- canon:begin -->").expect("begin marker");
    let end = text.find("<!-- canon:end -->").expect("end marker");
    &text[start..end]
}

/// authoring.init.103: `canon init` writes a block that names the delegated approval, and `canon migrate --commit` brings an old block to the same words.
#[test]
fn authoring_init_103_the_block_names_the_delegated_approval_from_init_and_from_migrate() {
    let dir = git_repo();
    let out = canon(dir.path(), &["init", "--no-harness", "--no-policy"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let agents = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    for token in TOKENS {
        assert!(
            block_of(&agents).contains(token),
            "init's block lacks {token}"
        );
    }

    let old = format!("# Mine\n\n{OLD_BLOCK}\n\nafter\n");
    std::fs::write(dir.path().join("AGENTS.md"), &old).unwrap();
    let preview = canon(dir.path(), &["migrate", "--json"]);
    assert_eq!(
        preview.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&preview.stdout)
    );
    let doc: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    let digest = doc["data"]["planDigest"]
        .as_str()
        .expect("a planDigest")
        .to_string();
    let done = canon(
        dir.path(),
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    );
    assert_eq!(
        done.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&done.stdout)
    );
    let migrated = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    for token in TOKENS {
        assert!(
            block_of(&migrated).contains(token),
            "migrate's block lacks {token}"
        );
    }
}

/// authoring.init.104: only the span between the markers is rewritten; the lines around it stay byte for byte, and a file without markers gets no block from migrate.
#[test]
fn authoring_init_104_only_the_marked_block_is_rewritten_and_a_file_without_markers_is_left_alone()
{
    let dir = git_repo();
    assert_eq!(
        canon(
            dir.path(),
            &["init", "--no-harness", "--no-policy", "--no-agents-md"]
        )
        .status
        .code(),
        Some(0)
    );
    assert!(
        !dir.path().join("AGENTS.md").exists(),
        "--no-agents-md writes no file"
    );

    let plain = "# Mine\n\nNo canon block here.\n";
    std::fs::write(dir.path().join("AGENTS.md"), plain).unwrap();
    let preview = canon(dir.path(), &["migrate", "--json"]);
    assert_eq!(
        preview.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&preview.stdout)
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(),
        plain
    );

    let before = "# Mine\n\nbefore\n\n";
    let after = "\n\nafter\n";
    std::fs::write(
        dir.path().join("AGENTS.md"),
        format!("{before}{OLD_BLOCK}{after}"),
    )
    .unwrap();
    let again = canon(dir.path(), &["init", "--no-harness", "--no-policy"]);
    assert_eq!(
        again.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    let rewritten = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(
        rewritten.starts_with(before) && rewritten.ends_with(after),
        "{rewritten}"
    );
    assert!(block_of(&rewritten).contains("--delegated"));
}
