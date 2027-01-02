//! Integration tests for Canon 0.81.0:
//! - `workflows.work_stages.<profile>` & `workflows.require_surface` stage/role/order/intake/receipt gates
//! - `canon works check-dispatch` & `workflowPlan` on `canon works get --json`
//! - `WorkKind::Experiment` & `WorkKind::Proof`
//! - Subagent cross-review unblocking (same actor, distinct non-empty sessions)

#[path = "support/hermetic.rs"]
mod hermetic;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

fn git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(repo)
        .status()
        .expect("spawn git");
    assert!(status.success(), "git {args:?} failed");
}

fn run_json(repo: &Path, args: &[&str]) -> (i32, Value) {
    let mut cmd = hermetic::canon();
    cmd.args(args).arg("--json").current_dir(repo);
    let out = cmd.output().expect("spawn canon");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "expected JSON from `canon {:?}` (exit {code}): {e}\nstdout:\n{stdout}\nstderr:\n{}",
            args,
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, parsed)
}

fn init_temp_repo() -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    let (code, body) = run_json(dir.path(), &["init"]);
    assert_eq!(code, 0, "canon init failed: {body}");
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "init"]);
    dir
}

fn write_staged_repo() -> TempDir {
    let repo = init_temp_repo();
    let canon_yaml = r#"storage:
  mode: local
items:
  sources:
    - {id: design, headings: "docs/*.md"}
workflows:
  root: .canon/workflows
  required: true
  require_surface: true
  work_stages:
    screen:
      require_order: true
      allowed_requesters:
        - "^(product-owner|domain-owner)$"
      stages:
        - id: mockup
          workflow: screen-design@1.0.0
          role: designer
          allowed_actors:
            - "^(design-lead|team/design-.*)$"
          disallow_requester: true
        - id: implement
          allowed_actors:
            - "^(product-owner|team/product-.*)$"
    experiment:
      work_kinds:
        - experiment
      required_fields:
        - question
        - hypothesis
        - metric
        - baseline
        - stop_condition
      require_prior_art_receipt: true
    proof:
      work_kinds:
        - proof
      required_fields:
        - theorem
        - axioms
"#;
    fs::write(repo.path().join("canon.yaml"), canon_yaml).expect("write canon.yaml");
    fs::create_dir_all(repo.path().join(".canon/workflows/screen-design")).expect("mkdir wf");
    fs::write(
        repo.path()
            .join(".canon/workflows/screen-design/1.0.0.yaml"),
        r#"schema: workflow/1
id: screen-design
version: 1.0.0
title: Screen design
roles:
  designer:
    actor: "^(design-lead|team/design-.*)$"
steps:
  - id: mockup
    title: Create mockup
    evidence:
      required: false
      kind: path
    next: []
    role: designer
"#,
    )
    .expect("write workflow");
    fs::create_dir_all(repo.path().join("docs")).expect("mkdir docs");
    fs::write(
        repo.path().join("docs/design.md"),
        "# Design {#design}\n\n## Login {#login}\n\nLogin screen.\n\n## Payment {#payment}\n\nPayment screen.\n\n## Trial {#trial}\n\nTrial.\n",
    )
    .expect("write design doc");
    git(repo.path(), &["add", "-A"]);
    git(
        repo.path(),
        &["commit", "-qm", "configure staged workflows"],
    );
    let (lock_code, lock_body) = run_json(repo.path(), &["workflows", "lock"]);
    assert_eq!(lock_code, 0, "{lock_body}");
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "lock staged workflow"]);
    repo
}

