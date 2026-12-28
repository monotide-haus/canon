//! `briefs.require_refs` (0.56 `canon-0-56-brief-design-refs`): a feature brief must cite the part of the design it builds, the
//! module of the module map it belongs to, and the code it brings over.
//!
//! # The setting
//! `canon.yaml`'s `briefs.require_refs` has three optional parts; a part that is absent checks nothing:
//!
//! - `design`: `paths` (a non-empty list of path globs, matched at the repository root), `anchor` (default `false`) and
//!   `pin` (absent, or `default-branch`).
//! - `modules`: `map`, `<file>#<anchor>`: the first fenced `yaml` block after that anchor lists the modules, as
//!   `modules[].name` or, for a mapping of names, its top-level keys.
//! - `imports`: `required` (default `true`).
//!
//! The section is validated when it is read: an unknown key, an empty `paths`, a `map` whose file, anchor or block is not there is
//! `CONFIG_INVALID` (reason `BRIEFS`) naming the key, so a typo fails closed ([`RequireRefs::load`]).
//!
//! # The three rules
//! Read by [`Refs::check`] over a `kind: feature` brief; the findings are whole-brief findings (`section: brief` in `waive:`):
//!
//! - `brief.design-ref`: a link in the `Source:` line or the `## Materials` section, as a markdown link `[text](path#anchor)` or a
//!   bare `path#anchor`, to a file matching `design.paths`; with `anchor: true` the link carries `#anchor` and the file has it
//!   (an explicit `{#id}` on a heading, an `<a id>` or `<a name>`, or the GitHub slug of a heading, Unicode letters kept).
//! - `brief.module-place`: the frontmatter `modules:` lists at least one name, each a module of the map.
//! - `brief.imports`: the frontmatter `imports:` is a non-empty list of `<repo>@<sha>:<path>` (`<sha>` seven or more lowercase hex
//!   characters) or `{ none: "<one-line reason>" }`. canon does not read the other repository.
//!
//! # A pinned design (0.62)
//! A design block that is active for the brief (the top one, or a matched conditional rule's) and has `pin:
//! default-branch` turns the pin on. A file such a block covers is cited `path@commit#anchor`, and every citation of it
//! is judged once, at the commit, against the default branch of `origin` as the clone records it
//! ([`crate::brief_pin`]); the checked-out copy is not read, and the other blocks covering the file accept the same
//! citation. With the pin on, only the one `Source:` line above the first section is read, as the contract has it.
//!
//! # An approved brief
//! On an approved, unedited brief nothing blocks: a missing citation is skipped, so a brief approved before the setting stays
//! clean, and a citation that is there and no longer holds (a file or anchor gone, a pin that fails, a module gone from
//! the map, a malformed `imports:`) is an advisory. A citation that names no commit is checked against the checked-out
//! files, as without the pin. An approval records the pinned citations it read; a brief that now lists others draws
//! `brief.pins-changed`. `canon briefs check` of an edited contract, and an approval of it, read every configured blocker again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_ingest::brief::{Brief, Frontmatter, Imports};
use canon_model::path_glob;

use crate::brief_pin::{Pin, PinJudge};
use crate::cli_error::CliError;

mod anchors;
mod setting;

pub use anchors::anchors_of;
use anchors::{cited_targets, heading_level, heading_of, resolve_from};
pub(crate) use anchors::{
    cited_words, headings_of, id_at_end, linked_parts, normalize, percent_decoded,
};
pub use setting::{ConditionalRule, Design, ModuleMap, Problem, RequireRefs};

/// The advisory of a configured design path that matches no tracked file.
pub(crate) const DESIGN_PATH_RULE: &str = "brief.design-path";

/// The advisory of an approved brief whose pinned citations differ from the approved ones. It is raised after the
/// waivers are applied, so none hides it.
pub(crate) const PINS_CHANGED_RULE: &str = "brief.pins-changed";

/// The key of the section, as the messages name it.
const SECTION: &str = "briefs.require_refs";

// ───────────────────────────── the check ─────────────────────────────

