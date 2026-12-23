//! `canon-server` against a local Forgejo 17 (F1 and F5 of `canon-0-51-remote-mode`): `prepare` run twice, `check`, the rules
//! of `tokens.create` for both callers, the narrowed token, the sweep, and the server's errors. These tests run Forgejo, so
//! they are `#[ignore]`d in the default run; CI's `remote` step runs them with `--ignored` (see `.github/workflows/test.yml`).

#[path = "support/remote_env.rs"]
mod remote_env;

use std::path::Path;
use std::process::Command;

use remote_env::{
    claims, jwt_entry, Issuer, Job, Remote, SigningKey, ADMIN, ALICE, BOB, CI_ACCOUNT, ISSUER,
    LAND_ACCOUNT, OTHER_OWNER, OWNER,
};
use serde_json::{json, Value};

const SERVER: &str = env!("CARGO_BIN_EXE_canon-server");

fn start() -> Remote {
    Remote::start(Path::new(SERVER))
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("run git")
}

/// Push one new commit on `branch` of `owner/name` as `user` with `token`: git's exit status and stderr.
fn push(
    remote: &Remote,
    owner: &str,
    name: &str,
    user: &str,
    token: &str,
    branch: &str,
) -> (bool, String) {
    let work = tempfile::tempdir().expect("a work tree");
    let dir = work.path();
    assert!(git(dir, &["init", "-q", "-b", branch]).status.success());
    std::fs::write(
        dir.join("note.txt"),
        format!("{branch} {}", remote_env::free_port()),
    )
    .expect("write");
    for args in [
        &["add", "note.txt"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.test",
            "commit",
            "-q",
            "-m",
            "a note",
        ][..],
    ] {
        assert!(git(dir, args).status.success());
    }
    let url = remote.git_url(owner, name, user, token);
    // a fetch first: the push then adds the note on top of what the branch holds
    let _ = git(dir, &["fetch", "-q", &url, branch]);
    let base = git(dir, &["rev-parse", "FETCH_HEAD"]);
    if base.status.success() {
        let fetched = String::from_utf8_lossy(&base.stdout).trim().to_string();
        // the index of the branch and the note, not the note alone: the layout file stays
        for args in [
            &["reset", "-q", "--soft", &fetched][..],
            &["read-tree", &fetched],
            &["add", "note.txt"],
        ] {
            assert!(git(dir, args).status.success());
        }
        assert!(git(
            dir,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.test",
                "commit",
                "-q",
                "-m",
                "a note"
            ]
        )
        .status
        .success());
    }
    let out = git(
        dir,
        &["push", "-q", &url, &format!("HEAD:refs/heads/{branch}")],
    );
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn token_create(remote: &Remote, headers: &[(&str, &str)], body: &Value) -> (u16, Value) {
    remote.call("POST", "/tokens", headers, Some(body))
}

fn code(answer: &Value) -> (&str, Option<&str>) {
    (
        answer["error"]["code"].as_str().unwrap_or_default(),
        answer["error"]["reason"].as_str(),
    )
}

fn ci_job(repository: &str, git_ref: &str, event: &str) -> Job {
    Job {
        repository: repository.to_string(),
        git_ref: git_ref.to_string(),
        event_name: event.to_string(),
        expires_in: 300,
        audience: None,
    }
}

/// The names of a Forgejo list (users, organizations, teams, tokens) as the instance admin reads it.
fn names(remote: &Remote, path: &str, field: &str) -> Vec<String> {
    let (status, body) = remote.admin("GET", path, None);
    assert_eq!(status, 200, "{path}: {body}");
    let mut names: Vec<String> = body
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item[field].as_str().map(str::to_string))
        .collect();
    names.sort();
    names
}

/// remote.any-worktree.19 (F5): under the catch-all rule a records branch nobody made yet is made and appended to by a
/// writer, and a forced push and a deletion are refused to a writer, to an owner of the organization and to the site
/// administrator. To delete a leftover branch an administrator lifts the rule; the bootstrap run again restores it.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_19_a_new_records_branch_takes_appends_and_refuses_a_forced_push_and_a_deletion(
) {
    let remote = start();
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    let request = json!({"repository": "acme:widget", "defaultBranch": "main"});
    let (status, answer) = token_create(&remote, &[("Forgejo-Token", &alice)], &request);
    assert_eq!(status, 201, "{answer}");
    let (status, _) = remote.admin(
        "PUT",
        &format!("/repos/{OWNER}/widget/collaborators/{BOB}"),
        Some(&json!({"permission": "write"})),
    );
    assert_eq!(status, 204, "bob writes the records");
    let bob = remote.user_token(BOB, &["write:repository"]);
    for branch in ["feature", "feat/deep/er"] {
        let made = push(&remote, OWNER, "widget", BOB, &bob, branch);
        assert!(made.0, "a new branch {branch}: {}", made.1);
        let appended = push(&remote, OWNER, "widget", BOB, &bob, branch);
        assert!(appended.0, "an append to {branch}: {}", appended.1);
    }
    let admin = std::fs::read_to_string(remote.dir.path().join(format!("{ADMIN}.password")))
        .expect("the admin password");
    let work = tempfile::tempdir().expect("a work tree");
    let dir = work.path();
    assert!(git(dir, &["init", "-q", "-b", "main"]).status.success());
    assert!(git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.test",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "another history",
        ]
    )
    .status
    .success());
    let tip = |branch: &str| remote.tip(OWNER, "widget", branch).map(|(sha, _)| sha);
    let before = (tip("feature"), tip("feat/deep/er"));
    for (user, secret) in [
        (BOB, bob.as_str()),
        (ALICE, alice.as_str()),
        (ADMIN, admin.trim()),
    ] {
        let url = remote.git_url(OWNER, "widget", user, secret);
        for branch in ["feature", "feat/deep/er"] {
            for refspec in [
                format!("+HEAD:refs/heads/{branch}"),
                format!(":refs/heads/{branch}"),
            ] {
                let out = git(dir, &["push", "-q", &url, &refspec]);
                let said = String::from_utf8_lossy(&out.stderr).to_string();
                assert!(!out.status.success(), "{user} pushes {refspec}: {said}");
                assert!(said.contains("protected from"), "{user} {refspec}: {said}");
            }
        }
    }
    assert_eq!((tip("feature"), tip("feat/deep/er")), before);

    let rules = format!("/repos/{OWNER}/widget/branch_protections");
    let (status, _) = remote.admin("DELETE", &format!("{rules}/%2A%2A"), None);
    assert_eq!(status, 204, "the administrator lifts the rule");
    let held = |key: &str| {
        let (status, answer) = remote.call(
            "GET",
            "/repositories/acme:widget",
            &[("Forgejo-Token", &alice)],
            None,
        );
        assert_eq!(status, 200, "{answer}");
        answer["data"]["protections"][key].clone()
    };
    assert_eq!(
        (held("records"), held("default")),
        (json!(false), json!(true))
    );
    let url = remote.git_url(OWNER, "widget", ADMIN, admin.trim());
    let deleted = git(dir, &["push", "-q", &url, ":refs/heads/feature"]);
    assert!(
        deleted.status.success(),
        "{}",
        String::from_utf8_lossy(&deleted.stderr)
    );
    let (status, answer) = token_create(&remote, &[("Forgejo-Token", &alice)], &request);
    assert_eq!(status, 201, "{answer}");
    assert_eq!(
        held("records"),
        json!(true),
        "the bootstrap restores the rule"
    );
}

