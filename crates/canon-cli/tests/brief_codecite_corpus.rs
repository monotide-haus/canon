//! The briefs canon's own repository has committed, against the rule on code citations. In a file of its own because it
//! reads the records: it runs for every tree (`CORPUS_TESTS` in `scripts/ci_reuse.py`), not once per code.

use std::path::Path;

const CITATION: &str = "prose.code-citation";
const STRAY: &str = "brief.stray-heading";

/// brief.codecite.16 (F5): no approved brief this repository has committed gets a draft blocker or an invalid waive,
/// code and all.
#[test]
fn brief_codecite_16_approved_committed_briefs_get_no_draft_blocker() {
    use canon_cli::{
        brief::approval_of,
        brief_check::{evaluate_with_approval, prose_tally, References, RepoRules},
        brief_words::Words,
        language::resolve,
    };
    use canon_gate::lint::LintPolicy;
    let changes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.canon/changes");
    let (mut read, mut wrong) = (0, Vec::new());
    for dir in [changes.join("archive"), changes] {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path().join("brief.md");
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let approval = approval_of(&text);
            if !approval.approved() {
                continue;
            }
            read += 1;
            let language = resolve(None, &prose_tally(&text));
            let rules = RepoRules {
                language: &language,
                words: &Words::default(),
                references: &References::default(),
                lint: &LintPolicy::default(),
                approved_at: None,
            };
            let report =
                evaluate_with_approval(&text, rules, None, None, Some(approval), true, &|| false);
            wrong.extend(
                report
                    .findings
                    .iter()
                    .filter(|f| {
                        [CITATION, STRAY, "brief.waiver-invalid"].contains(&f.rule.as_str())
                    })
                    .map(|f| format!("{} {} line {}", path.display(), f.rule, f.line)),
            );
        }
    }
    assert!(read > 0, "the committed briefs are read");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
