//! `canon gate check --pull-request` opens the records its linked changes turn on and answers as a read of every record does
//! (0.71): what of another change still blocks, what is left to a plain `canon gate check`, and what the numbers count.

#[path = "support/hermetic.rs"]
mod hermetic;
#[path = "support/records.rs"]
mod records;
#[path = "support/two_sides.rs"]
mod two_sides;

use std::path::{Path, PathBuf};

use canon_model::RecordKind;
use canon_store::git_tier::reads_under;
use clap::Parser as _;
use serde_json::Value;

use two_sides::{
    ARCHIVE, BANK, SHOP, Side, attest, command, commit, naming, note, put, repo, rewrite, sample,
    settle, tear, time,
};

/// The exit and the answer of `canon gate check` with `args`; `whole` reads every record.
fn gate(repo: &Path, args: &[&str], whole: bool) -> (Option<i32>, Value) {
    let args: Vec<&str> = ["gate", "check"].iter().chain(args).copied().collect();
    let mut command = command(repo, &args);
    if whole {
        command.env("CANON_TEST_WHOLE_READ", "1");
    }
    let out = command.output().expect("spawn canon binary");
    let answer = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), answer)
}

/// The check of the pull request of `side`, held to the answer a read of every record gives.
fn check(repo: &Path, side: &Side, more: &[&str]) -> (Option<i32>, Value) {
    let args: Vec<&str> = ["--pull-request", side.pull_request]
        .iter()
        .chain(more)
        .copied()
        .collect();
    let picked = gate(repo, &args, false);
    assert_eq!(picked, gate(repo, &args, true), "a read of every record");
    picked
}

/// Whether the answer says of `file` that it does not read.
fn tells(answer: &Value, file: &Path) -> bool {
    let name = file.file_name().unwrap().to_str().unwrap();
    ["reasons", "violations"]
        .iter()
        .any(|part| answer["data"][part].to_string().contains(name))
}

/// Checks the pull request of the shop in this process, so that [`reads_under`] counts what it opens.
fn here(repo: &Path) {
    let line = [
        "canon",
        "gate",
        "check",
        "--pull-request",
        SHOP.pull_request,
        "--json",
        "--repo",
        repo.to_str().unwrap(),
    ];
    let _answer = canon_cli::run::run(canon_cli::cli::Cli::try_parse_from(line).unwrap());
}

/// Holds that the check of the shop's pull request opens no record of the bank.
fn opens_no_record_of_the_bank(r: &Path) {
    here(r);
    for root in [".canon/ledger", ".canon/archive"] {
        for folder in ["kind=finding/change=pay-now", "kind=review/area=bank"] {
            let folder = r.join(root).join(folder);
            assert!(!records::files_below(&folder).is_empty());
            assert_eq!(reads_under(&folder).files, 0, "{}", folder.display());
        }
        // the records of both stand in one folder: no more are opened than name the shop
        for kind in ["evidence", "scenario", "subject", "change"] {
            let opened = reads_under(&r.join(root).join(format!("kind={kind}"))).files;
            let ours = naming(r, root, kind, "shop").len();
            assert!(opened <= ours, "{root} {kind}: {opened} opened of {ours}");
        }
    }
    assert!(reads_under(&r.join(".canon/ledger/kind=finding/change=cart-save")).files > 0);
}

#[test]
fn gate_pull_request_01_another_subjects_records_stay_closed_and_the_answer_is_that_of_every_record()
 {
    let dir = repo();
    let r = dir.path();
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(code, Some(0), "{answer}");
    check(r, &BANK, &[]);
    check(r, &SHOP, &["--release"]);

    opens_no_record_of_the_bank(r);
}