/// F1: `prepare` run again adds no account, organization, team or token; with the token file gone the server stays up and `prepare` makes the token again, which the running server takes up;
/// `check` passes and names every check.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_01_prepare_twice_changes_nothing_a_lost_token_file_is_made_again_and_check_names_its_checks(
) {
    let remote = start();
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(status, 200, "server.get: {answer}");
    assert_eq!(
        (
            answer["data"]["surface"].as_str(),
            answer["data"]["layout"].clone()
        ),
        (Some("v1"), json!([1])),
        "{answer}"
    );
    let state = |remote: &Remote| {
        (
            names(remote, "/admin/users?limit=50", "login"),
            names(remote, "/admin/orgs?limit=50", "username"),
            names(remote, &format!("/orgs/{OWNER}/teams"), "name"),
            names(remote, &format!("/users/{ADMIN}/tokens"), "name"),
        )
    };
    let before = state(&remote);
    assert!(
        before.0.contains(&CI_ACCOUNT.to_string()) && before.0.contains(&LAND_ACCOUNT.to_string()),
        "{before:?}"
    );
    assert!(before.2.contains(&"writers".to_string()), "{before:?}");
    assert_eq!(
        before
            .3
            .iter()
            .filter(|name| *name == "canon-server")
            .count(),
        1,
        "{before:?}"
    );
    let password_file = remote.dir.path().join(format!("{ADMIN}.password"));
    let prepare = [
        "prepare",
        "--admin-user",
        ADMIN,
        "--admin-password-file",
        password_file.to_str().expect("UTF-8"),
    ];
    let again = remote.server_command(&prepare);
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stdout)
    );
    assert_eq!(state(&remote), before, "a second prepare adds nothing");

    let token_file = remote.dir.path().join("admin-token");
    let old_token = std::fs::read_to_string(&token_file).expect("the token file");
    std::fs::remove_file(&token_file).expect("lose the token file");
    // with no token file (a fresh install before its post-install hook) the server is up, and what needs the admin token
    // (server.get too) is UPSTREAM_UNAVAILABLE until prepare writes it, which the running server then takes up
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    let request = json!({"repository": "acme:widget", "defaultBranch": "main"});
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(
        (status, answer["error"]["code"].as_str()),
        (503, Some("UPSTREAM_UNAVAILABLE")),
        "server.get without the token file: {answer}"
    );
    let (status, answer) = token_create(&remote, &[("Forgejo-Token", &alice)], &request);
    assert_eq!(
        (status, answer["error"]["code"].as_str()),
        (503, Some("UPSTREAM_UNAVAILABLE")),
        "{answer}"
    );
    let remade = remote.server_command(&prepare);
    assert!(
        remade.status.success(),
        "{}",
        String::from_utf8_lossy(&remade.stdout)
    );
    let (status, answer) = token_create(&remote, &[("Forgejo-Token", &alice)], &request);
    assert_eq!(
        status, 201,
        "the new token file is read with no restart: {answer}"
    );
    let new_token = std::fs::read_to_string(&token_file).expect("the token file is written again");
    assert_ne!(new_token.trim(), old_token.trim(), "a new token");
    assert_eq!(state(&remote), before, "the token is made again, not added");

    let check = remote.server_command(&["check"]);
    let report: Value = serde_json::from_slice(&check.stdout).expect("check prints JSON");
    assert!(check.status.success(), "{report}");
    let checks: Vec<&str> = report["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|check| check["name"].as_str())
        .collect();
    assert_eq!(checks, canon_server::check::NAMES, "{report}");
    assert!(
        report["checks"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|check| check["ok"] == true),
        "{report}"
    );
}

