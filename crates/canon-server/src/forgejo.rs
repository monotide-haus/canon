//! The Forgejo API calls the server makes (Forgejo 17, `/api/v1`), with the admin token or a caller's token.

use std::time::Duration;

use serde_json::{json, Value};

/// Why a call did not give an answer the server can use.
#[derive(Debug, thiserror::Error)]
pub enum ForgejoError {
    /// Forgejo did not answer, or answered 5xx: `UPSTREAM_UNAVAILABLE`.
    #[error("Forgejo is unavailable: {0}")]
    Unavailable(String),
    /// Forgejo answered with a status the call does not expect.
    #[error("Forgejo answered {method} {path} with {status}: {body}")]
    Status {
        method: &'static str,
        path: String,
        status: u16,
        body: String,
    },
}

impl ForgejoError {
    /// The status Forgejo answered, when it answered.
    pub fn status(&self) -> Option<u16> {
        match self {
            ForgejoError::Status { status, .. } => Some(*status),
            ForgejoError::Unavailable(_) => None,
        }
    }
}

/// `request` with the `Authorization` header `auth`.
fn authorized<B>(request: ureq::RequestBuilder<B>, auth: &str) -> ureq::RequestBuilder<B> {
    request.header("Authorization", auth)
}

/// How a call proves who it is.
#[derive(Debug, Clone)]
pub enum Auth {
    Token(String),
    /// The token in this file, read at each call: the server starts before `prepare` has written it (until then a call is
    /// `UPSTREAM_UNAVAILABLE`), and takes up a token `prepare` replaces.
    TokenFile(std::path::PathBuf),
    Basic {
        user: String,
        password: String,
    },
}

/// A Forgejo instance and the credential the calls carry.
#[derive(Debug, Clone)]
pub struct Forgejo {
    base: String,
    auth: Auth,
    agent: ureq::Agent,
}

/// The token Forgejo made: its name and its value, which Forgejo shows only once.
#[derive(Debug, Clone)]
pub struct MadeToken {
    pub name: String,
    pub value: String,
}

/// A branch protection rule as the server sets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub name: String,
    /// `Some(accounts)`: only these push (the default branch); `None`: every writer appends (every other records branch).
    pub push_allowlist: Option<Vec<String>>,
}

impl Rule {
    fn body(&self) -> Value {
        match &self.push_allowlist {
            Some(accounts) => {
                json!({"rule_name": self.name, "enable_push": true, "enable_push_whitelist": true, "push_whitelist_usernames": accounts, "apply_to_admins": true, "enable_force_push": false})
            }
            None => {
                json!({"rule_name": self.name, "enable_push": true, "enable_push_whitelist": false, "apply_to_admins": true, "enable_force_push": false})
            }
        }
    }

