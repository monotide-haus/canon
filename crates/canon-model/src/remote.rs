//! The records repository of remote mode (0.51): its layout version, the trailers every records commit carries, the
//! names canon reserves and the spellings of a repository. One definition for the CLI, the gate and the canon server.
//!
//! **Layout 1.** The top of a records repository is what `.canon/` holds in local mode, with the same file and digest
//! naming rules, plus [`LAYOUT_FILE`]. A records branch has the name of its product branch. Changing a path or the
//! branch naming rule is a new layout; adding a directory or a record kind is not.

/// The layout version this canon reads and writes.
pub const LAYOUT: u32 = 1;

/// The file at the top of a records repository that names its layout; the first commit of the default branch.
pub const LAYOUT_FILE: &str = "canon-layout.json";

/// The bytes of [`LAYOUT_FILE`] for [`LAYOUT`].
pub const LAYOUT_JSON: &str = "{\"layout\": 1}\n";

/// The surface version of the canon server's HTTP operations.
pub const SURFACE: &str = "v1";

/// The branch namespace progress records will use (`progress`, `progress/<branch>`); reserved in layout 1.
pub const PROGRESS_NAMESPACE: &str = "progress";

/// The protection rule pattern of [`PROGRESS_NAMESPACE`].
pub const PROGRESS_RULE: &str = "progress/**";

/// The protection rule pattern of every records branch: appends only, for administrators too. The default branch's own
/// rule has its exact name, which Forgejo matches before a pattern.
pub const RECORDS_RULE: &str = "**";

/// The product branch `canon remote enable` makes.
pub const ENABLE_BRANCH: &str = "canon/enable-remote";

/// The product branch `canon remote disable` makes.
pub const DISABLE_BRANCH: &str = "canon/disable-remote";

/// The prefix of every token the canon server makes: `canon:<expiry unix seconds>:<owner>/<name>:<random>`.
pub const TOKEN_PREFIX: &str = "canon";

/// The name of the canon server's own admin token in Forgejo.
pub const SERVER_TOKEN_NAME: &str = "canon-server";

/// The `.gitignore` of a records repository's first commit: the derived and local files of `.canon/`, relative to its top.
pub const RECORDS_GITIGNORE: &[&str] = &[
    "/progress.db*",
    "/index/",
    "/learn/",
    "/audit/",
    "/dispatch/",
    "/ingest/",
    "/r2/",
    "/migrate/",
    "/migrate-backup/",
    "/dashboard-snapshot/",
    "/REPORT.md",
    "/ledger/kind=scenario/",
    "/archive/kind=scenario/",
    "/archive/kind=change/",
    "/ledger/_staging/",
    "/scenario-index.lock",
    "/artifact-store.lock",
    "/repo-write.lock",
];

/// Whether `branch` is a product branch whose records canon does not write in remote mode: the progress namespace and
/// the two branches of the move between modes.
pub fn reserved_branch(branch: &str) -> bool {
    branch == PROGRESS_NAMESPACE
        || branch.starts_with("progress/")
        || branch == ENABLE_BRANCH
        || branch == DISABLE_BRANCH
}

/// The id of a records repository in the server's operations: `<owner>:<name>` (an ATIP id has no `/`, and a Forgejo
/// owner has no `:`). Owner and name are lowercased.
pub fn repository_id(owner: &str, name: &str) -> String {
    format!(
        "{}:{}",
        owner.to_ascii_lowercase(),
        name.to_ascii_lowercase()
    )
}

/// The owner and name of a repository id, when it is one.
pub fn parse_repository_id(id: &str) -> Option<(&str, &str)> {
    let (owner, name) = id.split_once(':')?;
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(name) && !name.contains(':')).then_some((owner, name))
}

/// The commit trailers of a records commit.
pub mod trailer {
    /// The product commit the records commit belongs to, as `git:<sha>`.
    pub const PRODUCT_REV: &str = "Canon-Product-Rev";
    /// The product ref, `refs/heads/<branch>`.
    pub const PRODUCT_REF: &str = "Canon-Product-Ref";
    /// The operation that made the commit ([`super::Op`]).
    pub const OP: &str = "Canon-Op";
    /// The shape of a land commit ([`super::LandShape`]); only land commits carry it.
    pub const LAND: &str = "Canon-Land";
    /// The layout version.
    pub const LAYOUT: &str = "Canon-Layout";
}

/// What made a records commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Write,
    Sync,
    Publish,
    Land,
    Enable,
    Disable,
}

impl Op {
    pub const ALL: [Op; 6] = [
        Op::Write,
        Op::Sync,
        Op::Publish,
        Op::Land,
        Op::Enable,
        Op::Disable,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Op::Write => "write",
            Op::Sync => "sync",
            Op::Publish => "publish",
            Op::Land => "land",
            Op::Enable => "enable",
            Op::Disable => "disable",
        }
    }

    pub fn parse(text: &str) -> Option<Op> {
        Op::ALL.into_iter().find(|op| op.as_str() == text)
    }
}

