//! `canon migrate` brings the scaffold comment lines an earlier `canon init` wrote up to date (0.52 #182; 0.54 also takes lines
//! away). Against the built binary; machine values only. The scaffold fixtures are the `canon.yaml` `canon init` 0.48.1 and 0.50.0
//! wrote.

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use canon_cli::scaffold_comments::ROWS;
use serde_json::Value;

const STORAGE: &str = "storage:\n  mode: local\n  attachments: git\n";
const V0_48: &str = include_str!("fixtures/v0_48/canon.yaml.fixture");
const V0_50: &str = include_str!("fixtures/v0_50/canon.yaml.fixture");

fn canon(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .env("CANON_ACTOR", "canon")
        .env_remove("CANON_SKILLS_SOURCE")
        .output()
        .expect("spawn canon")
}

fn ok(repo: &Path, args: &[&str]) -> Value {
    let out = canon(repo, args);
    assert!(
        out.status.success(),
        "canon {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "one JSON document ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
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

fn write(repo: &Path, path: &str, body: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, body).unwrap();
}

fn read(repo: &Path, path: &str) -> String {
    std::fs::read_to_string(repo.join(path)).unwrap()
}

/// A git repository holding `files`, committed.
fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    for (path, body) in files {
        write(dir.path(), path, body);
    }
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "fixture"]);
    dir
}

fn preview(repo: &Path) -> Value {
    ok(repo, &["migrate", "--json"])
}