/// What a rule found, before [`crate::brief_check`] gives it a severity: a blocker, or an advisory when the brief is approved and the
/// citation is there but no longer holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefFinding {
    pub rule: &'static str,
    pub advisory: bool,
    pub line: usize,
    pub excerpt: String,
    pub hint: String,
    pub matched: Option<String>,
    /// A citation of a pinned file that fails: no new approval is recorded over it.
    pub failed_pin: bool,
}

/// What [`Refs::check`] found.
#[derive(Debug)]
pub struct RefCheck {
    pub findings: Vec<RefFinding>,
    /// The pinned citations read, `path@commit#anchor` sorted: `Some` when a pin is on for the brief.
    pub pins: Option<Vec<String>>,
    /// The [`PINS_CHANGED_RULE`] advisory, kept apart from `findings` because no waiver applies to it.
    pub changed: Option<RefFinding>,
}

/// The setting, and what it is checked against: the repository, the directory of the brief (for `../` links) and whether the brief is
/// approved and unedited.
#[derive(Debug, Clone)]
pub struct Refs {
    config: RequireRefs,
    repo: PathBuf,
    /// The brief's directory, relative to the repository, `/`-separated.
    brief_dir: String,
    approved: bool,
    /// The pinned citations the head approval recorded, when it recorded any list.
    approved_pins: Option<Vec<String>>,
    /// The design paths are held against the files git tracks: by the commands that judge one brief.
    check_paths: bool,
}

/// The links of the `Source:` line and the `## Materials` sections: what every design block reads.
#[derive(Default)]
struct Citations {
    /// The 0-based index of the `Source:` line read.
    source: Option<usize>,
    /// `(line, target)` of every link.
    targets: Vec<(usize, String)>,
}

/// The state of one check with a pin on.
struct Pinning<'a> {
    /// The active design blocks, the top one first.
    blocks: Vec<&'a Design>,
    judge: PinJudge<'a>,
    /// The pinned citations read, each with the line it is first on.
    read: BTreeMap<String, usize>,
}

impl<'a> Pinning<'a> {
    /// The block that judges the pinned citations of `path`: the first pinned one that covers it.
    fn owner(&self, path: &str) -> Option<&'a Design> {
        self.blocks
            .iter()
            .copied()
            .find(|block| block.pin && block.covers(path))
    }

    fn anchor_required(&self, path: &str) -> bool {
        self.blocks
            .iter()
            .any(|block| block.anchor && block.covers(path))
    }
}

/// One link of the `Source:` line or the `## Materials` section that names a design file.
struct DesignLink<'c> {
    line: usize,
    written: &'c str,
    path: String,
    /// The commit of a citation of a pinned file.
    rev: Option<&'c str>,
    fragment: Option<String>,
}

impl Refs {
    /// The setting of the repository's `canon.yaml` for the brief at `brief_path`; `None` when the repository requires nothing.
    pub fn load(repo: &Path, brief_path: &Path, approved: bool) -> Result<Option<Refs>, CliError> {
        let Some(config) = RequireRefs::load(repo)? else {
            return Ok(None);
        };
        let dir = brief_path.parent().unwrap_or(brief_path);
        let brief_dir = dir
            .strip_prefix(repo)
            .unwrap_or(dir)
            .to_string_lossy()
            .replace('\\', "/");
        Ok(Some(Refs {
            config,
            repo: repo.to_path_buf(),
            brief_dir,
            approved,
            approved_pins: None,
            check_paths: false,
        }))
    }

    /// Holds an approved brief's pinned citations against the ones `head`, its approval record, read.
    #[must_use]
    pub fn with_approval(mut self, head: Option<&canon_model::ChangeState>) -> Self {
        self.approved_pins = head
            .and_then(|head| head.brief_read.as_ref())
            .and_then(|read| read.pins.clone());
        self
    }

    /// Also says each design path that matches no tracked file (`canon briefs check` and `approve`).
    #[must_use]
    pub fn with_path_check(mut self) -> Self {
        self.check_paths = true;
        self
    }

