//! Reading and writing the files of a projection, never through a symlink.

use sha2::Digest as _;
use sha2::Sha256;
use std::fs;
use std::path::Path;

use super::error::SkillsError;

pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, SkillsError> {
    fs::read(path).map_err(|source| SkillsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn read_to_string(path: &Path) -> Result<String, SkillsError> {
    String::from_utf8(read_bytes(path)?).map_err(|source| SkillsError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
    })
}

pub(crate) fn reject_symlink_path(path: &Path) -> Result<(), SkillsError> {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() {
            return Err(SkillsError::RefuseSymlink(path.to_path_buf()));
        }
    }
    Ok(())
}

pub(crate) fn reject_symlink_path_under(target_dir: &Path, path: &Path) -> Result<(), SkillsError> {
    let relative =
        path.strip_prefix(target_dir)
            .map_err(|source| SkillsError::PathOutsideTarget {
                path: path.to_path_buf(),
                source,
            })?;
    let mut current = target_dir.to_path_buf();
    if let Ok(metadata) = fs::symlink_metadata(&current) {
        if metadata.file_type().is_symlink() {
            return Err(SkillsError::RefuseSymlink(path.to_path_buf()));
        }
    }
    for component in relative.components() {
        current.push(component);
        if let Ok(metadata) = fs::symlink_metadata(&current) {
            if metadata.file_type().is_symlink() {
                return Err(SkillsError::RefuseSymlink(path.to_path_buf()));
            }
        }
    }
    Ok(())
}

pub(crate) fn write_bytes_under(
    target_dir: &Path,
    path: &Path,
    bytes: &[u8],
) -> Result<(), SkillsError> {
    reject_symlink_path_under(target_dir, path)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| SkillsError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, bytes).map_err(|source| SkillsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn write_file_under(
    target_dir: &Path,
    path: &Path,
    content: &str,
) -> Result<(), SkillsError> {
    write_bytes_under(target_dir, path, content.as_bytes())
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), SkillsError> {
    reject_symlink_path(path)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| SkillsError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, bytes).map_err(|source| SkillsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn write_file(path: &Path, content: &str) -> Result<(), SkillsError> {
    write_bytes(path, content.as_bytes())
}

pub fn content_hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_outside_the_target_is_refused_as_a_symlink_and_keeps_its_cause() {
        let error = reject_symlink_path_under(Path::new("/target"), Path::new("/elsewhere/file"))
            .unwrap_err();
        assert!(std::error::Error::source(&error).is_some());
    }
}