/// `canon migrate --commit` on the plan its preview printed.
fn migrate(repo: &Path) -> Value {
    let plan = preview(repo);
    let digest = plan["data"]["planDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("a plan to commit: {plan}"))
        .to_string();
    ok(
        repo,
        &["migrate", "--commit", "--plan-digest", &digest, "--json"],
    )
}

/// The effects of a preview on `canon.yaml`.
fn config_effects(preview: &Value) -> Vec<Value> {
    preview["data"]["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|effect| effect["path"] == "canon.yaml")
        .cloned()
        .collect()
}

/// `text` with every old spelling of the table brought to the current one, line by line (the expected result).
fn brought_up(text: &str) -> String {
    canon_cli::scaffold_comments::rewrite(text).0
}

/// The `detail` of each line the preview plans for `text`, as the step words it.
fn planned_lines(text: &str) -> Vec<String> {
    canon_cli::scaffold_comments::rewrite(text)
        .1
        .iter()
        .map(canon_cli::scaffold_comments::Rewrite::describe)
        .collect()
}

/// The line details of a preview.
fn line_details(preview: &Value) -> Vec<String> {
    config_effects(preview)
        .iter()
        .filter_map(|effect| effect["detail"].as_str())
        .filter(|detail| detail.starts_with("line "))
        .map(str::to_string)
        .collect()
}

/// Every old spelling of the table, one line each.
fn old_lines() -> Vec<&'static str> {
    ROWS.iter()
        .flat_map(|row| row.old.iter().flat_map(|old| old.lines.iter().copied()))
        .collect()
}

/// migrate.release052.15: the 0.50 scaffold's `hot.db` line is planned with its number and both spellings and written, with the
/// 0.52 `plans` comment; the 0.48 scaffold has every row brought up to date; `\r\n` endings stay; no other byte changes and a
/// second run has nothing to do.
#[test]
fn migrate_release052_15_the_scaffold_comments_of_an_earlier_init_are_brought_up_to_date() {
    let dir = repo(&[("canon.yaml", V0_50)]);
    let root = dir.path();
    let row = ROWS
        .iter()
        .find(|row| row.since == "0.51.0")
        .expect("the progress.db row");
    let planned = preview(root);
    let details = line_details(&planned);
    assert!(
        details.contains(&format!(
            "line 3: `{}` becomes `{}`",
            row.old[0].lines[0], row.current[0]
        )),
        "{planned}"
    );
    assert_eq!(details, planned_lines(V0_50), "{planned}");
    assert_eq!(read(root, "canon.yaml"), V0_50, "a preview writes nothing");
    migrate(root);
    let written = read(root, "canon.yaml");
    assert_eq!(written, brought_up(V0_50));
    assert!(
        written.lines().any(|line| line == row.current[0]),
        "{written}"
    );
    assert_eq!(
        config_effects(&preview(root)),
        Vec::<Value>::new(),
        "a second run has nothing to do"
    );

    let crlf = V0_48.replace('\n', "\r\n");
    let dir = repo(&[("canon.yaml", &crlf)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert_eq!(written, brought_up(&crlf));
    let rewrites = canon_cli::scaffold_comments::rewrite(&crlf).1;
    let removed = rewrites.iter().filter(|line| line.new.is_none()).count();
    assert_eq!(
        written.matches("\r\n").count() + removed,
        crlf.matches("\r\n").count(),
        "every ending that stays is still \\r\\n"
    );
    for old in old_lines() {
        assert!(
            !written
                .lines()
                .any(|line| line.trim_end_matches('\r') == old),
            "{old:?} is left"
        );
    }
    assert!(
        removed > 0,
        "the 0.48 scaffold holds lines the table removes"
    );
    assert_eq!(
        written.lines().count() + removed,
        crlf.lines().count(),
        "only the removed lines are gone"
    );
    assert!(
        rewrites.len() >= 7,
        "rows 1 to 5 of the brief, the approval line and the two skills lines: {}",
        rewrites.len()
    );
}

/// migrate.release052.16: a line changed by hand (words added, indent changed) is the user's: it is not planned and stays; a row of
/// two lines with another line between them stays.
#[test]
fn migrate_release052_16_a_line_changed_by_hand_or_split_by_another_stays() {
    let staged = ROWS
        .iter()
        .find(|row| row.current.len() == 2 && row.current[0].contains("Staged writes"))
        .expect("the staged writes row");
    let old = staged.old.last().expect("an old spelling");
    let progress = ROWS
        .iter()
        .find(|row| row.since == "0.51.0")
        .expect("the progress.db row");
    let task = "  # `canon task done` flips a task's checkbox in their tasks.md.";
    let (added, indented) = (
        format!("{} (and its WAL)", progress.old[0].lines[0]),
        format!("  {task}"),
    );
    let edited = V0_50.replace(progress.old[0].lines[0], &added);
    let dir = repo(&[("canon.yaml", &edited)]);
    let details = line_details(&preview(dir.path()));
    assert!(
        !details.iter().any(|detail| detail.starts_with("line 3:")),
        "a line with words added is not planned: {details:?}"
    );
    assert_eq!(details, planned_lines(&edited));
    migrate(dir.path());
    assert_eq!(read(dir.path(), "canon.yaml"), brought_up(&edited));
    assert!(
        read(dir.path(), "canon.yaml")
            .lines()
            .any(|line| line == added)
    );

    let edited = V0_48
        .replace(progress.old[0].lines[0], &added)
        .replace(&format!("{task}\n"), &format!("{indented}\n"));
    let dir = repo(&[("canon.yaml", &edited)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert!(
        written.lines().any(|line| line == added) && written.lines().any(|line| line == indented),
        "{written}"
    );

    let split = V0_48.replace(
        &format!("{}\n{}\n", old.lines[0], old.lines[1]),
        &format!("{}\n  # (a line of mine)\n{}\n", old.lines[0], old.lines[1]),
    );
    assert_ne!(split, V0_48);
    let dir = repo(&[("canon.yaml", &split)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert!(
        written.contains(&format!(
            "{}\n  # (a line of mine)\n{}\n",
            old.lines[0], old.lines[1]
        )),
        "{written}"
    );
}

/// migrate.release052.16: the table holds what `canon init` writes: every current line is in its `canon.yaml` and no old one is.
#[test]
fn migrate_release052_16_init_writes_the_current_line_of_every_row() {
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "init",
            "--repo",
            ".",
            "--no-harness",
            "--no-agents-md",
            "--no-policy",
            "--json",
        ],
    );
    let written = read(dir.path(), "canon.yaml");
    let lines: Vec<&str> = written.lines().collect();
    for row in ROWS.iter().filter(|row| !row.current.is_empty()) {
        assert!(
            lines
                .windows(row.current.len())
                .any(|window| window == row.current),
            "{:?} is not written",
            row.current
        );
    }
    for old in old_lines() {
        assert!(!lines.contains(&old), "{old:?} is written");
    }
}

/// The two lines of the `skills:` comment `canon init` writes from 0.53, after the line that names the harnesses.
const SKILLS_COMMENT: [&str; 2] = [
    "# (`[]` for none). `canon skills-install`, `canon skills-check` and `canon skills-doctor`",
    "# follow this list; `canon skills-install --harness <name>` (once per name) or `--no-harness` rewrites it.",
];

/// The index of the first of the two skills comment lines in `text` (`# (`[]` for none).`).
fn skills_comment_at(text: &str) -> usize {
    text.lines()
        .position(|line| line.starts_with("# (`[]` for none)."))
        .expect("the skills comment")
}

/// migrate.release053.09 (#195): the 0.37.0, 0.48.1 and 0.50.0 scaffolds' two `skills:` comment lines are planned with their numbers, the old
/// line and the new one, and written; every command name is in the result and no old line is; the second run has nothing to do; the
/// rewrite of the `skills:` section (`canon skills-install --harness`) and `canon init` write the same lines. Lines changed by hand
/// (words added, indent changed) stay, and `\r\n` endings stay.
#[test]
fn migrate_release053_09_the_skills_comment_names_all_three_commands_and_migrate_brings_the_old_lines_up()
 {
    // The scaffold of 0.17.0 to 0.37.0: the 0.48 one with the `--providers` wording of the second line (the option 0.38 replaced by `--harness`).
    let v0_37 = V0_48.replace(
        "# `canon skills install --harness <name>` (once per name) or `--no-harness` rewrites it.",
        "# `canon skills install --providers=<list>` rewrites it.",
    );
    assert_ne!(
        v0_37, V0_48,
        "the fixture holds the 0.38 wording of the line"
    );
    for yaml in [V0_50, V0_48, v0_37.as_str()] {
        let dir = repo(&[("canon.yaml", yaml)]);
        let root = dir.path();
        let at = skills_comment_at(yaml);
        let old: Vec<&str> = yaml.lines().skip(at).take(2).collect();
        let planned = preview(root);
        let details = line_details(&planned);
        for k in 0..2 {
            assert!(
                details.contains(&format!(
                    "line {}: `{}` becomes `{}`",
                    at + k + 1,
                    old[k].trim(),
                    SKILLS_COMMENT[k].trim()
                )),
                "{details:?}"
            );
        }
        assert_eq!(read(root, "canon.yaml"), yaml, "a preview writes nothing");
        migrate(root);
        let written = read(root, "canon.yaml");
        assert_eq!(
            written
                .lines()
                .skip(skills_comment_at(&written))
                .take(2)
                .collect::<Vec<_>>(),
            SKILLS_COMMENT
        );
        for name in [
            "canon skills-install",
            "canon skills-check",
            "canon skills-doctor",
        ] {
            assert!(written.contains(name), "{name}");
        }
        for line in old_lines() {
            assert!(!written.lines().any(|l| l == line), "{line:?} is left");
        }
        assert_eq!(
            config_effects(&preview(root)),
            Vec::<Value>::new(),
            "a second run has nothing to do"
        );
    }

    // The rewrite of the `skills:` section appends the same comment to a canon.yaml that has none.
    let dir = repo(&[("canon.yaml", STORAGE)]);
    ok(
        dir.path(),
        &["skills-install", "--harness", "claude", "--json"],
    );
    let written = read(dir.path(), "canon.yaml");
    assert_eq!(
        written
            .lines()
            .skip(skills_comment_at(&written))
            .take(2)
            .collect::<Vec<_>>(),
        SKILLS_COMMENT,
        "{written}"
    );

    // `canon init` leaves no old line.
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "init",
            "--repo",
            ".",
            "--no-harness",
            "--no-agents-md",
            "--no-policy",
            "--json",
        ],
    );
    let written = read(dir.path(), "canon.yaml");
    assert_eq!(
        written
            .lines()
            .skip(skills_comment_at(&written))
            .take(2)
            .collect::<Vec<_>>(),
        SKILLS_COMMENT
    );
    for line in old_lines() {
        assert!(
            !written.lines().any(|l| l == line),
            "{line:?} is written by init"
        );
    }

    // Failure paths: a line with words added and a line with its indent changed are the user's; `\r\n` stays.
    let at = skills_comment_at(V0_50);
    let old: Vec<&str> = V0_50.lines().skip(at).take(2).collect();
    let edited = V0_50
        .replace(old[0], &format!("{} (mine)", old[0]))
        .replace(old[1], &format!("  {}", old[1]));
    let dir = repo(&[("canon.yaml", &edited)]);
    let details = line_details(&preview(dir.path()));
    assert!(
        !details
            .iter()
            .any(|d| d.starts_with(&format!("line {}:", at + 1))
                || d.starts_with(&format!("line {}:", at + 2))),
        "{details:?}"
    );
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert!(
        written.contains(&format!("{} (mine)", old[0]))
            && written.contains(&format!("  {}", old[1])),
        "{written}"
    );

    let crlf = V0_50.replace('\n', "\r\n");
    let dir = repo(&[("canon.yaml", &crlf)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert_eq!(
        written
            .lines()
            .skip(skills_comment_at(&written))
            .take(2)
            .collect::<Vec<_>>(),
        SKILLS_COMMENT
    );
    let removed = canon_cli::scaffold_comments::rewrite(&crlf)
        .1
        .iter()
        .filter(|line| line.new.is_none())
        .count();
    assert_eq!(
        written.matches("\r\n").count() + removed,
        crlf.matches("\r\n").count(),
        "every ending stays \\r\\n"
    );
    assert!(written.contains(&format!(
        "{}\r\n{}\r\n",
        SKILLS_COMMENT[0], SKILLS_COMMENT[1]
    )));
}

/// The two 0.54 rows of the table: the one that takes the external-plan example lines away, and the one that shortens the
/// sentence before them.
fn rows_054() -> (
    &'static canon_cli::scaffold_comments::Row,
    &'static canon_cli::scaffold_comments::Row,
) {
    let gone = ROWS
        .iter()
        .find(|row| row.since == "0.54.0" && row.current.is_empty())
        .expect("the row that removes the example lines");
    let shorter = ROWS
        .iter()
        .find(|row| row.since == "0.54.0" && row.current.len() == 1)
        .expect("the row that shortens the sentence");
    (gone, shorter)
}

/// The scaffold `canon init` 0.52.1 wrote: the 0.50 one with the lines the 0.51 and 0.52 releases changed.
fn scaffold_0_52_1() -> String {
    let mut text = V0_50.to_string();
    for row in ROWS
        .iter()
        .filter(|row| row.since == "0.51.0" || row.since == "0.52.0")
    {
        for old in row.old {
            text = text.replace(&old.lines.join("\n"), &row.current.join("\n"));
        }
    }
    text
}

/// migrate.release054.04: the scaffolds of 0.52.1, 0.48.1 and 0.17.0 hold the example lines and the sentence 0.54 takes away. The
/// preview gives the number and the old line of each removed line (and no new line), the commit leaves one sentence and no
/// example, a second run has nothing to do, `migrate-revert` gives the first bytes back, and the `canon init` of this release
/// has the same lines.
#[test]
fn migrate_release054_04_the_external_plan_example_is_taken_out_of_every_earlier_scaffold() {
    let (gone, shorter) = rows_054();
    let removed = gone.old[0].lines;
    let sentence = shorter.current[0];
    let v0_52_1 = scaffold_0_52_1();
    let v0_17 = V0_48.replace("`canon task done`", "`canon gate task`");
    assert_ne!(v0_17, V0_48, "the 0.17.0 wording of the sentence");
    for (release, yaml) in [
        ("0.52.1", v0_52_1.as_str()),
        ("0.48.1", V0_48),
        ("0.17.0", v0_17.as_str()),
    ] {
        let dir = repo(&[("canon.yaml", yaml)]);
        let root = dir.path();
        let planned = preview(root);
        let details = line_details(&planned);
        for line in removed {
            let at = yaml
                .lines()
                .position(|have| have == *line)
                .unwrap_or_else(|| panic!("{release}: `{line}` is in the scaffold"));
            assert!(
                details.contains(&format!("line {}: `{}` is removed", at + 1, line.trim())),
                "{release}: {details:?}"
            );
        }
        assert!(
            details
                .iter()
                .any(|detail| detail.ends_with(&format!("` becomes `{}`", sentence.trim()))),
            "{release}: the first line of the old sentence becomes the new one: {details:?}"
        );
        assert_eq!(details, planned_lines(yaml), "{release}");
        assert_eq!(
            read(root, "canon.yaml"),
            yaml,
            "{release}: a preview writes nothing"
        );

        migrate(root);
        let written = read(root, "canon.yaml");
        for line in removed {
            assert!(
                !written.lines().any(|have| have == *line),
                "{release}: {line}"
            );
        }
        assert_eq!(
            written.lines().filter(|have| *have == sentence).count(),
            1,
            "{release}: one sentence, and no line of the old two-line one: {written}"
        );
        assert!(
            !written.contains("except that"),
            "{release}: the old sentence is gone: {written}"
        );
        assert_eq!(
            config_effects(&preview(root)),
            Vec::<Value>::new(),
            "{release}: a second run has nothing to do"
        );

        let backup = {
            let out = ok(root, &["migrate-revert", "--json"]);
            assert_eq!(out["data"]["committed"], false, "{out}");
            out["data"]["planDigest"].as_str().unwrap().to_string()
        };
        ok(
            root,
            &[
                "migrate-revert",
                "--commit",
                "--plan-digest",
                &backup,
                "--json",
            ],
        );
        assert_eq!(
            read(root, "canon.yaml"),
            yaml,
            "{release}: the revert gives the first bytes back"
        );
    }

    // `canon init` writes the sentence and none of the removed lines, so a fresh repository has nothing to bring up.
    let dir = tempfile::tempdir().unwrap();
    ok(
        dir.path(),
        &[
            "init",
            "--repo",
            ".",
            "--no-harness",
            "--no-agents-md",
            "--no-policy",
            "--json",
        ],
    );
    let written = read(dir.path(), "canon.yaml");
    assert!(written.lines().any(|have| have == sentence), "{written}");
    for line in removed {
        assert!(!written.lines().any(|have| have == *line), "{line}");
    }
}

/// migrate.release054.04 (failure paths): a removed example line the user changed stays, and so does the line pair when another
/// line stands between them; with `\r\n` endings the removed lines go with their endings and every other ending stays.
#[test]
fn migrate_release054_04_a_changed_or_split_example_stays_and_crlf_endings_stay() {
    let (gone, _) = rows_054();
    let removed = gone.old[0].lines;
    let v0_52_1 = scaffold_0_52_1();

    let by_hand = v0_52_1.replace(removed[1], &format!("{} # mine", removed[1]));
    assert_ne!(by_hand, v0_52_1);
    let dir = repo(&[("canon.yaml", &by_hand)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert!(
        written.contains(removed[0]) && written.contains(&format!("{} # mine", removed[1])),
        "a pair with one changed line is the user's: {written}"
    );

    let split = v0_52_1.replace(
        &format!("{}\n{}\n", removed[0], removed[1]),
        &format!("{}\n  # (a line of mine)\n{}\n", removed[0], removed[1]),
    );
    assert_ne!(split, v0_52_1);
    let dir = repo(&[("canon.yaml", &split)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    assert!(
        written.contains(&format!(
            "{}\n  # (a line of mine)\n{}\n",
            removed[0], removed[1]
        )),
        "{written}"
    );

    let crlf = v0_52_1.replace('\n', "\r\n");
    let dir = repo(&[("canon.yaml", &crlf)]);
    migrate(dir.path());
    let written = read(dir.path(), "canon.yaml");
    let gone_lines = canon_cli::scaffold_comments::rewrite(&crlf)
        .1
        .iter()
        .filter(|line| line.new.is_none())
        .count();
    assert!(gone_lines >= removed.len(), "{gone_lines}");
    assert_eq!(
        written.matches("\r\n").count() + gone_lines,
        crlf.matches("\r\n").count(),
        "every ending that stays is still \\r\\n"
    );
    assert_eq!(
        written.matches('\n').count(),
        written.matches("\r\n").count(),
        "no bare \\n appears"
    );
}
