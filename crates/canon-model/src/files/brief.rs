//! The brief's format (`.canon/changes/<slug>/brief.md`, 0.31 `brief-format`): the sections a brief of each kind
//! carries and the keys of its frontmatter.
//!
//! The template (`canon changes create`), the reader (`canon_ingest::brief::parse`), `canon briefs check` and the
//! generated `schemas/brief.schema.json` all read these definitions. The schema is the frontmatter's schema; the
//! section set, which is markdown and not JSON, rides along as the annotation `x-canon-sections`
//! ([`sections_annotation`]).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a section's text is judged: `normative` sections carry the requirements and get the prose rules; `context` and
/// `question` sections do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Normative,
    Context,
    Question,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Normative => "normative",
            Role::Context => "context",
            Role::Question => "question",
        }
    }

    pub fn parse(raw: &str) -> Option<Role> {
        match raw {
            "normative" => Some(Role::Normative),
            "context" => Some(Role::Context),
            "question" => Some(Role::Question),
            _ => None,
        }
    }
}

/// What a change is: a `chore` changes how the subject is built or kept, never what it does; a `fix` corrects broken
/// behavior without introducing a new feature flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Feature,
    Chore,
    Fix,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Feature => "feature",
            Kind::Chore => "chore",
            Kind::Fix => "fix",
        }
    }

    pub fn parse(raw: &str) -> Option<Kind> {
        match raw {
            "feature" => Some(Kind::Feature),
            "chore" => Some(Kind::Chore),
            "fix" => Some(Kind::Fix),
            _ => None,
        }
    }

    /// The sections a brief of this kind carries, in order.
    pub fn sections(self) -> &'static [SectionDef] {
        match self {
            Kind::Feature => &FEATURE_SECTIONS,
            Kind::Chore => &CHORE_SECTIONS,
            Kind::Fix => &FIX_SECTIONS,
        }
    }
}

/// What a brief declares it touches in its `touches` frontmatter key (0.53): the four things a delegation can leave
/// to a human.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Touch {
    Deletion,
    Contact,
    Hands,
    Money,
}

impl Touch {
    pub const ALL: [Touch; 4] = [Touch::Deletion, Touch::Contact, Touch::Hands, Touch::Money];

    pub fn parse(raw: &str) -> Option<Touch> {
        Self::ALL.into_iter().find(|touch| touch.as_str() == raw)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Touch::Deletion => "deletion",
            Touch::Contact => "contact",
            Touch::Hands => "hands",
            Touch::Money => "money",
        }
    }
}

/// One section of a brief: its key, role, English heading (what readers find it by) and the Korean heading canon 0.30
/// and earlier shipped (what `canon migrate` translates).
#[derive(Debug, PartialEq, Eq)]
pub struct SectionDef {
    pub key: &'static str,
    pub role: Role,
    pub heading: &'static str,
    pub shipped_ko_heading: &'static str,
}

/// The feature brief's sections, in the order a brief carries them.
pub const FEATURE_SECTIONS: [SectionDef; 7] = [
    SectionDef {
        key: "intent",
        role: Role::Context,
        heading: "Intent",
        shipped_ko_heading: "의도",
    },
    SectionDef {
        key: "outcome",
        role: Role::Normative,
        heading: "Desired outcome",
        shipped_ko_heading: "원하는 결과",
    },
    SectionDef {
        key: "flow",
        role: Role::Normative,
        heading: "User flow",
        shipped_ko_heading: "사용자 흐름",
    },
    SectionDef {
        key: "detail",
        role: Role::Normative,
        heading: "Step detail",
        shipped_ko_heading: "단계 상세",
    },
    SectionDef {
        key: "acceptance",
        role: Role::Normative,
        heading: "Acceptance",
        shipped_ko_heading: "인수 조건",
    },
    SectionDef {
        key: "questions",
        role: Role::Question,
        heading: "Questions and assumptions",
        shipped_ko_heading: "질문과 가정",
    },
    SectionDef {
        key: "out-of-scope",
        role: Role::Context,
        heading: "Out of scope",
        shipped_ko_heading: "범위 밖",
    },
];

/// The chore brief's sections, in order.
pub const CHORE_SECTIONS: [SectionDef; 5] = [
    SectionDef {
        key: "intent",
        role: Role::Context,
        heading: "Intent",
        shipped_ko_heading: "의도",
    },
    SectionDef {
        key: "category",
        role: Role::Context,
        heading: "Category",
        shipped_ko_heading: "분류",
    },
    SectionDef {
        key: "invariants",
        role: Role::Normative,
        heading: "Invariants",
        shipped_ko_heading: "불변 조건",
    },
    SectionDef {
        key: "checks",
        role: Role::Normative,
        heading: "Checks",
        shipped_ko_heading: "검증",
    },
    SectionDef {
        key: "out-of-scope",
        role: Role::Context,
        heading: "Out of scope",
        shipped_ko_heading: "범위 밖",
    },
];

/// The fix brief's sections, in order.
pub const FIX_SECTIONS: [SectionDef; 3] = [
    SectionDef {
        key: "problem",
        role: Role::Context,
        heading: "Problem",
        shipped_ko_heading: "",
    },
    SectionDef {
        key: "fix",
        role: Role::Normative,
        heading: "Fix",
        shipped_ko_heading: "",
    },
    SectionDef {
        key: "verification",
        role: Role::Normative,
        heading: "Verification",
        shipped_ko_heading: "",
    },
];