/// The shape of a land commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandShape {
    /// The records branch merged into the default branch with `--no-ff` (two parents).
    Merge,
    /// No records branch: one parent, the parent's tree.
    Empty,
    /// The merge of the move to remote mode: one parent, the parent's tree with the product's `.canon/` changes since enable.
    Import,
}

impl LandShape {
    pub const fn as_str(self) -> &'static str {
        match self {
            LandShape::Merge => "merge",
            LandShape::Empty => "empty",
            LandShape::Import => "import",
        }
    }

    pub fn parse(text: &str) -> Option<LandShape> {
        [LandShape::Merge, LandShape::Empty, LandShape::Import]
            .into_iter()
            .find(|shape| shape.as_str() == text)
    }
}

/// The trailers of one records commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trailers {
    /// The product commit, a full sha.
    pub product_rev: String,
    /// The product branch, without `refs/heads/`.
    pub product_branch: String,
    pub op: Op,
    pub land: Option<LandShape>,
    pub layout: u32,
}

impl Trailers {
    /// The trailer block, one `Key: value` line each, in the order of the layout.
    pub fn render(&self) -> String {
        let mut out = format!(
            "{}: git:{}\n{}: refs/heads/{}\n{}: {}\n",
            trailer::PRODUCT_REV,
            self.product_rev,
            trailer::PRODUCT_REF,
            self.product_branch,
            trailer::OP,
            self.op.as_str()
        );
        if let Some(shape) = self.land {
            out.push_str(&format!("{}: {}\n", trailer::LAND, shape.as_str()));
        }
        out.push_str(&format!("{}: {}\n", trailer::LAYOUT, self.layout));
        out
    }

    /// The commit message: a subject line, a blank line and the trailers.
    pub fn message(&self, subject: &str) -> String {
        format!("{subject}\n\n{}", self.render())
    }

    /// The trailers of a commit message, when it carries every one a records commit must (a land commit its shape too).
    pub fn parse(message: &str) -> Option<Trailers> {
        let value = |key: &str| {
            message
                .lines()
                .rev()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(':').map(str::trim))
        };
        let product_rev = value(trailer::PRODUCT_REV)?
            .strip_prefix("git:")?
            .to_string();
        let product_branch = value(trailer::PRODUCT_REF)?
            .strip_prefix("refs/heads/")?
            .to_string();
        let op = Op::parse(value(trailer::OP)?)?;
        let land = match value(trailer::LAND) {
            Some(text) => Some(LandShape::parse(text)?),
            None => None,
        };
        if (op == Op::Land) != land.is_some() {
            return None;
        }
        let layout = value(trailer::LAYOUT)?.parse().ok()?;
        let sha = |text: &str| text.len() >= 40 && text.chars().all(|c| c.is_ascii_hexdigit());
        (sha(&product_rev) && !product_branch.is_empty()).then_some(Trailers {
            product_rev,
            product_branch,
            op,
            land,
            layout,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailers_read_back_what_they_write_and_a_land_needs_its_shape() {
        let land = Trailers {
            product_rev: "a".repeat(40),
            product_branch: "main".into(),
            op: Op::Land,
            land: Some(LandShape::Import),
            layout: LAYOUT,
        };
        assert_eq!(Trailers::parse(&land.message("land")), Some(land.clone()));
        let write = Trailers {
            op: Op::Write,
            land: None,
            product_branch: "feat/x".into(),
            ..land.clone()
        };
        assert_eq!(Trailers::parse(&write.message("write")), Some(write));
        let shapeless = Trailers { land: None, ..land };
        assert_eq!(Trailers::parse(&shapeless.message("land")), None);
    }

    #[test]
    fn the_reserved_branches_are_the_progress_namespace_and_the_two_moves() {
        for name in [
            "progress",
            "progress/x",
            "progress/feat/deep",
            ENABLE_BRANCH,
            DISABLE_BRANCH,
        ] {
            assert!(reserved_branch(name), "{name}");
        }
        for name in ["main", "progressive", "feat/progress", "canon/enable"] {
            assert!(!reserved_branch(name), "{name}");
        }
    }

    #[test]
    fn a_repository_id_is_lowercase_owner_colon_name() {
        assert_eq!(repository_id("Acme", "Widget"), "acme:widget");
        assert_eq!(parse_repository_id("acme:widget"), Some(("acme", "widget")));
        for bad in ["acme/widget", "acme:", ":widget", "a:b:c", "a b:c"] {
            assert_eq!(parse_repository_id(bad), None, "{bad}");
        }
    }
}
