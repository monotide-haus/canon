//! Why a skills operation failed.

use std::path::PathBuf;

use super::selection::SkillsConfigError;

#[derive(Debug, thiserror::Error)]
pub enum SkillsError {
    #[error("source directory not found: {0}")]
    SourceNotFound(PathBuf),
    #[error("canonical skill source is missing SKILL.src.md under {0}")]
    CanonicalSourceMissing(PathBuf),
    #[error("unknown harness `{0}`; expected one of: claude, codex, omp, pi")]
    InvalidProvider(String),
    #[error(transparent)]
    Config(#[from] SkillsConfigError),
    #[error("canonical bundle has an unsupported or unsafe symlink at {0}")]
    UnsafeSymlink(PathBuf),
    #[error("refusing to overwrite a symlink at {0}")]
    RefuseSymlink(PathBuf),
    /// A path that is not under the target directory is refused the same way: nothing can be shown to be no symlink.
    #[error("refusing to overwrite a symlink at {path}")]
    PathOutsideTarget {
        path: PathBuf,
        #[source]
        source: std::path::StripPrefixError,
    },
    #[error("malformed lock file at {path}: {source}")]
    LockParse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("malformed canonical manifest at {path}: {source}")]
    ManifestParse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A file or directory the install writes cannot be written, known before
    /// anything was changed (`WRITE_DENIED` or `WRITE_INVALID`).
    #[error("{}", .0.message())]
    Unavailable(crate::cli_error::CliError),
    /// A link on the way to a projection canon does not accept (0.52 #181): `SKILLS_TARGET_INVALID` with `reason`.
    #[error("{message}")]
    TargetInvalid {
        reason: &'static str,
        message: String,
    },
}