    /// The `## ` titles the conditional rules require of a brief: each is a contract section of it.
    pub fn required_sections(&self) -> Vec<String> {
        self.config
            .conditional
            .iter()
            .flat_map(|rule| rule.required_sections.iter().cloned())
            .collect()
    }

    /// The findings of the rules over the brief `text` (already parsed as `brief`).
    pub fn check(&self, text: &str, brief: &Brief) -> RefCheck {
        let mut out = Vec::new();
        let frontmatter = brief.frontmatter.as_ref();
        let matched = self.matched_rules(frontmatter);
        let blocks: Vec<&Design> = self
            .config
            .design
            .iter()
            .chain(matched.iter().filter_map(|rule| rule.design.as_ref()))
            .collect();
        if self.check_paths {
            self.unmatched_paths(&blocks, &mut out);
        }
        let pinned = blocks.iter().any(|block| block.pin);
        let citations = if blocks.is_empty() {
            Citations::default()
        } else {
            self.citations(text, brief, pinned)
        };
        let mut pinning = pinned.then(|| Pinning {
            blocks,
            judge: PinJudge::new(&self.repo),
            read: BTreeMap::new(),
        });
        if let Some(design) = &self.config.design {
            let rule = ("brief.design-ref", None);
            self.design_with_rule(design, &citations, pinning.as_mut(), rule, &mut out);
        }
        if let Some(map) = &self.config.modules {
            self.modules(map, frontmatter, &mut out);
        }
        if self.config.imports {
            self.imports(frontmatter, &mut out);
        }
        for rule in matched {
            if let Some(design) = &rule.design {
                let named = ("brief.conditional-ref", Some(rule.id.as_str()));
                self.design_with_rule(design, &citations, pinning.as_mut(), named, &mut out);
            }
            for title in &rule.required_sections {
                if !has_non_empty_section(brief, title) {
                    self.push(
                        &mut out,
                        ("brief.conditional-ref", false, 1),
                        format!("conditional rule `{}` requires `## {title}`", rule.id),
                        format!(
                            "add a non-empty `## {title}` section to this brief (required by `briefs.require_refs.conditional` rule `{}`)",
                            rule.id
                        ),
                        Some(rule.id.clone()),
                    );
                }
            }
        }
        let changed = pinning
            .as_ref()
            .and_then(|pinning| self.pins_changed(pinning, citations.source));
        RefCheck {
            findings: out,
            pins: pinning.map(|pinning| pinning.read.into_keys().collect()),
            changed,
        }
    }

    /// One advisory for each path of the active design blocks that matches no tracked file; nothing when git cannot
    /// list them.
    fn unmatched_paths(&self, blocks: &[&Design], out: &mut Vec<RefFinding>) {
        if blocks.is_empty() {
            return;
        }
        let Some(tracked) = crate::git_rev::tracked_files(&self.repo) else {
            return;
        };
        let mut seen = std::collections::BTreeSet::new();
        for glob in blocks.iter().flat_map(|block| &block.paths) {
            if !seen.insert(glob) || tracked.iter().any(|path| glob_matches(glob, path)) {
                continue;
            }
            out.push(RefFinding {
                rule: DESIGN_PATH_RULE,
                advisory: true,
                line: 1,
                excerpt: format!("design path `{glob}` matches no tracked file"),
                hint: format!(
                    "no tracked file matches the design path `{glob}` of canon.yaml `{SECTION}`, so no link can name a design file through it; fix the path{}{}, or add the file to {}",
                    braces_note(glob),
                    crate::served::within("canon.yaml"),
                    crate::served::or("git", "the repository")
                ),
                matched: Some(glob.clone()),
                failed_pin: false,
            });
        }
    }

    /// The conditional rules the frontmatter's `touches:` paths activate.
    fn matched_rules(&self, frontmatter: Option<&Frontmatter>) -> Vec<&ConditionalRule> {
        let touched = frontmatter.map_or(&[][..], |fm| fm.touched_paths.as_slice());
        self.config
            .conditional
            .iter()
            .filter(|rule| {
                touched.iter().any(|path| {
                    rule.when_touches
                        .iter()
                        .any(|glob| glob_matches(glob, path))
                })
            })
            .collect()
    }