#[test]
fn screen_stage_gate_blocks_missing_surface_stages_wrong_roles_and_self_order() {
    let repo = write_staged_repo();

    // 1. Omitting --work-kind fails with WORKFLOW_REQUIRED (replays old untracked open).
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORKFLOW_REQUIRED", "{body}");

    // 2. Omitting --surface fails with WORK_STAGE_REQUIRED even on --work-kind fix.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_REQUIRED", "{body}");

    // 3. Non-visual fix with --surface none succeeds cleanly.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "none",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["ok"], true, "{body}");

    // 4. Screen work without --stage-owner fails with WORK_STAGE_REQUIRED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_REQUIRED", "{body}");

    // 5. Screen work assigning product-owner to mockup stage fails with WORK_STAGE_ROLE_DENIED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=product-owner",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=docs/design.md",
            "--no-claim",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_ROLE_DENIED", "{body}");
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_ROLE_MISMATCH",
        "{body}"
    );

    // Two owners that do not fit are named in one refusal.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=product-owner",
            "--stage-owner",
            "implement=nobody-here",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=docs/design.md",
            "--no-claim",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    let said = body["error"]["message"].as_str().unwrap();
    for stage in ["`mockup`", "`implement`"] {
        assert!(said.contains(stage), "{stage} in {said}");
    }

    // 6. Screen work without order/requester fails with WORK_STAGE_INPUT_REQUIRED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--no-claim",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED", "{body}");
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_FIELD_MISSING",
        "{body}"
    );

    // 7. House self-ordering (design-lead as requester) fails with WORK_STAGE_ROLE_DENIED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=design-lead",
            "--intake",
            "order=self.md",
            "--actor",
            "design-lead",
            "--session",
            "s-2",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_ROLE_DENIED", "{body}");

    // 8. Product owner opening WITHOUT --no-claim is refused because mockup is stage 0.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=docs/design.md",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_ROLE_DENIED", "{body}");

    // 9. Product owner opening WITH --no-claim succeeds!
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=docs/design.md",
            "--no-claim",
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 0, "{body}");
    let work_id = body["data"]["id"].as_str().expect("work id").to_string();

    // 10. `works get --json` exposes `workflowPlan` with activeStage = mockup.
    let (code, get_body) = run_json(repo.path(), &["works", "get", &work_id]);
    assert_eq!(code, 0, "{get_body}");
    assert_eq!(get_body["data"]["workflowPlan"]["surface"], "screen");
    assert_eq!(get_body["data"]["workflowPlan"]["activeStage"], "mockup");
    assert_eq!(
        get_body["data"]["workflowPlan"]["intake"]["requester"],
        "product-owner"
    );

    // 11. `works check-dispatch` denies product-owner on mockup, allows team/design-alpha.
    let (code, chk_bad) = run_json(
        repo.path(),
        &[
            "works",
            "check-dispatch",
            &work_id,
            "--receiver",
            "product-owner",
        ],
    );
    assert_eq!(code, 0, "{chk_bad}");
    assert_eq!(chk_bad["data"]["allowed"], false, "{chk_bad}");
    assert_eq!(chk_bad["data"]["stage"], "mockup", "{chk_bad}");
    assert_eq!(chk_bad["data"]["assignedOwner"], "design-lead", "{chk_bad}");

    let (code, chk_ok) = run_json(
        repo.path(),
        &[
            "works",
            "check-dispatch",
            &work_id,
            "--receiver",
            "team/design-alpha",
        ],
    );
    assert_eq!(code, 0, "{chk_ok}");
    assert_eq!(chk_ok["data"]["allowed"], true, "{chk_ok}");

    // 12. Product owner cannot claim mockup stage; design session claims it cleanly.
    let (code, claim_bad) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &work_id,
            "--actor",
            "product-owner",
            "--session",
            "s-1",
        ],
    );
    assert_eq!(code, 2, "{claim_bad}");
    assert_eq!(
        claim_bad["error"]["code"], "WORK_STAGE_ROLE_DENIED",
        "{claim_bad}"
    );

    let (code, claim_ok) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &work_id,
            "--actor",
            "team/design-alpha",
            "--session",
            "s-design",
        ],
    );
    assert_eq!(code, 0, "{claim_ok}");

    // 13. Handing mockup stage to product-owner without --stage implement fails; with --stage implement succeeds!
    let brief_path = repo.path().join("hand-brief.md");
    fs::write(
        &brief_path,
        "## Next\nImplement\n\n## Facts\nDone\n\n## Changes\nMockup\n\n## References\ndocs/design.md\n",
    )
    .expect("write hand brief");
    let (code, hand_bad) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "product-owner",
            "--file",
            "hand-brief.md",
            "--actor",
            "team/design-alpha",
            "--session",
            "s-design",
        ],
    );
    assert_eq!(code, 2, "{hand_bad}");
    assert_eq!(
        hand_bad["error"]["code"], "WORK_STAGE_ROLE_DENIED",
        "{hand_bad}"
    );

    let (code, hand_ok) = run_json(
        repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "product-owner",
            "--stage",
            "implement",
            "--file",
            "hand-brief.md",
            "--actor",
            "team/design-alpha",
            "--session",
            "s-design",
        ],
    );
    assert_eq!(code, 0, "{hand_ok}");

    // 14. Active stage is now `implement`, so product-owner can claim it.
    let (code, claim_impl) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &work_id,
            "--actor",
            "product-owner",
            "--session",
            "s-impl",
        ],
    );
    assert_eq!(code, 0, "{claim_impl}");
}