#[test]
fn gate_pull_request_02_ten_times_the_records_of_others_leave_the_number_opened() {
    let opened = |more: &dyn Fn(&Path)| {
        let dir = repo();
        let r = dir.path();
        more(r);
        settle(r);
        gate(r, &["--pull-request", SHOP.pull_request], false);
        here(r);
        [".canon/ledger", ".canon/archive"].map(|root| reads_under(&r.join(root)).files)
    };
    let few = opened(&|_| {});
    let many = opened(&|r| {
        let before = records::files_below(&r.join(".canon/ledger/kind=finding/change=pay-now"));
        for seq in 2..=(10 * before.len() + 1) {
            note(r, BANK.change, &seq.to_string());
        }
        for run in 3..13 {
            attest(r, "bank.till.01", &format!("run {run}"));
        }
        for kind in [RecordKind::ChangeState, RecordKind::ScenarioState] {
            for hour in 0..10 {
                let mut body = sample(kind);
                body["at"] = time(chrono::Utc::now() - chrono::Duration::hours(hour));
                if kind == RecordKind::ChangeState {
                    body["change_id"] = BANK.change.into();
                } else {
                    body["project_id"] = "root".into();
                    body["scenario_id"] = "bank.till.01".into();
                }
                put(r, ARCHIVE, kind, body);
            }
        }
    });
    assert_eq!(few, many);
}

#[test]
fn gate_pull_request_03_a_scenario_index_behind_the_feature_files_opens_no_more() {
    let dir = repo();
    let r = dir.path();
    // git keeps no scenario index: a fresh clone has none
    std::fs::remove_dir_all(r.join(".canon/ledger/kind=scenario")).unwrap();
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["meta"]["coverage"]["scenarios"], 2);

    opens_no_record_of_the_bank(r);
}

#[test]
fn gate_pull_request_04_evidence_altered_after_the_index_was_built_blocks() {
    let dir = repo();
    let r = dir.path();
    assert_eq!(check(r, &SHOP, &[]).0, Some(0));

    let file = &naming(r, ".canon/ledger", "evidence", "shop.cart.01")[0];
    let held = std::fs::read_to_string(file).unwrap();
    std::fs::write(file, held.replacen("run 2", "run 3", 1)).unwrap();
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(code, Some(1), "{answer}");
    assert!(tells(&answer, file), "{answer}");

    std::fs::remove_dir_all(r.join(".canon/index")).unwrap();
    assert_eq!(check(r, &SHOP, &[]), (code, answer));
}

/// The record file of the closed finding of `side` in `root`.
fn finding(r: &Path, root: &str, side: &Side) -> PathBuf {
    let folder = r.join(format!("{root}/kind=finding/change={}", side.change));
    records::record_files(&folder)
        .pop()
        .unwrap_or_else(|| panic!("no finding below {}", folder.display()))
}

#[test]
fn gate_pull_request_05_a_version_nobody_can_find_blocks_whoever_names_it() {
    let dir = repo();
    let r = dir.path();
    let file = finding(r, ".canon/ledger", &BANK);
    rewrite(&file, RecordKind::Finding, |body| {
        body["workflow"] = "gone@1.0.0".into();
        body["step"] = "plan".into();
    });
    settle(r);
    // the first builds the index, the second reads the name from it
    for _ in 0..2 {
        let (code, answer) = check(r, &SHOP, &[]);
        assert_eq!(code, Some(1), "{answer}");
        let subjects = answer["data"]["violations"].to_string();
        assert!(subjects.contains("workflow gone@1.0.0"), "{answer}");
    }
}

#[test]
fn gate_pull_request_06_the_counts_are_of_the_linked_changes() {
    let dir = repo();
    let r = dir.path();
    let (_, plain) = gate(r, &[], false);
    let (_, shop) = check(r, &SHOP, &[]);
    let (_, bank) = check(r, &BANK, &[]);
    for pointer in [
        "/meta/coverage/scenarios",
        "/meta/coverage/subjects",
        "/meta/coverage/evidence",
        "/data/alcoa/complete/totalScenarios",
        "/data/alcoa/original/noBoundSource",
    ] {
        let count = |answer: &Value| {
            answer
                .pointer(pointer)
                .and_then(Value::as_u64)
                .unwrap_or_else(|| panic!("{pointer}: {answer}"))
        };
        assert!(count(&shop) > 0, "{pointer}");
        assert_eq!(count(&shop) + count(&bank), count(&plain), "{pointer}");
    }
}

