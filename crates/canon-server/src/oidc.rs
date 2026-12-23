//! The CI identity: a JWT verified against its issuer's published keys, by one verification for both kinds of issuer.
//!
//! - GitHub Actions (`https://token.actions.githubusercontent.com`, RS256, keys found by issuer discovery). A debug build
//!   reads `CANON_SERVER_TEST_OIDC_ISSUER` instead, so a test drives the real server with its own issuer; a release build
//!   has no such variable.
//! - The `jwt` entries of the settings file (RS256 or ES256, keys read from the entry's `jwksUrl`).
//!
//! Keys are read at each exchange and never kept: an added key is accepted and a removed one refused at once.

use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::config::{is_name, Algorithm, Config, JwtIssuer};

/// GitHub Actions' issuer.
pub const GITHUB_ISSUER: &str = "https://token.actions.githubusercontent.com";

/// The issuer the server trusts.
pub fn issuer() -> String {
    #[cfg(debug_assertions)]
    {
        if let Some(test) = std::env::var("CANON_SERVER_TEST_OIDC_ISSUER")
            .ok()
            .filter(|value| !value.is_empty())
        {
            return test.trim_end_matches('/').to_string();
        }
    }
    GITHUB_ISSUER.to_string()
}

/// Why a token is not accepted.
#[derive(Debug, PartialEq, Eq)]
pub enum Rejected {
    /// The signature, the issuer, the audience or the form is wrong: `INVALID`.
    Invalid(String),
    /// Past `exp`: `EXPIRED`.
    Expired,
    /// The issuer's keys could not be read: the token cannot be judged (`UPSTREAM_UNAVAILABLE`).
    Unavailable(String),
}

/// The claims the server reads from a verified token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claims {
    /// `<owner>/<name>` on GitHub.
    pub repository: String,
    pub repository_owner: String,
    /// `refs/heads/<branch>`, `refs/pull/<n>/merge`, ...
    pub git_ref: String,
    pub event_name: String,
}

/// What a verified token of a `jwt` entry says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JwtClaims {
    /// The entry's issuer.
    pub issuer: String,
    /// `sub`, for the log only.
    pub subject: Option<String>,
    /// The organization the entry's `organizationClaim` names, as the token spells it.
    pub organization: String,
    /// Whether the entry's land claim equals its land value.
    pub lands: bool,
}

/// A verified identity token, by the kind of its issuer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identity {
    Actions(Claims),
    Jwt(JwtClaims),
}

fn decode(part: &str) -> Result<Vec<u8>, Rejected> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(part.trim_end_matches('='))
        .map_err(|e| Rejected::Invalid(format!("not base64url: {e}")))
}

/// A public key of a JWKS.
enum PublicKey {
    Rsa {
        n: Vec<u8>,
        e: Vec<u8>,
    },
    /// The uncompressed point of a P-256 key.
    P256(Vec<u8>),
}

impl PublicKey {
    /// The key `jwk` describes, `None` for another type or a broken one.
    fn read(jwk: &Value) -> Option<PublicKey> {
        let part = |name: &str| jwk[name].as_str().and_then(|text| decode(text).ok());
        match jwk["kty"].as_str()? {
            "RSA" => Some(PublicKey::Rsa {
                n: part("n")?,
                e: part("e")?,
            }),
            "EC" if jwk["crv"] == "P-256" => {
                let (x, y) = (part("x")?, part("y")?);
                (x.len() == 32 && y.len() == 32)
                    .then(|| PublicKey::P256([&[4_u8][..], &x, &y].concat()))
            }
            _ => None,
        }
    }

    /// Whether a signature of `algorithm` can be verified with this key: the type, and for RSA 2048 to 8192 bits.
    fn fits(&self, algorithm: Algorithm) -> bool {
        match (self, algorithm) {
            (PublicKey::Rsa { n, .. }, Algorithm::Rs256) => {
                (256..=1024).contains(&n.len()) && n[0] != 0
            }
            (PublicKey::P256(_), Algorithm::Es256) => true,
            _ => false,
        }
    }

    fn verifies(&self, algorithm: Algorithm, signed: &[u8], signature: &[u8]) -> bool {
        match (self, algorithm) {
            (PublicKey::Rsa { n, e }, Algorithm::Rs256) => {
                ring::signature::RsaPublicKeyComponents { n, e }
                    .verify(
                        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
                        signed,
                        signature,
                    )
                    .is_ok()
            }
            (PublicKey::P256(point), Algorithm::Es256) => ring::signature::UnparsedPublicKey::new(
                &ring::signature::ECDSA_P256_SHA256_FIXED,
                point,
            )
            .verify(signed, signature)
            .is_ok(),
            _ => false,
        }
    }
}

