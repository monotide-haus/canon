//! The one way a test starts the `canon` binary (0.38 test-determinism).
//!
//! canon reads the caller's declared role (`CANON_ROLE`) and actor (`CANON_ACTOR`) from the environment, and an agent session that runs
//! `cargo test` has both declared. A test that inherits them answers differently per caller, so a test starts canon here: the command
//! carries neither variable nor the machine's token file, and a test that wants one of them sets it on the command it gets back. `hermetic_env.rs` fails
//! any test file that starts the binary another way.

use std::process::Command;

/// The environment variables that declare who runs canon; a test sets what it needs and inherits nothing.
pub const CALLER_ENV: [&str; 7] = [
    "CANON_ROLE",
    "CANON_ACTOR",
    "CANON_SESSION",
    "PI_SESSION_ID",
    "CLAUDE_SESSION_ID",
    "ANTIGRAVITY_CONVERSATION_ID",
    // the machine's identity token: a canon server would be told it in place of the test's
    "CANON_TOKEN_FILE",
];

/// `command` without the caller's role, actor or token file: for a process that starts canon itself (a pty, a hook script).
pub fn scrub(command: &mut Command) -> &mut Command {
    for name in CALLER_ENV {
        command.env_remove(name);
    }
    command
}

/// The `canon` binary under test, without the caller's role, actor or token file.
pub fn canon() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_canon"));
    scrub(&mut command);
    command
}