/// F1, F5: the two callers of `tokens.create`, the narrowed token and the errors.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_02_tokens_create_gives_each_caller_the_account_its_rules_name_and_refuses_the_rest(
) {
    let remote = start();
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    let bob = remote.user_token(BOB, &["read:user", "write:repository"]);

    // The CI path makes no repository.
    let identity = remote.github.identity(
        &ci_job("acme/widget", "refs/heads/trunk", "push"),
        &remote.server_url,
    );
    let bearer = format!("Bearer {identity}");
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &bearer)],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (404, ("REPOSITORY_NOT_FOUND", None)),
        "{answer}"
    );
    assert!(
        remote.records_repo(OWNER, "widget").is_none(),
        "the CI path made no repository"
    );

    // An organization owner makes it with the default branch asked for, and gets the land account's token.
    let (status, answer) = token_create(
        &remote,
        &[("Forgejo-Token", &alice)],
        &json!({"repository": "acme:widget", "defaultBranch": "trunk"}),
    );
    assert_eq!(status, 201, "{answer}");
    assert_eq!(answer["data"]["account"], LAND_ACCOUNT, "{answer}");
    let repo = remote
        .records_repo(OWNER, "widget")
        .expect("the repository is made");
    assert_eq!(repo["default_branch"], "trunk", "{repo}");
    let (_, layout) = remote
        .tip(OWNER, "widget", "trunk")
        .expect("the layout commit");
    assert!(layout.contains("layout"), "{layout}");

    // A Forgejo user outside the Owners team; an owner's token that cannot read its user.
    let (status, answer) = token_create(
        &remote,
        &[("Forgejo-Token", &bob)],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (403, ("OWNER_DENIED", Some("NOT_ORG_OWNER"))),
        "{answer}"
    );
    let narrow = remote.user_token(ALICE, &["write:repository"]);
    let (status, answer) = token_create(
        &remote,
        &[("Forgejo-Token", &narrow)],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (401, ("AUTHENTICATION_REQUIRED", Some("INVALID"))),
        "{answer}"
    );
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("read:user")),
        "{answer}"
    );
    // a writer's token of `write:repository` alone reads the repository through the server
    let (status, answer) = remote.call(
        "GET",
        "/repositories/acme:widget",
        &[("Forgejo-Token", &narrow)],
        None,
    );
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["data"]["defaultBranch"], "trunk", "{answer}");

    // CI on the default branch's push gets the land account; any other job the CI account.
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &bearer)],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(status, 201, "{answer}");
    assert_eq!(answer["data"]["account"], LAND_ACCOUNT, "{answer}");
    let pull = remote.github.identity(
        &ci_job("acme/widget", "refs/pull/7/merge", "pull_request"),
        &remote.server_url,
    );
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &format!("Bearer {pull}"))],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(status, 201, "{answer}");
    assert_eq!(answer["data"]["account"], CI_ACCOUNT, "{answer}");
    let ci_token = answer["data"]["token"]
        .as_str()
        .expect("a token")
        .to_string();
    let not_default = remote.github.identity(
        &ci_job("acme/widget", "refs/heads/feature", "push"),
        &remote.server_url,
    );
    let (_, answer) = token_create(
        &remote,
        &[("Authorization", &format!("Bearer {not_default}"))],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(answer["data"]["account"], CI_ACCOUNT, "{answer}");

    // The narrowed token writes its repository and no other.
    let (status, _) = token_create(
        &remote,
        &[("Forgejo-Token", &alice)],
        &json!({"repository": "acme:gadget", "defaultBranch": "main"}),
    );
    assert_eq!(status, 201);
    let (pushed, why) = push(&remote, OWNER, "widget", CI_ACCOUNT, &ci_token, "feature");
    assert!(
        pushed,
        "the CI token pushes a branch of its repository: {why}"
    );
    let (pushed, why) = push(&remote, OWNER, "gadget", CI_ACCOUNT, &ci_token, "feature");
    assert!(
        !pushed && why.contains("403"),
        "the CI token is refused by another repository with 403: {why}"
    );
    let (pushed, why) = push(&remote, OWNER, "widget", CI_ACCOUNT, &ci_token, "trunk");
    assert!(
        !pushed,
        "the CI account does not push the protected default branch: {why}"
    );

    // The default branch holds more than the layout commit now: an owner's enable does not write over it.
    let (_, answer) = token_create(
        &remote,
        &[("Authorization", &bearer)],
        &json!({"repository": "acme:widget"}),
    );
    let land_token = answer["data"]["token"]
        .as_str()
        .expect("a land token")
        .to_string();
    let (pushed, why) = push(&remote, OWNER, "widget", LAND_ACCOUNT, &land_token, "trunk");
    assert!(
        pushed,
        "the land account appends to the default branch: {why}"
    );
    let (status, answer) = token_create(
        &remote,
        &[("Forgejo-Token", &alice)],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (409, ("REPOSITORY_CONFLICT", None)),
        "{answer}"
    );

    // An owner the server does not serve; an identity token for another audience; an expired one.
    let (status, answer) = token_create(
        &remote,
        &[("Forgejo-Token", &alice)],
        &json!({"repository": format!("{OTHER_OWNER}:x"), "defaultBranch": "main"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (403, ("OWNER_DENIED", Some("NOT_ALLOWED"))),
        "{answer}"
    );
    assert!(remote.records_repo(OTHER_OWNER, "x").is_none());
    let foreign = remote.github.identity(
        &ci_job("other/x", "refs/heads/main", "push"),
        &remote.server_url,
    );
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &format!("Bearer {foreign}"))],
        &json!({"repository": "other:x"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (403, ("OWNER_DENIED", Some("NOT_ALLOWED"))),
        "{answer}"
    );
    let mut wrong_audience = ci_job("acme/widget", "refs/heads/trunk", "push");
    wrong_audience.audience = Some("https://elsewhere.example".into());
    let token = remote.github.identity(&wrong_audience, &remote.server_url);
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &format!("Bearer {token}"))],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (401, ("AUTHENTICATION_REQUIRED", Some("INVALID"))),
        "{answer}"
    );
    let mut expired = ci_job("acme/widget", "refs/heads/trunk", "push");
    expired.expires_in = -60;
    let token = remote.github.identity(&expired, &remote.server_url);
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &format!("Bearer {token}"))],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (401, ("AUTHENTICATION_REQUIRED", Some("EXPIRED"))),
        "{answer}"
    );

    // Every exchange is a line of the server's log.
    assert!(
        remote
            .exchanges()
            .iter()
            .any(|line| line["account"] == LAND_ACCOUNT && line["result"] == "ok"),
        "{:?}",
        remote.exchanges()
    );
}