/// The optional `## Materials` section (0.56): the sources a brief rests on, written last. It is in no kind's section
/// list, so a brief without it is complete and no rule orders it; its links are what `briefs.require_refs.design`
/// reads.
pub const MATERIALS: SectionDef = SectionDef {
    key: "materials",
    role: Role::Context,
    heading: "Materials",
    shipped_ko_heading: "",
};

/// One entry of frontmatter `touches:` (0.53/0.59): either one of the four delegation risk tokens (`deletion`,
/// `contact`, `hands`, `money`) or a repository-relative path/glob used by `workflows.triggers` and
/// `briefs.require_refs.conditional`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TouchEntry {
    Risk(Touch),
    Path(#[schemars(pattern(r"^[^/\s\\].*[/*\.][^/\s\\]*$|^[^/\s\\]+/[^/\s\\]*$"))] String),
}

/// A brief's frontmatter: the YAML between a `---` first line and the next `---` line. Every key is optional; a feature
/// brief needs none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "canon brief frontmatter (.canon/changes/<slug>/brief.md)")]
pub struct BriefFrontmatter {
    /// `chore` or `fix` for a non-feature brief; a feature brief needs no `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    /// Findings of `canon briefs check` the brief waives, each with its reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waive: Option<Vec<Waiver>>,
    /// What the brief deletes, whom it contacts, whose hands it needs, what it costs (0.53), and/or repository-relative
    /// paths/globs touched (0.59); `[]` declares none of the four, no key declares nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches: Option<Vec<TouchEntry>>,
    /// The modules the change touches, as the module map spells them (0.56).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modules: Option<Vec<String>>,
    /// The imports the change depends on (0.56): `<repo>@<sha>:<path>` strings, or `{ none: "<reason>" }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imports: Option<Imports>,
    /// The workflow the brief was written in, `<id>@<version>` (0.58); set before approval with `step`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(crate::files::workflow::REF_PATTERN))]
    pub workflow: Option<String>,
    /// The step of `workflow` the brief was written in (0.58).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(crate::files::workflow::ID_PATTERN))]
    pub step: Option<String>,
}

/// One `waive` entry: the rule and section of the finding it waives, why, and optionally text the finding must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Waiver {
    pub rule: String,
    /// A section key, or `brief` for a finding of the whole brief.
    pub section: String,
    #[schemars(length(min = 1))]
    pub reason: String,
    #[serde(rename = "match", default, skip_serializing_if = "Option::is_none")]
    pub match_text: Option<String>,
}

/// The contract of a brief (0.62), as a record holds it: what an approval or a review binds. `canon_ingest::contract`
/// reads it from a brief.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BriefContract {
    pub kind: Kind,
    /// Section name → `sha256:<hex>` of its normalised text.
    pub sections: BTreeMap<String, String>,
}

/// What an approval or a review records of the brief it read (0.62), beside the contract's digest: enough to name the
/// sections that changed since without the text, and to hold a later brief to what was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BriefRead {
    pub contract: BriefContract,
    /// The section titles the repository required then; the contract is judged by these from then on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required: Vec<String>,
    /// The frontmatter's `touches`; `None` when the brief had no such key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches: Option<Vec<TouchEntry>>,
    /// The pinned design citations read, `path@commit#anchor` sorted: present on an approval and an approving plan
    /// review of a brief a `pin` was on for (`briefs.require_refs.design.pin`). Outside the contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<Vec<String>>,
    /// The frontmatter's `workflow`; `None` when the brief named none. A retirement is judged by the approved one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The `waive` entries that answered the asked lines and a `touches` without a kind (0.63.1): present on an approving
    /// plan review of a brief that had any. A delegated approval counts only an answer written here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<Waiver>>,
    /// Contract section name → `sha256:<hex>` of each of its paragraphs and list items that held a word of deleting or
    /// contacting, with the headings and the items it stands under (0.68): present, also when empty, on an approving plan
    /// review recorded under a delegation with `review_holds: later-edits`. What tells such a passage an edit added to a
    /// section, or gave another meaning, from one the review read there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_lines: Option<BTreeMap<String, Vec<String>>>,
    /// `sha256:<hex>` of the whole brief but its `Approved:` and `Delegated:` lines (0.85.9): present on a plan review. It
    /// tells an edit outside the contract, which leaves the contract's digest as it was, from no edit at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// The `imports` frontmatter key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Imports {
    /// `<repo>@<sha>:<path>` strings.
    List(Vec<String>),
    /// `{ none: "<reason>" }`: the change depends on no import, and why.
    None(NoImports),
}

/// `{ none: "<reason>" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoImports {
    pub none: String,
}

/// The frontmatter keys, in the order the schema declares them: what the reader accepts and names in its refusal of an
/// unknown key.
pub fn frontmatter_keys() -> &'static [String] {
    static KEYS: LazyLock<Vec<String>> = LazyLock::new(|| {
        let schema = schemars::schema_for!(BriefFrontmatter);
        schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .map_or_else(Vec::new, |properties| properties.keys().cloned().collect())
    });
    &KEYS
}

/// The section set the template defines, as the schema's `x-canon-sections`: the headings of a feature brief, a
/// chore brief, and a fix brief, in order, and the optional ones.
pub fn sections_annotation() -> serde_json::Value {
    let headings = |defs: &[SectionDef]| defs.iter().map(|def| def.heading).collect::<Vec<_>>();
    serde_json::json!({
        "feature": headings(&FEATURE_SECTIONS),
        "chore": headings(&CHORE_SECTIONS),
        "fix": headings(&FIX_SECTIONS),
        "optional": [MATERIALS.heading],
    })
}
