//! The lines of a brief that speak of deleting or contacting (0.63.1). A delegation whose `untouched` keeps one of the
//! two for a person asks for an answer to each such line: the kind in the frontmatter's `touches`, which leaves the brief
//! to a person, or a `waive` entry that an approving plan review has read.
//!
//! Every line of the body is read, whatever its section: fenced code and the title too, the frontmatter, HTML comments
//! and canon's `Approved:` line not. A line is asked about when it holds a word of a kind's list, ignoring letter case,
//! negated or quoted as well: telling what a sentence means is the reader's part.
//!
//! Under `review_holds: later-edits` (0.68) the same words find what an edit added after the plan review
//! ([`risk_lines`]), whether or not the entry has an `untouched`: there a comment and a word over a line break
//! count too. There is no list for spending or for a person's hands: only `touches` says those.

use std::collections::BTreeMap;
use std::path::Path;

use canon_ingest::brief::Brief;
use canon_ingest::contract;
use canon_model::files::brief::{Touch, Waiver};
use canon_model::files::policy_yaml::BriefsSection;
use canon_model::paths;
use schemars::JsonSchema;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization as _;

use crate::cli_error::CliError;

pub const DELETION_RULE: &str = "brief.deletion-word";
pub const CONTACT_RULE: &str = "brief.contact-word";
/// A `touches` that names paths and no kind.
pub const NO_KIND_RULE: &str = "brief.no-kind";
pub const TOUCHES_MISSING_RULE: &str = "brief.touches-missing";
/// The section a waiver names for a line above the first `## ` heading, and for a finding of the whole brief.
pub const WHOLE_BRIEF: &str = "brief";

// Each kind's forms (0.69, #434): one is listed when the lines it finds in this repository's briefs are mostly worth asking
// about, or when it is seldom in ordinary text. So a verb is listed where its noun or its bare stem finds other talk.
const DELETION: &[&str] = &[
    "delet",
    "destroy",
    "erase",
    "erasing",
    "erasure",
    "purge",
    "purging",
    "revok",
    "revoc",
    "drop table",
    "drop column",
    "truncate table",
    "logout",
    // No form of `remove`: most lines with one delete nothing.
    "삭제",
    "파기",
    "폐기",
    "지우",
    "지운",
    "지워",
    "지웁",
    "지울",
    "지웠",
    "지움",
    "없애",
    "없앨",
    "없앤다",
    "없앴",
    "없앱",
    "제거하",
    "제거한",
    "제거할",
    "제거합",
    "제거해",
    "제거했",
    "제거되",
    "제거된다",
    "제거됩",
    "제거됐",
    "말소",
    "탈퇴",
    "철회",
    // Not `해지` alone, which `정해지다` and `더해지다` hold.
    "해지하",
    "해지한",
    "해지할",
    "해지해",
    "해지합",
    "해지했",
    "해지를",
    "해지된",
    "해지됩",
    "구독 해지",
    "계약 해지",
    "계정 해지",
    "로그아웃",
    // Ending a session or a connection; `끊` and `끝내` alone find any interruption and any finishing.
    "세션을 끊",
    "세션을 끝",
    "세션을 모두 끊",
    "세션을 모두 끝",
    "로그인을 끊",
    "로그인을 끝",
    "접속을 끊",
    "연결을 끊",
    "접근을 끊",
    "구독을 끊",
    "계정을 끊",
];
/// Deletion words found only as words of their own ([`Word::whole`]): `swipe`, `design output`, `send every` and `log output`
/// hold one of them.
const DELETION_WHOLE: &[&str] = &[
    "wipe",
    "wipes",
    "wiped",
    "wiping",
    "sign out",
    "signs out",
    "sign-out",
    "signout",
    "log out",
    "logs out",
    "end every",
    "end all",
];
const CONTACT: &[&str] = &[
    "email",
    "e-mail",
    "notif",
    "send a message",
    "sends a message",
    "text message",
    "direct message",
    "contact the user",
    "contacts the user",
    "slack",
    "invit",
    "remind",
    "unsubscrib",
    "연락",
    "메일",
    "발송",
    "알림",
    "통지",
    "통보",
    "초대",
    "문자 메시지",
    // Not `공지` alone, which `인공지능` holds, nor `전화`, which `전화번호` and `이전화면` hold.
    "공지를",
    "공지하",
    "공지한",
    "공지합",
    "공지해",
    "전화를 걸",
    "전화를 건",
    "전화로",
    "전화한",
    "전화합",
    "전화해",
];
const CONTACT_WHOLE: &[&str] = &["sms"];

