//! `canon texts` and `canon files` — the clap trees of the two groups.

use std::path::PathBuf;

use canon_model::ChangeId;
use clap::{Args, Subcommand};

use crate::paging::PageFlags;

#[derive(Debug, Subcommand)]
pub enum TextCommand {
    /// Read one text (a brief, a feature file, a workflow definition, an evidence schema it names or a settings file) with its sha256
    #[command(
        after_help = "Examples:\n  canon texts get canon.yaml\n  canon texts get .canon~changes~add-login~brief.md --json\n  canon texts get canon.yaml .canon~policy.yaml --json\n  canon texts get --input ids.json --json    with [{\"id\": \"canon.yaml\"}, {\"id\": \".canon~policy.yaml\"}]\n\nSeveral ids are read in one call: `data.texts` has one entry for each, in the order asked, the text or its `error`. A page\nholds up to 8 MiB of text; `--cursor` continues."
    )]
    Get(TextGetArgs),
    /// List the texts that can be read and saved, each with its sha256
    List(TextListArgs),
    /// Save one text whole, if it is still the text you read; a text that does not pass its check is taken back
    #[command(
        after_help = "Examples:\n  canon texts put canon.yaml --content=\"$(cat canon.yaml)\" --expected <sha256 of the text you read>\n\n`--expected` is the `sha256` `texts get` answered, or `none` for a new text. When the text has moved since, nothing is saved\nand the refusal (TEXT_CONFLICT) names the current sha256, writer and time. A published workflow version and the schema it names cannot change.\nAn evidence schema is a text only below `.canon/schemas/`, once a definition names it: save the definition first.\nSaving a brief records its author (`--actor`, `--session`). A brief with blockers is saved as a draft, and the answer says so."
    )]
    Put(TextPutArgs),
}

#[derive(Debug, Args)]
pub struct TextGetArgs {
    /// The text's id as `texts list` prints it: its path in the repository with `/` written `~` and `=` written `:`
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// Further ids, read in the same call
    #[arg(id = "also", value_name = "ID")]
    pub also: Vec<String>,
    /// Answer with `texts` also when one id is asked, as with several
    #[arg(long)]
    pub each: bool,
    /// At most this many texts in one page
    #[arg(long, value_name = "LIMIT", value_parser = crate::cli::safe_min1)]
    pub limit: Option<u64>,
    /// Resume after the last text of the previous page (the `nextCursor` it reported)
    #[arg(long, value_name = "CURSOR")]
    pub cursor: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct TextListArgs {
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct TextPutArgs {
    /// The text's id as `texts list` prints it; a new text takes the id of the path it gets
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The whole new text; joined to the option (`--content=<TEXT>`) when it starts with `-`, as a brief with front matter does
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub content: String,
    /// The `sha256` of the text you read, or `none` for a new text
    #[arg(long, value_name = "SHA256")]
    pub expected: String,
    #[command(flatten)]
    pub author: crate::cli::AuthorArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum FileCommand {
    /// Read one file a change holds, with its bytes
    #[command(
        after_help = "Examples:\n  canon files get design~receipt.json --parent add-login --json"
    )]
    Get(FileGetArgs),
    /// List the files a change holds beside its brief
    #[command(after_help = "Examples:\n  canon files list --parent add-login")]
    List(FileListArgs),
    /// Put a file beside a change's brief
    #[command(
        after_help = "Examples:\n  canon files put design~receipt.json --parent add-login --file out/receipt.json\n\nThe id is the file's name beside the brief, with `/` written `~`. `--expected` (the `sha256` `files list` answered, or\n`none` for a new file) refuses the write (FILE_CONFLICT) when the file has moved since.\n\nThe file lies in git as it is, also with `attachments: lfs`: attach videos and large pictures to evidence."
    )]
    Put(FilePutArgs),
}

#[derive(Debug, Args)]
pub struct FileGetArgs {
    /// The file's name beside the brief, with `/` written `~`
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The change that holds the file
    #[arg(long, value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub parent: ChangeId,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FileListArgs {
    /// The change whose files to list
    #[arg(long, value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub parent: ChangeId,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub page: PageFlags,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FilePutArgs {
    /// The file's name beside the brief, with `/` written `~`
    #[arg(id = "id", value_name = "ID")]
    pub id: String,
    /// The change that holds the file
    #[arg(long, value_name = "ID", value_parser = crate::subject::parse_change_id)]
    pub parent: ChangeId,
    /// The file whose bytes are stored
    #[arg(long, value_name = "PATH")]
    pub file: PathBuf,
    /// The `sha256` of the file you read, or `none` for a new file; absent, the file is written as it is
    #[arg(long, value_name = "SHA256")]
    pub expected: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