#[test]
fn gate_pull_request_08_a_record_of_the_ledger_that_does_not_read_blocks_unless_named_anothers() {
    let dir = repo();
    let r = dir.path();
    let theirs = finding(r, ".canon/ledger", &BANK);
    tear(&theirs);
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(
        (code, tells(&answer, &theirs)),
        (Some(0), false),
        "{answer}"
    );
    let (code, answer) = check(r, &BANK, &[]);
    assert_eq!((code, tells(&answer, &theirs)), (Some(1), true), "{answer}");

    // a line of evidence stands in a file whose name tells nobody
    let evidence = &naming(r, ".canon/ledger", "evidence", "bank.till.01")[0];
    tear(evidence);
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(
        (code, tells(&answer, evidence)),
        (Some(1), true),
        "{answer}"
    );
}

#[test]
fn gate_pull_request_09_an_archived_record_of_the_change_that_does_not_read_blocks() {
    let dir = repo();
    let r = dir.path();
    assert_eq!(check(r, &SHOP, &[]).0, Some(0));
    let ours = finding(r, ".canon/archive", &SHOP);
    tear(&ours);
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!((code, tells(&answer, &ours)), (Some(1), true), "{answer}");
}

#[test]
fn gate_pull_request_10_an_archived_record_of_another_change_blocks_the_range_that_brings_it_in() {
    let dir = repo();
    let r = dir.path();
    let base = commit(r);
    let theirs = finding(r, ".canon/archive", &BANK);
    tear(&theirs);
    let head = commit(r);
    let range = format!("{base}..{head}");
    let (code, answer) = check(r, &SHOP, &["--diff", &range]);
    assert_eq!((code, tells(&answer, &theirs)), (Some(1), true), "{answer}");
    assert!(
        answer["data"]["reasons"]
            .to_string()
            .contains(theirs.file_name().unwrap().to_str().unwrap())
    );

    // a later range brings in nothing
    let after = commit(r);
    let (code, answer) = check(r, &SHOP, &["--diff", &format!("{head}..{after}")]);
    assert_eq!(
        (code, tells(&answer, &theirs)),
        (Some(0), false),
        "{answer}"
    );
}

#[test]
fn gate_pull_request_11_an_archived_record_of_another_change_is_left_to_the_plain_check() {
    let dir = repo();
    let r = dir.path();
    let theirs = finding(r, ".canon/archive", &BANK);
    tear(&theirs);
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(
        (code, tells(&answer, &theirs)),
        (Some(0), false),
        "{answer}"
    );
    let (code, answer) = gate(r, &[], false);
    assert_eq!((code, tells(&answer, &theirs)), (Some(1), true), "{answer}");
}

#[test]
fn gate_pull_request_12_a_misnamed_finding_and_unread_archived_evidence_block_every_pull_request() {
    for root in [".canon/ledger", ".canon/archive"] {
        let dir = repo();
        let r = dir.path();
        assert_eq!(check(r, &SHOP, &[]).0, Some(0));
        let theirs = finding(r, root, &BANK);
        let stem = theirs.file_stem().unwrap().to_str().unwrap();
        let (key, _) = stem.rsplit_once('_').unwrap();
        let misnamed = theirs.with_file_name(format!("{key}_00000000.json"));
        std::fs::rename(&theirs, &misnamed).unwrap();
        settle(r);
        let (code, answer) = check(r, &SHOP, &[]);
        assert_eq!(
            (code, tells(&answer, &misnamed)),
            (Some(1), true),
            "{answer}"
        );
    }

    let dir = repo();
    let r = dir.path();
    let archived = naming(r, ".canon/archive", "evidence", "bank.till");
    tear(archived.first().expect("superseded evidence is archived"));
    let (code, answer) = check(r, &SHOP, &[]);
    assert_eq!(
        (code, tells(&answer, &archived[0])),
        (Some(1), true),
        "{answer}"
    );
}
