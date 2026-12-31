//! `canon-0-56-brief-design-refs` through the real binary (F1-F3 of the brief): with `briefs.require_refs` in `canon.yaml`, `canon briefs
//! check` and `canon briefs approve` hold a feature brief to a design anchor (`brief.design-ref`), a module of the module map
//! (`brief.module-place`) and its imported code (`brief.imports`).
//!
//!
//! The pin of `canon-0-62-design-ref-pin` (`design.pin: default-branch`) is proved in real clones of a bare `origin`, running the
//! commands the findings print.
//!
//! Each test is named by the id of the scenario it proves (`authoring.brief-refs.NN`, `authoring.design-pin.NN`).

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

/// `(rule, level)` of the three rules' findings in a `briefs check --json` answer.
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
                f["level"].as_str().unwrap_or_default().to_string(),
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
fn authoring_brief_refs_01_a_brief_with_none_of_the_citations_has_three_blockers_and_cannot_be_approved()
 {
    let dir = repo(ALL_THREE);
    let r = dir.path();
    write_brief(r, "add-login", &brief_text("", "", ""));
    let out = check(r, "add-login");
    assert_eq!(out.status.code(), Some(1));
    let found = refs_findings(&out);
    for rule in REFS {
        assert!(
            found.contains(&(rule.to_string(), "error".to_string())),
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
        (
            format!(
                "briefs:\n  require_refs:\n{design}    modules:\n      map: docs/design/x.md#nope\n"
            ),
            "briefs.require_refs.modules.map",
        ),
        (
            format!("briefs:\n  require_refs:\n{design}      anchr: true\n"),
            "briefs.require_refs.design.anchr",
        ),
        (
            "briefs:\n  require_refs:\n    design:\n      paths: []\n".to_string(),
            "briefs.require_refs.design.paths",
        ),
        (
            "briefs:\n  require_refs:\n    modules:\n      map: docs/design/gone.md#module-map\n"
                .to_string(),
            "briefs.require_refs.modules.map",
        ),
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
        [("brief.module-place".to_string(), "error".to_string())]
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
        [("brief.module-place".to_string(), "error".to_string())]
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
    let blocked = [("brief.imports".to_string(), "error".to_string())];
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
fn authoring_brief_refs_08_a_renamed_design_anchor_is_a_blocker_on_an_unapproved_brief_and_an_advisory_on_an_approved_one()
 {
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
        [("brief.design-ref".to_string(), "warn".to_string())]
    );
    assert_eq!(blockers(&out), 0);
    assert_eq!(json_of(&out)["data"]["approved"], true);
    // The unapproved brief: a blocker naming the link.
    let out = check(r, "add-search");
    assert_eq!(
        refs_findings(&out),
        [("brief.design-ref".to_string(), "error".to_string())]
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
        refs_findings(&out).contains(&("brief.module-place".to_string(), "warn".to_string())),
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
            found.contains(&(rule.to_string(), "error".to_string())),
            "{rule}: {found:?}"
        );
    }
}

// ───────────────────────────── a pinned design (0.62) ─────────────────────────────

const PINNED: &str = "briefs:\n  require_refs:\n    design:\n      paths: [\"docs/design/**/*.md\"]\n      anchor: true\n      pin: default-branch\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `git <args>` with `input` on its stdin.
fn git_fed(dir: &Path, args: &[&str], input: &str) -> String {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn git");
    std::io::Write::write_all(&mut child.stdin.take().expect("stdin"), input.as_bytes())
        .expect("feed git");
    let out = child.wait_with_output().expect("git");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn url(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn short(dir: &Path, rev: &str) -> String {
    git(dir, &["rev-parse", "--short=8", rev])
}

fn identify(dir: &Path) {
    git(dir, &["config", "user.name", "t"]);
    git(dir, &["config", "user.email", "t@example.com"]);
}

/// Adds `## <heading>` to the design file of `dir` and commits it; the commit's short id.
fn design_commit(dir: &Path, heading: &str) -> String {
    let path = dir.join("docs/design/x.md");
    let text = std::fs::read_to_string(&path).expect("design file");
    std::fs::write(&path, format!("{text}\n## {heading}\n\nText.\n")).expect("design file");
    git(dir, &["commit", "-qam", heading]);
    short(dir, "HEAD")
}

/// The author's canon repository, and the bare `origin` it was published to and fetches from.
struct World {
    work: TempDir,
    elsewhere: TempDir,
}

impl World {
    fn new(config: &str) -> World {
        let work = repo(config);
        let r = work.path();
        git(r, &["add", "-A"]);
        git(r, &["commit", "-qm", "the design and the change"]);
        let elsewhere = TempDir::new().expect("temp dir");
        git(
            elsewhere.path(),
            &["clone", "-q", "--bare", &url(r), "origin.git"],
        );
        let origin = elsewhere.path().join("origin.git");
        git(&origin, &["config", "uploadpack.allowFilter", "true"]);
        git(r, &["remote", "add", "origin", &url(&origin)]);
        git(r, &["fetch", "-q", "origin"]);
        git(r, &["remote", "set-head", "origin", "-a"]);
        World { work, elsewhere }
    }

    fn work(&self) -> &Path {
        self.work.path()
    }

    fn origin(&self) -> String {
        url(&self.elsewhere.path().join("origin.git"))
    }

    /// `git clone <flags>` of `origin`, in the directory `name`.
    fn clone(&self, name: &str, flags: &[&str]) -> std::path::PathBuf {
        let origin = self.origin();
        let mut args = vec!["clone", "-q"];
        args.extend_from_slice(flags);
        args.extend([origin.as_str(), name]);
        git(self.elsewhere.path(), &args);
        let dir = self.elsewhere.path().join(name);
        identify(&dir);
        dir
    }
}

/// The brief of `add-login` with `front` as frontmatter, citing `citation` on its `Source:` line.
fn cite_with(repo: &Path, front: &str, citation: &str) {
    let source = format!("Source: {citation}\n\n");
    write_brief(repo, "add-login", &brief_text(front, &source, ""));
}

fn cite(repo: &Path, citation: &str) {
    cite_with(repo, "", citation);
}

fn at(rev: &str, anchor: &str) -> String {
    format!("docs/design/x.md@{rev}#{anchor}")
}

/// `(rule, level, hint)` of the design findings of the brief now.
fn design_findings(repo: &Path) -> Vec<(String, String, String)> {
    let body = json_of(&check(repo, "add-login"));
    body["data"]["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("findings: {body}"))
        .iter()
        .filter(|f| {
            [
                "brief.design-ref",
                "brief.conditional-ref",
                "brief.pins-changed",
            ]
            .contains(&f["rule"].as_str().unwrap_or_default())
        })
        .map(|f| {
            let text = |key: &str| f[key].as_str().unwrap_or_default().to_string();
            (text("rule"), text("level"), text("hint"))
        })
        .collect()
}

fn rules(found: &[(String, String, String)]) -> Vec<(&str, &str)> {
    found
        .iter()
        .map(|(rule, level, _)| (rule.as_str(), level.as_str()))
        .collect()
}

fn passes(repo: &Path) {
    let out = check(repo, "add-login");
    assert_eq!(
        blockers(&out),
        0,
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(design_findings(repo), []);
}

/// The hint of the one design blocker of the brief, raised by `rule`.
fn blocked_by(repo: &Path, rule: &str) -> String {
    let found = design_findings(repo);
    assert_eq!(rules(&found), [(rule, "error")], "{found:?}");
    assert_eq!(check(repo, "add-login").status.code(), Some(1));
    found[0].2.clone()
}

fn blocked(repo: &Path) -> String {
    blocked_by(repo, "brief.design-ref")
}

/// What a hint puts between backticks.
fn quoted(hint: &str) -> impl Iterator<Item = &str> {
    hint.split('`').skip(1).step_by(2)
}

/// Runs the git commands a hint prints, as printed, with `origin` for `<url>`.
fn follow(repo: &Path, hint: &str, origin: &str) {
    let commands: Vec<&str> = quoted(hint).filter(|c| c.starts_with("git ")).collect();
    assert!(!commands.is_empty(), "no command in: {hint}");
    for command in commands {
        let command = command.replace("<url>", origin);
        let out = Command::new("sh")
            .args(["-c", &command])
            .current_dir(repo)
            .output()
            .expect("spawn sh");
        assert!(
            out.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The citation a hint offers, pinned to the tip of the default branch.
fn offered(hint: &str) -> Option<&str> {
    hint.split_once("holds it now as `")?.1.split('`').next()
}

/// From now on every contact of `repo` with `origin` leaves the file returned.
fn watch_origin(repo: &Path) -> std::path::PathBuf {
    let mark = repo.join(".git/contacted");
    let program = format!("touch '{}' && git-upload-pack", mark.display());
    git(repo, &["config", "remote.origin.uploadpack", &program]);
    mark
}

/// The records of one kind in the ledger, oldest first.
fn records(repo: &Path, kind: &str) -> Vec<Value> {
    fn walk(dir: &Path, out: &mut Vec<Value>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "json") {
                let text = std::fs::read_to_string(&path).expect("record");
                out.push(serde_json::from_str(&text).expect("record is JSON"));
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo.join(format!(".canon/ledger/kind={kind}")), &mut out);
    out.sort_by_key(|r| r["at"].as_str().unwrap_or_default().to_string());
    out
}

fn approved_record(repo: &Path) -> Value {
    records(repo, "change_state").pop().expect("an approval")
}

fn approved(repo: &Path) -> Value {
    let out = approve(repo, "add-login");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    json_of(&out)
}

/// An approving plan review of the brief as it is.
fn plan_review(repo: &Path) {
    ok(
        repo,
        &[
            "briefs",
            "attribute",
            "add-login",
            "--actor",
            "test-author",
            "--session",
            "test-author-session",
        ],
    );
    let read = json_of(&run(
        repo,
        &["briefs", "get", "add-login", "--body", "--json"],
    ));
    let digest = format!(
        "add-login={}",
        read["data"]["digest"].as_str().expect("digest")
    );
    ok(
        repo,
        &[
            "reviews",
            "brief",
            "add-login",
            "--as",
            "reviewer",
            "--actor",
            "rev-1",
            "--session",
            "rev-1-session",
            "--round",
            "1",
            "--verdict",
            "approve",
            "--digest",
            &digest,
        ],
    );
}

/// Design built on a branch and squash-merged: `(the branch commit, the commit on main)`, both fetched by the author.
fn squashed(world: &World) -> (String, String) {
    let mate = world.clone("mate", &[]);
    git(&mate, &["checkout", "-q", "-b", "topic"]);
    let branch = design_commit(&mate, "Cache");
    git(&mate, &["push", "-q", "origin", "topic"]);
    git(&mate, &["checkout", "-q", "main"]);
    git(&mate, &["merge", "-q", "--squash", "topic"]);
    git(&mate, &["commit", "-qm", "squash"]);
    git(&mate, &["push", "-q", "origin", "main"]);
    git(world.work(), &["fetch", "-q", "origin"]);
    (branch, short(&mate, "HEAD"))
}

#[test]
fn authoring_design_pin_01_without_the_setting_a_citation_with_an_at_sign_reads_as_before() {
    let dir = repo(&PINNED.replace("      pin: default-branch\n", ""));
    let r = dir.path();
    std::fs::write(r.join("docs/design/a@2x.md"), "## Layer\n").expect("design file");
    // No remote at all: nothing is asked of git.
    cite(r, "docs/design/a@2x.md#layer");
    passes(r);
    // A `Source:` line inside a section is still read.
    let inside = brief_text("", "", "").replace(
        "Visitors lose",
        "Source: docs/design/x.md#layer\n\nVisitors lose",
    );
    write_brief(r, "add-login", &inside);
    assert_eq!(design_findings(r), []);
    // `x.md@abc1234` is not a `.md` file, so it cites no design.
    cite(r, &at("abc1234", "layer"));
    let hint = blocked(r);
    assert!(hint.starts_with("link the part of the design"), "{hint}");
    cite(r, "docs/design/x.md#layer");
    let answer = approved(r);
    assert!(answer["data"].get("referenceWaivers").is_none(), "{answer}");
    let record = approved_record(r);
    assert!(record["brief_read"].get("pins").is_none(), "{record}");
    assert!(record.get("reference_waivers").is_none(), "{record}");
}

#[test]
fn authoring_design_pin_02_another_pin_value_and_a_branch_or_tag_as_the_commit_are_refused() {
    let world = World::new(PINNED);
    let r = world.work();
    let refused_config = |config: &str, key: &str| {
        set_config(r, config);
        for out in [check(r, "add-login"), approve(r, "add-login")] {
            let error = refusal(&out);
            assert_eq!(error["code"], "CONFIG_INVALID", "{error}");
            assert_eq!(error["reason"], "BRIEFS", "{error}");
            assert!(
                error["message"].as_str().unwrap_or_default().contains(key),
                "{error}"
            );
        }
    };
    for value in ["main", "true", "", "[default-branch]"] {
        let config = PINNED.replace("pin: default-branch", &format!("pin: {value}"));
        refused_config(&config, "briefs.require_refs.design.pin");
    }
    refused_config(
        "briefs:\n  require_refs:\n    conditional:\n      - id: core\n        when_touches: [\"src/**\"]\n        design:\n          paths: [\"docs/design/**\"]\n          pin: main\n",
        "design.pin",
    );
    set_config(r, PINNED);
    git(r, &["branch", "v1"]);
    git(r, &["tag", "release-1"]);
    let tip = git(r, &["rev-parse", "HEAD"]);
    for rev in ["main", "release-1", "origin/main", &tip[..6], "ABCDEF1"] {
        cite(r, &at(rev, "layer"));
        let hint = blocked(r);
        assert!(
            hint.contains("lowercase hex") && hint.contains("`origin/main`"),
            "{rev}: {hint}"
        );
    }
}

/// A top block over `docs/**` and a conditional one over the design files, one of the two pinned.
fn two_blocks(top_pinned: bool) -> String {
    let pin = |on: bool| if on { "pin: default-branch" } else { "" };
    format!(
        "briefs:\n  require_refs:\n    design:\n      paths: [\"docs/**/*.md\"]\n      anchor: true\n      {}\n    conditional:\n      - id: core\n        when_touches: [\"src/**\"]\n        design:\n          paths: [\"docs/design/**/*.md\"]\n          {}\n",
        pin(top_pinned),
        pin(!top_pinned)
    )
}

const TOUCHING: &str = "---\ntouches: [src/login.rs]\n---\n";

#[test]
fn authoring_design_pin_03_one_pinned_citation_satisfies_a_pinned_and_an_unpinned_block() {
    for top_pinned in [false, true] {
        let world = World::new(&two_blocks(top_pinned));
        let r = world.work();
        // The unpinned block accepts the pinned citation: it does not read the checked-out file.
        rename_layer(r);
        cite_with(r, TOUCHING, &at(&short(r, "HEAD"), "layer"));
        passes(r);
    }
}

#[test]
fn authoring_design_pin_04_the_same_citation_without_its_commit_blocks() {
    for (top_pinned, rule) in [(false, "brief.conditional-ref"), (true, "brief.design-ref")] {
        let world = World::new(&two_blocks(top_pinned));
        let r = world.work();
        cite_with(r, TOUCHING, "docs/design/x.md#layer");
        let hint = blocked_by(r, rule);
        assert!(hint.contains("names no commit"), "{hint}");
        let tip = at(&short(r, "HEAD"), "layer");
        assert_eq!(offered(&hint), Some(tip.as_str()), "{hint}");
        cite_with(r, TOUCHING, &tip);
        passes(r);
    }
}

#[test]
fn authoring_design_pin_05_a_commit_inside_a_merged_branch_passes_after_its_section_is_removed() {
    let world = World::new(PINNED);
    let r = world.work();
    let mate = world.clone("mate", &[]);
    git(&mate, &["checkout", "-q", "-b", "topic"]);
    let inside = design_commit(&mate, "Cache");
    design_commit(&mate, "Later");
    git(&mate, &["checkout", "-q", "main"]);
    git(&mate, &["merge", "-q", "--no-ff", "topic", "-m", "merge"]);
    std::fs::write(mate.join("docs/design/x.md"), DESIGN).expect("design file");
    git(&mate, &["commit", "-qam", "drop the sections"]);
    git(&mate, &["push", "-q", "origin", "main"]);
    git(r, &["fetch", "-q", "origin"]);
    cite(r, &at(&inside, "cache"));
    passes(r);
    // Bare and as a link, in `## Materials` too.
    let linked = format!("## Materials\n\n- [cache]({})\n", at(&inside, "cache"));
    write_brief(r, "add-login", &brief_text("", "", &linked));
    passes(r);
}

#[test]
fn authoring_design_pin_06_a_rewritten_commit_a_local_anchor_and_a_second_unpinned_citation_block()
{
    let world = World::new(PINNED);
    let r = world.work();
    let mate = world.clone("mate", &[]);
    let cache = design_commit(&mate, "Cache");
    git(&mate, &["push", "-q", "origin", "main"]);
    git(r, &["fetch", "-q", "origin"]);
    cite(r, &at(&cache, "cache"));
    passes(r);
    git(&mate, &["reset", "-q", "--hard", "HEAD~1"]);
    design_commit(&mate, "Other");
    git(&mate, &["push", "-qf", "origin", "main"]);
    git(r, &["fetch", "-q", "origin"]);
    let hint = blocked(r);
    assert!(hint.contains("is not on `origin/main`"), "{hint}");

    let tip = short(r, "origin/main");
    let design = std::fs::read_to_string(r.join("docs/design/x.md")).expect("design file");
    std::fs::write(r.join("docs/design/x.md"), format!("{design}\n## Local\n"))
        .expect("design file");
    cite(r, &at(&tip, "local"));
    let hint = blocked(r);
    assert!(hint.contains("`#local` is not in"), "{hint}");

    let second = "## Materials\n\n- docs/design/x.md#layer\n";
    let source = format!("Source: {}\n\n", at(&tip, "layer"));
    write_brief(r, "add-login", &brief_text("", &source, second));
    let hint = blocked(r);
    assert!(hint.contains("names no commit"), "{hint}");

    // With the pin on, only the `Source:` line above the first section is read.
    let inside = brief_text("", "", "").replace("Visitors lose", &format!("{source}Visitors lose"));
    write_brief(r, "add-login", &inside);
    let hint = blocked(r);
    assert!(hint.contains("above the first section"), "{hint}");
}

#[test]
fn authoring_design_pin_07_squash_merged_design_passes_at_the_merged_commit() {
    let world = World::new(PINNED);
    let r = world.work();
    let (_, merged) = squashed(&world);
    cite(r, &at(&merged, "cache"));
    passes(r);
    approved(r);
    let record = approved_record(r);
    assert_eq!(
        record["brief_read"]["pins"],
        serde_json::json!([at(&merged, "cache")]),
        "{record}"
    );
}

#[test]
fn authoring_design_pin_08_the_branch_commit_of_squashed_design_blocks_and_cannot_be_approved() {
    let world = World::new(PINNED);
    let r = world.work();
    let (branch, merged) = squashed(&world);
    cite(r, &at(&branch, "cache"));
    let hint = blocked(r);
    assert!(
        hint.contains("is not on `origin/main`") && hint.contains("cite the merged commit"),
        "{hint}"
    );
    assert_eq!(
        offered(&hint),
        Some(at(&merged, "cache").as_str()),
        "{hint}"
    );
    let error = refusal(&approve(r, "add-login"));
    assert_eq!(error["code"], "BRIEF_INVALID", "{error}");
    assert_eq!(error["reason"], "BLOCKERS", "{error}");
    assert!(!has_approval(r, "add-login"));
    cite(r, offered(&hint).expect("offered"));
    passes(r);
}

fn waiver_of(matched: &str) -> String {
    format!(
        "---\nwaive:\n  - rule: brief.design-ref\n    section: brief\n    reason: the design lands with this change\n    match: \"{matched}\"\n---\n"
    )
}

fn listed(matched: &str) -> Value {
    serde_json::json!([{ "rule": "brief.design-ref", "reason": "the design lands with this change", "match": matched }])
}

#[test]
fn authoring_design_pin_09_approving_a_waived_citation_lists_the_waiver() {
    let world = World::new(PINNED);
    let r = world.work();
    let (branch, _) = squashed(&world);
    cite_with(r, &waiver_of(&branch), &at(&branch, "cache"));
    passes(r);
    let answer = approved(r);
    assert_eq!(
        answer["data"]["referenceWaivers"],
        listed(&branch),
        "{answer}"
    );
    let record = approved_record(r);
    assert_eq!(record["reference_waivers"], listed(&branch), "{record}");
    assert_eq!(
        record["brief_read"]["pins"],
        serde_json::json!([at(&branch, "cache")]),
        "{record}"
    );
    // A repeat writes nothing and still says what is waived.
    let count = records(r, "change_state").len();
    let again = run(
        r,
        &[
            "briefs",
            "approve",
            "add-login",
            "--approver",
            "Ana",
            "--note",
            "Go.",
        ],
    );
    let said = String::from_utf8_lossy(&again.stdout);
    assert!(
        said.contains("already approved, unchanged")
            && said.contains("reference waiver in force: brief.design-ref"),
        "{said}"
    );
    assert_eq!(records(r, "change_state").len(), count);
}

#[test]
fn authoring_design_pin_10_a_waiver_added_after_the_plan_review_is_listed_too() {
    let world = World::new(PINNED);
    let r = world.work();
    let (branch, _) = squashed(&world);
    cite(r, &at(&branch, "cache"));
    plan_review(r);
    let review = records(r, "review").pop().expect("a plan review");
    assert_eq!(
        review["brief_read"]["pins"],
        serde_json::json!([at(&branch, "cache")]),
        "{review}"
    );
    cite_with(r, &waiver_of(&branch), &at(&branch, "cache"));
    let answer = approved(r);
    assert_eq!(
        answer["data"]["referenceWaivers"],
        listed(&branch),
        "{answer}"
    );
    assert_eq!(approved_record(r)["reference_waivers"], listed(&branch));
}

#[test]
fn authoring_design_pin_11_a_citation_with_no_commit_is_told_to_add_one() {
    let world = World::new(PINNED);
    let r = world.work();
    cite(r, "docs/design/x.md#layer");
    let hint = blocked(r);
    assert!(
        hint.contains("`docs/design/x.md#layer` names no commit") && hint.contains("`origin/main`"),
        "{hint}"
    );
    cite(r, offered(&hint).expect("the tip citation"));
    passes(r);
    // The tip does not hold the anchor: nothing to offer.
    cite(r, "docs/design/x.md#nowhere");
    let hint = blocked(r);
    assert_eq!(offered(&hint), None, "{hint}");
}

#[test]
fn authoring_design_pin_12_a_commit_the_clone_does_not_yet_see_merged_passes_after_a_refresh() {
    let world = World::new(PINNED);
    let r = world.work();
    let mate = world.clone("mate", &[]);
    git(&mate, &["checkout", "-q", "-b", "topic"]);
    let cache = design_commit(&mate, "Cache");
    git(&mate, &["push", "-q", "origin", "topic"]);
    git(r, &["fetch", "-q", "origin"]);
    git(&mate, &["checkout", "-q", "main"]);
    git(&mate, &["merge", "-q", "--no-ff", "topic", "-m", "merge"]);
    git(&mate, &["push", "-q", "origin", "main"]);
    cite(r, &at(&cache, "cache"));
    let hint = blocked(r);
    assert!(hint.contains("is not on `origin/main`"), "{hint}");
    // #398 point 5: the first command named is the fetch, not the merge of a design that is merged.
    let first = quoted(&hint).find(|command| command.starts_with("git "));
    assert_eq!(first, Some("git fetch origin"), "{hint}");
    follow(r, &hint, &world.origin());
    passes(r);
}

#[test]
fn authoring_design_pin_13_a_commit_not_found_is_told_to_refresh_and_merge_unmerged_design_first() {
    let world = World::new(PINNED);
    let r = world.work();
    let mate = world.clone("mate", &[]);
    git(&mate, &["checkout", "-q", "-b", "topic"]);
    let cache = design_commit(&mate, "Cache");
    git(&mate, &["push", "-q", "origin", "topic"]);
    cite(r, &at(&cache, "cache"));
    let hint = blocked(r);
    assert!(
        hint.contains("is not found") && hint.contains("merge it first"),
        "{hint}"
    );
    follow(r, &hint, &world.origin());
    let hint = blocked(r);
    assert!(
        hint.contains("is not on `origin/main`") && hint.contains("merge the design"),
        "{hint}"
    );
    git(&mate, &["checkout", "-q", "main"]);
    git(&mate, &["merge", "-q", "--no-ff", "topic", "-m", "merge"]);
    git(&mate, &["push", "-q", "origin", "main"]);
    follow(r, &hint, &world.origin());
    passes(r);
}

#[test]
fn authoring_design_pin_14_a_file_or_anchor_absent_at_the_commit_is_told_to_cite_one_that_holds_it()
{
    let world = World::new(PINNED);
    let r = world.work();
    let before_file = short(r, "HEAD~1");
    cite(r, &at(&before_file, "layer"));
    let hint = blocked(r);
    assert!(
        hint.contains("is not a file at") && hint.contains("cite a commit that holds it"),
        "{hint}"
    );
    cite(r, offered(&hint).expect("the tip citation"));
    passes(r);

    let before_anchor = short(r, "HEAD");
    let mate = world.clone("mate", &[]);
    let cache = design_commit(&mate, "Cache");
    git(&mate, &["push", "-q", "origin", "main"]);
    git(r, &["fetch", "-q", "origin"]);
    cite(r, &at(&before_anchor, "cache"));
    let hint = blocked(r);
    assert!(hint.contains("the anchor `#cache` is not in"), "{hint}");
    assert_eq!(offered(&hint), Some(at(&cache, "cache").as_str()), "{hint}");
    cite(r, offered(&hint).expect("offered"));
    passes(r);
}

#[test]
fn authoring_design_pin_15_a_short_commit_matching_several_is_told_to_write_more() {
    // Two commits of one tree whose ids both start `8c07e45`: the messages were searched for.
    const SHARED: &str = "8c07e45";
    let world = World::new(PINNED);
    let r = world.work();
    let mate = world.clone("mate", &[]);
    let commit = |dir: &Path, message: u32| {
        let blob = git_fed(dir, &["hash-object", "-w", "--stdin"], "## Layer\n");
        let design = git_fed(dir, &["mktree"], &format!("100644 blob {blob}\tx.md\n"));
        let docs = git_fed(dir, &["mktree"], &format!("040000 tree {design}\tdesign\n"));
        let root = git_fed(dir, &["mktree"], &format!("040000 tree {docs}\tdocs\n"));
        let body = format!(
            "tree {root}\nauthor t <t@example.com> 0 +0000\ncommitter t <t@example.com> 0 +0000\n\n{message}\n"
        );
        git_fed(
            dir,
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            &body,
        )
    };
    let merged = commit(&mate, 9952);
    git(
        &mate,
        &[
            "merge",
            "-q",
            "-s",
            "ours",
            "--allow-unrelated-histories",
            &merged,
            "-m",
            "merge",
        ],
    );
    git(&mate, &["push", "-q", "origin", "main"]);
    git(r, &["fetch", "-q", "origin"]);
    let other = commit(r, 19182);
    assert!(
        merged.starts_with(SHARED) && other.starts_with(SHARED),
        "{merged} {other}"
    );
    cite(r, &at(SHARED, "layer"));
    let hint = blocked(r);
    assert!(
        hint.contains("matches several commits") && hint.contains("write more characters"),
        "{hint}"
    );
    cite(r, &at(&merged[..12], "layer"));
    passes(r);
}

#[test]
fn authoring_design_pin_16_a_shallow_clone_is_told_to_refresh_and_contacts_no_server() {
    let world = World::new(PINNED);
    let mate = world.clone("mate", &[]);
    let cache = design_commit(&mate, "Cache");
    let tip = design_commit(&mate, "Later");
    git(&mate, &["push", "-q", "origin", "main"]);
    let shallow = world.clone("shallow", &["--depth", "1"]);
    cite(&shallow, &at(&tip, "cache"));
    passes(&shallow);
    cite(&shallow, &at(&cache, "cache"));
    let mark = watch_origin(&shallow);
    let hint = blocked(&shallow);
    assert!(
        hint.contains("this shallow clone cannot show")
            && hint.contains("`git fetch origin --unshallow`"),
        "{hint}"
    );
    assert!(!mark.exists(), "the check contacted origin");
    follow(&shallow, &hint, &world.origin());
    assert!(mark.exists(), "the watch sees a contact");
    passes(&shallow);
}

#[test]
fn authoring_design_pin_17_a_clone_with_no_recorded_default_branch_is_told_to_refresh() {
    let world = World::new(PINNED);
    git(world.work(), &["push", "-q", "origin", "main:topic"]);
    let mate = world.clone("mate", &[]);
    let cache = design_commit(&mate, "Cache");
    git(&mate, &["push", "-q", "origin", "main"]);
    let single = world.clone("single", &["--single-branch", "--branch", "topic"]);
    cite(&single, &at(&cache, "cache"));
    let mark = watch_origin(&single);
    let hint = blocked(&single);
    assert!(hint.contains("records no default branch"), "{hint}");
    assert!(!mark.exists(), "the check contacted origin");
    follow(&single, &hint, &world.origin());
    passes(&single);
}

#[test]
fn authoring_design_pin_18_a_clone_with_no_origin_is_told_to_add_it() {
    let world = World::new(PINNED);
    let r = world.work();
    git(r, &["remote", "remove", "origin"]);
    cite(r, &at(&short(r, "HEAD"), "layer"));
    let hint = blocked(r);
    assert!(
        hint.contains("no `origin` remote") && hint.contains("remove `pin`"),
        "{hint}"
    );
    follow(r, &hint, &world.origin());
    passes(r);
}

#[test]
fn authoring_design_pin_19_a_filtered_clone_is_told_how_to_fetch_the_version_and_does_not_fetch_it()
{
    let world = World::new(PINNED);
    let mate = world.clone("mate", &[]);
    let cache = design_commit(&mate, "Cache");
    design_commit(&mate, "Later");
    git(&mate, &["push", "-q", "origin", "main"]);
    let filtered = world.clone("filtered", &["--filter=blob:none"]);
    cite(&filtered, &at(&cache, "cache"));
    let mark = watch_origin(&filtered);
    for _ in 0..2 {
        let hint = blocked(&filtered);
        assert!(
            hint.contains("this filtered clone does not hold that version")
                && hint.contains(&format!("`git cat-file -p '{cache}:docs/design/x.md'`")),
            "{hint}"
        );
        assert!(!mark.exists(), "the check fetched from origin");
    }
    let hint = blocked(&filtered);
    follow(&filtered, &hint, &world.origin());
    assert!(mark.exists(), "the printed command fetches");
    passes(&filtered);
}

#[test]
fn authoring_design_pin_20_a_brief_approved_before_the_pin_stays_clean() {
    let dir = repo(&PINNED.replace("      pin: default-branch\n", ""));
    let r = dir.path();
    cite(r, "docs/design/x.md#layer");
    approved(r);
    // No origin either: nothing has to be asked of the clone.
    set_config(r, PINNED);
    passes(r);
    let body = json_of(&check(r, "add-login"));
    assert_eq!(body["data"]["approved"], true, "{body}");
}

#[test]
fn authoring_design_pin_21_a_swapped_or_removed_pin_keeps_the_approval_and_draws_an_advisory() {
    let world = World::new(PINNED);
    let r = world.work();
    let first = at(&short(r, "HEAD"), "layer");
    let before_file = at(&short(r, "HEAD~1"), "layer");
    let mate = world.clone("mate", &[]);
    let second = at(&design_commit(&mate, "Cache"), "cache");
    git(&mate, &["push", "-q", "origin", "main"]);
    git(r, &["fetch", "-q", "origin"]);
    cite(r, &first);
    approved(r);
    let approval = std::fs::read_to_string(r.join(".canon/changes/add-login/brief.md"))
        .expect("brief")
        .lines()
        .find(|l| l.starts_with("Approved:"))
        .expect("approval line")
        .to_string();
    // The brief as approved but for its citation, frontmatter aside: both are outside the contract.
    let now = |front: &str, citation: &str| {
        cite_with(r, front, citation);
        let path = r.join(".canon/changes/add-login/brief.md");
        let text = std::fs::read_to_string(&path).expect("brief");
        std::fs::write(&path, format!("{text}\n{approval}\n")).expect("brief");
    };
    let advisory = |rule: &'static str| (rule, "warn");
    let still_approved = || {
        let out = check(r, "add-login");
        assert_eq!(blockers(&out), 0);
        assert_eq!(json_of(&out)["data"]["approved"], true);
    };

    now("", &second);
    let found = design_findings(r);
    assert_eq!(rules(&found), [advisory("brief.pins-changed")]);
    assert!(
        found[0].2.contains(&format!("added `{second}`"))
            && found[0].2.contains(&format!("removed `{first}`")),
        "{}",
        found[0].2
    );
    still_approved();
    let status = run(r, &["status", "--json"]);
    assert!(
        String::from_utf8_lossy(&status.stdout)
            .contains("\"findings\":{\"blockers\":0,\"advisories\":1}"),
        "{}",
        String::from_utf8_lossy(&status.stdout)
    );
    // No waiver hides it.
    let waived = "---\nwaive:\n  - rule: brief.pins-changed\n    section: brief\n    reason: known\n  - rule: brief.design-ref\n    section: brief\n    reason: known\n---\n";
    now(waived, &second);
    assert_eq!(rules(&design_findings(r)), [advisory("brief.pins-changed")]);

    // A new pin that fails: its own advisory, and no new approval over it.
    now("", &before_file);
    assert_eq!(
        rules(&design_findings(r)),
        [advisory("brief.design-ref"), advisory("brief.pins-changed")]
    );
    still_approved();
    let count = records(r, "change_state").len();
    let error = refusal(&approve(r, "add-login"));
    assert_eq!(error["code"], "BRIEF_INVALID", "{error}");
    assert_eq!(records(r, "change_state").len(), count);

    // Design the default branch lacks, its commit taken off: the advisory says only that the pins differ, and no new
    // approval is recorded over it.
    let design = std::fs::read_to_string(r.join("docs/design/x.md")).expect("design file");
    std::fs::write(r.join("docs/design/x.md"), format!("{design}\n## Local\n"))
        .expect("design file");
    now("", "docs/design/x.md#local");
    assert_eq!(rules(&design_findings(r)), [advisory("brief.pins-changed")]);
    let count = records(r, "change_state").len();
    let error = refusal(&approve(r, "add-login"));
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("names no commit"),
        "{error}"
    );
    assert_eq!(records(r, "change_state").len(), count);

    // The commit taken off, and the whole citation taken out.
    for citation in ["docs/design/x.md#layer", "none"] {
        now("", citation);
        let found = design_findings(r);
        assert_eq!(
            rules(&found),
            [advisory("brief.pins-changed")],
            "{citation}"
        );
        assert!(found[0].2.contains(&format!("removed `{first}`")));
        still_approved();
    }

    // Approving again records the new pin.
    now("", &second);
    approved(r);
    passes(r);
    assert_eq!(
        approved_record(r)["brief_read"]["pins"],
        serde_json::json!([second])
    );

    // After a contract edit a bad pin blocks.
    now("", &before_file);
    let path = r.join(".canon/changes/add-login/brief.md");
    let text = std::fs::read_to_string(&path).expect("brief");
    std::fs::write(&path, text.replace("Social sign-in.", "Passkeys.")).expect("brief");
    assert_eq!(json_of(&check(r, "add-login"))["data"]["approved"], false);
    blocked(r);
}

// ── a design path that matches no tracked file (#402) ──

const BRACED: &str = "docs/{prd,design}/*.md";

fn paths(globs: &[&str]) -> String {
    format!("briefs:\n  require_refs:\n    design:\n      paths: {globs:?}\n")
}

/// `(level, hint)` of the design path findings of the brief now.
fn path_findings(repo: &Path) -> Vec<(String, String)> {
    json_of(&check(repo, "add-login"))["data"]["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .filter(|f| f["rule"] == "brief.design-path")
        .map(|f| {
            let text = |key: &str| f[key].as_str().unwrap_or_default().to_string();
            (text("level"), text("hint"))
        })
        .collect()
}

#[test]
fn a_design_path_that_matches_no_tracked_file_is_named_and_blocks_nothing() {
    let dir = repo(&paths(&["docs/design/**/*.md", BRACED]));
    let r = dir.path();
    git(r, &["add", "docs/design/x.md"]);
    write_brief(r, "add-login", &brief_text("", SOURCE, ""));
    // The path that matches the tracked file is not named.
    let found = path_findings(r);
    assert_eq!(found.len(), 1, "{found:?}");
    let (level, hint) = &found[0];
    assert_eq!(level, "warn");
    assert!(
        hint.contains(&format!("`{BRACED}`")) && hint.contains("does not expand braces"),
        "{hint}"
    );
    passes(r);

    // A waiver clears it.
    let waived =
        "---\nwaive:\n  - rule: brief.design-path\n    section: brief\n    reason: planned\n---\n";
    write_brief(r, "add-login", &brief_text(waived, SOURCE, ""));
    assert_eq!(path_findings(r), []);

    // An approved brief that is not edited draws it too.
    write_brief(r, "add-login", &brief_text("", SOURCE, ""));
    let out = approve(r, "add-login");
    assert!(out.status.success(), "{}", json_of(&out));
    let warnings = json_of(&out)["meta"]["warnings"].to_string();
    assert!(
        warnings.contains("BRIEF_DESIGN_PATH_UNMATCHED"),
        "{warnings}"
    );
    assert_eq!(path_findings(r).len(), 1);
}

#[test]
fn the_refusal_of_a_braced_design_path_says_braces_are_not_expanded() {
    let dir = repo(&paths(&[BRACED]));
    let r = dir.path();
    git(r, &["add", "docs/design/x.md"]);
    write_brief(r, "add-login", &brief_text("", SOURCE, ""));
    assert!(blocked(r).contains("does not expand braces"));

    set_config(r, &paths(&["specs/*.md"]));
    let hint = blocked(r);
    assert!(!hint.contains("braces"), "{hint}");
}
