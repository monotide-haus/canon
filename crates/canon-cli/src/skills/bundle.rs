//! The canonical bundle: the files of the embedded or overridden source, and their hash.

use sha2::Digest as _;
use sha2::Sha256;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::CANON_VERSION;
use super::CANONICAL_SOURCE_ENV;
use super::disk::read_bytes;
use super::disk::read_to_string;
use super::error::SkillsError;

#[derive(Debug, Clone)]
pub(crate) struct BundleFile {
    pub(crate) relative: PathBuf,
    pub(crate) bytes: Vec<u8>,
}

fn collect_bundle_files(
    root: &Path,
    relative_root: &Path,
    out: &mut Vec<BundleFile>,
) -> Result<(), SkillsError> {
    let dir = root.join(relative_root);
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(&dir).map_err(|source| SkillsError::Io {
        path: dir.clone(),
        source,
    })? {
        let entry = entry.map_err(|source| SkillsError::Io {
            path: dir.clone(),
            source,
        })?;
        let file_type = entry.file_type().map_err(|source| SkillsError::Io {
            path: entry.path(),
            source,
        })?;
        let relative = relative_root.join(entry.file_name());
        if file_type.is_symlink() {
            return Err(SkillsError::UnsafeSymlink(entry.path()));
        }
        if file_type.is_dir() {
            collect_bundle_files(root, &relative, out)?;
        } else if file_type.is_file() {
            out.push(BundleFile {
                relative,
                bytes: read_bytes(&entry.path())?,
            });
        }
    }
    Ok(())
}

/// The files `skills-install` projects next to nothing else (0.28 D10): the stub
/// `SKILL.md` (written from `SKILL.src.md`, whose frontmatter it keeps, and
/// this canon's version) and the `scripts/**` sidecar. The guide itself is not
/// projected: `canon skills get` prints it from the binary. `source` is the
/// developer override directory; `None` reads the text embedded in the binary.
pub(crate) fn canonical_bundle(source: Option<&Path>) -> Result<Vec<BundleFile>, SkillsError> {
    let mut files = Vec::new();
    match source {
        None => {
            files.push(BundleFile {
                relative: PathBuf::from("SKILL.src.md"),
                bytes: crate::guide::stub(crate::guide::core(), CANON_VERSION).into_bytes(),
            });
            files.extend(crate::guide::scripts().map(|(path, text)| BundleFile {
                relative: PathBuf::from(path),
                bytes: text.as_bytes().to_vec(),
            }));
        }
        Some(source_dir) => {
            let root = source_dir.join("SKILL.src.md");
            if !root.is_file() {
                return Err(SkillsError::CanonicalSourceMissing(
                    source_dir.to_path_buf(),
                ));
            }
            let text = read_to_string(&root)?;
            files.push(BundleFile {
                relative: PathBuf::from("SKILL.src.md"),
                bytes: crate::guide::stub(&text, CANON_VERSION).into_bytes(),
            });
            collect_bundle_files(source_dir, Path::new("scripts"), &mut files)?;
        }
    }
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(files)
}

pub(crate) fn bundle_hash(files: &[BundleFile]) -> String {
    let mut hasher = Sha256::new();
    for file in files {
        let path = file.relative.to_string_lossy();
        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update(&file.bytes);
        hasher.update([0]);
    }
    format!("sha256:{}", canon_model::hex_lower(hasher.finalize()))
}

/// The developer override directory: `--skills-source`, else `CANON_SKILLS_SOURCE`
/// when set and not empty; `None` means the text embedded in the binary (0.28 O15).
pub fn resolve_source(explicit: Option<&Path>) -> Option<PathBuf> {
    explicit.map(Path::to_path_buf).or_else(|| {
        std::env::var_os(CANONICAL_SOURCE_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    })
}