#[test]
fn experiment_and_proof_kinds_enforce_intake_and_prior_art_receipt() {
    let repo = write_staged_repo();
    let receipt_path = repo.path().join("prior-art-check.json");
    fs::write(
        &receipt_path,
        r#"{"schema":"prior-art-check/1","candidates":[],"priorArt":["DOC-1"]}"#,
    )
    .expect("write receipt");

    // 1. Experiment without required intake fields fails with WORK_STAGE_INPUT_REQUIRED.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--actor",
            "researcher",
            "--session",
            "s-exp",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED", "{body}");
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_FIELD_MISSING",
        "{body}"
    );

    // 2. Experiment with intake fields but without --prior-art-receipt fails with WORK_STAGE_RECEIPT_MISSING.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--intake",
            "question=Does B beat A?",
            "--intake",
            "hypothesis=B improves accuracy by 5%",
            "--intake",
            "metric=f1",
            "--intake",
            "baseline=0.70",
            "--intake",
            "stop_condition=n=60",
            "--actor",
            "researcher",
            "--session",
            "s-exp",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_INPUT_REQUIRED", "{body}");
    assert_eq!(
        body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING",
        "{body}"
    );

    // 3. Experiment with valid intake + receipt succeeds and seals sha256 on works get.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#trial",
            "--work-kind",
            "experiment",
            "--surface",
            "none",
            "--deliver",
            "measurement=researcher",
            "--deliver",
            "decision=researcher",
            "--closest",
            "measurement=docs/design.md",
            "--closest",
            "decision=docs/design.md",
            "--intake",
            "question=Does B beat A?",
            "--intake",
            "hypothesis=B improves accuracy by 5%",
            "--intake",
            "metric=f1",
            "--intake",
            "baseline=0.70",
            "--intake",
            "stop_condition=n=60",
            "--prior-art-receipt",
            "prior-art-check.json",
            "--actor",
            "researcher",
            "--session",
            "s-exp",
        ],
    );
    assert_eq!(code, 0, "{body}");
    let exp_id = body["data"]["id"].as_str().expect("exp id");
    let (code, get_body) = run_json(repo.path(), &["works", "get", exp_id]);
    assert_eq!(code, 0, "{get_body}");
    assert_eq!(get_body["data"]["kind"], "experiment", "{get_body}");
    assert!(
        get_body["data"]["workflowPlan"]["priorArtReceipt"]["sha256"]
            .as_str()
            .is_some_and(|s| s.starts_with("sha256:")),
        "{get_body}"
    );

    // 4. Proof work kind enforces theorem + axioms intake fields.
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#payment",
            "--work-kind",
            "proof",
            "--surface",
            "none",
            "--deliver",
            "code=prover",
            "--deliver",
            "review=prover",
            "--closest",
            "code=docs/design.md",
            "--closest",
            "review=docs/design.md",
            "--intake",
            "theorem=safety_invariant",
            "--intake",
            "axioms=propext,Classical.choice,Quot.sound",
            "--actor",
            "prover",
            "--session",
            "s-proof",
        ],
    );
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["kind"], "proof", "{body}");
}

