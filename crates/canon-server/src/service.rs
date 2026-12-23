//! What the server's operations do on Forgejo: the token exchange of both callers, the bootstrap of a records
//! repository, archiving and the sweep of expired tokens.

use canon_model::remote::{self, Op, Trailers};
use serde_json::{json, Value};

use crate::config::Config;
use crate::errors::error;
use crate::forgejo::{Auth, Forgejo, ForgejoError, Rule};
use crate::oidc::{Claims, JwtClaims};

/// The scope every token the server makes carries.
const TOKEN_SCOPE: &str = "write:repository";

/// Who sent a request, once its credential verified.
#[derive(Debug, Clone)]
pub enum Caller {
    /// A CI job: the claims of its identity token.
    Ci(Claims),
    /// A caller with a token of a `jwt` entry: it speaks for the organization the token names.
    Jwt(JwtClaims),
    /// A Forgejo token. Whose it is, and what it may read, is asked of Forgejo when an operation needs it: a token of
    /// `write:repository` alone reads its repositories and not its user (Forgejo's `/user` takes `read:user`).
    Forgejo { token: String },
}

impl Caller {
    /// The caller as the exchange log names it, never with a token value.
    pub fn shown(&self) -> String {
        match self {
            Caller::Ci(claims) => format!("ci:{}@{}", claims.repository, claims.git_ref),
            Caller::Jwt(_) => "jwt".to_string(),
            Caller::Forgejo { .. } => "forgejo-token".to_string(),
        }
    }
}

/// The server's state: its settings and its admin connection to Forgejo.
#[derive(Debug, Clone)]
pub struct Service {
    pub config: Config,
    pub forgejo: Forgejo,
    pub version: String,
}

fn upstream(problem: &ForgejoError) -> atip::Error {
    error(
        "UPSTREAM_UNAVAILABLE",
        format!("the server could not use its Forgejo: {problem}"),
    )
}

fn not_found(id: &str) -> atip::Error {
    error(
        "REPOSITORY_NOT_FOUND",
        format!("the server has no records repository {id}"),
    )
}

/// The owner and name of a repository id the operation's domain already admitted.
fn split(id: &str) -> Result<(&str, &str), atip::Error> {
    remote::parse_repository_id(id).ok_or_else(|| {
        error("INPUT_INVALID", "the repository id is not <owner>:<name>").reason("INVALID_VALUE")
    })
}

/// A random suffix of a token name: 16 hex digits.
fn random_suffix() -> String {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0_u8; 8];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .expect("the system random source is available");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The expiry, in unix seconds, a token name `canon:<expiry>:<owner>/<name>:<random>` carries.
pub fn token_expiry(name: &str) -> Option<i64> {
    let mut parts = name.splitn(3, ':');
    (parts.next()? == remote::TOKEN_PREFIX).then_some(())?;
    parts.next()?.parse().ok()
}

fn rfc3339(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0).map_or_else(String::new, |time| {
        time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    })
}

impl Service {
    /// The service of `config` at `version`. Its Forgejo calls carry the admin token `prepare` writes, read from
    /// `adminTokenFile` at each call, so the server starts before the first `prepare` has run; until then every call
    /// that needs Forgejo, `server.get` included, is `UPSTREAM_UNAVAILABLE` naming the missing token file.
    pub fn new(config: Config, version: &str) -> Service {
        let forgejo = Forgejo::new(
            &config.forgejo_url,
            Auth::TokenFile(config.admin_token_file.clone()),
        );
        Service {
            config,
            forgejo,
            version: version.to_string(),
        }
    }

    /// `server.get`: the server's versions and Forgejo's, read with the admin token (the chart's Forgejo answers an
    /// anonymous `/version` with 403, `REQUIRE_SIGNIN_VIEW`).
    ///
    /// # Errors
    /// `UPSTREAM_UNAVAILABLE`.
    pub fn server(&self) -> Result<Value, atip::Error> {
        let forgejo = self.forgejo.version().map_err(|e| upstream(&e))?;
        Ok(
            json!({"id": "server", "version": self.version, "layout": [remote::LAYOUT], "surface": remote::SURFACE, "forgejoVersion": forgejo}),
        )
    }