/// F1: a token past its expiry is deleted by `sweep`, and git then answers 401.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_03_sweep_deletes_an_expired_token_and_git_then_refuses_it() {
    let remote = start();
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    let (status, _) = token_create(
        &remote,
        &[("Forgejo-Token", &alice)],
        &json!({"repository": "acme:widget", "defaultBranch": "main"}),
    );
    assert_eq!(status, 201);
    let config = canon_server::config::Config::load(&remote.config).expect("the settings");
    let service = canon_server::service::Service::new(config, "test");
    let past = chrono::Utc::now().timestamp() - 3600;
    let issued = service
        .issue(
            CI_ACCOUNT,
            OWNER,
            "widget",
            std::time::Duration::from_secs(60),
            past,
        )
        .expect("a token that expired an hour ago");
    let token = issued["token"].as_str().expect("the value").to_string();
    let (pushed, why) = push(&remote, OWNER, "widget", CI_ACCOUNT, &token, "feature");
    assert!(
        pushed,
        "Forgejo does not know the expiry in the name: the token works until the sweep: {why}"
    );
    let swept = remote.server_command(&["sweep"]);
    let report: Value = serde_json::from_slice(&swept.stdout).expect("sweep prints JSON");
    assert!(
        report["data"]["deleted"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|name| name == &issued["id"]),
        "{report}"
    );
    let before = remote.git_requests(OWNER, "widget").len();
    let (pushed, why) = push(&remote, OWNER, "widget", CI_ACCOUNT, &token, "feature");
    assert!(!pushed, "the swept token pushes nothing: {why}");
    // git's stderr does not carry the status; Forgejo's access log does
    let after = remote.git_requests(OWNER, "widget");
    let answered = &after[before..];
    assert!(
        !answered.is_empty() && answered.iter().all(|line| line.contains("\" 401 ")),
        "git answers 401 after the sweep: {answered:?}"
    );
}

/// F1: with Forgejo down the server answers `UPSTREAM_UNAVAILABLE` (retryable, 503) and makes nothing.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release051_04_a_forgejo_that_is_down_is_upstream_unavailable_and_nothing_is_made() {
    let mut remote = start();
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    remote.stop_forgejo();
    let (status, answer) = token_create(
        &remote,
        &[("Forgejo-Token", &alice)],
        &json!({"repository": "acme:widget", "defaultBranch": "main"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (503, ("UPSTREAM_UNAVAILABLE", None)),
        "{answer}"
    );
    assert_eq!(answer["error"]["retryable"], true, "{answer}");
    let identity = remote.github.identity(
        &ci_job("acme/widget", "refs/heads/main", "push"),
        &remote.server_url,
    );
    let (status, answer) = token_create(
        &remote,
        &[("Authorization", &format!("Bearer {identity}"))],
        &json!({"repository": "acme:widget"}),
    );
    assert_eq!(
        (status, code(&answer)),
        (503, ("UPSTREAM_UNAVAILABLE", None)),
        "{answer}"
    );
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(
        (status, code(&answer)),
        (503, ("UPSTREAM_UNAVAILABLE", None)),
        "{answer}"
    );
    remote.start_forgejo();
    assert!(
        remote.records_repo(OWNER, "widget").is_none(),
        "nothing was made"
    );
    let (status, _) = remote.admin("GET", &format!("/users/{CI_ACCOUNT}"), None);
    assert_eq!(status, 200, "the accounts prepare made are still there");
}

/// atip.release052.09 (0.52 F2, ATIP-0037@4.0): every 401 leaves `Accept-Query` out: no credential (`MISSING`), a CI identity
/// token the server refuses before the route (`INVALID`), and a Forgejo token Forgejo refuses in the handler (`INVALID`). A valid
/// token reaches the route.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn atip_release052_09_no_401_carries_accept_query() {
    let remote = start();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{}/v1/repositories/acme:widget", remote.server_url);
    let answer = |header: Option<(&str, &str)>| {
        let request = agent.get(&url);
        let request = match header {
            Some((name, value)) => request.header(name, value),
            None => request,
        };
        let mut response = request.call().expect("the server answers");
        let accept_query = response.headers().get("Accept-Query").is_some();
        let body: Value =
            serde_json::from_str(&response.body_mut().read_to_string().unwrap_or_default())
                .unwrap_or(Value::Null);
        (
            response.status().as_u16(),
            body["error"]["reason"].as_str().map(str::to_string),
            accept_query,
        )
    };
    assert_eq!(answer(None), (401, Some("MISSING".to_string()), false));
    assert_eq!(
        answer(Some(("Authorization", "Bearer not-a-token"))),
        (401, Some("INVALID".to_string()), false)
    );
    assert_eq!(
        answer(Some((
            "Forgejo-Token",
            "0000000000000000000000000000000000000000"
        ))),
        (401, Some("INVALID".to_string()), false)
    );
    // a valid token reaches the route: the repository is not there
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    assert_eq!(answer(Some(("Forgejo-Token", &alice))).0, 404);
}

/// INC-1634: the chart's Forgejo sets `REQUIRE_SIGNIN_VIEW`, which answers an anonymous `GET /version` with 403; `server.get`
/// (the server's readiness) must still answer, with Forgejo's version, because the server asks with its admin token.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release0522_01_server_get_answers_when_forgejo_requires_sign_in_to_view() {
    let remote = start();
    let (status, anonymous) = remote_env::http(
        "GET",
        &format!("{}/api/v1/version", remote.forgejo_url),
        &[],
        None,
    );
    assert_eq!(
        status, 403,
        "this Forgejo refuses an anonymous /version: {anonymous}"
    );
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(status, 200, "server.get: {answer}");
    assert!(
        answer["data"]["forgejoVersion"]
            .as_str()
            .is_some_and(|version| !version.is_empty()),
        "{answer}"
    );
}

/// The path the chart's readiness probe asks, read from the template (`readinessProbe:` then its `httpGet: {path: …}`).
fn chart_probe_path() -> String {
    let template = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../deploy/chart/canon-remote/templates/deployment.yaml");
    let text = std::fs::read_to_string(&template)
        .unwrap_or_else(|e| panic!("read {}: {e}", template.display()));
    let block = text
        .split_once("readinessProbe:")
        .expect("the chart's deployment has a readinessProbe")
        .1;
    let path = block
        .split_once("path:")
        .expect("the readinessProbe is an httpGet with a path")
        .1;
    path.split([',', '}', '\n'])
        .next()
        .expect("a path")
        .trim()
        .to_string()
}

