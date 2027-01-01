//! canon as a client of a canon server (0.63): [`address`] says which server and repository a command works on, [`client`]
//! makes the command one HTTP call and prints its answer, [`http`] sends it, [`pending`] keeps the key of a write until it is
//! answered, and [`credentials`] keeps a token per server.

pub mod address;
mod away;
pub mod client;
pub mod credentials;
mod http;
pub(crate) mod kept;
mod patience;
pub(crate) mod pending;