    /// Whether the rule Forgejo holds (`GET branch_protections/<name>`) is this one.
    pub fn matches(&self, held: &Value) -> bool {
        let enabled = held["enable_push"].as_bool() == Some(true)
            && held["enable_force_push"].as_bool() != Some(true)
            && held["apply_to_admins"].as_bool() == Some(true);
        let push = match &self.push_allowlist {
            Some(accounts) => {
                let mut listed: Vec<String> = held["push_whitelist_usernames"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                listed.sort();
                let mut wanted = accounts.clone();
                wanted.sort();
                held["enable_push_whitelist"].as_bool() == Some(true) && listed == wanted
            }
            None => held["enable_push_whitelist"].as_bool() != Some(true),
        };
        enabled && push
    }
}

fn encode(segment: &str) -> String {
    let mut out = String::new();
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

impl Forgejo {
    /// Calls to the Forgejo at `base` with `auth`; every call ends within 30 seconds.
    pub fn new(base: &str, auth: Auth) -> Forgejo {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build()
            .into();
        Forgejo {
            base: base.trim_end_matches('/').to_string(),
            auth,
            agent,
        }
    }

    /// The same Forgejo with another credential.
    pub fn with_auth(&self, auth: Auth) -> Forgejo {
        Forgejo {
            base: self.base.clone(),
            auth,
            agent: self.agent.clone(),
        }
    }

    /// The base URL.
    pub fn base(&self) -> &str {
        &self.base
    }

    fn authorization(&self) -> Result<String, ForgejoError> {
        use base64::Engine as _;
        Ok(match &self.auth {
            Auth::Token(token) => format!("token {token}"),
            Auth::TokenFile(path) => {
                let token = std::fs::read_to_string(path)
                    .map_or_else(|_| String::new(), |text| text.trim().to_string());
                if token.is_empty() {
                    return Err(ForgejoError::Unavailable(format!("the admin token file {} is missing or empty; `canon-server prepare` writes it", path.display())));
                }
                format!("token {token}")
            }
            Auth::Basic { user, password } => format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"))
            ),
        })
    }

    /// One call: `(status, body as JSON or Null)`. No answer or a 5xx is [`ForgejoError::Unavailable`].
    pub fn call(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), ForgejoError> {
        let url = format!("{}/api/v1{path}", self.base);
        let auth = self.authorization()?;
        let auth = auth.as_str();
        let result = match (method, body) {
            ("GET", _) => authorized(self.agent.get(&url), auth).call(),
            ("DELETE", _) => authorized(self.agent.delete(&url), auth).call(),
            ("POST", Some(body)) => authorized(self.agent.post(&url), auth).send_json(body),
            ("POST", None) => authorized(self.agent.post(&url), auth).send_empty(),
            ("PATCH", Some(body)) => authorized(self.agent.patch(&url), auth).send_json(body),
            ("PUT", Some(body)) => authorized(self.agent.put(&url), auth).send_json(body),
            ("PUT", None) => authorized(self.agent.put(&url), auth).send_empty(),
            _ => {
                return Err(ForgejoError::Unavailable(format!(
                    "{method} {path}: no such call"
                )))
            }
        };
        let mut response =
            result.map_err(|e| ForgejoError::Unavailable(format!("{method} {path}: {e}")))?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        if status >= 500 {
            return Err(ForgejoError::Unavailable(format!(
                "{method} {path} answered {status}"
            )));
        }
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }

    /// [`Self::call`], `Ok` only for one of `expected`.
    pub fn expect(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
        expected: &[u16],
    ) -> Result<(u16, Value), ForgejoError> {
        let (status, value) = self.call(method, path, body)?;
        if expected.contains(&status) {
            Ok((status, value))
        } else {
            Err(ForgejoError::Status {
                method,
                path: path.to_string(),
                status,
                body: value.to_string(),
            })
        }
    }

    /// Forgejo's version.
    pub fn version(&self) -> Result<String, ForgejoError> {
        // with the credential the client was made with (the server's admin token file, `Service::new`): the chart's Forgejo sets `REQUIRE_SIGNIN_VIEW`, so an anonymous `/version` is 403;
        // before `prepare` has written the token the call is `UPSTREAM_UNAVAILABLE`, naming the token file
        let (_, value) = self.expect("GET", "/version", None, &[200])?;
        Ok(value["version"].as_str().unwrap_or_default().to_string())
    }

    /// The user the credential belongs to (`GET /user`): `None` when Forgejo refuses the credential (401).
    pub fn me(&self) -> Result<Option<Value>, ForgejoError> {
        let (status, value) = self.expect("GET", "/user", None, &[200, 401, 403])?;
        Ok((status == 200).then_some(value))
    }

    /// Whether the user `name` exists.
    pub fn user_exists(&self, name: &str) -> Result<bool, ForgejoError> {
        let (status, _) = self.expect(
            "GET",
            &format!("/users/{}", encode(name)),
            None,
            &[200, 404],
        )?;
        Ok(status == 200)
    }

    /// Make the user `name` with a password nobody knows: the server's accounts sign in only with the tokens it makes.
    pub fn create_user(&self, name: &str, password: &str) -> Result<(), ForgejoError> {
        let body = json!({"username": name, "email": format!("{name}@canon.invalid"), "password": password, "must_change_password": false, "visibility": "private"});
        self.expect("POST", "/admin/users", Some(&body), &[201])
            .map(drop)
    }

    /// Whether the organization `name` exists.
    pub fn org_exists(&self, name: &str) -> Result<bool, ForgejoError> {
        let (status, _) =
            self.expect("GET", &format!("/orgs/{}", encode(name)), None, &[200, 404])?;
        Ok(status == 200)
    }

    /// Make the private organization `name`, owned by the admin user `admin`.
    pub fn create_org(&self, admin: &str, name: &str) -> Result<(), ForgejoError> {
        self.expect(
            "POST",
            &format!("/admin/users/{}/orgs", encode(admin)),
            Some(&json!({"username": name, "visibility": "private"})),
            &[201],
        )
        .map(drop)
    }

    /// Delete the organization `name` (its repositories go first).
    pub fn delete_org(&self, name: &str) -> Result<(), ForgejoError> {
        let (_, repos) = self.expect(
            "GET",
            &format!("/orgs/{}/repos?limit=50", encode(name)),
            None,
            &[200, 404],
        )?;
        for repo in repos.as_array().into_iter().flatten() {
            if let Some(repo) = repo["name"].as_str() {
                self.expect(
                    "DELETE",
                    &format!("/repos/{}/{}", encode(name), encode(repo)),
                    None,
                    &[204, 404],
                )?;
            }
        }
        self.expect(
            "DELETE",
            &format!("/orgs/{}", encode(name)),
            None,
            &[204, 404],
        )
        .map(drop)
    }

    /// The teams of an organization.
    pub fn teams(&self, org: &str) -> Result<Vec<Value>, ForgejoError> {
        let (_, value) = self.expect(
            "GET",
            &format!("/orgs/{}/teams?limit=50", encode(org)),
            None,
            &[200],
        )?;
        Ok(value.as_array().cloned().unwrap_or_default())
    }

    /// The team `name` of `org`, made with write access to every repository when it is missing.
    pub fn ensure_writers_team(&self, org: &str, name: &str) -> Result<(), ForgejoError> {
        if self
            .teams(org)?
            .iter()
            .any(|team| team["name"].as_str() == Some(name))
        {
            return Ok(());
        }
        let body = json!({"name": name, "permission": "write", "includes_all_repositories": true, "units": ["repo.code"], "can_create_org_repo": false});
        self.expect(
            "POST",
            &format!("/orgs/{}/teams", encode(org)),
            Some(&body),
            &[201],
        )
        .map(drop)
    }

    /// Whether `user` is a member of the `Owners` team of `org`.
    pub fn is_org_owner(&self, org: &str, user: &str) -> Result<bool, ForgejoError> {
        let teams = self.teams(org)?;
        let Some(owners) = teams
            .iter()
            .find(|team| team["name"].as_str() == Some("Owners"))
            .and_then(|team| team["id"].as_i64())
        else {
            return Ok(false);
        };
        let (status, _) = self.expect(
            "GET",
            &format!("/teams/{owners}/members/{}", encode(user)),
            None,
            &[200, 404],
        )?;
        Ok(status == 200)
    }

    /// Add `user` to the team `team` of `org`.
    pub fn add_team_member(&self, org: &str, team: &str, user: &str) -> Result<(), ForgejoError> {
        let teams = self.teams(org)?;
        let Some(id) = teams
            .iter()
            .find(|held| held["name"].as_str() == Some(team))
            .and_then(|held| held["id"].as_i64())
        else {
            return Err(ForgejoError::Status {
                method: "GET",
                path: format!("/orgs/{org}/teams"),
                status: 404,
                body: format!("no team {team}"),
            });
        };
        self.expect(
            "PUT",
            &format!("/teams/{id}/members/{}", encode(user)),
            None,
            &[204],
        )
        .map(drop)
    }

    /// The tokens of `user` (admin call): their names.
    pub fn token_names(&self, user: &str) -> Result<Vec<String>, ForgejoError> {
        let mut names = Vec::new();
        for page in 1.. {
            let (_, value) = self.expect(
                "GET",
                &format!("/admin/users/{}/tokens?limit=50&page={page}", encode(user)),
                None,
                &[200],
            )?;
            let found: Vec<String> = value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|token| token["name"].as_str().map(str::to_string))
                .collect();
            let done = found.len() < 50;
            names.extend(found);
            if done {
                break;
            }
        }
        Ok(names)
    }