/// A fresh install before its `prepare` hook: the pod's readiness probe, the path the chart's template names, passes with no
/// credential and no token file, so `helm --wait`, Flux and Argo CD go on to run `prepare`. A probe on a route that needs the token
/// (`/v1/server`, 0.52.1's) would leave the pod unready until a hook that runs only after it is ready.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release0522_02_the_charts_readiness_probe_passes_before_prepare_has_written_the_token() {
    let remote = start();
    std::fs::remove_file(remote.dir.path().join("admin-token")).expect("lose the token file");
    let probe = chart_probe_path();
    let (status, answer) = remote.call(
        "GET",
        probe.strip_prefix("/v1").expect("the probe is a /v1 route"),
        &[],
        None,
    );
    assert_eq!(
        status, 200,
        "the chart's readiness probe {probe} before prepare: {answer}"
    );
}

/// Before `prepare` has written the token, `server.get` is `UPSTREAM_UNAVAILABLE` and names the missing token file and `prepare`; once
/// `prepare` has run it answers, with no restart.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release0522_03_before_prepare_server_get_names_the_missing_token_file() {
    let remote = start();
    std::fs::remove_file(remote.dir.path().join("admin-token")).expect("lose the token file");
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(
        (status, answer["error"]["code"].as_str()),
        (503, Some("UPSTREAM_UNAVAILABLE")),
        "{answer}"
    );
    let message = answer["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("admin token file") && message.contains("prepare"),
        "{answer}"
    );
    let password_file = remote.dir.path().join(format!("{ADMIN}.password"));
    let prepared = remote.server_command(&[
        "prepare",
        "--admin-user",
        ADMIN,
        "--admin-password-file",
        password_file.to_str().expect("UTF-8"),
    ]);
    assert!(
        prepared.status.success(),
        "{}",
        String::from_utf8_lossy(&prepared.stderr)
    );
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(
        status, 200,
        "server.get once prepare has written the token: {answer}"
    );
}

/// The probe does not follow Forgejo: with Forgejo down the probe route still answers 200 (a rollout does not wait on Forgejo, which
/// `GET /v1/server` reports), and `server.get` is `UPSTREAM_UNAVAILABLE`.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_release0522_04_with_forgejo_down_the_probe_passes_and_server_get_is_upstream_unavailable()
{
    let mut remote = start();
    remote.stop_forgejo();
    let probe = chart_probe_path();
    let (status, _) = remote.call(
        "GET",
        probe.strip_prefix("/v1").expect("the probe is a /v1 route"),
        &[],
        None,
    );
    assert_eq!(status, 200, "the probe {probe} with Forgejo down");
    let (status, answer) = remote.call("GET", "/server", &[], None);
    assert_eq!(
        (status, answer["error"]["code"].as_str()),
        (503, Some("UPSTREAM_UNAVAILABLE")),
        "{answer}"
    );
}

// ── `remote.ci-jwt`: the `jwt` entries of `ci` ──

const GITHUB: &str = "{kind: github-actions}";

/// Make the records repository `acme:<name>` as `remote enable` does, with alice's token.
fn enable(remote: &Remote, alice: &str, name: &str) {
    let (status, answer) = token_create(
        remote,
        &[("Forgejo-Token", alice)],
        &json!({"repository": format!("acme:{name}"), "defaultBranch": "main"}),
    );
    assert_eq!(status, 201, "{answer}");
}

/// A server that takes GitHub Actions and [`ISSUER`] (ES256 and RS256), with `acme:widget` enabled.
fn start_jwt(keys: &[&SigningKey]) -> (Remote, Issuer, String) {
    let mut remote = start();
    let issuer = Issuer::start(keys);
    remote.set_ci(&[
        GITHUB.to_string(),
        jwt_entry(ISSUER, &issuer.jwks_url(), "ES256, RS256"),
    ]);
    let alice = remote.user_token(ALICE, &["read:user", "write:repository"]);
    enable(&remote, &alice, "widget");
    (remote, issuer, alice)
}

fn exchange(remote: &Remote, jwt: &str, repository: &str) -> (u16, Value) {
    let bearer = format!("Bearer {jwt}");
    token_create(
        remote,
        &[("Authorization", &bearer)],
        &json!({"repository": repository}),
    )
}

/// The exchanged token of a 201 answer and its account.
fn issued(answer: &(u16, Value)) -> (String, String) {
    assert_eq!(answer.0, 201, "{}", answer.1);
    let text = |name: &str| {
        answer.1["data"][name]
            .as_str()
            .expect("a member of the token")
            .to_string()
    };
    (text("token"), text("account"))
}

/// `claims(OWNER)` with `name` set to `value`, or removed for `None`.
fn changed(name: &str, value: Option<Value>) -> Value {
    let mut claims = claims(OWNER);
    let object = claims.as_object_mut().expect("claims are an object");
    match value {
        Some(value) => object.insert(name.to_string(), value),
        None => object.remove(name),
    };
    claims
}

/// The token names of the two accounts: a refusal adds none.
fn held_tokens(remote: &Remote) -> (Vec<String>, Vec<String>) {
    (
        names(remote, &format!("/users/{CI_ACCOUNT}/tokens"), "name"),
        names(remote, &format!("/users/{LAND_ACCOUNT}/tokens"), "name"),
    )
}