#[test]
fn subagent_distinct_session_same_actor_passes_workflow_verify_and_separate_roles() {
    let repo = init_temp_repo();
    fs::write(
        repo.path().join("canon.yaml"),
        "storage:\n  mode: local\nworkflows:\n  root: .canon/workflows\n",
    )
    .expect("write canon.yaml");
    fs::create_dir_all(repo.path().join(".canon/workflows/demo")).expect("mkdir");
    fs::write(
        repo.path().join(".canon/workflows/demo/1.0.0.yaml"),
        r"schema: workflow/1
id: demo
version: 1.0.0
title: Demo
separate:
  - [maker, checker]
steps:
  - id: build
    title: Build
    evidence:
      required: false
      kind: path
    role: maker
    verify:
      role: checker
      independent: true
    next: []
",
    )
    .expect("write wf");
    let (code, lock_body) = run_json(repo.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "{lock_body}");

    let (code, _) = run_json(
        repo.path(),
        &[
            "subjects", "create", "--id", "sub-1", "--domain", "core", "--title", "Sub 1",
        ],
    );
    assert_eq!(code, 0);
    let (code, _) = run_json(
        repo.path(),
        &[
            "changes",
            "create",
            "--id",
            "chg-1",
            "--subject",
            "sub-1",
            "--title",
            "Chg 1",
            "--actor",
            "owner-agent",
            "--session",
            "ses-parent",
        ],
    );
    assert_eq!(code, 0);

    // Parent session marks step done as `maker`.
    let (code, done_body) = run_json(
        repo.path(),
        &[
            "workflows",
            "done",
            "chg-1",
            "--workflow",
            "demo@1.0.0",
            "--step",
            "build",
            "--workflow-role",
            "maker",
            "--actor",
            "owner-agent",
            "--session",
            "ses-parent",
        ],
    );
    assert_eq!(code, 0, "{done_body}");

    // Same session verifying MUST still fail with WORKFLOW_SELF_VERIFY.
    let (code, self_v) = run_json(
        repo.path(),
        &[
            "workflows",
            "verify",
            "chg-1",
            "--workflow",
            "demo@1.0.0",
            "--step",
            "build",
            "--result",
            "pass",
            "--workflow-role",
            "checker",
            "--actor",
            "owner-agent",
            "--session",
            "ses-parent",
        ],
    );
    assert_eq!(code, 2, "{self_v}");
    assert_eq!(
        self_v["error"]["reason"], "WORKFLOW_SELF_VERIFY",
        "{self_v}"
    );

    // Subagent with SAME actor (`owner-agent`) but DISTINCT session (`ses-subagent`) MUST PASS both verify & separate!
    let (code, sub_v) = run_json(
        repo.path(),
        &[
            "workflows",
            "verify",
            "chg-1",
            "--workflow",
            "demo@1.0.0",
            "--step",
            "build",
            "--result",
            "pass",
            "--workflow-role",
            "checker",
            "--actor",
            "owner-agent",
            "--session",
            "ses-subagent",
        ],
    );
    assert_eq!(code, 0, "{sub_v}");
}

