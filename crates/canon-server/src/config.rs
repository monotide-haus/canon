//! The canon server's settings file (YAML), one file for the chart and the compose setup:
//!
//! ```yaml
//! url: https://canon.example.com          # the server's outside address; the audience of CI identity tokens
//! forgejo:
//!   url: http://forgejo:3000              # where the server reaches Forgejo
//!   adminTokenFile: /var/lib/canon/admin-token
//!   ciAccount: canon-ci
//!   landAccount: canon-land
//! owners: [acme]                          # the owners served, each a Forgejo organization of the same name
//! ci:                                     # whose identity tokens are exchanged
//!   - {kind: github-actions}
//!   - kind: jwt                           # an issuer of your own; every key except `land` is required
//!     issuer: runner.example              # the token's `iss`
//!     audience: canon-server              # the token's `aud`, or one of them
//!     jwksUrl: http://id.internal/jwks.json
//!     algorithms: [ES256]                 # from RS256, ES256
//!     organizationClaim: org              # the claim naming the organization
//!     land: {claim: purpose, value: merge}
//! tokenTtl: 1h
//! enableTokenTtl: 10m
//! ```
//!
//! Sign-in sources and quotas are Forgejo's own settings, not this file's.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_yaml::{Mapping, Value};

use crate::oidc;

/// Why the settings file cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not a valid settings file: {source}")]
    Parse {
        path: String,
        source: serde_yaml::Error,
    },
    #[error("{path}: `{field}` {problem}")]
    Invalid {
        path: String,
        field: String,
        problem: String,
    },
}

/// A signature algorithm a `jwt` entry may allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    Rs256,
    Es256,
}

impl Algorithm {
    /// The algorithm's `alg` name.
    pub fn name(self) -> &'static str {
        match self {
            Algorithm::Rs256 => "RS256",
            Algorithm::Es256 => "ES256",
        }
    }

    /// The algorithm of the `alg` name `name`; `None` for every other one, `none` and the symmetric ones included.
    pub fn named(name: &str) -> Option<Algorithm> {
        match name {
            "RS256" => Some(Algorithm::Rs256),
            "ES256" => Some(Algorithm::Es256),
            _ => None,
        }
    }
}

/// The claim and value whose token gets the land account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandClaim {
    pub claim: String,
    pub value: String,
}

/// A `jwt` entry of `ci`: an issuer the operator named. It may speak for every owner of `owners`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JwtIssuer {
    /// The token's `iss`, compared exactly.
    pub issuer: String,
    pub audience: String,
    /// Where the public keys are read, at each exchange.
    pub jwks_url: String,
    pub algorithms: Vec<Algorithm>,
    pub organization_claim: String,
    pub land: Option<LandClaim>,
}

/// Whether `name` is a Forgejo user or organization name.
pub(crate) fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The key of a `ci` entry that is wrong, and what is wrong with it.
type Bad = (String, String);

fn bad(key: impl Into<String>, problem: impl Into<String>) -> Bad {
    (key.into(), problem.into())
}

/// Every key of `mapping`, which `at` names, is one of `allowed`.
fn only(mapping: &Mapping, at: &str, allowed: &[&str]) -> Result<(), Bad> {
    for key in mapping.keys() {
        let name = key.as_str();
        if !name.is_some_and(|name| allowed.contains(&name)) {
            let name = name.map_or_else(|| format!("{key:?}"), str::to_string);
            return Err(bad(format!("{at}.{name}"), "is not a known key"));
        }
    }
    Ok(())
}

/// The non-empty string at `key` of `mapping`, which `at` names.
fn text(mapping: &Mapping, at: &str, key: &str) -> Result<String, Bad> {
    let problem = match mapping.get(key) {
        None => "is missing",
        Some(value) => match value.as_str() {
            Some(text) if !text.trim().is_empty() => return Ok(text.to_string()),
            Some(_) => "is empty",
            None => "is not a string",
        },
    };
    Err(bad(format!("{at}.{key}"), problem))
}

