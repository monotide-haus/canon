//! `canon-server check`: the conformance run. It makes a scratch organization with two records repositories through
//! the real bootstrap, runs the spike's probes with real git pushes, and deletes the organization. A deployment runs
//! it on its own instance; it needs `git`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::JwtIssuer;
use crate::git;
use crate::oidc;
use crate::service::Service;

/// One check: its name, whether it held, and what was seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

impl Outcome {
    /// The check as a JSON object.
    pub fn value(&self) -> Value {
        json!({"name": self.name, "ok": self.ok, "detail": self.detail})
    }
}

/// The check of one `jwt` entry of `ci`, after the seven.
pub const JWT_ISSUER: &str = "jwt_issuer_keys";

/// The seven checks, in the order they are printed.
pub const NAMES: [&str; 7] = [
    "default_branch_refuses_others",
    "land_account_appends_only",
    "progress_namespace_protected",
    "records_branches_append_only",
    "token_narrowed_to_one_repository",
    "bootstrap_repeatable",
    "unused_units_disabled",
];

const BRANCH: &str = "main";

struct Scratch {
    dir: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // the scratch clone of a check run; nothing else lives in it
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn suffix() -> String {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0_u8; 4];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .expect("the system random source is available");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether a push of `refspec` (with `extra` arguments) by `token` was accepted.
fn pushed(dir: &Path, token: &str, extra: &[&str], refspec: &str) -> bool {
    let mut args = vec!["push", "origin"];
    args.extend_from_slice(extra);
    args.push(refspec);
    git::ok(dir, Some(token), &args).is_ok()
}

fn commit(dir: &Path, file: &str) -> Result<(), String> {
    std::fs::write(dir.join(file), format!("{file}\n")).map_err(|e| e.to_string())?;
    git::ok(dir, None, &["add", "-A"])?;
    git::ok(dir, None, &["commit", "-q", "-m", file]).map(drop)
}

fn amend(dir: &Path) -> Result<(), String> {
    git::ok(dir, None, &["commit", "-q", "--amend", "-m", "rewritten"]).map(drop)
}

fn token_of(issued: &Value) -> (String, String) {
    (
        issued["token"].as_str().unwrap_or_default().to_string(),
        issued["id"].as_str().unwrap_or_default().to_string(),
    )
}

/// One result per `jwt` entry: whether its address serves a key that fits it. A wrong issuer or audience shows only at
/// the first exchange.
pub fn issuers(entries: &[JwtIssuer]) -> Vec<Outcome> {
    entries
        .iter()
        .map(|entry| {
            let found = oidc::probe(entry);
            Outcome {
                name: JWT_ISSUER,
                ok: found.is_ok(),
                detail: format!(
                    "issuer {} at {}: {}",
                    entry.issuer,
                    entry.jwks_url,
                    found.unwrap_or_else(|cause| cause)
                ),
            }
        })
        .collect()
}

/// Run the seven checks against the Forgejo of `service`, then [`issuers`].
///
/// # Errors
/// When the scratch organization or its tokens cannot be made at all.
pub fn check(service: &Service) -> Result<Vec<Outcome>, String> {
    let admin = service
        .forgejo
        .me()
        .map_err(|e| e.to_string())?
        .ok_or("Forgejo refuses the admin token")?;
    let login = admin["login"].as_str().unwrap_or_default().to_string();
    let admin_token = service.config.admin_token()?;
    let org = format!("canon-check-{}", suffix());
    service
        .forgejo
        .create_org(&login, &org)
        .map_err(|e| e.to_string())?;
    let scratch = Scratch {
        dir: std::env::temp_dir().join(&org),
    };
    let result = run(service, &org, &admin_token, &scratch.dir);
    let cleanup = service.forgejo.delete_org(&org).map_err(|e| e.to_string());
    let mut outcomes = result?;
    cleanup?;
    outcomes.extend(issuers(&service.config.jwt));
    Ok(outcomes)
}

fn run(
    service: &Service,
    org: &str,
    admin_token: &str,
    dir: &Path,
) -> Result<Vec<Outcome>, String> {
    let config = &service.config;
    let up = |e: atip::Error| e.message().to_string();
    service
        .bootstrap(org, "records", BRANCH)
        .map_err(|e| e.to_string())?;
    let first = service.describe(org, "records").map_err(up)?;
    service
        .bootstrap(org, "records", BRANCH)
        .map_err(|e| e.to_string())?;
    let second = service.describe(org, "records").map_err(up)?;
    service
        .bootstrap(org, "other", BRANCH)
        .map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp();
    let ttl = Duration::from_secs(600);
    let (ci, ci_name) = token_of(
        &service
            .issue(&config.ci_account, org, "records", ttl, now)
            .map_err(up)?,
    );
    let (land, land_name) = token_of(
        &service
            .issue(&config.land_account, org, "records", ttl, now)
            .map_err(up)?,
    );
    let (other, other_name) = token_of(
        &service
            .issue(&config.ci_account, org, "other", ttl, now)
            .map_err(up)?,
    );
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let url = |name: &str| format!("{}/{org}/{name}.git", config.forgejo_url);
    let records = dir.join("records");
    git::ok(
        dir,
        Some(&land),
        &["clone", "-q", &url("records"), "records"],
    )?;
    commit(&records, "a")?;
    let ci_main = pushed(&records, &ci, &[], "HEAD:refs/heads/main");
    let admin_main = pushed(&records, admin_token, &[], "HEAD:refs/heads/main");
    let refuses = Outcome {
        name: NAMES[0],
        ok: !ci_main && !admin_main,
        detail: format!(
            "push to {BRANCH} by {}: {}; by the site administrator: {}",
            config.ci_account,
            verdict(ci_main),
            verdict(admin_main)
        ),
    };
    let land_appends = pushed(&records, &land, &[], "HEAD:refs/heads/main");
    amend(&records)?;
    let land_forces = pushed(&records, &land, &["--force"], "HEAD:refs/heads/main");
    let appends = Outcome {
        name: NAMES[1],
        ok: land_appends && !land_forces,
        detail: format!(
            "append by {}: {}; force push: {}",
            config.land_account,
            verdict(land_appends),
            verdict(land_forces)
        ),
    };
    let progress = format!(
        "refs/heads/{}/check/deep",
        canon_model::remote::PROGRESS_NAMESPACE
    );
    let protected = append_only(&records, NAMES[2], &progress, &ci, admin_token)?;
    let kept = append_only(
        &records,
        NAMES[3],
        "refs/heads/feat/check/deep",
        &ci,
        admin_token,
    )?;
    let other_dir = dir.join("other");
    git::ok(dir, Some(&other), &["clone", "-q", &url("other"), "other"])?;
    commit(&other_dir, "c")?;
    let wrong = pushed(&other_dir, &ci, &[], "HEAD:refs/heads/feature");
    let right = pushed(&other_dir, &other, &[], "HEAD:refs/heads/feature");
    let narrowed = Outcome {
        name: NAMES[4],
        ok: !wrong && right,
        detail: format!(
            "push to {org}/other with the token of {org}/records: {}; with its own token: {}",
            verdict(wrong),
            verdict(right)
        ),
    };
    let after = service.describe(org, "records").map_err(up)?;
    let repeatable = Outcome {
        name: NAMES[5],
        ok: first == second
            && second["defaultBranch"] == json!(BRANCH)
            && after["defaultBranch"] == json!(BRANCH)
            && second["protections"] == json!({"default": true, "progress": true, "records": true}),
        detail: format!(
            "first {first}; second {second}; after pushes the default branch is {}",
            after["defaultBranch"]
        ),
    };
    let repo = service
        .forgejo
        .repo(org, "records")
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let units = [
        "has_issues",
        "has_pull_requests",
        "has_wiki",
        "has_projects",
        "has_packages",
        "has_actions",
    ];
    let on: Vec<&str> = units
        .into_iter()
        .filter(|unit| repo[*unit].as_bool() == Some(true))
        .collect();
    let disabled = Outcome {
        name: NAMES[6],
        ok: on.is_empty(),
        detail: if on.is_empty() {
            "every unused unit is off".into()
        } else {
            format!("still on: {}", on.join(", "))
        },
    };
    for (account, name) in [
        (&config.ci_account, ci_name),
        (&config.land_account, land_name),
        (&config.ci_account, other_name),
    ] {
        service
            .forgejo
            .delete_token_of(account, &name)
            .map_err(|e| e.to_string())?;
    }
    Ok(vec![
        refuses, appends, protected, kept, narrowed, repeatable, disabled,
    ])
}

/// The check `name` that the branch `target`, which nobody made yet, can be made and appended to by `writer`, and that a
/// forced push and a deletion are refused, the administrator's too.
fn append_only(
    dir: &Path,
    name: &'static str,
    target: &str,
    writer: &str,
    admin: &str,
) -> Result<Outcome, String> {
    commit(dir, &format!("{name}-new"))?;
    let made = pushed(dir, writer, &[], &format!("HEAD:{target}"));
    commit(dir, &format!("{name}-next"))?;
    let appended = pushed(dir, writer, &[], &format!("HEAD:{target}"));
    amend(dir)?;
    let mut forced = Vec::new();
    let mut deleted = Vec::new();
    for token in [writer, admin] {
        forced.push(pushed(dir, token, &["--force"], &format!("HEAD:{target}")));
        deleted.push(pushed(dir, token, &[], &format!(":{target}")));
    }
    Ok(Outcome {
        name,
        ok: made && appended && !forced.contains(&true) && !deleted.contains(&true),
        detail: format!(
            "{target}: a new branch: {}; an append: {}; a force push by a writer: {}, by the site administrator: {}; a delete by a writer: {}, by the site administrator: {}",
            verdict(made),
            verdict(appended),
            verdict(forced[0]),
            verdict(forced[1]),
            verdict(deleted[0]),
            verdict(deleted[1])
        ),
    })
}

fn verdict(accepted: bool) -> &'static str {
    if accepted {
        "accepted"
    } else {
        "refused"
    }
}
