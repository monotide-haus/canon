//! The files a change holds beside its brief: receipts, images and whatever a workflow step names. A file is named by its
//! path beside the brief; its id is that name as [`crate::texts::id_of`] writes it.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use canon_model::{paths, ChangeId};
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief_approve::sha256_hex;
use crate::change_read::{change_dir, read_failed, write_failed, PartState};
use crate::cli::text::{FileGetArgs, FileListArgs, FilePutArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::texts::{id_of, path_of};

/// The files of a change's directory that canon writes and reads through their own operations.
pub(crate) const OWN: [&str; 4] = [
    "brief.md",
    crate::authors::FILE,
    "approval-relay.json",
    crate::links::FILE,
];
/// The largest file a change holds.
const MAX_BYTES: u64 = 25 * 1024 * 1024;

/// One file of a change.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// What `files get` and `files put` take; absent for a name that has no id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The path beside the brief.
    pub name: String,
    /// The path from the repository's root.
    pub path: String,
    pub state: PartState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// The `files list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileListReport {
    pub change: String,
    pub files: Vec<FileEntry>,
}

impl Report for FileListReport {}

/// The `files get` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    pub id: String,
    pub change: String,
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    /// The file's bytes in base64.
    pub content: String,
}

impl Report for FileReport {}

/// The `files put` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FilePutReport {
    pub id: String,
    pub change: String,
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    /// The sha256 of the file it replaced; absent for a new file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

impl Report for FilePutReport {}

/// The files of `change`, sorted by name. An `Err` says which directory is there and cannot be read.
pub(crate) fn entries(repo: &Path, change: &ChangeId) -> Result<Vec<FileEntry>, String> {
    let root = format!("{}/{}", paths::CHANGES_DIR, change.as_str());
    let mut found = Vec::new();
    walk(repo, &root, "", &mut found)?;
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

fn walk(repo: &Path, root: &str, below: &str, found: &mut Vec<FileEntry>) -> Result<(), String> {
    let directory = repo.join(root).join(below);
    let unread = |e: std::io::Error| format!("{root}/{below}: {e}");
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(unread(e)),
    };
    for entry in entries {
        let entry = entry.map_err(unread)?;
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            return Err(format!(
                "{root}/{below}: a file name that is not UTF-8 text"
            ));
        };
        let name = if below.is_empty() {
            file_name.to_string()
        } else {
            format!("{below}/{file_name}")
        };
        // A write that was stopped leaves its temporary file.
        if OWN.contains(&name.as_str()) || file_name.contains(".tmp.") {
            continue;
        }
        let kind = entry.file_type().map_err(unread)?;
        if kind.is_dir() {
            walk(repo, root, &name, found)?;
            continue;
        }
        // A link may point anywhere: it is there, and its bytes are not the change's.
        let bytes = kind
            .is_file()
            .then(|| std::fs::read(entry.path()).ok())
            .flatten();
        found.push(FileEntry {
            id: id_of(&name).ok(),
            path: format!("{root}/{name}"),
            state: if bytes.is_some() {
                PartState::Present
            } else {
                PartState::Unreadable
            },
            bytes: bytes.as_ref().map(|bytes| bytes.len() as u64),
            sha256: bytes.map(|bytes| sha256_hex(&bytes)),
            name,
        });
    }
    Ok(())
}

/// Where the file `id` of `change` lies: its name and its path from the root. `FILE_INVALID` for a name canon writes itself
/// or one that leaves the change's directory.
fn place(repo: &Path, change: &ChangeId, id: &str) -> Result<(String, String), CliError> {
    let name = path_of(id);
    let path = format!("{}/{}/{name}", paths::CHANGES_DIR, change.as_str());
    if OWN.contains(&name.as_str()) || !crate::texts::contained(repo, &path) {
        return Err(crate::cli_error::refused(
            "FILE_INVALID",
            format!("`{name}` is not a file a change holds: canon writes it itself, or it leaves the change's directory"),
        )
        .field("/id")
        .hint(atip::Hint::text(
            "give a plain name beside the brief that canon does not write itself",
        )));
    }
    Ok((name, path))
}

fn absent(path: &str) -> CliError {
    crate::cli_error::refused("FILE_NOT_FOUND", format!("`{path}` does not exist"))
        .field("/id")
        .hint(atip::Hint::text(
            "`canon files list --parent <change>` lists the files the change holds",
        ))
}

fn get(repo: &Path, args: &FileGetArgs) -> Result<(FileReport, Vec<u8>), CliError> {
    change_dir(repo, &args.parent)?;
    let (name, path) = place(repo, &args.parent, &args.id)?;
    let bytes = match canon_store::eio::read(repo.join(&path)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(absent(&path)),
        Err(e) => return Err(read_failed(&path, &e)),
    };
    let report = FileReport {
        id: args.id.clone(),
        change: args.parent.as_str().to_string(),
        name,
        bytes: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
        content: base64::engine::general_purpose::STANDARD.encode(&bytes),
        path,
    };
    Ok((report, bytes))
}

