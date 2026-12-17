//! JSON signer list for Ed25519 DSSE approvals (`allowed-signers.schema.json`, 0.58b F5).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One authorized Ed25519 signer entry in the file named by `approval.allowed_signers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AllowedSignerEntry {
    /// Human signer principal matching `--actor`/`--approver` and the DSSE statement `signer`.
    #[schemars(length(min = 1))]
    pub principal: String,
    /// Signing algorithm; only `"ed25519"` is accepted.
    #[schemars(pattern("^ed25519$"))]
    pub algorithm: String,
    /// Standard base64-encoded SubjectPublicKeyInfo (SPKI) DER for an Ed25519 public key (44 bytes).
    #[schemars(length(min = 1))]
    pub public_key: String,
}