/// One word of a list, in lower case. A policy's word is found wherever its letters stand.
#[derive(Debug, Clone)]
struct Word {
    text: String,
    /// Found only where no letter or digit of the Latin alphabet goes on before or after it; a particle may (`SMS를`).
    whole: bool,
}

impl Word {
    fn is_in(&self, text: &str) -> bool {
        if !self.whole {
            return text.contains(&self.text);
        }
        let goes_on = |next: Option<char>| next.is_some_and(|c| c.is_ascii_alphanumeric());
        text.match_indices(&self.text).any(|(at, found)| {
            !goes_on(text[..at].chars().next_back())
                && !goes_on(text[at + found.len()..].chars().next())
        })
    }
}

/// canon's own words of one kind.
fn own(anywhere: &[&str], whole: &[&str]) -> Vec<Word> {
    let word = |whole: bool| {
        move |text: &&str| Word {
            text: (*text).to_string(),
            whole,
        }
    };
    let anywhere = anywhere.iter().map(word(false));
    anywhere.chain(whole.iter().map(word(true))).collect()
}

/// The words of each kind: canon's own, or those of the policy's `briefs.risk_words`.
#[derive(Debug, Clone)]
pub struct Words {
    deletion: Vec<Word>,
    contact: Vec<Word>,
    /// What the `untouched` of some `delegation:` entry holds. Nothing is asked about a brief where no entry has one.
    kept: Vec<Touch>,
}

impl Default for Words {
    /// canon's own words, under a policy that keeps nothing out.
    fn default() -> Self {
        Self {
            deletion: own(DELETION, DELETION_WHOLE),
            contact: own(CONTACT, CONTACT_WHOLE),
            kept: Vec::new(),
        }
    }
}

impl Words {
    /// The words of the repository at `repo`. A list the policy has replaces canon's of its kind, and an empty one turns
    /// the kind off. A `briefs` section that does not read is refused; a policy that is no YAML is the gate's to report.
    pub fn read(repo: &Path) -> Result<Self, CliError> {
        let raw = match std::fs::read_to_string(repo.join(paths::POLICY_FILE)) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(crate::cli_error::failed(
                    crate::read_cause::policy_code(&e),
                    format!("cannot read `{}`: {e}", paths::POLICY_FILE),
                )
                .hint(atip::Hint::text(crate::served::operators(
                    "make the policy file readable by this user, then run the command again",
                ))))
            }
        };
        let Ok(serde_yaml::Value::Mapping(policy)) = serde_yaml::from_str(&raw) else {
            return Ok(Self::default());
        };
        let mut words = Self {
            kept: crate::delegation::declared_in(&raw)
                .grants
                .into_iter()
                .filter_map(|grant| grant.scope.untouched)
                .flatten()
                .collect(),
            ..Self::default()
        };
        let Some(section) = policy.get("briefs") else {
            return Ok(words);
        };
        let section: BriefsSection = serde_yaml::from_value(section.clone()).map_err(|e| {
            crate::cli_error::refused(
                "POLICY_INVALID",
                format!("`briefs` in {} does not read: {e}", paths::POLICY_FILE),
            )
            .hint(atip::Hint::text("`briefs.risk_words` has the optional keys `deletion` and `contact`, each a list of words; fix it, then the owner approves the policy again (`canon policy approve`)"))
        })?;
        let listed = section.risk_words.unwrap_or_default();
        let lower = |list: Vec<String>| -> Vec<Word> {
            list.iter()
                .map(|word| word.trim().to_lowercase())
                .filter(|word| !word.is_empty())
                .map(|text| Word { text, whole: false })
                .collect()
        };
        if let Some(list) = listed.deletion {
            words.deletion = lower(list);
        }
        if let Some(list) = listed.contact {
            words.contact = lower(list);
        }
        Ok(words)
    }

    /// Whether some entry keeps anything out, so that a brief is asked what it touches.
    pub fn any_kept(&self) -> bool {
        !self.kept.is_empty()
    }
}

/// The rule that reports a line of `touch`'s words.
pub fn rule_of(touch: Touch) -> &'static str {
    match touch {
        Touch::Contact => CONTACT_RULE,
        _ => DELETION_RULE,
    }
}