    /// A finding, or nothing: a missing citation (`cited` false) is skipped on an approved brief, a broken one is an advisory.
    fn push(
        &self,
        out: &mut Vec<RefFinding>,
        (rule, cited, line): (&'static str, bool, usize),
        excerpt: String,
        hint: String,
        matched: Option<String>,
    ) {
        if self.approved && !cited {
            return;
        }
        out.push(RefFinding {
            rule,
            advisory: self.approved,
            line,
            excerpt,
            hint,
            matched,
            failed_pin: false,
        });
    }

    /// The links of the `Source:` line and the `## Materials` sections. With a pin on the `Source:` line is the one the
    /// contract leaves out, above the first section; else the first one of the file.
    fn citations(&self, text: &str, brief: &Brief, pinned: bool) -> Citations {
        let source = if pinned {
            canon_ingest::contract::layout(text, &self.required_sections()).source_line
        } else {
            canon_ingest::markdown::field_index(text, "Source:")
        };
        Citations {
            source,
            targets: cited_targets(brief, source),
        }
    }

    /// `path@commit` of a file a pinned block covers, split and resolved. A branch or tag name is split off too, so it is
    /// refused as one; a file of the checkout whose own name holds `@` is that file.
    fn split_pin<'c>(&self, pinning: &Pinning<'_>, target: &'c str) -> Option<(String, &'c str)> {
        let (path, rev) = target.rsplit_once('@')?;
        let resolved = self.resolve(path)?;
        pinning.owner(&resolved)?;
        let a_file = || {
            self.resolve(target).is_some_and(|whole| {
                crate::git_rev::committed_file(&self.repo, &whole).is_ok_and(|held| held.is_some())
                    || self.repo.join(whole).is_file()
            })
        };
        (crate::brief_pin::is_commit_id(rev) || !a_file()).then_some((resolved, rev))
    }