/// F1 step 2 and 3: a good entry passes the check as its seventh result; a bad one stops the server, naming the key.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_03_a_good_entry_passes_the_check_and_a_bad_one_stops_the_server() {
    let mut remote = start();
    let key = SigningKey::es256("es-1");
    let issuer = Issuer::start(&[&key]);
    remote.set_ci(&[
        GITHUB.to_string(),
        jwt_entry(ISSUER, &issuer.jwks_url(), "ES256"),
    ]);
    let check = remote.server_command(&["check"]);
    let report: Value = serde_json::from_slice(&check.stdout).expect("check prints JSON");
    assert!(check.status.success(), "{report}");
    let checks = report["checks"].as_array().expect("checks");
    let found: Vec<&str> = checks
        .iter()
        .filter_map(|check| check["name"].as_str())
        .collect();
    let mut expected = canon_server::check::NAMES.to_vec();
    expected.push(canon_server::check::JWT_ISSUER);
    assert_eq!(found, expected, "{report}");
    assert!(checks.iter().all(|check| check["ok"] == true), "{report}");

    let text = std::fs::read_to_string(&remote.config).expect("the server settings");
    std::fs::write(&remote.config, text.replace("audience: canon-server, ", ""))
        .expect("write the server settings");
    let refused = remote.server_command(&["serve"]);
    assert_eq!(refused.status.code(), Some(2));
    let said = String::from_utf8_lossy(&refused.stdout);
    assert!(said.contains("ci[1].audience"), "{said}");
}

/// F1 step 4: a closed address, a 404 and an empty key set each fail their result and the command, with the cause.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_04_the_check_names_a_closed_address_a_404_and_an_empty_key_set() {
    let mut remote = start();
    let empty = Issuer::start(&[]);
    let closed = format!("http://127.0.0.1:{}/jwks.json", remote_env::free_port());
    let missing = format!("{}/nothing", empty.url);
    let cases = [
        ("closed.example", closed, "refused"),
        ("missing.example", missing, "answered 404"),
        ("empty.example", empty.jwks_url(), "no signing key"),
    ];
    let entries: Vec<String> = cases
        .iter()
        .map(|(issuer, url, _)| jwt_entry(issuer, url, "ES256"))
        .collect();
    remote.set_ci(&entries);
    let check = remote.server_command(&["check"]);
    let report: Value = serde_json::from_slice(&check.stdout).expect("check prints JSON");
    assert_eq!(check.status.code(), Some(1), "{report}");
    let results: Vec<&Value> = report["checks"]
        .as_array()
        .expect("checks")
        .iter()
        .filter(|check| check["name"] == canon_server::check::JWT_ISSUER)
        .collect();
    assert_eq!(results.len(), cases.len(), "{report}");
    for (result, (issuer, url, cause)) in results.iter().zip(&cases) {
        let detail = result["detail"].as_str().expect("a detail");
        assert_eq!(result["ok"], false, "{report}");
        assert!(
            detail.contains(issuer) && detail.contains(url.as_str()) && detail.contains(cause),
            "{issuer}: {detail}"
        );
    }
}

/// F2: ES256 and RS256 tokens each push a records branch of the named repository and of no other; the same JWT reads its
/// organization's repositories.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_05_es256_and_rs256_tokens_each_push_a_branch_of_the_named_repository_only() {
    let (es, rs) = (SigningKey::es256("es-1"), SigningKey::rs256("rs-1"));
    let (remote, _issuer, alice) = start_jwt(&[&es, &rs]);
    enable(&remote, &alice, "gadget");
    for (key, branch) in [(&es, "work-es"), (&rs, "work-rs")] {
        // the organization is compared ignoring case
        let jwt = key.sign(&claims("ACME"));
        let answer = exchange(&remote, &jwt, "acme:widget");
        let (token, account) = issued(&answer);
        assert_eq!(account, CI_ACCOUNT, "{}", answer.1);
        assert_eq!(answer.1["data"]["repository"], "acme:widget");
        assert!(answer.1["data"]["expiresAt"].is_string(), "{}", answer.1);
        let (ok, why) = push(&remote, OWNER, "widget", &account, &token, branch);
        assert!(ok, "{branch}: {why}");
        let (ok, _) = push(&remote, OWNER, "gadget", &account, &token, branch);
        assert!(!ok, "the token of acme:widget pushed to acme:gadget");

        let bearer = format!("Bearer {jwt}");
        for name in ["widget", "gadget"] {
            let (status, answer) = remote.call(
                "GET",
                &format!("/repositories/acme:{name}"),
                &[("Authorization", &bearer)],
                None,
            );
            assert_eq!(status, 200, "{answer}");
        }
    }
}

/// remote.any-worktree.29: a records repository made before 0.62 has no rule for its other branches (`**`): a signed identity
/// token is exchanged for it as before, the token pushes, and `repositories.get` says which rule is missing.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_any_worktree_29_a_records_repository_without_the_new_rule_still_exchanges_tokens() {
    let key = SigningKey::es256("es-1");
    let (remote, _issuer, _) = start_jwt(&[&key]);
    let rule = format!("/repos/{OWNER}/widget/branch_protections/%2A%2A");
    assert_eq!(remote.admin("DELETE", &rule, None).0, 204);
    let jwt = key.sign(&claims(OWNER));
    let bearer = format!("Bearer {jwt}");
    let (status, answer) = remote.call(
        "GET",
        "/repositories/acme:widget",
        &[("Authorization", &bearer)],
        None,
    );
    assert_eq!(status, 200, "{answer}");
    assert_eq!(
        answer["data"]["protections"],
        json!({"default": true, "progress": true, "records": false})
    );
    let (token, account) = issued(&exchange(&remote, &jwt, "acme:widget"));
    let (ok, why) = push(&remote, OWNER, "widget", &account, &token, "work");
    assert!(ok, "{why}");
}

/// F2 step 4: only the land value gets the land account, which appends to the records default branch.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_06_only_the_land_value_appends_to_the_default_branch() {
    let key = SigningKey::es256("es-1");
    let (remote, _issuer, _) = start_jwt(&[&key]);
    for (purpose, expected) in [
        (Some(json!("merge")), LAND_ACCOUNT),
        (Some(json!("work")), CI_ACCOUNT),
        (Some(json!("Merge")), CI_ACCOUNT),
        (Some(json!(["merge"])), CI_ACCOUNT),
        (None, CI_ACCOUNT),
    ] {
        let jwt = key.sign(&changed("purpose", purpose.clone()));
        let (token, account) = issued(&exchange(&remote, &jwt, "acme:widget"));
        assert_eq!(account, expected, "{purpose:?}");
        let (ok, why) = push(&remote, OWNER, "widget", &account, &token, "main");
        assert_eq!(ok, expected == LAND_ACCOUNT, "{purpose:?}: {why}");
    }
}

