//! `atip.schemadoc.12` (0.34 `canon-0-34-atip-schema-doc`, 0.49 `canon-0-49-atip-2`): help is conformant only if its first line points to `canon schema --json`.
//! The checker (`atip check`, run by CI's `atip` job and `just atip`) is the atip repository's and is not run here: this holds the built binary and the tree it
//! is built from to the line the check reads, and shows that line is what tells a conformant help from one that is not (a tree without it, a line that does not
//! name `--json`, the pointer on a later line). The tests are named by the scenario id so `canon evidence add-all` owns them.

#[path = "support/hermetic.rs"]
mod hermetic;

fn first_line(args: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = hermetic::canon()
        .args(args)
        .current_dir(dir.path())
        .output()
        .expect("spawn canon");
    assert_eq!(out.status.code(), Some(0), "{args:?}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

/// What the check reads: the first line of a help names `canon schema --json`.
fn points_at_schema(help: &str) -> bool {
    help.lines()
        .next()
        .is_some_and(|line| line.contains("\"canon schema --json\""))
}

/// The commands of a tree, the root first, as the words a person types, each with the long help clap renders for it.
fn helps(command: &clap::Command, words: &str, out: &mut Vec<(String, String)>) {
    out.push((
        words.to_string(),
        command.clone().render_long_help().to_string(),
    ));
    for child in command
        .get_subcommands()
        .filter(|child| child.get_name() != "help")
    {
        helps(child, format!("{words} {}", child.get_name()).trim(), out);
    }
}

fn tree_helps(root: &mut clap::Command) -> Vec<(String, String)> {
    root.build();
    let mut all = Vec::new();
    helps(root, "", &mut all);
    all
}

/// atip.schemadoc.12: help of the built binary, at the root, a collection and an operation, and of every command of its tree, is conformant.
#[test]
fn atip_schemadoc_12_help_of_the_built_binary_is_conformant_in_every_command() {
    for args in [
        &["--help"][..],
        &["findings", "--help"],
        &["findings", "close", "--help"],
        &["help", "findings"],
        &["schema", "--help"],
    ] {
        let line = first_line(args);
        assert!(points_at_schema(&line), "{args:?}: {line}");
    }
    let all = tree_helps(&mut canon_cli::cli::command());
    assert!(all.len() > 100, "the whole tree is walked: {}", all.len());
    let broken: Vec<&str> = all
        .iter()
        .filter(|(_, help)| !points_at_schema(help))
        .map(|(words, _)| words.as_str())
        .collect();
    assert!(
        broken.is_empty(),
        "help whose first line does not point at `canon schema --json`: {broken:?}"
    );
}

/// atip.schemadoc.12 (the failure path): help without the pointer is not conformant, and only the commands without it are found.
#[test]
fn atip_schemadoc_12_help_without_the_pointer_is_found_and_only_that_help() {
    // One command of the real tree without the line, the others as built.
    let mut without = canon_cli::cli::command().mut_subcommand("findings", |findings| {
        findings.mut_subcommand("close", |close| close.before_help(None::<&str>))
    });
    let missing: Vec<String> = tree_helps(&mut without)
        .into_iter()
        .filter(|(_, help)| !points_at_schema(help))
        .map(|(words, _)| words)
        .collect();
    assert_eq!(missing, ["findings close"]);

    // A tree nobody pointed: every command is found, the root included.
    let bare = || {
        clap::Command::new("canon").about("A tool").subcommand(
            clap::Command::new("group")
                .about("G")
                .subcommand(clap::Command::new("leaf").about("L")),
        )
    };
    let missing: Vec<String> = tree_helps(&mut bare())
        .into_iter()
        .filter(|(_, help)| !points_at_schema(help))
        .map(|(words, _)| words)
        .collect();
    assert_eq!(missing, ["", "group", "group leaf"]);

    // The line atip builds for the tree makes the same tree conformant.
    let mut pointed = atip::project::point_help_at_schema(bare(), "canon", atip::doc::Level::L1);
    assert!(
        tree_helps(&mut pointed)
            .iter()
            .all(|(_, help)| points_at_schema(help))
    );

    // A line that names `canon schema` without `--json`, and a pointer that is not on the first line, are no pointer.
    assert!(!points_at_schema(
        "Agents: \"canon schema\" describes every operation.\n\nUsage: canon"
    ));
    assert!(!points_at_schema(
        "A tool\n\nAgents: \"canon schema --json\" describes every operation.\n\nUsage: canon"
    ));
}