/// Whether what `jwk` says about itself allows it to verify `algorithm`.
fn signs(jwk: &Value, algorithm: Algorithm) -> bool {
    jwk.get("use").is_none_or(|used| used == "sig")
        && jwk.get("alg").is_none_or(|alg| alg == algorithm.name())
        && jwk.get("key_ops").is_none_or(|ops| {
            ops.as_array()
                .is_some_and(|ops| ops.iter().any(|op| op == "verify"))
        })
}

/// The JSON document at `url`, or why it cannot be read. `redirects` is how many the server may send.
fn fetch(url: &str, redirects: u32) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(redirects)
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("answered {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json::<Value>()
        .map_err(|e| e.to_string())
}

/// The keys of GitHub Actions' issuer, found by discovery.
fn actions_keys(issuer: &str) -> Result<Vec<Value>, Rejected> {
    let read =
        |url: &str| fetch(url, 10).map_err(|why| Rejected::Unavailable(format!("{url}: {why}")));
    let discovery = read(&format!("{issuer}/.well-known/openid-configuration"))?;
    let jwks_uri = discovery["jwks_uri"]
        .as_str()
        .ok_or_else(|| Rejected::Unavailable("the issuer names no jwks_uri".to_string()))?;
    let jwks = read(jwks_uri)?;
    Ok(jwks["keys"].as_array().cloned().unwrap_or_default())
}

/// The keys at the address of `entry`. A redirect is not followed: the operator named this address.
fn entry_keys(entry: &JwtIssuer) -> Result<Vec<Value>, String> {
    let mut jwks = fetch(&entry.jwks_url, 0)?;
    match jwks.get_mut("keys").map(Value::take) {
        Some(Value::Array(keys)) => Ok(keys),
        _ => Err("the answer holds no `keys` list".to_string()),
    }
}

/// Whether the address of `entry` serves a key with a key id that fits an allowed algorithm: what was found, or the cause.
///
/// # Errors
/// The address cannot be read, or serves no such key.
pub fn probe(entry: &JwtIssuer) -> Result<String, String> {
    let keys = entry_keys(entry)?;
    let usable = keys
        .iter()
        .filter(|jwk| {
            jwk["kid"].as_str().is_some_and(|kid| !kid.is_empty())
                && PublicKey::read(jwk).is_some_and(|key| {
                    entry
                        .algorithms
                        .iter()
                        .any(|algorithm| key.fits(*algorithm) && signs(jwk, *algorithm))
                })
        })
        .count();
    if usable == 0 {
        let allowed: Vec<&str> = entry
            .algorithms
            .iter()
            .copied()
            .map(Algorithm::name)
            .collect();
        return Err(format!(
            "serves no signing key with a key id for {}",
            allowed.join(" or ")
        ));
    }
    Ok(format!("{usable} usable key(s)"))
}

/// What a token is held to.
struct Rules<'a> {
    issuer: &'a str,
    audience: &'a str,
    algorithms: &'a [Algorithm],
    /// The rules of a `jwt` entry: the header names its key and no critical extension, the key says nothing against
    /// signing, `exp` is there, and `nbf` has no leeway. GitHub Actions' tokens are judged as before these entries.
    strict: bool,
}

/// The one verification of every identity token: its claims, once the signature, `iss`, `aud`, `exp` and `nbf` hold.
/// `keys` is asked only for a token whose header passes.
fn verified(
    token: &str,
    rules: &Rules<'_>,
    keys: impl FnOnce() -> Result<Vec<Value>, Rejected>,
    now: i64,
) -> Result<Value, Rejected> {
    let parts: Vec<&str> = token.split('.').collect();
    let [head, body, signature] = parts.as_slice() else {
        return Err(Rejected::Invalid("not a JWT of three parts".to_string()));
    };
    let header: Value = serde_json::from_slice(&decode(head)?)
        .map_err(|e| Rejected::Invalid(format!("the header is not JSON: {e}")))?;
    let Some(algorithm) = header["alg"]
        .as_str()
        .and_then(Algorithm::named)
        .filter(|algorithm| rules.algorithms.contains(algorithm))
    else {
        let allowed: Vec<&str> = rules
            .algorithms
            .iter()
            .copied()
            .map(Algorithm::name)
            .collect();
        return Err(Rejected::Invalid(format!(
            "the token is not signed {}",
            allowed.join(" or ")
        )));
    };
    let kid = header["kid"].as_str().unwrap_or_default();
    if rules.strict && kid.is_empty() {
        return Err(Rejected::Invalid(
            "the token names no key (`kid`)".to_string(),
        ));
    }
    if rules.strict && header.get("crit").is_some() {
        return Err(Rejected::Invalid(
            "the token's header has critical extensions".to_string(),
        ));
    }
    let signed = format!("{head}.{body}");
    let signature = decode(signature)?;
    let holds = keys()?
        .iter()
        .filter(|jwk| kid.is_empty() || jwk["kid"].as_str() == Some(kid))
        .filter(|jwk| !rules.strict || signs(jwk, algorithm))
        .filter_map(PublicKey::read)
        .any(|key| key.verifies(algorithm, signed.as_bytes(), &signature));
    if !holds {
        return Err(Rejected::Invalid(
            "the signature does not verify with the issuer's keys".to_string(),
        ));
    }
    let claims: Value = serde_json::from_slice(&decode(body)?)
        .map_err(|e| Rejected::Invalid(format!("the claims are not JSON: {e}")))?;
    if claims["iss"].as_str() != Some(rules.issuer) {
        return Err(Rejected::Invalid(format!(
            "the issuer is not {}",
            rules.issuer
        )));
    }
    let audience_matches = match &claims["aud"] {
        Value::String(aud) => aud == rules.audience,
        Value::Array(list) => list.iter().any(|aud| aud.as_str() == Some(rules.audience)),
        _ => false,
    };
    if !audience_matches {
        return Err(Rejected::Invalid(format!(
            "the audience is not {}",
            rules.audience
        )));
    }
    match claims["exp"].as_i64() {
        Some(exp) if exp > now => {}
        None if rules.strict => {
            return Err(Rejected::Invalid(
                "the token has no `exp` in whole seconds".to_string(),
            ))
        }
        _ => return Err(Rejected::Expired),
    }
    let early = match claims.get("nbf") {
        None => false,
        Some(nbf) if rules.strict => nbf.as_i64().is_none_or(|nbf| nbf > now),
        Some(nbf) => nbf.as_i64().is_some_and(|nbf| nbf > now + 60),
    };
    if early {
        return Err(Rejected::Invalid("the token is not valid yet".to_string()));
    }
    Ok(claims)
}