/// Whether a `waive` entry of `rule` needs `match`: none answers a whole section unseen.
pub fn needs_match(rule: &str) -> bool {
    rule == DELETION_RULE || rule == CONTACT_RULE
}

/// A line that holds a word of a kind's list; a line with words of both kinds is asked about twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub touch: Touch,
    /// The key of the section the line is in, or [`WHOLE_BRIEF`].
    pub section: &'static str,
    pub line: usize,
    /// The line, its runs of white space made one: what a `match` is looked for in.
    pub text: String,
}

/// The asked lines of the brief `text`, parsed as `brief`, in file order. `text` has `\n` line endings.
pub fn asked(text: &str, brief: &Brief, words: &Words) -> Vec<Asked> {
    let approved = contract::approval_line(text).map(|index| index + 1);
    let mut found = Vec::new();
    for line in canon_ingest::brief::body_lines(text) {
        if line.text.is_empty() || approved == Some(line.no) {
            continue;
        }
        let flat = line.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let lower = flat.to_lowercase();
        for (touch, list) in [
            (Touch::Deletion, &words.deletion),
            (Touch::Contact, &words.contact),
        ] {
            if !words.kept.contains(&touch) || !list.iter().any(|word| word.is_in(&lower)) {
                continue;
            }
            let section = brief
                .sections
                .iter()
                .find(|section| (section.start..section.end).contains(&(line.no - 1)))
                .map_or(WHOLE_BRIEF, |section| section.key);
            found.push(Asked {
                touch,
                section,
                line: line.no,
                text: flat.clone(),
            });
        }
    }
    found
}

/// A block of the contract that holds a word of deleting or contacting ([`risk_lines`]).
#[derive(Debug, Clone)]
pub struct RiskLine {
    /// The name of its contract section.
    pub section: String,
    /// `sha256:<hex>` of the block and of what it stands under ([`contract::Block`]): what a review records of it.
    pub digest: String,
    pub touch: Touch,
    /// The line of the word, or the first of the block where it runs over a line break.
    pub line: usize,
    /// That line, or the block.
    pub text: String,
}

/// The blocks of the contract that hold a word of deleting or contacting, whatever the policy keeps for a person (0.68), each
/// once, in file order. A block is a whole paragraph or item, since the word may be on one line and what turns its meaning
/// on the next; the digest covers the headings and the items above it for the same reason. A word is found in a comment too, and however
/// it is written ([`plain`]). Materials, the title and the `Source:` line are outside the contract and are left out. `required`
/// are the sections the repository requires.
pub fn risk_lines(text: &str, words: &Words, required: &[String]) -> Vec<RiskLine> {
    let kinds = [
        (Touch::Deletion, &words.deletion),
        (Touch::Contact, &words.contact),
    ]
    .map(|(touch, list)| {
        (
            touch,
            list.iter()
                .map(|word| Word {
                    text: plain(&word.text),
                    whole: word.whole,
                })
                .filter(|word| !word.text.is_empty())
                .collect::<Vec<_>>(),
        )
    });
    let kind_in = |text: &str| {
        let text = plain(text);
        kinds
            .iter()
            .find(|(_, list)| list.iter().any(|word| word.is_in(&text)))
            .map(|(touch, _)| *touch)
    };
    let raw: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    // A comment may hold a word, and may stand in the middle of one.
    let bare = canon_ingest::brief::body_lines(text);
    contract::blocks(text, required)
        .into_iter()
        .filter_map(|block| {
            let without: Vec<&str> = bare[block.lines.clone()]
                .iter()
                .map(|line| line.text.trim())
                .collect();
            let touch = kind_in(&block.text).or_else(|| kind_in(&without.join(" ")))?;
            let at = block.lines.clone().find(|&index| {
                kind_in(raw[index])
                    .or_else(|| kind_in(&bare[index].text))
                    .is_some()
            });
            let mut read = String::new();
            for above in &block.under {
                read.push_str(above);
                read.push('\n');
            }
            read.push_str(&block.text);
            Some(RiskLine {
                section: block.section,
                digest: format!(
                    "sha256:{}",
                    crate::brief_approve::sha256_hex(read.as_bytes())
                ),
                touch,
                line: at.unwrap_or(block.lines.start) + 1,
                text: at.map_or(block.text, |index| raw[index].to_string()),
            })
        })
        .collect()
}