#[test]
fn review_hardening_fail_closed_stage_order_requester_and_duplicate_intake() {
    // 1. Fail-closed when workflow+role has no workflows.root and no allowed_actors -> CONFIG_INVALID.
    let fail_closed = init_temp_repo();
    fs::write(
        fail_closed.path().join("canon.yaml"),
        r#"storage:
  mode: local
items:
  sources:
    - id: design
      headings: "docs/*.md"
workflows:
  require_surface: true
  work_stages:
    screen:
      stages:
        - id: mockup
          workflow: missing-wf@1.0.0
          role: designer
"#,
    )
    .expect("write canon.yaml");
    fs::create_dir_all(fail_closed.path().join("docs")).expect("mkdir docs");
    fs::write(
        fail_closed.path().join("docs/design.md"),
        "# Design {#design}\n\n## Login {#login}\n\nLogin.\n",
    )
    .expect("write doc");
    git(fail_closed.path(), &["add", "-A"]);
    git(fail_closed.path(), &["commit", "-qm", "fail-closed cfg"]);

    let (code, body) = run_json(
        fail_closed.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=anyone",
            "--actor",
            "anyone",
            "--session",
            "ses-fc",
        ],
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "CONFIG_INVALID", "{body}");

    // 2. disallow_requester enforced even when require_order is false, and conflicting duplicate --intake refused.
    let req_repo = init_temp_repo();
    fs::write(
        req_repo.path().join("canon.yaml"),
        r#"storage:
  mode: local
items:
  sources:
    - id: design
      headings: "docs/*.md"
workflows:
  require_surface: true
  work_stages:
    screen:
      require_order: false
      stages:
        - id: research
          allowed_actors: ["^design-lead$"]
          disallow_requester: true
        - id: mockup
          allowed_actors: ["^mockup-lead$"]
        - id: implement
          allowed_actors: ["^product-owner$"]
"#,
    )
    .expect("write canon.yaml");
    fs::create_dir_all(req_repo.path().join("docs")).expect("mkdir docs");
    fs::write(
        req_repo.path().join("docs/design.md"),
        "# Design {#design}\n\n## Login {#login}\n\nLogin.\n",
    )
    .expect("write doc");
    git(req_repo.path(), &["add", "-A"]);
    git(req_repo.path(), &["commit", "-qm", "3-stage cfg"]);

    // Conflicting duplicate --intake is refused with INPUT_INVALID.
    let (code, dup) = run_json(
        req_repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "research=design-lead",
            "--stage-owner",
            "mockup=mockup-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=design-lead",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ORD-1",
            "--actor",
            "design-lead",
            "--session",
            "ses-dup",
        ],
    );
    assert_eq!(code, 2, "{dup}");
    assert_eq!(dup["error"]["code"], "INPUT_INVALID", "{dup}");

    // Self-order via --intake requester=<stage-owner> is refused even when require_order: false.
    let (code, self_ord) = run_json(
        req_repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "research=design-lead",
            "--stage-owner",
            "mockup=mockup-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=design-lead",
            "--actor",
            "design-lead",
            "--session",
            "ses-self",
        ],
    );
    assert_eq!(code, 2, "{self_ord}");
    assert_eq!(
        self_ord["error"]["code"], "WORK_STAGE_ROLE_DENIED",
        "{self_ord}"
    );

    // 3. Valid open -> works hand --stage cannot skip from stage 0 (`research`) directly to stage 2 (`implement`).
    let (code, opened) = run_json(
        req_repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "research=design-lead",
            "--stage-owner",
            "mockup=mockup-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ORD-1",
            "--actor",
            "design-lead",
            "--session",
            "ses-open",
        ],
    );
    assert_eq!(code, 0, "{opened}");
    let work_id = opened["data"]["id"].as_str().expect("work id").to_string();

    let brief_file = req_repo.path().join("hand-brief.md");
    fs::write(
        &brief_file,
        "## Next\nContinue with mockup.\n## Facts\nResearch done.\n## Changes\nNone.\n## References\ndesign#login\n",
    )
    .expect("write brief");

    // Skipping `mockup` to hand straight to `implement` MUST be refused.
    let (code, skip_hand) = run_json(
        req_repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "product-owner",
            "--stage",
            "implement",
            "--file",
            brief_file.to_str().expect("path"),
            "--actor",
            "design-lead",
            "--session",
            "ses-open",
        ],
    );
    assert_eq!(code, 2, "{skip_hand}");
    assert_eq!(
        skip_hand["error"]["code"], "WORK_STAGE_ROLE_DENIED",
        "{skip_hand}"
    );

    // Handing to the immediately next stage (`mockup`) MUST succeed.
    let (code, next_hand) = run_json(
        req_repo.path(),
        &[
            "works",
            "hand",
            &work_id,
            "--receiver",
            "mockup-lead",
            "--stage",
            "mockup",
            "--file",
            brief_file.to_str().expect("path"),
            "--actor",
            "design-lead",
            "--session",
            "ses-open",
        ],
    );
    assert_eq!(code, 0, "{next_hand}");
}

#[test]
fn works_open_no_claim_with_brief_allows_non_first_stage_opener_and_preserves_draft() {
    let repo = write_staged_repo();
    let brief_path = repo.path().join("initial-brief.md");
    let brief_body =
        "# Login Screen Brief\n\nPreserve this initial brief for the first stage owner.\n";
    fs::write(&brief_path, brief_body).expect("write initial brief");

    // Without `--no-claim`, `product-owner` (not in `mockup.allowed_actors`) is refused with WORK_STAGE_ROLE_DENIED.
    let (code, denied) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ORD-1",
            "--actor",
            "product-owner",
            "--session",
            "ses-req",
        ],
    );
    assert_eq!(code, 2, "{denied}");
    assert_eq!(
        denied["error"]["code"], "WORK_STAGE_ROLE_DENIED",
        "{denied}"
    );

    // With `--no-claim --brief <PATH>`, `product-owner` succeeds and saves the initial brief draft without claiming.
    let (code, opened) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ORD-1",
            "--no-claim",
            "--brief",
            brief_path.to_str().expect("brief path"),
            "--actor",
            "product-owner",
            "--session",
            "ses-req",
        ],
    );
    assert_eq!(code, 0, "{opened}");
    let work_id = opened["data"]["id"].as_str().expect("work id").to_string();

    // `works get` shows the work is open/unclaimed and exposes the saved initial brief.
    let (code, got) = run_json(repo.path(), &["works", "get", &work_id]);
    assert_eq!(code, 0, "{got}");
    assert_eq!(got["data"]["state"], "open", "{got}");
    assert!(
        got["data"]["owner"].is_null(),
        "work opened with --no-claim must be unclaimed: {got}"
    );
    let saved_body = got["data"]["draft"]["text"].as_str().unwrap_or_default();
    assert!(
        saved_body.contains("Preserve this initial brief"),
        "initial brief must be persisted and visible on works get: {got}"
    );
    assert!(
        got["data"]["holder"].is_null(),
        "work opened with --no-claim must have no holder: {got}"
    );

    // First stage owner (`design-lead`) can claim the work and still see the initial brief.
    let (code, claimed) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &work_id,
            "--actor",
            "design-lead",
            "--session",
            "ses-des",
        ],
    );
    assert_eq!(code, 0, "{claimed}");
}