/// The bytes of the file `--file` names, refused when there is none or it is too large.
fn source(repo: &Path, file: &Path) -> Result<Vec<u8>, CliError> {
    let shown = file.display();
    let refuse = |code: &'static str, message: String| {
        crate::cli_error::refused(code, message)
            .field("/file")
            .hint(atip::Hint::text(
                "give --file a readable file of at most 25 MiB",
            ))
    };
    let meta =
        std::fs::metadata(file).map_err(|e| refuse("FILE_NOT_FOUND", format!("`{shown}`: {e}")))?;
    crate::served::sent(repo, file)
        .map_err(|e| refuse("FILE_INVALID", format!("`{shown}`: {e}")))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(refuse(
            "FILE_INVALID",
            format!("`{shown}` is not a file of at most 25 MiB"),
        ));
    }
    std::fs::read(file).map_err(|e| refuse("FILE_INVALID", format!("`{shown}`: {e}")))
}

fn put(repo: &Path, args: &FilePutArgs) -> Result<(FilePutReport, bool), CliError> {
    change_dir(repo, &args.parent)?;
    let (name, path) = place(repo, &args.parent, &args.id)?;
    let bytes = source(repo, &args.file)?;
    let target: PathBuf = repo.join(&path);
    let held = match canon_store::eio::read(&target) {
        Ok(held) => Some(held),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(read_failed(&path, &e)),
    };
    let current = held.as_deref().map(sha256_hex);
    let changed = held.as_deref() != Some(bytes.as_slice());
    if changed {
        if let Some(expected) = &args.expected {
            if !crate::texts::expects(expected, current.as_deref()) {
                let now = current.as_deref().map_or_else(
                    || "does not exist".to_string(),
                    |sha| format!("is sha256 {sha} now"),
                );
                return Err(crate::cli_error::refused(
                    "FILE_CONFLICT",
                    format!("`{path}` {now}: it moved since it was read, and nothing was written"),
                )
                .field("/expected")
                .expected([current.unwrap_or_else(|| "none".to_string())])
                .hint(atip::Hint::text(
                    "read the change's files again, then write with the sha256 it answers",
                )));
            }
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| write_failed(&path, &e))?;
        }
        canon_store::atomic::write_atomic(&target, &bytes).map_err(|e| write_failed(&path, &e))?;
    }
    let report = FilePutReport {
        id: args.id.clone(),
        change: args.parent.as_str().to_string(),
        name,
        bytes: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
        previous: current,
        path,
    };
    Ok((report, changed))
}

pub(crate) fn run_get(args: &FileGetArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    match get(&repo, args) {
        Ok((report, bytes)) => {
            if args.json {
                crate::json_out::data("files get", &report);
            } else {
                use std::io::Write as _;
                let _ = std::io::stdout().lock().write_all(&bytes);
            }
            0
        }
        Err(e) => e.emit("canon files get", args.json),
    }
}

pub(crate) fn run_list(args: &FileListArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    let listed = change_dir(&repo, &args.parent)
        .and_then(|_| entries(&repo, &args.parent).map_err(crate::read_cause::repo_io_error))
        .and_then(|files| {
            crate::paging::paginate(
                "files list",
                files,
                |file| file.name.clone(),
                &args.page.page(),
            )
        });
    match listed {
        Ok((files, meta)) => {
            if args.json {
                let report = FileListReport {
                    change: args.parent.as_str().to_string(),
                    files,
                };
                crate::json_out::data_with_meta("files list", &report, meta.to_json());
            } else {
                for file in &files {
                    println!(
                        "{}  {}",
                        file.sha256
                            .as_deref()
                            .and_then(|sha| sha.get(..8))
                            .unwrap_or("unreadable"),
                        file.name
                    );
                }
                if let Some(line) = meta.human_line() {
                    println!("{line}");
                }
            }
            0
        }
        Err(e) => e.emit("canon files list", args.json),
    }
}

pub(crate) fn run_put(args: &FilePutArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    match put(&repo, args) {
        Ok((report, changed)) => {
            if !changed {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("files put", &report);
            } else {
                let named = crate::served::named(&report.path, || {
                    format!("`{}` of change `{}`", report.name, report.change)
                });
                println!(
                    "canon files put: {named} {} (sha256 {})",
                    if changed { "written" } else { "unchanged" },
                    report.sha256.get(..8).unwrap_or_default()
                );
            }
            0
        }
        Err(e) => e.emit("canon files put", args.json),
    }
}