    /// Make a token for `user` (admin call) with `scopes`, narrowed to `repositories` (`owner`, `name`) when given.
    pub fn create_token_for(
        &self,
        user: &str,
        name: &str,
        scopes: &[&str],
        repositories: &[(String, String)],
    ) -> Result<MadeToken, ForgejoError> {
        let repos: Vec<Value> = repositories
            .iter()
            .map(|(owner, repo)| json!({"owner": owner, "name": repo}))
            .collect();
        let mut body = json!({"name": name, "scopes": scopes});
        if !repos.is_empty() {
            body["repositories"] = Value::Array(repos);
        }
        let (_, value) = self.expect(
            "POST",
            &format!("/admin/users/{}/tokens", encode(user)),
            Some(&body),
            &[201],
        )?;
        Ok(MadeToken {
            name: name.to_string(),
            value: value["sha1"].as_str().unwrap_or_default().to_string(),
        })
    }

    /// Delete the token `name` of `user` (admin call); a token already gone is fine.
    pub fn delete_token_of(&self, user: &str, name: &str) -> Result<(), ForgejoError> {
        self.expect(
            "DELETE",
            &format!("/admin/users/{}/tokens/{}", encode(user), encode(name)),
            None,
            &[204, 404],
        )
        .map(drop)
    }