#[test]
fn works_get_warns_instead_of_failing_when_stage_workflow_config_is_invalid() {
    let repo = write_staged_repo();
    let (code, opened) = run_json(
        repo.path(),
        &[
            "works",
            "open",
            "design#login",
            "--work-kind",
            "fix",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=design-lead",
            "--stage-owner",
            "implement=product-owner",
            "--intake",
            "requester=product-owner",
            "--intake",
            "order=ORD-1",
            "--actor",
            "design-lead",
            "--session",
            "ses-des",
        ],
    );
    assert_eq!(code, 0, "{opened}");
    let work_id = opened["data"]["id"].as_str().expect("work id").to_string();

    // Break `canon.yaml` stage workflow reference after opening (mirrors reading a work whose repo has a different/newer workflow).
    fs::write(
        repo.path().join("canon.yaml"),
        r#"storage:
  mode: local
items:
  sources:
    - id: design
      headings: "docs/*.md"
workflows:
  require_surface: true
  work_stages:
    screen:
      stages:
        - id: mockup
          workflow: missing-wf@1.0.0
          role: designer
"#,
    )
    .expect("rewrite canon.yaml");

    // `works get` must still succeed (exit 0) and emit a `CONFIG_INVALID` warning instead of failing hard.
    let (code, got) = run_json(repo.path(), &["works", "get", &work_id]);
    assert_eq!(code, 0, "{got}");
    assert_eq!(got["data"]["id"], work_id, "{got}");
    let warnings = got["meta"]["warnings"]
        .as_array()
        .expect("warnings array on works get");
    assert!(
        warnings.iter().any(|w| w["code"] == "CONFIG_INVALID"),
        "expected CONFIG_INVALID warning: {got}"
    );
}

/// `mockup` → `approval` → `build`: `alice` and `delegate` may hold the approval, each with a receipt of their own, and
/// the work is about the change `login`, whose workflow leads to `build` from `design` and from `api`.
fn write_approval_repo() -> TempDir {
    let repo = init_temp_repo();
    let write = |path: &str, text: &str| {
        let path = repo.path().join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write fixture");
    };
    for name in ["final", "provisional", "build"] {
        write(
            &format!(".canon/schemas/{name}.schema.json"),
            &format!(
                r#"{{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","required":["{name}"]}}"#
            ),
        );
        write(&format!("{name}.json"), &format!(r#"{{"{name}":true}}"#));
    }
    write(
        "canon.yaml",
        r#"storage:
  mode: local
items:
  sources:
    - {id: changes, headings: "docs/*.md"}
workflows:
  root: .canon/workflows
  work_stages:
    screen:
      stages:
        - id: mockup
          allowed_actors: ["agent:designer"]
        - id: approval
          allowed_actors: ["person:alice", "agent:delegate"]
          require_receipt_schema_by_actor:
            - actor: "person:alice"
              schema: .canon/schemas/final.schema.json
            - actor: "agent:delegate"
              schema: .canon/schemas/provisional.schema.json
        - id: build
          allowed_actors: ["agent:builder"]
          require_receipt_schema: .canon/schemas/build.schema.json
"#,
    );
    let mut steps = String::new();
    for (id, requires, next) in [
        ("design", "", "api, build, copy"),
        ("api", "design", "build"),
        ("build", "design", "review"),
        ("review", "build", "build, release"),
        ("release", "review", ""),
        // listed after `build`, and leads to it
        ("copy", "design", "build"),
    ] {
        steps.push_str(&format!(
            "  - {{id: {id}, title: {id}, evidence: {{required: false, kind: path}}, requires: [{requires}], next: [{next}]}}\n"
        ));
    }
    write(
        ".canon/workflows/feature/1.0.0.yaml",
        &format!(
            "schema: workflow/1\nid: feature\nversion: 1.0.0\ntitle: Feature\nsteps:\n{steps}"
        ),
    );
    write(".canon/changes/login/brief.md", "# Login\n");
    write(
        "docs/changes.md",
        "# Changes\n\n## Login {#login}\n\nLogin.\n\n## Signup {#signup}\n\nSignup.\n",
    );
    write(
        "handover.md",
        "## Done\nAll.\n\n## Next\nGo on.\n\n## Facts\nNone.\n\n## Changes\nNone.\n\n## References\nNone.\n",
    );
    let (code, body) = run_json(repo.path(), &["workflows", "lock"]);
    assert_eq!(code, 0, "{body}");
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "configure approval stages"]);
    repo
}