/// The `jwt` entry whose issuer `token` says is its own, and its place in `issuers`. Nothing is verified: this only picks
/// the rules the token is then held to.
pub fn entry_of<'a>(token: &str, issuers: &'a [JwtIssuer]) -> Option<(usize, &'a JwtIssuer)> {
    if issuers.is_empty() {
        return None;
    }
    let body = decode(token.split('.').nth(1)?).ok()?;
    let claims: Value = serde_json::from_slice(&body).ok()?;
    let named = claims["iss"].as_str()?;
    issuers
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.issuer == named)
}

fn jwt(token: &str, entry: &JwtIssuer, now: i64) -> Result<JwtClaims, Rejected> {
    let rules = Rules {
        issuer: &entry.issuer,
        audience: &entry.audience,
        algorithms: &entry.algorithms,
        strict: true,
    };
    let keys = || {
        entry_keys(entry).map_err(|why| {
            // the address is the operator's: the log names it, the answer does not
            eprintln!(
                "{}",
                json!({"event": "jwks", "issuer": entry.issuer, "jwksUrl": entry.jwks_url, "error": why})
            );
            Rejected::Unavailable(format!("the keys of {} cannot be read", entry.issuer))
        })
    };
    let claims = verified(token, &rules, keys, now)?;
    let organization = claims[&entry.organization_claim]
        .as_str()
        .filter(|name| is_name(name))
        .ok_or_else(|| {
            Rejected::Invalid(format!(
                "the token's `{}` claim names no organization",
                entry.organization_claim
            ))
        })?;
    Ok(JwtClaims {
        issuer: entry.issuer.clone(),
        subject: claims["sub"].as_str().map(str::to_string),
        organization: organization.to_string(),
        lands: entry
            .land
            .as_ref()
            .is_some_and(|land| claims[&land.claim].as_str() == Some(land.value.as_str())),
    })
}

/// A token of GitHub Actions for the audience `audience`.
fn actions(token: &str, audience: &str, now: i64) -> Result<Claims, Rejected> {
    let issuer = issuer();
    let rules = Rules {
        issuer: &issuer,
        audience,
        algorithms: &[Algorithm::Rs256],
        strict: false,
    };
    let claims = verified(token, &rules, || actions_keys(&issuer), now)?;
    let text = |name: &str| {
        claims[name]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| Rejected::Invalid(format!("the token has no `{name}` claim")))
    };
    Ok(Claims {
        repository: text("repository")?,
        repository_owner: text("repository_owner")?,
        git_ref: text("ref")?,
        event_name: text("event_name")?,
    })
}

/// Verify `token` at the time `now` (unix seconds): by the `jwt` entry of its issuer, else, with GitHub Actions
/// configured, as a GitHub Actions token.
///
/// # Errors
/// [`Rejected`].
pub fn verify(token: &str, config: &Config, now: i64) -> Result<Identity, Rejected> {
    if let Some((_, entry)) = entry_of(token, &config.jwt) {
        return jwt(token, entry, now).map(Identity::Jwt);
    }
    if config.github_actions {
        return actions(token, &config.url, now).map(Identity::Actions);
    }
    Err(Rejected::Invalid(
        "the issuer is not one this server trusts".to_string(),
    ))
}