    /// The tokens of the signed-in user (basic auth): their names.
    pub fn own_token_names(&self, user: &str) -> Result<Vec<String>, ForgejoError> {
        let (_, value) = self.expect(
            "GET",
            &format!("/users/{}/tokens?limit=50", encode(user)),
            None,
            &[200],
        )?;
        Ok(value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|token| token["name"].as_str().map(str::to_string))
            .collect())
    }

    /// Make a token of the signed-in user (basic auth).
    pub fn create_own_token(
        &self,
        user: &str,
        name: &str,
        scopes: &[&str],
    ) -> Result<MadeToken, ForgejoError> {
        let (_, value) = self.expect(
            "POST",
            &format!("/users/{}/tokens", encode(user)),
            Some(&json!({"name": name, "scopes": scopes})),
            &[201],
        )?;
        Ok(MadeToken {
            name: name.to_string(),
            value: value["sha1"].as_str().unwrap_or_default().to_string(),
        })
    }

    /// Delete a token of the signed-in user (basic auth).
    pub fn delete_own_token(&self, user: &str, name: &str) -> Result<(), ForgejoError> {
        self.expect(
            "DELETE",
            &format!("/users/{}/tokens/{}", encode(user), encode(name)),
            None,
            &[204, 404],
        )
        .map(drop)
    }

    /// The repository `owner/name`, or `None`.
    pub fn repo(&self, owner: &str, name: &str) -> Result<Option<Value>, ForgejoError> {
        let (status, value) = self.expect(
            "GET",
            &format!("/repos/{}/{}", encode(owner), encode(name)),
            None,
            &[200, 404],
        )?;
        Ok((status == 200).then_some(value))
    }

    /// Make the empty private repository `owner/name` (no initial commit) whose default branch is `branch`.
    pub fn create_repo(&self, owner: &str, name: &str, branch: &str) -> Result<(), ForgejoError> {
        let body = json!({"name": name, "private": true, "auto_init": false, "default_branch": branch, "description": "canon records"});
        self.expect(
            "POST",
            &format!("/orgs/{}/repos", encode(owner)),
            Some(&body),
            &[201],
        )
        .map(drop)
    }

    /// Delete the repository `owner/name`.
    pub fn delete_repo(&self, owner: &str, name: &str) -> Result<(), ForgejoError> {
        self.expect(
            "DELETE",
            &format!("/repos/{}/{}", encode(owner), encode(name)),
            None,
            &[204, 404],
        )
        .map(drop)
    }

    /// Change repository settings (`default_branch`, `archived`, the units).
    pub fn edit_repo(&self, owner: &str, name: &str, body: &Value) -> Result<(), ForgejoError> {
        self.expect(
            "PATCH",
            &format!("/repos/{}/{}", encode(owner), encode(name)),
            Some(body),
            &[200],
        )
        .map(drop)
    }

    /// Make the file `path` with `content` on `branch` (the contents API): the first commit of an empty repository.
    pub fn create_file(
        &self,
        owner: &str,
        name: &str,
        path: &str,
        content: &str,
        branch: &str,
        message: &str,
    ) -> Result<(), ForgejoError> {
        use base64::Engine as _;
        let body = json!({"content": base64::engine::general_purpose::STANDARD.encode(content), "message": message, "branch": branch, "new_branch": branch});
        self.expect(
            "POST",
            &format!(
                "/repos/{}/{}/contents/{}",
                encode(owner),
                encode(name),
                path
            ),
            Some(&body),
            &[201],
        )
        .map(drop)
    }

    /// Whether `owner/name` has the branch `branch` (one lookup: a records repository's branches are never deleted, so
    /// listing them would page without end).
    pub fn has_branch(&self, owner: &str, name: &str, branch: &str) -> Result<bool, ForgejoError> {
        let (status, _) = self.expect(
            "GET",
            &format!(
                "/repos/{}/{}/branches/{}",
                encode(owner),
                encode(name),
                encode(branch)
            ),
            None,
            &[200, 404],
        )?;
        Ok(status == 200)
    }

    /// The first commits of `branch` in `owner/name`, newest first: (sha, message), at most `limit`.
    pub fn commits(
        &self,
        owner: &str,
        name: &str,
        branch: &str,
        limit: usize,
    ) -> Result<Vec<(String, String)>, ForgejoError> {
        let path = format!(
            "/repos/{}/{}/commits?sha={}&limit={limit}&stat=false&verification=false&files=false",
            encode(owner),
            encode(name),
            encode(branch)
        );
        let (status, value) = self.expect("GET", &path, None, &[200, 404, 409])?;
        if status != 200 {
            return Ok(Vec::new());
        }
        Ok(value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|commit| {
                Some((
                    commit["sha"].as_str()?.to_string(),
                    commit["commit"]["message"].as_str()?.to_string(),
                ))
            })
            .collect())
    }

    /// Give `user` write access to `owner/name`.
    pub fn add_collaborator(
        &self,
        owner: &str,
        name: &str,
        user: &str,
    ) -> Result<(), ForgejoError> {
        self.expect(
            "PUT",
            &format!(
                "/repos/{}/{}/collaborators/{}",
                encode(owner),
                encode(name),
                encode(user)
            ),
            Some(&json!({"permission": "write"})),
            &[204],
        )
        .map(drop)
    }

    /// The protection rule `rule` of `owner/name`, or `None`.
    pub fn protection(
        &self,
        owner: &str,
        name: &str,
        rule: &str,
    ) -> Result<Option<Value>, ForgejoError> {
        let (status, value) = self.expect(
            "GET",
            &format!(
                "/repos/{}/{}/branch_protections/{}",
                encode(owner),
                encode(name),
                encode(rule)
            ),
            None,
            &[200, 404],
        )?;
        Ok((status == 200).then_some(value))
    }

    /// Make the rule, or bring the rule Forgejo holds in line with it.
    pub fn ensure_protection(
        &self,
        owner: &str,
        name: &str,
        rule: &Rule,
    ) -> Result<(), ForgejoError> {
        match self.protection(owner, name, &rule.name)? {
            Some(held) if rule.matches(&held) => Ok(()),
            Some(_) => self
                .expect(
                    "PATCH",
                    &format!(
                        "/repos/{}/{}/branch_protections/{}",
                        encode(owner),
                        encode(name),
                        encode(&rule.name)
                    ),
                    Some(&rule.body()),
                    &[200],
                )
                .map(drop),
            None => self
                .expect(
                    "POST",
                    &format!(
                        "/repos/{}/{}/branch_protections",
                        encode(owner),
                        encode(name)
                    ),
                    Some(&rule.body()),
                    &[201],
                )
                .map(drop),
        }
    }

    /// The repositories of the organization `org`: their names.
    pub fn org_repos(&self, org: &str) -> Result<Vec<String>, ForgejoError> {
        let mut names = Vec::new();
        for page in 1.. {
            let (_, value) = self.expect(
                "GET",
                &format!("/orgs/{}/repos?limit=50&page={page}", encode(org)),
                None,
                &[200],
            )?;
            let found: Vec<String> = value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|repo| repo["name"].as_str().map(str::to_string))
                .collect();
            let done = found.len() < 50;
            names.extend(found);
            if done {
                break;
            }
        }
        Ok(names)
    }
}