    fn default_rule(&self, branch: &str) -> Rule {
        Rule {
            name: branch.to_string(),
            push_allowlist: Some(vec![self.config.land_account.clone()]),
        }
    }

    /// A rule under which every writer appends and nobody, administrators included, force-pushes or deletes.
    fn append_only(pattern: &str) -> Rule {
        Rule {
            name: pattern.to_string(),
            push_allowlist: None,
        }
    }

    /// The rules of a records repository whose default branch is `branch`, by the name `repositories.get` gives each.
    /// Forgejo matches an exact name before a pattern, so the default branch keeps its own rule under the catch-all.
    fn rules(&self, branch: &str) -> [(&'static str, Rule); 3] {
        [
            ("default", self.default_rule(branch)),
            ("progress", Service::append_only(remote::PROGRESS_RULE)),
            ("records", Service::append_only(remote::RECORDS_RULE)),
        ]
    }

    fn served(&self, owner: &str) -> Result<(), atip::Error> {
        if self.config.serves(owner) {
            Ok(())
        } else {
            Err(error(
                "OWNER_DENIED",
                format!("this server does not serve the owner {owner}"),
            )
            .reason("NOT_ALLOWED"))
        }
    }

    /// The organization a `jwt` caller speaks for is the one asked for, and one this server serves. The message never
    /// holds the claim.
    fn spoken_for(&self, identity: &JwtClaims, owner: &str) -> Result<(), atip::Error> {
        if !identity.organization.eq_ignore_ascii_case(owner) {
            return Err(error(
                "OWNER_DENIED",
                format!("the identity token names another organization than {owner}"),
            )
            .reason("NOT_ALLOWED"));
        }
        self.served(owner)
    }

    /// The `repositories.get` answer of a records repository `remote enable` made: its layout file, the rule of its default
    /// branch and the one of `progress/**` are there. A repository of the same name without them is none. One made before
    /// 0.62 has no rule for the other branches: it is served as before, and `canon remote check` names the missing rule.
    fn enabled(&self, owner: &str, name: &str) -> Result<Value, atip::Error> {
        let repo = self.describe(owner, name)?;
        let held = |rule: &str| repo["protections"][rule] == true;
        if repo["layout"] == u64::from(remote::LAYOUT) && held("default") && held("progress") {
            Ok(repo)
        } else {
            Err(not_found(&remote::repository_id(owner, name)))
        }
    }

    /// The login of the Forgejo user whose token `token` is.
    ///
    /// # Errors
    /// `AUTHENTICATION_REQUIRED` (`INVALID`) when Forgejo refuses the token or the token cannot read its user (no
    /// `read:user`), `UPSTREAM_UNAVAILABLE`.
    pub fn login_of(&self, token: &str) -> Result<String, atip::Error> {
        let (status, user) = self
            .forgejo
            .with_auth(Auth::Token(token.to_string()))
            .call("GET", "/user", None)
            .map_err(|e| upstream(&e))?;
        match status {
            200 => Ok(user["login"].as_str().unwrap_or_default().to_string()),
            403 => Err(error("AUTHENTICATION_REQUIRED", "the Forgejo token cannot read its user: an organization administrator's token needs the read:user scope besides write:repository").reason("INVALID")),
            _ => Err(error("AUTHENTICATION_REQUIRED", "Forgejo does not accept the Forgejo-Token").reason("INVALID")),
        }
    }

    /// `repositories.get` of `id` for `caller`: a Forgejo token that reads the repository, the CI identity of its
    /// product repository, or a `jwt` caller of its organization.
    ///
    /// # Errors
    /// `OWNER_DENIED` for an owner the server does not serve or another repository's CI, `AUTHENTICATION_REQUIRED`,
    /// `REPOSITORY_NOT_FOUND` (also for a repository the token may not read), `UPSTREAM_UNAVAILABLE`.
    pub fn repository(&self, caller: &Caller, id: &str) -> Result<Value, atip::Error> {
        let (owner, name) = split(id)?;
        match caller {
            Caller::Jwt(identity) => {
                self.spoken_for(identity, owner)?;
                return self.enabled(owner, name);
            }
            Caller::Ci(claims) => {
                self.served(owner)?;
                let named = claims.repository.to_ascii_lowercase();
                if named != format!("{owner}/{name}") {
                    return Err(error(
                        "OWNER_DENIED",
                        format!("the identity token is for {named}, not {owner}/{name}"),
                    )
                    .reason("NOT_ALLOWED"));
                }
            }
            Caller::Forgejo { token } => {
                self.served(owner)?;
                let path = format!("/repos/{owner}/{name}");
                let (status, _) = self
                    .forgejo
                    .with_auth(Auth::Token(token.clone()))
                    .call("GET", &path, None)
                    .map_err(|e| upstream(&e))?;
                match status {
                    200 => {}
                    401 => {
                        return Err(error(
                            "AUTHENTICATION_REQUIRED",
                            "Forgejo does not accept the Forgejo-Token",
                        )
                        .reason("INVALID"))
                    }
                    _ => return Err(not_found(id)),
                }
            }
        }
        self.describe(owner, name)
    }

    /// The `repositories.get` answer of `owner/name`, whoever its owner is.
    pub(crate) fn describe(&self, owner: &str, name: &str) -> Result<Value, atip::Error> {
        let id = remote::repository_id(owner, name);
        let repo = self
            .forgejo
            .repo(owner, name)
            .map_err(|e| upstream(&e))?
            .ok_or_else(|| not_found(&id))?;
        let branch = repo["default_branch"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let exists = self
            .forgejo
            .has_branch(owner, name, &branch)
            .map_err(|e| upstream(&e))?;
        let layout = if exists {
            self.layout(owner, name, &branch)?
        } else {
            None
        };
        let mut protections = serde_json::Map::new();
        for (key, rule) in self.rules(&branch) {
            let held = self
                .forgejo
                .protection(owner, name, &rule.name)
                .map_err(|e| upstream(&e))?
                .is_some_and(|value| rule.matches(&value));
            protections.insert(key.to_string(), json!(held));
        }
        Ok(json!({
            "id": id,
            "defaultBranch": branch,
            "layout": layout,
            "exists": exists,
            "protections": protections,
            "gitUrl": repo["clone_url"].as_str().unwrap_or_default(),
        }))
    }

    /// The layout `canon-layout.json` names on `branch`, `None` when the file is missing or not a layout document.
    fn layout(&self, owner: &str, name: &str, branch: &str) -> Result<Option<u64>, atip::Error> {
        let path = format!(
            "/repos/{owner}/{name}/raw/{}?ref={branch}",
            remote::LAYOUT_FILE
        );
        let (status, value) = self
            .forgejo
            .call("GET", &path, None)
            .map_err(|e| upstream(&e))?;
        Ok((status == 200).then(|| value["layout"].as_u64()).flatten())
    }

    /// The bootstrap of `owner/name` with the default branch `branch`, in the order the spike proved: the empty
    /// repository, the layout file as the first commit of `branch` (before any rule, so nobody's first push picks another
    /// default branch), the two accounts as collaborators, the protection rules (after the collaborators: a rule made
    /// first saves an empty push allowlist), and the default branch put back. Running it again changes nothing.
    ///
    /// # Errors
    /// The Forgejo call that failed.
    pub fn bootstrap(&self, owner: &str, name: &str, branch: &str) -> Result<(), ForgejoError> {
        let repo = if let Some(repo) = self.forgejo.repo(owner, name)? {
            repo
        } else {
            self.forgejo.create_repo(owner, name, branch)?;
            self.forgejo.repo(owner, name)?.unwrap_or_default()
        };
        if !self.forgejo.has_branch(owner, name, branch)? {
            self.forgejo.create_file(
                owner,
                name,
                remote::LAYOUT_FILE,
                remote::LAYOUT_JSON,
                branch,
                "canon: records repository, layout 1",
            )?;
        }
        self.forgejo
            .add_collaborator(owner, name, &self.config.ci_account)?;
        self.forgejo
            .add_collaborator(owner, name, &self.config.land_account)?;
        for (_, rule) in self.rules(branch) {
            self.forgejo.ensure_protection(owner, name, &rule)?;
        }
        if repo["default_branch"].as_str() != Some(branch) {
            self.forgejo
                .edit_repo(owner, name, &json!({"default_branch": branch}))?;
        }
        Ok(())
    }

    /// Whether the default branch of `owner/name` holds only the layout commit, or that and one `Canon-Op: enable`
    /// commit: what `remote enable` may write over or run again on.
    fn fresh(&self, owner: &str, name: &str, branch: &str) -> Result<bool, ForgejoError> {
        let commits = self.forgejo.commits(owner, name, branch, 3)?;
        Ok(match commits.as_slice() {
            [(_, only)] => only.starts_with("canon: records repository"),
            [(_, newest), _] => {
                Trailers::parse(newest).is_some_and(|trailers| trailers.op == Op::Enable)
            }
            _ => false,
        })
    }

    /// A token of `account` narrowed to `owner/name`, living `ttl` from `now`.
    pub fn issue(
        &self,
        account: &str,
        owner: &str,
        name: &str,
        ttl: std::time::Duration,
        now: i64,
    ) -> Result<Value, atip::Error> {
        let expires = now.saturating_add(i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX));
        let token_name = format!(
            "{}:{expires}:{owner}/{name}:{}",
            remote::TOKEN_PREFIX,
            random_suffix()
        );
        let made = self
            .forgejo
            .create_token_for(
                account,
                &token_name,
                &[TOKEN_SCOPE],
                &[(owner.to_string(), name.to_string())],
            )
            .map_err(|e| upstream(&e))?;
        Ok(
            json!({"id": made.name, "token": made.value, "account": account, "repository": remote::repository_id(owner, name), "expiresAt": rfc3339(expires)}),
        )
    }

    /// `tokens.create` for `caller`: a token narrowed to the repository `id` (the rules of the brief's F1).
    ///
    /// # Errors
    /// `OWNER_DENIED`, `REPOSITORY_NOT_FOUND`, `REPOSITORY_CONFLICT`, `INPUT_INVALID` (an administrator's request for a
    /// repository to make without `defaultBranch`), `UPSTREAM_UNAVAILABLE`.
    pub fn exchange(
        &self,
        caller: &Caller,
        id: &str,
        default_branch: Option<&str>,
        now: i64,
    ) -> Result<Value, atip::Error> {
        let (owner, name) = split(id)?;
        match caller {
            Caller::Ci(claims) => {
                self.served(&claims.repository_owner.to_ascii_lowercase())?;
                let named = claims.repository.to_ascii_lowercase();
                if named != format!("{owner}/{name}") {
                    return Err(error(
                        "OWNER_DENIED",
                        format!("the identity token is for {named}, not {owner}/{name}"),
                    )
                    .reason("NOT_ALLOWED"));
                }
                let repo = self
                    .forgejo
                    .repo(owner, name)
                    .map_err(|e| upstream(&e))?
                    .ok_or_else(|| not_found(id))?;
                let branch = repo["default_branch"].as_str().unwrap_or_default();
                let lands =
                    claims.git_ref == format!("refs/heads/{branch}") && claims.event_name == "push";
                let account = if lands {
                    &self.config.land_account
                } else {
                    &self.config.ci_account
                };
                self.issue(account, owner, name, self.config.token_ttl, now)
            }
            // never makes, archives or changes a repository
            Caller::Jwt(identity) => {
                self.spoken_for(identity, owner)?;
                self.enabled(owner, name)?;
                let account = if identity.lands {
                    &self.config.land_account
                } else {
                    &self.config.ci_account
                };
                self.issue(account, owner, name, self.config.token_ttl, now)
            }
            Caller::Forgejo { token } => {
                self.served(owner)?;
                let login = &self.login_of(token)?;
                if !self
                    .forgejo
                    .is_org_owner(owner, login)
                    .map_err(|e| upstream(&e))?
                {
                    return Err(error(
                        "OWNER_DENIED",
                        format!("{login} is not in the Owners team of {owner}"),
                    )
                    .reason("NOT_ORG_OWNER"));
                }
                let existing = self.forgejo.repo(owner, name).map_err(|e| upstream(&e))?;
                // the caller's default branch wins: a rerun puts back a default branch someone else's push changed
                let branch = match (default_branch, &existing) {
                    (Some(branch), _) => branch.to_string(),
                    (None, Some(repo)) => repo["default_branch"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    (None, None) => {
                        return Err(error(
                            "INPUT_INVALID",
                            "the repository does not exist yet; making it needs defaultBranch",
                        )
                        .reason("MISSING_ARGUMENT")
                        .field("/defaultBranch"))
                    }
                };
                let conflict = |why: &str| {
                    error(
                        "REPOSITORY_CONFLICT",
                        format!("{id} {why}; remote enable does not write over it"),
                    )
                };
                // a repository that holds other records is refused before anything of it changes
                if let Some(repo) = &existing {
                    if repo["archived"] == true {
                        return Err(conflict("is archived"));
                    }
                    if self
                        .forgejo
                        .has_branch(owner, name, &branch)
                        .map_err(|e| upstream(&e))?
                        && !self.fresh(owner, name, &branch).map_err(|e| upstream(&e))?
                    {
                        return Err(conflict("already holds records"));
                    }
                }
                self.bootstrap(owner, name, &branch)
                    .map_err(|e| upstream(&e))?;
                self.issue(
                    &self.config.land_account,
                    owner,
                    name,
                    self.config.enable_token_ttl,
                    now,
                )
            }
        }
    }

    /// `repositories.archive` of `id` for the owner of the Forgejo token `token`.
    ///
    /// # Errors
    /// `AUTHENTICATION_REQUIRED`, `OWNER_DENIED`, `REPOSITORY_NOT_FOUND`, `UPSTREAM_UNAVAILABLE`.
    pub fn archive(&self, token: &str, id: &str) -> Result<Value, atip::Error> {
        let (owner, name) = split(id)?;
        self.served(owner)?;
        let login = self.login_of(token)?;
        if !self
            .forgejo
            .is_org_owner(owner, &login)
            .map_err(|e| upstream(&e))?
        {
            return Err(error(
                "OWNER_DENIED",
                format!("{login} is not in the Owners team of {owner}"),
            )
            .reason("NOT_ORG_OWNER"));
        }
        let repo = self
            .forgejo
            .repo(owner, name)
            .map_err(|e| upstream(&e))?
            .ok_or_else(|| not_found(id))?;
        if repo["archived"].as_bool() != Some(true) {
            self.forgejo
                .edit_repo(owner, name, &json!({"archived": true}))
                .map_err(|e| upstream(&e))?;
        }
        Ok(json!({"id": id, "archived": true}))
    }

    /// Delete every `canon:` token of the two accounts whose expiry is at or before `now`: their names.
    ///
    /// # Errors
    /// The Forgejo call that failed.
    pub fn sweep(&self, now: i64) -> Result<Vec<String>, ForgejoError> {
        let mut deleted = Vec::new();
        for account in [&self.config.ci_account, &self.config.land_account] {
            for name in self.forgejo.token_names(account)? {
                if token_expiry(&name).is_some_and(|expiry| expiry <= now) {
                    self.forgejo.delete_token_of(account, &name)?;
                    deleted.push(name);
                }
            }
        }
        Ok(deleted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_expiry_is_read_from_the_server_s_token_names_only() {
        assert_eq!(
            token_expiry("canon:1700000000:acme/widget:0011223344556677"),
            Some(1_700_000_000)
        );
        assert_eq!(token_expiry("canon-server"), None);
        assert_eq!(token_expiry("ci:1700000000:acme/widget"), None);
    }
}
