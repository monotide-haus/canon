//! `canon login` and `canon logout`: the token canon keeps for a canon server.

use clap::Args;

#[derive(Debug, Args)]
pub struct LoginArgs {
    /// The canon server (default: `CANON_SERVER`, else the `remote:` block of canon.yaml)
    #[arg(long, value_name = "URL")]
    pub server: Option<String>,
    /// Read the token from stdin
    #[arg(long)]
    pub token_stdin: bool,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct LogoutArgs {
    /// The canon server whose token to forget (default: `CANON_SERVER`, else the `remote:` block of canon.yaml)
    #[arg(long, value_name = "URL")]
    pub server: Option<String>,
    #[arg(from_global)]
    pub json: bool,
}
