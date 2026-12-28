//! The allowed signers file that `policy.yaml` names.

use std::path::{Path, PathBuf};

use super::POLICY_YAML_RELATIVE_PATH;

/// Why the policy-pinned allowed-signers file could not be resolved.
#[derive(Debug, thiserror::Error)]
pub enum AllowedSignersError {
    #[error("read policy {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("parse policy {}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_yaml::Error,
    },
    #[error("policy {} must be a mapping", .0.display())]
    NotMapping(PathBuf),
    #[error("approval.allowed_signers must be a path string")]
    NotPathString,
    #[error("approval.allowed_signers must not be empty")]
    Empty,
}

/// Resolve the policy-pinned SSH allowed-signers file. Supported spelling is
/// `approval: { allowed_signers: path }`; `risk_approvals` and a top-level
/// `allowed_signers` are accepted as compatibility aliases. A malformed
/// policy is an error, never an absent verifier.
pub fn allowed_signers_path(repo: &Path) -> Result<Option<PathBuf>, AllowedSignersError> {
    let path = repo.join(POLICY_YAML_RELATIVE_PATH);
    let content = match canon_store::eio::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(AllowedSignersError::Read { path, source }),
    };
    let value: serde_yaml::Value =
        serde_yaml::from_str(&content).map_err(|source| AllowedSignersError::Parse {
            path: path.clone(),
            source,
        })?;
    let mapping = value
        .as_mapping()
        .ok_or_else(|| AllowedSignersError::NotMapping(path.clone()))?;
    let key = |name: &str| serde_yaml::Value::String(name.to_string());
    let configured = mapping
        .get(key("approval"))
        .or_else(|| mapping.get(key("risk_approvals")))
        .and_then(serde_yaml::Value::as_mapping)
        .and_then(|map| map.get(key("allowed_signers")))
        .or_else(|| mapping.get(key("allowed_signers")));
    let Some(configured) = configured else {
        return Ok(None);
    };
    let configured = configured
        .as_str()
        .ok_or(AllowedSignersError::NotPathString)?;
    if configured.trim().is_empty() {
        return Err(AllowedSignersError::Empty);
    }
    let path = PathBuf::from(configured);
    Ok(Some(if path.is_absolute() {
        path
    } else {
        repo.join(path)
    }))
}
