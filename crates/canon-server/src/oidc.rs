//! Identity tokens: a JWT verified against its issuer's published keys. A person's ID token of the single sign-on and
//! GitHub Actions' token of a CI job go through this one verification.
//!
//! A debug build reads `CANON_SERVER_TEST_OIDC_ISSUER` in place of GitHub Actions' issuer, so a test drives the real
//! server with its own issuer; a release build has no such variable.
//!
//! Keys are kept for five minutes and read again when a token names one that is not held.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::Value;

/// GitHub Actions' issuer.
const GITHUB_ISSUER: &str = "https://token.actions.githubusercontent.com";

/// The issuer of CI identity tokens the server trusts.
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

/// What a token is held to.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
    /// Where the keys are. `None`: named by the issuer's discovery document.
    pub jwks_url: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Algorithm {
    Rs256,
    Es256,
}

impl Algorithm {
    fn named(name: &str) -> Option<Algorithm> {
        match name {
            "RS256" => Some(Algorithm::Rs256),
            "ES256" => Some(Algorithm::Es256),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Algorithm::Rs256 => "RS256",
            Algorithm::Es256 => "ES256",
        }
    }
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

/// The JSON document at `url`. `redirects` is how many the server may send.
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

/// The keys of `expected`'s issuer, from its own address or the one its discovery document names.
fn read_keys(expected: &Expected<'_>) -> Result<Vec<Value>, String> {
    let at =
        |url: &str, redirects: u32| fetch(url, redirects).map_err(|why| format!("{url}: {why}"));
    let mut jwks = match expected.jwks_url {
        // a redirect is not followed: the operator named this address
        Some(url) => at(url, 0)?,
        None => {
            let discovery = at(
                &format!(
                    "{}/.well-known/openid-configuration",
                    expected.issuer.trim_end_matches('/')
                ),
                10,
            )?;
            let url = discovery["jwks_uri"]
                .as_str()
                .ok_or("the issuer names no jwks_uri")?;
            at(url, 10)?
        }
    };
    match jwks.get_mut("keys").map(Value::take) {
        Some(Value::Array(keys)) => Ok(keys),
        _ => Err("the answer holds no `keys` list".to_string()),
    }
}

/// How long read keys are used.
const KEEP: Duration = Duration::from_secs(300);
/// The soonest keys are read again for a key id that is not held: a token anyone can make starts a read.
const AGAIN: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct Held {
    read: Instant,
    keys: Arc<Vec<Value>>,
}

/// The issuers' keys, as last read, by issuer.
#[derive(Debug, Default)]
pub struct Keys(Mutex<HashMap<String, Held>>);

impl Keys {
    fn of(&self, expected: &Expected<'_>, kid: &str) -> Result<Arc<Vec<Value>>, Rejected> {
        // a poisoned map holds whole entries only, so it is still good
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = held.get(expected.issuer) {
            let age = entry.read.elapsed();
            let has = entry
                .keys
                .iter()
                .any(|jwk| jwk["kid"].as_str() == Some(kid));
            if age < KEEP && (has || age < AGAIN) {
                return Ok(Arc::clone(&entry.keys));
            }
        }
        // no lock while reading: an issuer that does not answer delays no other one
        drop(held);
        let keys = Arc::new(read_keys(expected).map_err(|why| {
            // the address is the operator's: the log names it, the answer does not
            eprintln!(
                "{}",
                serde_json::json!({"event": "jwks", "issuer": expected.issuer, "error": why})
            );
            Rejected::Unavailable(format!("the keys of {} cannot be read", expected.issuer))
        })?);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                expected.issuer.to_string(),
                Held {
                    read: Instant::now(),
                    keys: Arc::clone(&keys),
                },
            );
        Ok(keys)
    }
}

/// The claims of `token`, once its signature, `iss`, `aud`, `exp` and `nbf` hold at the time `now` (unix seconds).
///
/// # Errors
/// [`Rejected`].
pub fn verify(
    token: &str,
    expected: &Expected<'_>,
    keys: &Keys,
    now: i64,
) -> Result<Value, Rejected> {
    let mut parts = token.split('.');
    let (Some(head), Some(body), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(Rejected::Invalid("not a JWT of three parts".to_string()));
    };
    let header: Value = serde_json::from_slice(&decode(head)?)
        .map_err(|e| Rejected::Invalid(format!("the header is not JSON: {e}")))?;
    let Some(algorithm) = header["alg"].as_str().and_then(Algorithm::named) else {
        return Err(Rejected::Invalid(
            "the token is not signed RS256 or ES256".to_string(),
        ));
    };
    let Some(kid) = header["kid"].as_str().filter(|kid| !kid.is_empty()) else {
        return Err(Rejected::Invalid(
            "the token names no key (`kid`)".to_string(),
        ));
    };
    if header.get("crit").is_some() {
        return Err(Rejected::Invalid(
            "the token's header has critical extensions".to_string(),
        ));
    }
    let signed = &token[..head.len() + 1 + body.len()];
    let signature = decode(signature)?;
    let holds = keys
        .of(expected, kid)?
        .iter()
        .filter(|jwk| jwk["kid"].as_str() == Some(kid) && signs(jwk, algorithm))
        .filter_map(PublicKey::read)
        .any(|key| key.verifies(algorithm, signed.as_bytes(), &signature));
    if !holds {
        return Err(Rejected::Invalid(
            "the signature does not verify with the issuer's keys".to_string(),
        ));
    }
    let claims: Value = serde_json::from_slice(&decode(body)?)
        .map_err(|e| Rejected::Invalid(format!("the claims are not JSON: {e}")))?;
    if claims["iss"].as_str() != Some(expected.issuer) {
        return Err(Rejected::Invalid(format!(
            "the issuer is not {}",
            expected.issuer
        )));
    }
    let audience_matches = match &claims["aud"] {
        Value::String(aud) => aud == expected.audience,
        Value::Array(list) => list
            .iter()
            .any(|aud| aud.as_str() == Some(expected.audience)),
        _ => false,
    };
    if !audience_matches {
        return Err(Rejected::Invalid(format!(
            "the audience is not {}",
            expected.audience
        )));
    }
    match claims["exp"].as_i64() {
        Some(exp) if exp > now => {}
        Some(_) => return Err(Rejected::Expired),
        None => {
            return Err(Rejected::Invalid(
                "the token has no `exp` in whole seconds".to_string(),
            ))
        }
    }
    // a minute for a clock that runs ahead of this one
    if claims
        .get("nbf")
        .is_some_and(|nbf| nbf.as_i64().is_none_or(|nbf| nbf > now + 60))
    {
        return Err(Rejected::Invalid("the token is not valid yet".to_string()));
    }
    Ok(claims)
}