/// F2 step 8: a key added to the JWKS is accepted at the next exchange and a removed one refused, with no restart.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_08_after_a_key_swap_the_new_key_is_accepted_and_the_old_refused() {
    let (old, new) = (SigningKey::es256("es-1"), SigningKey::es256("es-2"));
    let (remote, issuer, _) = start_jwt(&[&old]);
    issued(&exchange(&remote, &old.sign(&claims(OWNER)), "acme:widget"));
    let (status, _) = exchange(&remote, &new.sign(&claims(OWNER)), "acme:widget");
    assert_eq!(status, 401, "the new key is not served yet");
    issuer.publish(&[&new]);
    issued(&exchange(&remote, &new.sign(&claims(OWNER)), "acme:widget"));
    let (status, answer) = exchange(&remote, &old.sign(&claims(OWNER)), "acme:widget");
    assert_eq!(
        (status, code(&answer)),
        (401, ("AUTHENTICATION_REQUIRED", Some("INVALID"))),
        "{answer}"
    );
}

/// F2 step 7: the log line names issuer, subject, organization, repository, account and result, and no token.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_09_the_log_line_of_an_exchange_names_the_caller_and_holds_no_token() {
    let key = SigningKey::es256("es-1");
    let (remote, _issuer, _) = start_jwt(&[&key]);
    let jwt = key.sign(&claims(OWNER));
    let (token, _) = issued(&exchange(&remote, &jwt, "acme:widget"));
    let line = remote.exchanges().pop().expect("a log line");
    for (name, value) in [
        ("issuer", ISSUER),
        ("subject", "unit-1"),
        ("organization", OWNER),
        ("repository", "acme:widget"),
        ("account", CI_ACCOUNT),
        ("result", "ok"),
    ] {
        assert_eq!(line[name], value, "{line}");
    }
    let log = std::fs::read_to_string(&remote.server_log).expect("the server log");
    let signature = jwt.rsplit('.').next().expect("a signature");
    assert!(!log.contains(&token) && !log.contains(signature), "{log}");
}

/// F3 step 1: each token the server cannot accept answers its code and reason, and Forgejo holds no new token.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_10_every_unacceptable_token_answers_its_code_and_makes_nothing() {
    let (es, rs) = (SigningKey::es256("es-1"), SigningKey::rs256("rs-1"));
    // another pair under the published key id
    let wrong = SigningKey::es256("es-1");
    let (mut remote, issuer, _) = start_jwt(&[&es, &rs]);
    remote.set_ci(&[
        GITHUB.to_string(),
        jwt_entry(ISSUER, &issuer.jwks_url(), "ES256, RS256"),
        jwt_entry("es-only.example", &issuer.jwks_url(), "ES256"),
    ]);
    let before = held_tokens(&remote);
    let now = chrono::Utc::now().timestamp();
    let good = claims(OWNER);
    let header = |alg: &str| json!({"alg": alg, "typ": "JWT", "kid": "es-1"});
    let unsigned = |token: String| {
        let (signed, _) = token.rsplit_once('.').expect("a signature");
        format!("{signed}.")
    };
    let cases = [
        (
            "expired",
            es.sign(&changed("exp", Some(json!(now - 1)))),
            "EXPIRED",
        ),
        (
            "wrong audience",
            es.sign(&changed("aud", Some(json!("someone-else")))),
            "INVALID",
        ),
        (
            "a list without the audience",
            es.sign(&changed("aud", Some(json!(["a", "b"])))),
            "INVALID",
        ),
        (
            "unknown issuer",
            es.sign(&changed("iss", Some(json!("stranger.example")))),
            "INVALID",
        ),
        (
            "alg none",
            unsigned(es.sign_as(&header("none"), &good)),
            "INVALID",
        ),
        (
            "a symmetric alg",
            es.sign_as(&header("HS256"), &good),
            "INVALID",
        ),
        (
            "an alg the entry does not allow",
            rs.sign(&changed("iss", Some(json!("es-only.example")))),
            "INVALID",
        ),
        (
            "an alg that is not the key's",
            es.sign_as(&header("RS256"), &good),
            "INVALID",
        ),
        (
            "no kid",
            es.sign_as(&json!({"alg": "ES256"}), &good),
            "INVALID",
        ),
        (
            "unknown kid",
            es.sign_as(&json!({"alg": "ES256", "kid": "es-9"}), &good),
            "INVALID",
        ),
        (
            "a critical extension",
            es.sign_as(
                &json!({"alg": "ES256", "kid": "es-1", "crit": ["x"], "x": 1}),
                &good,
            ),
            "INVALID",
        ),
        ("wrong key", wrong.sign(&good), "INVALID"),
        (
            "not yet valid",
            es.sign(&changed("nbf", Some(json!(now + 30)))),
            "INVALID",
        ),
        ("no exp", es.sign(&changed("exp", None)), "INVALID"),
        (
            "no organization claim",
            es.sign(&changed("org", None)),
            "INVALID",
        ),
        (
            "an organization that is a number",
            es.sign(&changed("org", Some(json!(7)))),
            "INVALID",
        ),
        (
            "an organization that is no name",
            es.sign(&changed("org", Some(json!("acme/widget")))),
            "INVALID",
        ),
    ];
    for (case, jwt, reason) in cases {
        let (status, answer) = exchange(&remote, &jwt, "acme:widget");
        assert_eq!(
            (status, code(&answer)),
            (401, ("AUTHENTICATION_REQUIRED", Some(reason))),
            "{case}: {answer}"
        );
        let said = answer.to_string();
        let body = jwt.split('.').nth(1).expect("claims");
        assert!(!said.contains(body), "{case}: {said}");
    }
    // a list that holds the audience is accepted
    let listed = es.sign(&changed("aud", Some(json!(["a", "canon-server"]))));
    assert_eq!(held_tokens(&remote), before, "a refusal made a token");
    issued(&exchange(&remote, &listed, "acme:widget"));

    // without GitHub Actions, any other issuer is unknown
    remote.set_ci(&[jwt_entry(ISSUER, &issuer.jwks_url(), "ES256")]);
    let stranger = es.sign(&changed("iss", Some(json!("stranger.example"))));
    let (status, answer) = exchange(&remote, &stranger, "acme:widget");
    assert_eq!(
        (status, code(&answer)),
        (401, ("AUTHENTICATION_REQUIRED", Some("INVALID"))),
        "{answer}"
    );
}