fn jwt_issuer(entry: &Mapping, at: &str) -> Result<JwtIssuer, Bad> {
    only(
        entry,
        at,
        &[
            "kind",
            "issuer",
            "audience",
            "jwksUrl",
            "algorithms",
            "organizationClaim",
            "land",
        ],
    )?;
    let issuer = text(entry, at, "issuer")?;
    if [oidc::GITHUB_ISSUER, oidc::issuer().as_str()]
        .iter()
        .any(|github| same_issuer(github, &issuer))
    {
        return Err(bad(
            format!("{at}.issuer"),
            "is GitHub Actions' issuer: use `kind: github-actions`",
        ));
    }
    let audience = text(entry, at, "audience")?;
    let jwks_url = text(entry, at, "jwksUrl")?;
    // the address is shown in the check and the log, so it carries no credential
    let authority = jwks_url
        .split_once("://")
        .map_or("", |(_, rest)| rest.split('/').next().unwrap_or_default());
    if !is_http_url(&jwks_url) || authority.contains('@') || jwks_url.contains(char::is_whitespace)
    {
        return Err(bad(
            format!("{at}.jwksUrl"),
            "is not an http(s) URL without user information",
        ));
    }
    let invalid_algorithms = || {
        bad(
            format!("{at}.algorithms"),
            "is not a list of one or more of RS256, ES256",
        )
    };
    let algorithms = match entry.get("algorithms") {
        None => return Err(bad(format!("{at}.algorithms"), "is missing")),
        Some(value) => value
            .as_sequence()
            .filter(|list| !list.is_empty())
            .ok_or_else(invalid_algorithms)?
            .iter()
            .map(|name| {
                name.as_str()
                    .and_then(Algorithm::named)
                    .ok_or_else(invalid_algorithms)
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    let organization_claim = text(entry, at, "organizationClaim")?;
    let land = match entry.get("land") {
        None => None,
        Some(value) => {
            let at = format!("{at}.land");
            let land = value
                .as_mapping()
                .ok_or_else(|| bad(at.as_str(), "is not `{claim: <name>, value: <text>}`"))?;
            only(land, &at, &["claim", "value"])?;
            Some(LandClaim {
                claim: text(land, &at, "claim")?,
                value: text(land, &at, "value")?,
            })
        }
    };
    Ok(JwtIssuer {
        issuer,
        audience,
        jwks_url,
        algorithms,
        organization_claim,
        land,
    })
}

fn same_issuer(left: &str, right: &str) -> bool {
    left.trim_end_matches('/')
        .eq_ignore_ascii_case(right.trim_end_matches('/'))
}

/// The `ci` list: whether it takes GitHub Actions, and its `jwt` entries.
fn ci(entries: &[Value]) -> Result<(bool, Vec<JwtIssuer>), Bad> {
    let mut github_actions = false;
    let mut issuers: Vec<JwtIssuer> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let at = format!("ci[{index}]");
        let entry = entry
            .as_mapping()
            .ok_or_else(|| bad(at.as_str(), "is not a mapping with a `kind`"))?;
        match text(entry, &at, "kind")?.as_str() {
            "github-actions" => {
                only(entry, &at, &["kind"])?;
                github_actions = true;
            }
            "jwt" => {
                let issuer = jwt_issuer(entry, &at)?;
                if issuers
                    .iter()
                    .any(|held| same_issuer(&held.issuer, &issuer.issuer))
                {
                    return Err(bad(
                        format!("{at}.issuer"),
                        "is the issuer of an earlier entry too",
                    ));
                }
                issuers.push(issuer);
            }
            _ => {
                return Err(bad(
                    format!("{at}.kind"),
                    "is not `github-actions` or `jwt`",
                ))
            }
        }
    }
    Ok((github_actions, issuers))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForgejoFile {
    url: String,
    admin_token_file: PathBuf,
    ci_account: String,
    land_account: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    url: String,
    forgejo: ForgejoFile,
    owners: Vec<String>,
    #[serde(default)]
    ci: Vec<Value>,
    #[serde(default)]
    token_ttl: Option<String>,
    #[serde(default)]
    enable_token_ttl: Option<String>,
}

/// The server's settings, resolved.
#[derive(Debug, Clone)]
pub struct Config {
    /// The outside address, without a trailing `/`.
    pub url: String,
    /// Where the server reaches Forgejo, without a trailing `/`.
    pub forgejo_url: String,
    pub admin_token_file: PathBuf,
    pub ci_account: String,
    pub land_account: String,
    /// Lowercase owners, each a Forgejo organization.
    pub owners: Vec<String>,
    pub github_actions: bool,
    /// The `jwt` entries of `ci`, in their order.
    pub jwt: Vec<JwtIssuer>,
    pub token_ttl: Duration,
    pub enable_token_ttl: Duration,
}

/// `30s`, `10m`, `1h`, `2d`: a positive whole number and a unit.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let text = text.trim();
    let unit = text.chars().last()?;
    let number: u64 = text[..text.len() - unit.len_utf8()]
        .parse()
        .ok()
        .filter(|n| *n > 0)?;
    let seconds = match unit {
        's' => number,
        'm' => number.checked_mul(60)?,
        'h' => number.checked_mul(3600)?,
        'd' => number.checked_mul(86_400)?,
        _ => return None,
    };
    Some(Duration::from_secs(seconds))
}

fn is_http_url(text: &str) -> bool {
    text.strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

impl Config {
    /// Read the settings file at `path`.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: shown.clone(),
            source,
        })?;
        Config::parse(&text, &shown)
    }

    /// Read a settings text; `path` names it in an error.
    pub fn parse(text: &str, path: &str) -> Result<Config, ConfigError> {
        let file: File = serde_yaml::from_str(text).map_err(|source| ConfigError::Parse {
            path: path.to_string(),
            source,
        })?;
        let invalid = |field: &str, problem: &str| ConfigError::Invalid {
            path: path.to_string(),
            field: field.to_string(),
            problem: problem.to_string(),
        };
        if !is_http_url(&file.url) {
            return Err(invalid("url", "is not an http(s) URL"));
        }
        if !is_http_url(&file.forgejo.url) {
            return Err(invalid("forgejo.url", "is not an http(s) URL"));
        }
        if !is_name(&file.forgejo.ci_account) {
            return Err(invalid("forgejo.ciAccount", "is not a Forgejo user name"));
        }
        if !is_name(&file.forgejo.land_account)
            || file.forgejo.land_account == file.forgejo.ci_account
        {
            return Err(invalid(
                "forgejo.landAccount",
                "is not a Forgejo user name other than forgejo.ciAccount",
            ));
        }
        if file.owners.is_empty() || !file.owners.iter().all(|owner| is_name(owner)) {
            return Err(invalid(
                "owners",
                "is not a list of one or more Forgejo organization names",
            ));
        }
        let (github_actions, jwt) =
            ci(&file.ci).map_err(|(field, problem)| invalid(&field, &problem))?;
        let ttl = |field: &str, given: Option<String>, default: Duration| match given {
            None => Ok(default),
            Some(text) => parse_duration(&text)
                .ok_or_else(|| invalid(field, "is not a duration such as 10m or 1h")),
        };
        Ok(Config {
            url: file.url.trim_end_matches('/').to_string(),
            forgejo_url: file.forgejo.url.trim_end_matches('/').to_string(),
            admin_token_file: file.forgejo.admin_token_file,
            ci_account: file.forgejo.ci_account,
            land_account: file.forgejo.land_account,
            owners: file
                .owners
                .iter()
                .map(|owner| owner.to_ascii_lowercase())
                .collect(),
            github_actions,
            jwt,
            token_ttl: ttl("tokenTtl", file.token_ttl, Duration::from_secs(3600))?,
            enable_token_ttl: ttl(
                "enableTokenTtl",
                file.enable_token_ttl,
                Duration::from_secs(600),
            )?,
        })
    }

    /// The admin token `prepare` wrote, trimmed.
    pub fn admin_token(&self) -> Result<String, String> {
        let text = std::fs::read_to_string(&self.admin_token_file).map_err(|e| {
            format!(
                "cannot read the admin token file {}: {e}",
                self.admin_token_file.display()
            )
        })?;
        let token = text.trim().to_string();
        if token.is_empty() {
            return Err(format!(
                "the admin token file {} is empty; run `canon-server prepare`",
                self.admin_token_file.display()
            ));
        }
        Ok(token)
    }

    /// Whether the server serves `owner`.
    pub fn serves(&self, owner: &str) -> bool {
        self.owners
            .iter()
            .any(|served| served.eq_ignore_ascii_case(owner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "url: https://canon.example.com/\nforgejo:\n  url: http://forgejo:3000\n  adminTokenFile: /t\n  ciAccount: canon-ci\n  landAccount: canon-land\nowners: [Acme]\nci: [{kind: github-actions}]\n";

    #[test]
    fn the_defaults_are_an_hour_and_ten_minutes_and_owners_are_lowercase() {
        let config = Config::parse(GOOD, "c.yaml").unwrap();
        assert_eq!(
            (config.token_ttl, config.enable_token_ttl),
            (Duration::from_secs(3600), Duration::from_secs(600))
        );
        assert_eq!(config.url, "https://canon.example.com");
        assert!(config.serves("acme") && config.github_actions);
    }

    const JWT: &str = "  - kind: jwt\n    issuer: runner.example\n    audience: canon-server\n    jwksUrl: http://id.internal/jwks.json\n    algorithms: [ES256]\n    organizationClaim: org\n    land: {claim: purpose, value: merge}\n";

    fn with_ci(entries: &str) -> String {
        GOOD.replace(
            "ci: [{kind: github-actions}]\n",
            &format!("ci:\n  - {{kind: github-actions}}\n{entries}"),
        )
    }

    #[test]
    fn remote_ci_jwt_01_a_jwt_entry_is_read_beside_github_actions_and_land_is_optional() {
        let config = Config::parse(&with_ci(JWT), "c.yaml").unwrap();
        assert!(config.github_actions);
        assert_eq!(
            config.jwt,
            [JwtIssuer {
                issuer: "runner.example".into(),
                audience: "canon-server".into(),
                jwks_url: "http://id.internal/jwks.json".into(),
                algorithms: vec![Algorithm::Es256],
                organization_claim: "org".into(),
                land: Some(LandClaim {
                    claim: "purpose".into(),
                    value: "merge".into()
                }),
            }]
        );
        let without = JWT.replace("    land: {claim: purpose, value: merge}\n", "");
        let config = Config::parse(&with_ci(&without), "c.yaml").unwrap();
        assert_eq!(config.jwt[0].land, None);
        // the issuer is only compared, never fetched: any non-empty string
        let url = JWT.replace("runner.example", "http://runner.example");
        let config = Config::parse(&with_ci(&url), "c.yaml").unwrap();
        assert_eq!(config.jwt[0].issuer, "http://runner.example");
        let github = Config::parse(GOOD, "c.yaml").unwrap();
        assert!(github.github_actions && github.jwt.is_empty());
    }

    #[test]
    fn remote_ci_jwt_02_a_bad_entry_stops_the_server_naming_the_entry_and_key() {
        let changed = |from: &str, to: &str| with_ci(&JWT.replace(from, to));
        for (text, field) in [
            (changed("    issuer: runner.example\n", ""), "ci[1].issuer"),
            (changed("runner.example", "''"), "ci[1].issuer"),
            (
                changed(
                    "runner.example",
                    "https://token.actions.githubusercontent.com/",
                ),
                "ci[1].issuer",
            ),
            (
                changed("    audience: canon-server\n", ""),
                "ci[1].audience",
            ),
            (changed("canon-server", "[a]"), "ci[1].audience"),
            (
                changed("    jwksUrl: http://id.internal/jwks.json\n", ""),
                "ci[1].jwksUrl",
            ),
            (
                changed("http://id.internal/jwks.json", "id.internal"),
                "ci[1].jwksUrl",
            ),
            (changed("http://id.", "http://user:pw@id."), "ci[1].jwksUrl"),
            (changed("    algorithms: [ES256]\n", ""), "ci[1].algorithms"),
            (changed("[ES256]", "[]"), "ci[1].algorithms"),
            (changed("[ES256]", "[HS256]"), "ci[1].algorithms"),
            (changed("[ES256]", "[ES256, none]"), "ci[1].algorithms"),
            (
                changed("    organizationClaim: org\n", ""),
                "ci[1].organizationClaim",
            ),
            (changed("value: merge", "value: ''"), "ci[1].land.value"),
            (changed("claim: purpose, ", ""), "ci[1].land.claim"),
            (
                changed("value: merge", "value: merge, more: 1"),
                "ci[1].land.more",
            ),
            (
                changed("    land:", "    owners: [acme]\n    land:"),
                "ci[1].owners",
            ),
            (changed("kind: jwt", "kind: oidc"), "ci[1].kind"),
            (with_ci(&format!("{JWT}{JWT}")), "ci[2].issuer"),
            (
                with_ci("  - {kind: github-actions, issuer: x}\n"),
                "ci[1].issuer",
            ),
            (GOOD.replace("owners: [Acme]", "owners: []"), "owners"),
        ] {
            match Config::parse(&text, "c.yaml") {
                Err(error @ ConfigError::Invalid { .. }) => {
                    let shown = error.to_string();
                    assert!(
                        shown.contains(&format!("`{field}`")),
                        "{field}: {shown}\n{text}"
                    );
                }
                other => panic!("{field}: {other:?}\n{text}"),
            }
        }
    }

    #[test]
    fn remote_ci_jwt_14_the_server_guide_s_entry_is_one_the_server_takes() {
        let guide = include_str!("../../../docs/remote/install.md");
        let block = guide
            .split("```yaml\n")
            .skip(1)
            .filter_map(|rest| rest.split("```").next())
            .find(|block| block.contains("kind: jwt"))
            .expect("the guide shows a `jwt` entry");
        let config = Config::parse(
            &GOOD.replace("ci: [{kind: github-actions}]\n", block),
            "c.yaml",
        )
        .unwrap_or_else(|problem| panic!("{problem}"));
        assert!(config.github_actions && config.jwt.len() == 1);
    }

    #[test]
    fn a_bad_value_names_its_key() {
        for (text, field) in [
            (
                GOOD.replace("tokenTtl", "x")
                    .replace("ci: [", "tokenTtl: soon\nci: ["),
                "tokenTtl",
            ),
            (
                GOOD.replace("landAccount: canon-land", "landAccount: canon-ci"),
                "forgejo.landAccount",
            ),
            (GOOD.replace("owners: [Acme]", "owners: []"), "owners"),
            (
                GOOD.replace("url: https://canon.example.com/", "url: canon"),
                "url",
            ),
        ] {
            match Config::parse(&text, "c.yaml") {
                Err(ConfigError::Invalid { field: found, .. }) => {
                    assert_eq!(found, field, "{text}");
                }
                other => panic!("{text}: {other:?}"),
            }
        }
        assert!(matches!(
            Config::parse(&format!("{GOOD}quota: 3\n"), "c.yaml"),
            Err(ConfigError::Parse { .. })
        ));
    }
}