fn record_step(repo: &Path, step: &str) -> Value {
    let (code, body) = run_json(
        repo,
        &[
            "workflows",
            "done",
            "login",
            "--workflow",
            "feature@1.0.0",
            "--step",
            step,
            "--actor",
            "agent:builder",
            "--session",
            "ses-step",
        ],
    );
    assert_eq!(code, 0, "{body}");
    body
}

fn open_approval_work(repo: &Path, item: &str) -> String {
    let (code, body) = run_json(
        repo,
        &[
            "works",
            "open",
            item,
            "--work-kind",
            "build",
            "--surface",
            "screen",
            "--stage-owner",
            "mockup=agent:designer",
            "--stage-owner",
            "approval=person:alice",
            "--stage-owner",
            "build=agent:builder",
            "--deliver",
            "code=agent:builder",
            "--deliver",
            "text=none",
            "--deliver",
            "tests=none",
            "--deliver",
            "measurement=none",
            "--deliver",
            "review=none",
            "--deliver",
            "release=none",
            "--closest",
            "code=docs/changes.md",
            "--actor",
            "agent:designer",
            "--session",
            "ses-agent:designer",
        ],
    );
    assert_eq!(code, 0, "{body}");
    body["data"]["id"].as_str().expect("work id").to_string()
}

fn hand_stage(
    repo: &Path,
    work: &str,
    actor: &str,
    receiver: &str,
    stage: &str,
    receipt: &str,
) -> (i32, Value) {
    let session = format!("ses-{actor}");
    run_json(
        repo,
        &[
            "works",
            "hand",
            work,
            "--receiver",
            receiver,
            "--stage",
            stage,
            "--receipt",
            receipt,
            "--file",
            "handover.md",
            "--actor",
            actor,
            "--session",
            &session,
        ],
    )
}

fn warning_of<'a>(body: &'a Value, code: &str) -> Option<&'a str> {
    body["meta"]["warnings"]
        .as_array()?
        .iter()
        .find(|warning| warning["code"] == code)?["message"]
        .as_str()
}