/// F3 step 1 and 2: the organization comes from the claim alone, only a repository `enable` made is found, and a JWT never
/// makes, archives or changes a repository.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_11_another_organization_or_an_unenabled_repository_is_refused_and_nothing_is_made()
{
    let key = SigningKey::es256("es-1");
    let (remote, _issuer, _) = start_jwt(&[&key]);
    for (org, name) in [(OWNER, "plain"), (OTHER_OWNER, "widget")] {
        let (status, body) = remote.admin(
            "POST",
            &format!("/orgs/{org}/repos"),
            Some(&json!({"name": name, "auto_init": true, "private": true})),
        );
        assert_eq!(status, 201, "{body}");
    }
    let before = held_tokens(&remote);
    for (claimed, repository) in [
        // not in owners
        (OTHER_OWNER, "other:widget"),
        ("zeta-org", "acme:widget"),
        // not the requested one
        (OTHER_OWNER, "acme:widget"),
        (OWNER, "other:widget"),
    ] {
        let (status, answer) = exchange(&remote, &key.sign(&claims(claimed)), repository);
        assert_eq!(
            (status, code(&answer)),
            (403, ("OWNER_DENIED", Some("NOT_ALLOWED"))),
            "{claimed} asks {repository}: {answer}"
        );
        assert!(!answer.to_string().contains("zeta"), "{answer}");
    }
    let jwt = key.sign(&claims(OWNER));
    let bearer = format!("Bearer {jwt}");
    for repository in ["acme:plain", "acme:fresh"] {
        let (status, answer) = token_create(
            &remote,
            &[("Authorization", &bearer)],
            &json!({"repository": repository, "defaultBranch": "main"}),
        );
        assert_eq!(
            (status, code(&answer)),
            (404, ("REPOSITORY_NOT_FOUND", None)),
            "{repository}: {answer}"
        );
    }
    assert!(remote.records_repo(OWNER, "fresh").is_none());
    assert_eq!(remote.branches(OWNER, "plain"), ["main"]);
    let (status, answer) = remote.call(
        "POST",
        "/repositories/acme:widget/archive",
        &[("Authorization", &bearer)],
        None,
    );
    assert_eq!(
        (status, code(&answer)),
        (401, ("AUTHENTICATION_REQUIRED", Some("INVALID"))),
        "{answer}"
    );
    let repo = remote.records_repo(OWNER, "widget").expect("widget");
    assert_eq!(repo["archived"], false, "{repo}");
    assert_eq!(held_tokens(&remote), before, "a refusal made a token");
}

/// F3: while one issuer's address hangs, a GitHub Actions job and a caller of another issuer get their tokens without
/// waiting for it; a hanging or closed address is `UPSTREAM_UNAVAILABLE`, and the answer does not name it.
#[test]
#[ignore = "runs a local Forgejo 17; CI's remote step runs it with --ignored"]
fn remote_ci_jwt_12_a_hanging_or_closed_key_address_delays_no_other_caller() {
    let key = SigningKey::es256("es-1");
    let (mut remote, issuer, _) = start_jwt(&[&key]);
    // accepts a connection and never answers it
    let hanging = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let stalled = format!(
        "http://{}/jwks.json",
        hanging.local_addr().expect("an address")
    );
    let closed = format!("http://127.0.0.1:{}/jwks.json", remote_env::free_port());
    remote.set_ci(&[
        GITHUB.to_string(),
        jwt_entry(ISSUER, &issuer.jwks_url(), "ES256"),
        jwt_entry("stalled.example", &stalled, "ES256"),
        jwt_entry("closed.example", &closed, "ES256"),
    ]);
    let before = held_tokens(&remote);
    let of = |name: &str| key.sign(&changed("iss", Some(json!(name))));
    let unavailable = |status: u16, answer: &Value| {
        assert_eq!(
            (status, code(answer)),
            (503, ("UPSTREAM_UNAVAILABLE", None)),
            "{answer}"
        );
        assert!(!answer.to_string().contains("jwks.json"), "{answer}");
    };
    let (status, answer) = exchange(&remote, &of("closed.example"), "acme:widget");
    unavailable(status, &answer);
    assert_eq!(held_tokens(&remote), before);

    let url = format!("{}/v1/tokens", remote.server_url);
    let bearer = format!("Bearer {}", of("stalled.example"));
    let waiting = std::thread::spawn(move || {
        remote_env::http(
            "POST",
            &url,
            &[("Authorization", &bearer)],
            Some(&json!({"repository": "acme:widget"})),
        )
    });
    // the server is reading the stalled address once it has connected
    let _held = hanging.accept().expect("the server connects");
    let start = std::time::Instant::now();
    issued(&exchange(&remote, &key.sign(&claims(OWNER)), "acme:widget"));
    let identity = remote.github.identity(
        &ci_job("acme/widget", "refs/heads/main", "push"),
        &remote.server_url,
    );
    let (_, account) = issued(&exchange(&remote, &identity, "acme:widget"));
    assert_eq!(account, LAND_ACCOUNT);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(5) && !waiting.is_finished(),
        "the other callers waited for the stalled issuer: {:?}",
        start.elapsed()
    );
    let (status, answer) = waiting.join().expect("the stalled caller");
    unavailable(status, &answer);
}
