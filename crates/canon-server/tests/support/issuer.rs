//! The signing key and the tokens of the issuers the tests stand up.

use base64::Engine as _;
use ring::signature::KeyPair as _;
use serde_json::{json, Value};

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A signing key of a test's issuer.
pub struct Key {
    pair: ring::signature::EcdsaKeyPair,
    rng: ring::rand::SystemRandom,
    pub kid: &'static str,
}

impl Key {
    pub fn new(kid: &'static str) -> Key {
        let rng = ring::rand::SystemRandom::new();
        let algorithm = &ring::signature::ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = ring::signature::EcdsaKeyPair::generate_pkcs8(algorithm, &rng).expect("a key");
        let pair = ring::signature::EcdsaKeyPair::from_pkcs8(algorithm, pkcs8.as_ref(), &rng)
            .expect("the key");
        Key { pair, rng, kid }
    }

    pub fn jwks(&self) -> Value {
        let point = self.pair.public_key().as_ref();
        json!({"keys": [{"kty": "EC", "crv": "P-256", "kid": self.kid, "alg": "ES256", "use": "sig",
            "x": b64(&point[1..33]), "y": b64(&point[33..])}]})
    }

    pub fn sign(&self, claims: &Value) -> String {
        let header = json!({"alg": "ES256", "kid": self.kid});
        let signed = format!(
            "{}.{}",
            b64(header.to_string().as_bytes()),
            b64(claims.to_string().as_bytes())
        );
        let signature = self.pair.sign(&self.rng, signed.as_bytes()).expect("sign");
        format!("{signed}.{}", b64(signature.as_ref()))
    }
}

/// The claims of a token a platform binds to the pod `pod` of `namespace`, for `audience`.
pub fn pod_claims(issuer: &str, audience: &str, namespace: &str, pod: &str) -> Value {
    json!({"iss": issuer, "aud": [audience], "exp": now() + 600,
        "sub": format!("system:serviceaccount:{namespace}:default"),
        "kubernetes.io": {"namespace": namespace, "pod": {"name": pod}}})
}
