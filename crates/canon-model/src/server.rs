//! What a canon client and a canon server say to each other beside the operations themselves: the surface version, the
//! headers and the media type of a run's answer. One definition for both sides.
//!
//! A request is an operation of canon's catalog as `atip` renders it on HTTP, under `/repos/<owner>/<name>`. A client that
//! accepts [`RUN_JSON`] gets a [`Run`]: what the `canon` binary printed and its exit status, so that it can say the same.

use serde::{Deserialize, Serialize};

/// The surface version of the server's operations: the first path segment after the repository.
pub const SURFACE: &str = "v2";

/// How large one uploaded file may be when the server's settings do not say, in MiB.
pub const UPLOAD_MAX_MIB: u64 = 25;

/// A file up to this size is taken by every server: the least its settings can ask for. For a larger one a client asks first.
pub const UPLOAD_ALWAYS_BYTES: u64 = MIB;

/// Bytes in one MiB.
pub const MIB: u64 = 1024 * 1024;

/// The arguments that name a file for its bytes alone: no record keeps the name. A repeat may give another one, such as that
/// of a new temporary file, and is the same request.
pub const BYTES_ALONE: [&str; 3] = ["file", "rows", "signatureFile"];

/// The media type of a [`Run`].
pub const RUN_JSON: &str = "application/vnd.canon.run+json";

/// Request and answer: the version of the canon, or of the server, that sent it.
pub const VERSION_HEADER: &str = "Canon-Version";
/// Answer: [`SURFACE`] of the server, on every answer it gives, refusals included.
pub const SURFACE_HEADER: &str = "Canon-Surface";
/// Request: how the run prints, `json` or `text`.
pub const OUTPUT_HEADER: &str = "Canon-Output";
/// Request: the actor, session and role of the caller, each percent-encoded UTF-8 and absent when the caller has none.
pub const ACTOR_HEADER: &str = "Canon-Actor";
pub const SESSION_HEADER: &str = "Canon-Session";
pub const ROLE_HEADER: &str = "Canon-Role";
/// Request: how the client knew the session, `harness` or `declared` (0.69). The server hands it to the canon it runs
/// in [`SESSION_ORIGIN_ENV`]; a call without it records no origin.
pub const SESSION_ORIGIN_HEADER: &str = "Canon-Session-Origin";
pub const SESSION_ORIGIN_ENV: &str = "CANON_SESSION_ORIGIN";
/// Answer to `OPTIONS` on an upload's path: the most bytes one file may hold.
pub const UPLOAD_LIMIT_HEADER: &str = "Canon-Upload-Limit";
/// Request, once per file: `<sha256> <percent-encoded relative path>`, a file uploaded before and the name the input
/// document gives it. Several may stand in one header, with commas between them.
pub const FILE_HEADER: &str = "Canon-File";

/// Whether nobody on the way reads what is sent to `url`: it is `https`, or `http` to this machine itself. A credential and
/// an issuer's keys travel no other way.
#[must_use]
pub fn is_private_address(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return url.starts_with("https://");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next(),
        None => authority.split(':').next(),
    }
    .unwrap_or_default();
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

/// What a run of the binary printed, byte for byte, and its exit status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub exit: u8,
    pub stdout: String,
    pub stderr: String,
}

/// The operations that change who holds a work and no record: a server makes no commit for them.
const KEEPS_NO_RECORD: [&str; 3] = ["works.claim", "works.release", "works.save"];

/// Whether the operation `id` writes, and what it writes is no record.
#[must_use]
pub fn keeps_no_record(id: &str) -> bool {
    KEEPS_NO_RECORD.contains(&id)
}

/// The operations of the caller's own machine and of a folder's layout.
const NOT_SERVED: &[&str] = &[
    "adapter-authorize",
    "adapter-validate",
    "completion",
    "dashboard",
    "demo-init",
    "demo-review",
    "export",
    "gate.install-hooks",
    "ingest-plans",
    "ingest-records",
    "init",
    "init-check",
    "login",
    "logout",
    "migrate",
    "migrate-revert",
    "regime-show",
    "schema",
    "selftest",
    "skills-check",
    "skills-doctor",
    "skills-install",
    "works-backup",
    "works-import",
    "works-index",
];

/// The collections of the caller's own machine and of the removed remote mode.
const NOT_SERVED_COLLECTIONS: &[&str] = &[
    "context-packs",
    "docs",
    "prompts",
    "remote",
    "report",
    "runs",
    "skills",
];

/// Whether a canon server runs the operation `id`. It offers no other, and names no other to its caller.
#[must_use]
pub fn serves(id: &str) -> bool {
    let collection = id.split_once('.').map(|(collection, _)| collection);
    !NOT_SERVED.contains(&id)
        && !collection.is_some_and(|collection| NOT_SERVED_COLLECTIONS.contains(&collection))
}
