//! The canon server of remote mode (0.51): it hands out Forgejo tokens narrowed to one records repository, sets records
//! repositories up on the first `remote enable`, archives them, sweeps expired tokens, and checks that its Forgejo keeps
//! the rules the records depend on. It speaks `atip/2` over HTTP, surface `v1`.

pub mod backup;
pub mod catalog;
pub mod check;
pub mod config;
pub mod errors;
pub mod forgejo;
pub mod git;
pub mod http;
pub mod identity;
pub mod oidc;
pub mod prepare;
pub mod run;
pub mod service;
pub mod web;
