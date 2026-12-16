//! `canon-0-56-brief-design-refs` through the real binary (F1-F3 of the brief): with `briefs.require_refs` in `canon.yaml`, `canon briefs
//! check` and `canon briefs approve` hold a feature brief to a design anchor (`brief.design-ref`), a module of the module map
//! (`brief.module-place`) and its imported code (`brief.imports`).
//!
//! Each test is named by the id of the scenario it proves (`authoring.brief-refs.NN`).

#[path = "support/hermetic.rs"]
mod hermetic;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const REFS: [&str; 3] = ["brief.design-ref", "brief.module-place", "brief.imports"];

/// The design file: a heading, a heading with an explicit id and a Korean title, an `<a id>`, and the module map.
const DESIGN: &str = "# Design\n\n## Layer\n\nThe layer.\n\n## 모듈 지도\n\nKorean.\n\n## Records {#records-id}\n\n<a id=\"legacy\"></a>\n\n## Module map {#module-map}\n\n```yaml\nmodules:\n  - name: records\n  - name: ledger\n```\n";

const ALL_THREE: &str = "briefs:\n  require_refs:\n    design:\n      paths: [\"docs/design/**/*.md\"]\n      anchor: true\n    modules:\n      map: docs/design/x.md#module-map\n    imports: {}\n";

const SOURCE: &str = "Source: [the layer](docs/design/x.md#layer)\n\n";
const FRONT: &str =
    "---\nmodules: [records]\nimports: { none: \"greenfield; no donor code\" }\n---\n";

fn git_seed(repo: &Path) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
        &["commit", "-q", "--allow-empty", "-m", "x"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn run(repo: &Path, args: &[&str]) -> Output {
    hermetic::canon()
        .args(args)
        .current_dir(repo)
        .output()
        .expect("spawn canon binary")
}

fn ok(repo: &Path, args: &[&str]) {
    let out = run(repo, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "not one JSON document ({e}): {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// A repo with subject `demo`, change `add-login` and the design file; `canon.yaml` ends with `config`.
fn repo(config: &str) -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let r = dir.path();
    git_seed(r);
    ok(r, &["init", "--no-harness"]);
    ok(
        r,
        &[
            "subjects", "create", "--id", "demo", "--domain", "dev", "--title", "Demo",
        ],
    );
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-login",
            "--subject",
            "demo",
            "--title",
            "Add login",
        ],
    );
    std::fs::create_dir_all(r.join("docs/design")).expect("design dir");
    std::fs::write(r.join("docs/design/x.md"), DESIGN).expect("design file");
    set_config(r, config);
    dir
}

fn set_config(repo: &Path, config: &str) {
    let path = repo.join("canon.yaml");
    let text = std::fs::read_to_string(&path).expect("canon.yaml");
    let base = text
        .split("\nbriefs:\n")
        .next()
        .expect("a split has a first part");
    std::fs::write(&path, format!("{base}\n{config}")).expect("canon.yaml");
}

/// A complete, clean English feature brief: `front` (frontmatter), `source` (the line under the title), `tail` after Out of scope.
fn brief_text(front: &str, source: &str, tail: &str) -> String {
    format!(
        "{front}# Add login\n\n{source}\
## Intent\n\nAdd login\n\nVisitors lose their cart when they switch devices.\n\n\
## Desired outcome\n\nA visitor who signs in sees the saved cart. ==**The cart follows the account.**==\n\n\
## User flow\n\n1. F1 The visitor sees the form → submits credentials → lands on the catalog. ==**Only a valid sign-in opens a session.**==\n2. F2 The visitor submits a wrong password → sees an error → can retry.\n\n\
## Step detail\n\n### F1 Submit\n\nThe server issues the session. ==**The password is never logged.**==\n\n### F2 Failed submit\n\nFive failures lock the form for thirty seconds.\n\n\
## Acceptance\n\n- F1: valid credentials open the catalog and set a session cookie.\n- F2: a wrong password shows the error and sets no cookie. ==**F2 covers the failure path.**==\n\n\
## Questions and assumptions\n\nNone.\n\n\
## Out of scope\n\nSocial sign-in.\n\n{tail}"
    )
}

fn write_brief(repo: &Path, change: &str, text: &str) {
    std::fs::write(repo.join(format!(".canon/changes/{change}/brief.md")), text).expect("brief");
}

fn check(repo: &Path, change: &str) -> Output {
    run(repo, &["briefs", "check", change, "--json"])
}

