//! The canon server: it keeps one folder per product repository, whose records are the only copy, and runs canon's own
//! operations in it for clients over HTTP. A request names an operation and carries its input as JSON; the server runs the
//! `canon` binary in the repository's folder and returns its answer. A client needs no checkout and no git.

pub mod actuals;
pub mod archive;
pub mod backup;
pub mod catalog;
pub mod checks;
pub mod code;
pub mod config;
pub mod directives_text;
pub mod errors;
pub mod git;
pub mod github;
pub mod host;
pub mod http;
pub mod identity;
pub mod import;
pub mod lake;
pub(crate) mod lfs;
pub mod line;
pub mod migrate;
pub mod moving;
pub mod oidc;
pub(crate) mod ours;
pub mod run;
pub mod store;
pub mod uploads;
pub mod web;
pub mod webhook;
pub mod works;

/// The version of this server.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