    fn design_with_rule<'c>(
        &self,
        design: &Design,
        citations: &'c Citations,
        mut pinning: Option<&mut Pinning<'_>>,
        (rule_name, rule_id): (&'static str, Option<&str>),
        out: &mut Vec<RefFinding>,
    ) {
        let mut links: Vec<DesignLink<'c>> = Vec::new();
        for (line, written) in &citations.targets {
            let (target, fragment) = match written.split_once('#') {
                Some((target, fragment)) => (target, Some(percent_decoded(fragment))),
                None => (written.as_str(), None),
            };
            let split = pinning
                .as_deref()
                .and_then(|pinning| self.split_pin(pinning, target));
            let (path, rev) = match split {
                Some((path, rev)) => (path, Some(rev)),
                None => match self.resolve(target) {
                    Some(path) => (path, None),
                    None => continue,
                },
            };
            if !design.covers(&path) {
                continue;
            }
            if links
                .iter()
                .any(|l| l.path == path && l.rev == rev && l.fragment == fragment)
            {
                continue;
            }
            links.push(DesignLink {
                line: *line,
                written,
                path,
                rev,
                fragment,
            });
        }
        let globs = design
            .paths
            .iter()
            .map(|g| format!("`{g}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let rule_note = rule_id.map_or_default(|id| format!(" (conditional rule `{id}`)"));
        if links.is_empty() {
            let target = if design.pin {
                "path@commit#anchor"
            } else {
                "path#anchor"
            };
            let above = if pinning.is_some() {
                " above the first section, in a paragraph of its own,"
            } else {
                ""
            };
            let braces = design
                .paths
                .iter()
                .find(|glob| glob.contains('{'))
                .map_or("", |glob| braces_note(glob));
            self.push(
                out,
                (rule_name, false, citations.source.map_or(1, |i| i + 1)),
                format!("no link to a design file{rule_note}"),
                format!("link the part of the design this change builds in the `Source:` line{above} or a `## Materials` section, as `[text]({target})` or `{target}`; the design files are {globs}{rule_note}{braces}"),
                rule_id.map(str::to_string),
            );
            return;
        }
        for link in links {
            if let Some(pinning) = pinning.as_deref_mut() {
                if let Some(owner) = pinning.owner(&link.path) {
                    // A citation that names no commit is, on an approved brief, checked as without the pin.
                    if link.rev.is_some() || !self.approved {
                        if std::ptr::eq(owner, design) {
                            self.judge_pin(pinning, &link, (rule_name, &rule_note), out);
                        }
                        continue;
                    }
                }
            }
            let written = link.written.to_string();
            let Ok(file) = crate::git_rev::read_text(&self.repo, &link.path) else {
                self.push(
                    out,
                    (rule_name, true, link.line),
                    written.clone(),
                    format!(
                        "`{}` is not a readable file in the repository{rule_note}; fix the link",
                        link.path
                    ),
                    Some(written),
                );
                continue;
            };
            if !design.anchor {
                continue;
            }
            match link.fragment.as_deref().filter(|f| !f.is_empty()) {
                None => self.push(
                    out,
                    (rule_name, false, link.line),
                    written.clone(),
                    format!("the link carries no `#anchor`; name the part of `{}` this change builds{rule_note}", link.path),
                    Some(written),
                ),
                Some(anchor) if !anchors_of(&file).iter().any(|(id, _)| id == anchor) => self.push(
                    out,
                    (rule_name, true, link.line),
                    written.clone(),
                    format!("the anchor `#{anchor}` is not in `{}` (an explicit `{{#id}}`, an `<a id>`, or the GitHub slug of a heading){rule_note}; fix the link or the file", link.path),
                    Some(written),
                ),
                Some(_) => {}
            }
        }
    }

    /// Judges one citation of a pinned file at its commit, and keeps it among the pins read.
    fn judge_pin(
        &self,
        pinning: &mut Pinning<'_>,
        link: &DesignLink<'_>,
        (rule_name, rule_note): (&'static str, &str),
        out: &mut Vec<RefFinding>,
    ) {
        if let Some(rev) = link.rev {
            let anchor = link.fragment.as_ref().map_or_default(|f| format!("#{f}"));
            pinning
                .read
                .entry(format!("{}@{rev}{anchor}", link.path))
                .or_insert(link.line);
        }
        let refusal = pinning.judge.refusal(&Pin {
            written: link.written,
            path: &link.path,
            rev: link.rev,
            fragment: link.fragment.as_deref(),
            anchor_required: pinning.anchor_required(&link.path),
        });
        if let Some(hint) = refusal {
            out.push(RefFinding {
                rule: rule_name,
                advisory: self.approved,
                line: link.line,
                excerpt: link.written.to_string(),
                hint: format!("{hint}{rule_note}"),
                matched: Some(link.written.to_string()),
                failed_pin: true,
            });
        }
    }

    /// The advisory of an approved brief whose pinned citations are not the ones its approval read. An approval that
    /// recorded no list (given before the pin) is held to none.
    fn pins_changed(&self, pinning: &Pinning<'_>, source: Option<usize>) -> Option<RefFinding> {
        let approved = self.approved_pins.as_ref().filter(|_| self.approved)?;
        let added: Vec<(&String, usize)> = pinning
            .read
            .iter()
            .filter(|(pin, _)| !approved.contains(pin))
            .map(|(pin, line)| (pin, *line))
            .collect();
        let removed: Vec<&String> = approved
            .iter()
            .filter(|pin| !pinning.read.contains_key(*pin))
            .collect();
        if added.is_empty() && removed.is_empty() {
            return None;
        }
        let listed = |what: &str, pins: &mut dyn Iterator<Item = &String>| {
            let pins: Vec<String> = pins.map(|pin| format!("`{pin}`")).collect();
            (!pins.is_empty()).then(|| format!("{what} {}", pins.join(", ")))
        };
        let differences: Vec<String> = [
            listed("added", &mut added.iter().map(|(pin, _)| *pin)),
            listed("removed", &mut removed.into_iter()),
        ]
        .into_iter()
        .flatten()
        .collect();
        Some(RefFinding {
            rule: PINS_CHANGED_RULE,
            advisory: true,
            line: added
                .first()
                .map_or_else(|| source.map_or(1, |i| i + 1), |(_, line)| *line),
            excerpt: "the pinned citations differ from the approved ones".to_string(),
            hint: format!(
                "{}; the approval stands: restore the approved citations, or have the brief approved again to record these",
                differences.join("; ")
            ),
            matched: None,
            failed_pin: false,
        })
    }

    /// The repository-relative path a link names: `../` is the brief's directory, anything else the repository root.
    fn resolve(&self, path: &str) -> Option<String> {
        resolve_from(&self.brief_dir, path)
    }

    fn modules(
        &self,
        map: &ModuleMap,
        frontmatter: Option<&Frontmatter>,
        out: &mut Vec<RefFinding>,
    ) {
        let place = format!("{}#{}", map.file, map.anchor);
        let known = map.names.join(", ");
        let Some(listed) = frontmatter
            .and_then(|f| f.modules.as_ref())
            .filter(|m| !m.names.is_empty())
        else {
            self.push(
                out,
                ("brief.module-place", false, frontmatter.and_then(|f| f.modules.as_ref()).map_or(1, |m| m.line)),
                "no module named".to_string(),
                format!("name the module of the map `{place}` this change belongs to in the frontmatter, `modules: [<name>]`; the map lists: {known}"),
                None,
            );
            return;
        };
        for name in &listed.names {
            if map.names.iter().any(|n| n == name) {
                continue;
            }
            let near = map
                .names
                .iter()
                .filter(|n| canon_ingest::brief::edit_distance(n, name) <= 2)
                .map(|n| format!(" (did you mean `{n}`?)"))
                .next()
                .unwrap_or_default();
            self.push(
                out,
                ("brief.module-place", true, listed.line),
                name.clone(),
                format!(
                    "`{name}` is not a module of the map `{place}`{near}; the map lists: {known}"
                ),
                Some(name.clone()),
            );
        }
    }

    fn imports(&self, frontmatter: Option<&Frontmatter>, out: &mut Vec<RefFinding>) {
        const FORM: &str = "`imports:` is a list of `<repo>@<sha>:<path>` (the sha at least 7 lowercase hex characters), or `imports: { none: \"<one-line reason>\" }` when no code is brought over";
        let Some(decl) = frontmatter.and_then(|f| f.imports.as_ref()) else {
            self.push(
                out,
                ("brief.imports", false, 1),
                "no `imports:`".to_string(),
                format!("cite the code this change brings over in the frontmatter: {FORM}"),
                None,
            );
            return;
        };
        match &decl.value {
            Imports::List(items) if items.is_empty() => self.push(
                out,
                ("brief.imports", false, decl.line),
                "`imports:` is empty".to_string(),
                format!("an empty list says nothing: {FORM}"),
                None,
            ),
            Imports::List(items) => {
                for item in items {
                    match item.as_deref() {
                        Some(entry) if valid_import(entry) => {}
                        Some(entry) => self.push(
                            out,
                            ("brief.imports", true, decl.line),
                            entry.to_string(),
                            format!("`{entry}` is not `<repo>@<sha>:<path>` with a sha of at least 7 lowercase hex characters"),
                            Some(entry.to_string()),
                        ),
                        None => self.push(
                            out,
                            ("brief.imports", true, decl.line),
                            "an entry that is not text".to_string(),
                            format!("each entry is text, `<repo>@<sha>:<path>`: {FORM}"),
                            None,
                        ),
                    }
                }
            }
            Imports::None { reason }
                if reason.trim().is_empty() || reason.trim().contains('\n') =>
            {
                self.push(
                    out,
                    ("brief.imports", reason.trim().contains('\n'), decl.line),
                    "`none` with no one-line reason".to_string(),
                    format!("say why no code is brought over, in one line: {FORM}"),
                    None,
                );
            }
            Imports::None { .. } => {}
            Imports::Other(what) => self.push(
                out,
                ("brief.imports", true, decl.line),
                format!("`imports:` is {what}"),
                format!("{FORM}; a bare `none` is not accepted"),
                None,
            ),
        }
    }
}

/// Whether `brief` contains a `## <title>` heading (case-insensitive match) followed by at least one non-empty body
/// line before the next `##` heading.
fn has_non_empty_section(brief: &Brief, title: &str) -> bool {
    let wanted = title.trim().to_ascii_lowercase();
    for (idx, line) in brief.lines.iter().enumerate() {
        let Some((heading, _)) = heading_of(&line.text) else {
            continue;
        };
        if heading_level(&line.text) != Some(2) {
            continue;
        }
        if heading.trim().to_ascii_lowercase() != wanted {
            continue;
        }
        for body in brief.lines.iter().skip(idx + 1) {
            if heading_level(&body.text).is_some_and(|lvl| lvl <= 2) {
                break;
            }
            if !body.text.trim().is_empty() {
                return true;
            }
        }
    }
    false
}

/// Whether a glob over design files matches `path`; `docs/**/*.md` matches `docs/a.md` too (the matcher's `**` needs the `/` after it to be there,
/// a person reads it as "any depth, none included").
pub(crate) fn glob_matches(glob: &str, path: &str) -> bool {
    path_glob::matches_rooted(glob, path)
        || (glob.contains("**/") && path_glob::matches_rooted(&glob.replace("**/", ""), path))
}

/// What to say of a path that holds braces: a glob takes them literally.
fn braces_note(glob: &str) -> &'static str {
    if glob.contains('{') {
        " (canon does not expand braces: write each alternative as its own path)"
    } else {
        ""
    }
}

/// `<repo>@<sha>:<path>`: a repository name, a sha of seven or more lowercase hex characters, a path.
fn valid_import(entry: &str) -> bool {
    let Some((repo, rest)) = entry.split_once('@') else {
        return false;
    };
    let Some((sha, path)) = rest.split_once(':') else {
        return false;
    };
    !repo.is_empty()
        && !repo.contains(char::is_whitespace)
        && !repo.contains(':')
        && sha.len() >= 7
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !path.is_empty()
        && path.trim() == path
}

/// The link targets of one line of the brief: markdown links `[text](target)` (a title after a space is dropped), then every other
/// whitespace-separated token with the punctuation around it trimmed (a bare `path#anchor`). Which of them name a design file is decided
/// by `design.paths`, not here.
fn link_targets(line: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest_of_line = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find("](") {
        let after = &rest[open + 2..];
        let Some(close) = after.find(')') else {
            break;
        };
        let text_start = rest[..open].rfind('[').unwrap_or(open);
        rest_of_line.push_str(&rest[..text_start]);
        rest_of_line.push(' ');
        let target = after[..close]
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(['<', '>']);
        if !target.is_empty() {
            targets.push(target.to_string());
        }
        rest = &after[close + 1..];
    }
    rest_of_line.push_str(rest);
    for token in rest_of_line.split_whitespace() {
        let token = token.trim_matches(|c: char| {
            matches!(
                c,
                '`' | '\'' | '"' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | ':' | '*'
            )
        });
        let token = token.trim_end_matches('.');
        if !token.is_empty() {
            targets.push(token.to_string());
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_is_repo_at_a_sha_of_seven_lowercase_hex_and_a_path() {
        assert!(valid_import("forca@abc1234:packages/launcher"));
        assert!(!valid_import("forca@abc123:packages/launcher"));
        assert!(!valid_import("forca@ABC1234:packages/launcher"));
        assert!(!valid_import("forca@abc1234:"));
        assert!(!valid_import("forca:packages/launcher"));
    }

    #[test]
    fn links_are_markdown_targets_and_bare_tokens_once() {
        let targets = link_targets("Source: see [the layer](docs/design/x.md#layer \"t\") and `docs/design/y.md#a`, later.");
        assert!(
            targets.contains(&"docs/design/x.md#layer".to_string()),
            "{targets:?}"
        );
        assert!(
            targets.contains(&"docs/design/y.md#a".to_string()),
            "{targets:?}"
        );
        assert_eq!(
            targets
                .iter()
                .filter(|t| t.starts_with("docs/design/x.md"))
                .count(),
            1
        );
    }
}