/// `(rule, severity)` of the three rules' findings in a `briefs check --json` answer.
fn refs_findings(out: &Output) -> Vec<(String, String)> {
    let body = json_of(out);
    body["data"]["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .filter(|f| REFS.contains(&f["rule"].as_str().unwrap_or_default()))
        .map(|f| {
            (
                f["rule"].as_str().unwrap_or_default().to_string(),
                f["severity"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn blockers(out: &Output) -> u64 {
    json_of(out)["data"]["counts"]["blockers"]
        .as_u64()
        .expect("blocker count")
}

fn finding<'a>(body: &'a Value, rule: &str) -> &'a Value {
    body["data"]["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|f| f["rule"] == rule)
        .unwrap_or_else(|| panic!("no {rule} in {body}"))
}

fn approve(repo: &Path, change: &str) -> Output {
    run(
        repo,
        &[
            "briefs",
            "approve",
            change,
            "--approver",
            "Ana",
            "--note",
            "Go.",
            "--json",
        ],
    )
}

fn has_approval(repo: &Path, change: &str) -> bool {
    std::fs::read_to_string(repo.join(format!(".canon/changes/{change}/brief.md")))
        .expect("brief")
        .lines()
        .any(|l| l.starts_with("Approved:"))
}

fn refusal(out: &Output) -> Value {
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let body = json_of(out);
    assert_eq!(body["ok"], false, "{body}");
    body["error"].clone()
}

#[test]
fn authoring_brief_refs_01_a_brief_with_none_of_the_citations_has_three_blockers_and_cannot_be_approved(
) {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    write_brief(r, "add-login", &brief_text("", "", ""));
    let out = check(r, "add-login");
    assert_eq!(out.status.code(), Some(1));
    let found = refs_findings(&out);
    for rule in REFS {
        assert!(
            found.contains(&(rule.to_string(), "blocker".to_string())),
            "{rule}: {found:?}"
        );
    }
    let body = json_of(&out);
    assert!(
        finding(&body, "brief.design-ref")["section"].is_null(),
        "a whole-brief finding"
    );
    // `section: brief` clears one of them, and the waiver is listed as applied.
    let waived = brief_text(
        "---\nwaive:\n  - rule: brief.imports\n    section: brief\n    reason: greenfield\n---\n",
        "",
        "",
    );
    write_brief(r, "add-login", &waived);
    let body = json_of(&check(r, "add-login"));
    assert!(
        !refs_findings(&check(r, "add-login"))
            .iter()
            .any(|(rule, _)| rule == "brief.imports"),
        "{body}"
    );
    assert!(
        body["data"]["waivers"]
            .as_array()
            .expect("waivers")
            .iter()
            .any(|w| w["rule"] == "brief.imports" && w["applied"] == true),
        "{body}"
    );
    // `canon briefs approve` refuses the brief and writes no `Approved:` line.
    write_brief(r, "add-login", &brief_text("", "", ""));
    let error = refusal(&approve(r, "add-login"));
    assert_eq!(error["code"], "BRIEF_INVALID", "{error}");
    assert_eq!(error["reason"], "BLOCKERS", "{error}");
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("brief.design-ref"),
        "{error}"
    );
    assert!(!has_approval(r, "add-login"));
}

#[test]
fn authoring_brief_refs_02_a_require_refs_section_that_does_not_read_is_refused_naming_the_key() {
    let design = "    design:\n      paths: [\"docs/design/**/*.md\"]\n";
    let cases: [(String, &str); 4] = [
        (format!("briefs:\n  require_refs:\n{design}    modules:\n      map: docs/design/x.md#nope\n"), "briefs.require_refs.modules.map"),
        (format!("briefs:\n  require_refs:\n{design}      anchr: true\n"), "briefs.require_refs.design.anchr"),
        ("briefs:\n  require_refs:\n    design:\n      paths: []\n".to_string(), "briefs.require_refs.design.paths"),
        ("briefs:\n  require_refs:\n    modules:\n      map: docs/design/gone.md#module-map\n".to_string(), "briefs.require_refs.modules.map"),
    ];
    for (config, key) in cases {
        let dir = repo(&config);
        let r = dir.path();
        write_brief(r, "add-login", &brief_text("", "", ""));
        for out in [check(r, "add-login"), approve(r, "add-login")] {
            let error = refusal(&out);
            assert_eq!(error["code"], "CONFIG_INVALID", "{key}: {error}");
            assert_eq!(error["reason"], "BRIEFS", "{key}: {error}");
            assert!(
                error["message"].as_str().unwrap_or_default().contains(key),
                "{key}: {error}"
            );
        }
        assert!(!has_approval(r, "add-login"), "{key}");
    }
}

#[test]
fn authoring_brief_refs_03_without_the_setting_and_on_a_chore_brief_none_of_the_three_is_reported()
{
    let dir = repo("");
    let r = dir.path();
    write_brief(r, "add-login", &brief_text("", "", ""));
    let out = check(r, "add-login");
    assert_eq!(blockers(&out), 0);
    assert_eq!(refs_findings(&out), []);
    set_config(r, ALL_THREE);
    let chore = "---\nkind: chore\n---\n# Tidy the build\n\n## Intent\n\nTidy the build scripts.\n\n## Category\n\nbuild\n\n## Invariants\n\nThe built binary is byte-identical.\n\n## Checks\n\nRun the whole suite and compare the binary hashes.\n\n## Out of scope\n\nNone.\n";
    write_brief(r, "add-login", chore);
    let out = check(r, "add-login");
    assert_eq!(
        blockers(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(refs_findings(&out), []);
}

#[test]
fn authoring_brief_refs_04_a_brief_that_cites_a_design_anchor_a_module_and_its_imports_is_clean() {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    write_brief(r, "add-login", &brief_text(FRONT, SOURCE, ""));
    let out = check(r, "add-login");
    assert_eq!(
        blockers(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(refs_findings(&out), []);
    // The other places a link and an anchor can be: the Materials section; a bare token; an explicit id, an `<a id>` and a Korean slug.
    for (source, tail) in [
        (
            "",
            "## Materials\n\n- [the layer](docs/design/x.md#layer)\n",
        ),
        ("", "## Materials\n\n- docs/design/x.md#module-map\n"),
        (
            "",
            "## Materials\n\n- [records](docs/design/x.md#records-id)\n",
        ),
        ("", "## Materials\n\n- [old](docs/design/x.md#legacy)\n"),
        ("Source: docs/design/x.md#모듈-지도\n\n", ""),
    ] {
        write_brief(r, "add-login", &brief_text(FRONT, source, tail));
        let out = check(r, "add-login");
        assert_eq!(
            blockers(&out),
            0,
            "{tail}{source}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_eq!(refs_findings(&out), [], "{tail}{source}");
    }
    // `## Materials` is a section of its own wherever it sits: before another section its links are still read, and no rule orders it.
    let moved = brief_text(FRONT, "", "").replace(
        "## Out of scope",
        "## Materials\n\n- [the layer](docs/design/x.md#layer)\n\n## Out of scope",
    );
    write_brief(r, "add-login", &moved);
    let out = check(r, "add-login");
    assert_eq!(
        blockers(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(refs_findings(&out), []);
}

#[test]
fn authoring_brief_refs_05_a_module_the_map_does_not_list_is_a_blocker_naming_it() {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    let typo = FRONT.replace("[records]", "[recrods]");
    write_brief(r, "add-login", &brief_text(&typo, SOURCE, ""));
    let out = check(r, "add-login");
    assert_eq!(
        refs_findings(&out),
        [("brief.module-place".to_string(), "blocker".to_string())]
    );
    let body = json_of(&out);
    let found = finding(&body, "brief.module-place");
    assert_eq!(found["excerpt"], "recrods", "{found}");
    let hint = found["hint"].as_str().unwrap_or_default();
    assert!(
        hint.contains("recrods")
            && hint.contains("docs/design/x.md#module-map")
            && hint.contains("did you mean `records`"),
        "{hint}"
    );
    let none = FRONT.replace("modules: [records]\n", "");
    write_brief(r, "add-login", &brief_text(&none, SOURCE, ""));
    assert_eq!(
        refs_findings(&check(r, "add-login")),
        [("brief.module-place".to_string(), "blocker".to_string())]
    );
}

#[test]
fn authoring_brief_refs_06_a_list_of_imports_of_the_form_repo_at_sha_colon_path_passes() {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    let listed = "---\nmodules: [records]\nimports: [\"tools@abc1234:packages/launcher\", \"payments@0123456789abcdef:modules/x\"]\n---\n";
    write_brief(r, "add-login", &brief_text(listed, SOURCE, ""));
    let out = check(r, "add-login");
    assert_eq!(
        blockers(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(refs_findings(&out), []);
}

#[test]
fn authoring_brief_refs_07_an_imports_that_is_a_bare_none_or_has_no_reason_is_a_blocker() {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    let blocked = [("brief.imports".to_string(), "blocker".to_string())];
    for imports in [
        "imports: none\n",
        "imports: { none: \"\" }\n",
        "imports: []\n",
        "imports: [\"forca@abc12:packages/launcher\"]\n",
        "imports: [\"forca@ABC1234:packages/launcher\"]\n",
        "",
    ] {
        let front = format!("---\nmodules: [records]\n{imports}---\n");
        write_brief(r, "add-login", &brief_text(&front, SOURCE, ""));
        assert_eq!(
            refs_findings(&check(r, "add-login")),
            blocked,
            "{imports:?}"
        );
    }
}

/// A design file whose heading `## Layer` is renamed: the anchor `#layer` is gone.
fn rename_layer(repo: &Path) {
    let path = repo.join("docs/design/x.md");
    let text = std::fs::read_to_string(&path).expect("design file");
    std::fs::write(path, text.replace("## Layer", "## Tiers")).expect("design file");
}

#[test]
fn authoring_brief_refs_08_a_renamed_design_anchor_is_a_blocker_on_an_unapproved_brief_and_an_advisory_on_an_approved_one(
) {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    ok(
        r,
        &[
            "changes",
            "create",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
            "--id",
            "add-search",
            "--subject",
            "demo",
            "--title",
            "Add search",
        ],
    );
    let text = brief_text(FRONT, SOURCE, "");
    write_brief(r, "add-login", &text);
    write_brief(
        r,
        "add-search",
        &text.replace("# Add login", "# Add search"),
    );
    let approved = approve(r, "add-login");
    assert!(
        approved.status.success(),
        "{}{}",
        String::from_utf8_lossy(&approved.stdout),
        String::from_utf8_lossy(&approved.stderr)
    );
    assert_eq!(refs_findings(&check(r, "add-login")), []);
    rename_layer(r);
    // The approved, unedited brief: an advisory, and no blocker.
    let out = check(r, "add-login");
    assert_eq!(
        refs_findings(&out),
        [("brief.design-ref".to_string(), "advisory".to_string())]
    );
    assert_eq!(blockers(&out), 0);
    assert_eq!(json_of(&out)["data"]["approved"], true);
    // The unapproved brief: a blocker naming the link.
    let out = check(r, "add-search");
    assert_eq!(
        refs_findings(&out),
        [("brief.design-ref".to_string(), "blocker".to_string())]
    );
    let body = json_of(&out);
    assert_eq!(
        finding(&body, "brief.design-ref")["excerpt"],
        "docs/design/x.md#layer",
        "{body}"
    );
    assert_eq!(json_of(&out)["data"]["approved"], false);
    // A module that leaves the map is an advisory on the approved brief too.
    let map = std::fs::read_to_string(r.join("docs/design/x.md")).expect("design file");
    std::fs::write(
        r.join("docs/design/x.md"),
        map.replace("  - name: records\n", ""),
    )
    .expect("design file");
    let out = check(r, "add-login");
    assert!(
        refs_findings(&out).contains(&("brief.module-place".to_string(), "advisory".to_string())),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(blockers(&out), 0);
}

#[test]
fn authoring_brief_refs_09_an_approved_brief_with_no_citations_stays_clean_until_it_is_edited() {
    let dir = repo("");
    let r = dir.path();
    write_brief(r, "add-login", &brief_text("", "", ""));
    let approved = approve(r, "add-login");
    assert!(
        approved.status.success(),
        "{}{}",
        String::from_utf8_lossy(&approved.stdout),
        String::from_utf8_lossy(&approved.stderr)
    );
    set_config(r, ALL_THREE);
    let out = check(r, "add-login");
    assert_eq!(
        blockers(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(refs_findings(&out), []);
    assert_eq!(json_of(&out)["data"]["approved"], true);
    // An edit voids the approval and turns every configured blocker on.
    let path = r.join(".canon/changes/add-login/brief.md");
    let text = std::fs::read_to_string(&path).expect("brief");
    std::fs::write(
        &path,
        text.replace("Social sign-in.", "Social sign-in and passkeys."),
    )
    .expect("brief");
    let out = check(r, "add-login");
    assert_eq!(json_of(&out)["data"]["approved"], false);
    let found = refs_findings(&out);
    for rule in REFS {
        assert!(
            found.contains(&(rule.to_string(), "blocker".to_string())),
            "{rule}: {found:?}"
        );
    }
}