#[test]
fn an_entry_lets_its_actor_hold_a_stage_with_a_schema_it_cannot_seal() {
    let repo = write_approval_repo();
    let work = open_approval_work(repo.path(), "changes#login");
    let (code, body) = hand_stage(
        repo.path(),
        &work,
        "agent:designer",
        "person:alice",
        "approval",
        "final.json",
    );
    assert_eq!(code, 0, "{body}");

    let claim = [
        "works",
        "claim",
        &work,
        "--actor",
        "agent:delegate",
        "--session",
        "ses-agent:delegate",
    ];
    let (code, body) = run_json(repo.path(), &claim);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["reason"], "WORK_STAGE_RECEIPT_MISSING");

    let config = repo.path().join("canon.yaml");
    let plain = fs::read_to_string(&config).expect("read canon.yaml");
    let own = "schema: .canon/schemas/provisional.schema.json\n";
    let holding = |schema: &str| {
        plain.replace(
            own,
            &format!("{own}              hold_schemas: [{schema}]\n"),
        )
    };

    // a schema that is not there is reported where it is named
    fs::write(&config, holding(".canon/schemas/missing.schema.json")).expect("write canon.yaml");
    let (code, body) = run_json(repo.path(), &["workflows", "check"]);
    assert_ne!(code, 0, "{body}");
    assert!(
        body.to_string()
            .contains("require_receipt_schema_by_actor/1/hold_schemas/0"),
        "{body}"
    );

    fs::write(&config, holding(".canon/schemas/final.schema.json")).expect("write canon.yaml");
    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "check-dispatch",
            &work,
            "--receiver",
            "agent:delegate",
        ],
    );
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["allowed"], true, "{body}");
    assert_eq!(
        body["data"]["requiredReceiptSchema"],
        ".canon/schemas/provisional.schema.json | .canon/schemas/final.schema.json"
    );
    let (code, body) = run_json(repo.path(), &claim);
    assert_eq!(code, 0, "{body}");

    // holding with it is not sealing it
    let (code, body) = hand_stage(
        repo.path(),
        &work,
        "agent:delegate",
        "agent:delegate",
        "approval",
        "final.json",
    );
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["error"]["code"], "WORK_STAGE_RECEIPT_INVALID");

    let (code, body) = hand_stage(
        repo.path(),
        &work,
        "agent:delegate",
        "agent:builder",
        "build",
        "build.json",
    );
    assert_eq!(code, 0, "{body}");
}

#[test]
fn a_hand_over_and_a_done_say_early_what_build_and_the_next_stage_still_need() {
    let repo = write_approval_repo();
    record_step(repo.path(), "design");
    let work = open_approval_work(repo.path(), "changes#login");
    let (code, body) = hand_stage(
        repo.path(),
        &work,
        "agent:designer",
        "person:alice",
        "approval",
        "final.json",
    );
    assert_eq!(code, 0, "{body}");
    let next = warning_of(&body, "WORK_NEXT_STAGE_RECEIPT").expect("next stage warning");
    assert!(
        next.contains("stage `build`") && next.contains(".canon/schemas/build.schema.json"),
        "{next}"
    );
    assert_eq!(warning_of(&body, "WORKFLOW_BUILD_EARLY"), None, "{body}");

    let (code, body) = run_json(
        repo.path(),
        &[
            "works",
            "claim",
            &work,
            "--actor",
            "person:alice",
            "--session",
            "ses-person:alice",
        ],
    );
    assert_eq!(code, 0, "{body}");
    let (code, body) = hand_stage(
        repo.path(),
        &work,
        "person:alice",
        "agent:builder",
        "build",
        "build.json",
    );
    assert_eq!(code, 0, "{body}");
    let early = warning_of(&body, "WORKFLOW_BUILD_EARLY").expect("build warning on hand");
    assert!(early.ends_with("lead to it: `api`, `copy`"), "{early}");
    assert_eq!(warning_of(&body, "WORK_NEXT_STAGE_RECEIPT"), None, "{body}");

    let body = record_step(repo.path(), "build");
    let early = warning_of(&body, "WORKFLOW_BUILD_EARLY").expect("build warning on done");
    assert!(early.ends_with("lead to it: `api`, `copy`"), "{early}");

    // with both done nothing is said: `review`, which points back to `build`, requires it
    record_step(repo.path(), "api");
    record_step(repo.path(), "copy");
    let body = record_step(repo.path(), "build");
    assert_eq!(warning_of(&body, "WORKFLOW_BUILD_EARLY"), None, "{body}");

    // a next stage whose schema the work has sealed already is not named
    let config = repo.path().join("canon.yaml");
    let text = fs::read_to_string(&config).expect("read canon.yaml");
    let sealed = text.replace("schemas/build.schema.json", "schemas/final.schema.json");
    fs::write(&config, sealed).expect("write canon.yaml");
    let other = open_approval_work(repo.path(), "changes#signup");
    let (code, body) = hand_stage(
        repo.path(),
        &other,
        "agent:designer",
        "person:alice",
        "approval",
        "final.json",
    );
    assert_eq!(code, 0, "{body}");
    assert_eq!(warning_of(&body, "WORK_NEXT_STAGE_RECEIPT"), None, "{body}");
}