/// `text` as a word is looked for in it: compatible forms made one (decomposed Hangul, wide letters), characters nobody sees left out,
/// lower case, and each run of white space one space.
fn plain(text: &str) -> String {
    let seen = text
        .chars()
        .filter(|c| !is_invisible(*c))
        .nfkc()
        .collect::<String>()
        .to_lowercase();
    seen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A character that takes no room and may stand inside a word: soft hyphen, zero-width and direction marks, variation
/// selectors, Hangul fillers.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0000}'..='\u{e0fff}')
}

/// [`risk_lines`] as a plan review records them: the digests of each section's blocks, each once.
pub fn recorded_lines(
    text: &str,
    words: &Words,
    required: &[String],
) -> BTreeMap<String, Vec<String>> {
    let mut sections: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in risk_lines(text, words, required) {
        let digests = sections.entry(line.section).or_default();
        if !digests.contains(&line.digest) {
            digests.push(line.digest);
        }
    }
    sections
}

/// The `waive` entries of `brief` that answer an asked line or a `touches` without a kind: the ones a review records.
pub fn answers(brief: &Brief) -> Vec<Waiver> {
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    brief
        .frontmatter
        .iter()
        .flat_map(|front| &front.waivers)
        .filter(|entry| entry.unknown_keys.is_empty() && entry.not_text.is_empty())
        .filter_map(|entry| {
            let rule = filled(&entry.rule)?;
            let needs = needs_match(&rule);
            if !needs && rule != NO_KIND_RULE {
                return None;
            }
            let match_text = entry.match_text.clone();
            match &match_text {
                Some(text) if text.trim().is_empty() => return None,
                None if needs => return None,
                _ => {}
            }
            Some(Waiver {
                rule,
                section: filled(&entry.section)?,
                reason: filled(&entry.reason)?,
                match_text,
            })
        })
        .collect()
}

/// Whether the entry `answer` answers the asked line.
pub fn covers(answer: &Waiver, line: &Asked) -> bool {
    answer.rule == rule_of(line.touch)
        && answer.section == line.section
        && answer
            .match_text
            .as_deref()
            .is_some_and(|text| line.text.contains(text))
}

/// Whether `brief` names paths in `touches` and none of the four kinds.
pub fn names_no_kind(brief: &Brief) -> bool {
    brief.frontmatter.as_ref().is_some_and(|front| {
        front.touches.as_ref().is_some_and(Vec::is_empty) && !front.touched_paths.is_empty()
    })
}

/// An asked line and what answers it, as `canon reviews brief` shows it to the reviewer.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AskedLine {
    pub kind: Touch,
    pub section: &'static str,
    pub line: usize,
    pub text: String,
    /// `touches` when the frontmatter declares the kind, `waive` when an entry answers the line, else `none`.
    pub answered_by: &'static str,
    /// The reason of the `waive` entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Every asked line of `brief` with its answer.
pub fn with_answers(text: &str, brief: &Brief, words: &Words) -> Vec<AskedLine> {
    let answers = answers(brief);
    let declared = brief
        .frontmatter
        .as_ref()
        .and_then(|front| front.touches.as_deref())
        .unwrap_or_default();
    asked(text, brief, words)
        .into_iter()
        .map(|line| {
            let waived = answers.iter().find(|answer| covers(answer, &line));
            let (answered_by, reason) = if declared.contains(&line.touch) {
                ("touches", None)
            } else if let Some(answer) = waived {
                ("waive", Some(answer.reason.clone()))
            } else {
                ("none", None)
            };
            AskedLine {
                kind: line.touch,
                section: line.section,
                line: line.line,
                text: line.text,
                answered_by,
                reason,
            }
        })
        .collect()
}

/// The text form of `asked`: what the reviewer signs beside the brief.
pub(crate) fn say_asked(json: bool, asked: &[AskedLine]) {
    for line in asked {
        let answer = match &line.reason {
            Some(reason) => format!("waived: {reason}"),
            None if line.answered_by == "touches" => "declared in `touches`".to_string(),
            None => "no answer".to_string(),
        };
        crate::say!(
            json,
            "  asked {} line {} ({}): {} — {answer}",
            line.section,
            line.line,
            line.kind.as_str(),
            line.text
        );
    }
}
