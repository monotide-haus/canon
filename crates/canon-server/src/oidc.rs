//! Identity tokens: a JWT verified against its issuer's published keys. A person's ID token of the single sign-on,
//! GitHub Actions' token of a CI job and a platform's token of a pod go through this one verification.
//!
//! Keys are kept for five minutes and read again when a token names one that is not held.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::Value;
use ureq::tls::{parse_pem, PemItem, RootCerts, TlsConfig};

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
    /// A file with the bearer token `jwks_url` is read with.
    pub token_file: Option<&'a Path>,
    /// A file with the only certificate authorities trusted for `jwks_url`.
    pub ca_file: Option<&'a Path>,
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

/// The JSON document at `url`. `redirects` is how many the server may send; `token_file` and `ca_file` are those of
/// [`Expected`], both read now, since the platform rewrites them.
fn fetch(
    url: &str,
    redirects: u32,
    token_file: Option<&Path>,
    ca_file: Option<&Path>,
) -> Result<Value, String> {
    let read = |file: &Path| {
        std::fs::read_to_string(file)
            .map_err(|problem| format!("cannot read {}: {problem}", file.display()))
    };
    let mut config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(redirects)
        .http_status_as_error(false);
    // what takes a token or an authority of its own is asked directly: a proxy would be told the token
    if token_file.is_some() || ca_file.is_some() {
        config = config.proxy(None);
    }
    if let Some(file) = ca_file {
        let pem = read(file)?;
        let authorities = parse_pem(pem.as_bytes())
            .filter_map(|item| match item {
                Ok(PemItem::Certificate(certificate)) => Some(Ok(certificate)),
                Ok(_) => None,
                Err(problem) => Some(Err(format!("{}: {problem}", file.display()))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        config = config.tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::Specific(Arc::new(authorities)))
                .build(),
        );
    }
    let agent: ureq::Agent = config.build().into();
    let mut request = agent.get(url);
    if let Some(file) = token_file {
        request = request.header("Authorization", format!("Bearer {}", read(file)?.trim()));
    }
    let mut response = request.call().map_err(|e| e.to_string())?;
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
    let at = |url: &str, redirects: u32, token_file, ca_file| {
        fetch(url, redirects, token_file, ca_file).map_err(|why| format!("{url}: {why}"))
    };
    // a redirect of the address the operator named is not followed, and what reads it is for that address alone
    let mut jwks = if let Some(url) = expected.jwks_url {
        at(url, 0, expected.token_file, expected.ca_file)?
    } else {
        let discovery = at(
            &format!(
                "{}/.well-known/openid-configuration",
                expected.issuer.trim_end_matches('/')
            ),
            10,
            None,
            None,
        )?;
        let url = discovery["jwks_uri"]
            .as_str()
            .ok_or("the issuer names no jwks_uri")?;
        at(url, 10, None, None)?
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

/// The `iss` that `token` claims, before anything of it is verified: it says only what to verify it against.
#[must_use]
pub fn claimed_issuer(token: &str) -> Option<String> {
    let claims: Value = serde_json::from_slice(&decode(token.split('.').nth(1)?).ok()?).ok()?;
    claims["iss"].as_str().map(str::to_string)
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

#[cfg(test)]
mod tests {
    use super::*;

    // signed once with a key that was then thrown away
    const N: &str = "oXWz9l4j9of425fqQitDIhganxlBRcd-gw1r9L8suB79p3uOokxdjqwQRNZQuiVG7kaekDmMmdv7bcFa6uK8vdvnaHwkzyJBz_oS0ZO-U-MMZkJt3kHvze_Xs8jSFLxUu4vUSHnuCmrOGwr7D1y9C3u2ruNRtwAg6A8IAWWpjFWTUYnMIhATeCR0cYTJ3x804-IaZFNl_7KRqkntq5IFx6en-SlEmpsSgJjLS9ffV1QZNHX5rRWIL4jOvVypYHPehSHykYwjgMCnDEZBIaG-jLTpqwAkLj_Nay709B5Dl08Bj3W9uOex0iNLbbtIChBAKAmlnKp-64AMJ28hA-OPGw";
    const HEADER: &str = "eyJhbGciOiJSUzI1NiIsImtpZCI6InIxIn0";
    const CLAIMS: &str = "eyJpc3MiOiJodHRwczovL2lkLmV4YW1wbGUuY29tIiwiYXVkIjoiY2Fub24iLCJzdWIiOiJzdWItYW5hIiwiZXhwIjoyMDAwMDAwMDAwfQ";
    /// The same claims for another `sub`, which the signature does not cover.
    const OTHER_CLAIMS: &str = "eyJpc3MiOiJodHRwczovL2lkLmV4YW1wbGUuY29tIiwiYXVkIjoiY2Fub24iLCJzdWIiOiJzdWItYm8iLCJleHAiOjIwMDAwMDAwMDB9";
    const SIGNATURE: &str = "ZXaR2xdZGJG0YYyVYwtaF1TDk5I9RQ0S1hFd5z1WJIn5Z7QJZ5w5LySWlxo_0FYUNGKgv0eyQqnEMItvI84N9RJ9bv3dlbX8KKKmgugMtwx9EGkKQmlV87BaazFL53XXWYSRzelPs9QnJD3BWjGLhJ6DvxIjvAK4Q3Hgs9YWB1keXKHT-cLOUWEzKkRsSKubaFPNCQeyjywPNT3PXGicJKbZk_ep-8-gx1W0Ibrz-PR5YEdNdhY1AuBchs2OdsrD_jeFHgkt3e9zydUlF-U6qqv9VsoIZudVphM3E8Iq9PHC7QSBS5t5uNI7sJRr8Pii6U5YBR8HwoMlOI3_fpvrmA";

    #[test]
    fn remote_ci_jwt_05_a_token_signed_rs256_is_taken_and_one_with_other_claims_is_not() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/jwks", server.server_addr());
        let jwks = serde_json::json!({"keys": [{"kty": "RSA", "kid": "r1", "alg": "RS256", "use": "sig", "n": N, "e": "AQAB"}]})
            .to_string();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let _ = request.respond(tiny_http::Response::from_string(jwks.clone()));
            }
        });
        let expected = Expected {
            issuer: "https://id.example.com",
            audience: "canon",
            jwks_url: Some(&url),
            token_file: None,
            ca_file: None,
        };
        let keys = Keys::default();
        let held = |claims: &str| {
            verify(
                &format!("{HEADER}.{claims}.{SIGNATURE}"),
                &expected,
                &keys,
                1_900_000_000,
            )
        };
        assert_eq!(held(CLAIMS).unwrap()["sub"], "sub-ana");
        assert!(matches!(held(OTHER_CLAIMS), Err(Rejected::Invalid(_))));
    }
}
