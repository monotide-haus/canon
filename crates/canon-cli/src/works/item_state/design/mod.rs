//! How far the sections of the design are built beside what is written of them, computed like the state of an item from what
//! is recorded already. Nobody writes it down, and nothing is refused by it.
//!
//! A section is written first and built later, and its text goes on changing. What says last how the two stand counts:
//!
//! | says that it is built | says that its text is ahead |
//! |---|---|
//! | a finished build or fix that delivered its code | a finished work that delivered text and no code |
//! | the scenarios right below it, all built | a line that says that its meaning changed, or that it came from another section |
//! | the last survey, with a proof | the last survey, when it found it not built |
//!
//! | progress | when |
//! |---|---|
//! | `in_work` | an open build or fix is about it |
//! | `built` | something says that it is built |
//! | `partly_built` | it is built and a section below it is `text_first`, or some of its scenarios are built and not all |
//! | `text_first` | it is not built, and something says that its text is ahead |
//! | `unchecked` | no record says whether it is built |
//!
//! A built section can have come apart from its text since: the text is ahead ([`DesignProgress::text_ahead`]), or the code a
//! survey was shown changed and the text did not ([`code_since`]).
//!
//! A section that is dropped or has nothing to build has no progress. A text that changed alone says nothing: most changes of
//! a text leave what is to be built as it was, so a section whose text nobody recorded a change of is not ahead.

mod code_since;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use canon_model::ItemEvent;
use canon_model::work_event::NotCompared;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use self::code_since::Shown;
use super::super::items::Item;
use super::{Ground, States, of_work};

/// The source of the sections of the design.
const SOURCE: &str = "design";

/// How far a section of the design is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    Built,
    PartlyBuilt,
    InWork,
    TextFirst,
    Unchecked,
}

/// How far a section of the design is built, and what says that its text is ahead of that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DesignProgress {
    /// `built`, `partly_built`, `in_work`, `text_first` (written, not built yet) or `unchecked` (no record says whether it is built).
    pub progress: Progress,
    /// What says that its text is newer than what is built: works that delivered text, a survey that found it not built, and
    /// lines that say that it changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub text_ahead: Vec<Ground>,
    /// The sections below it that are written and not built, when it is built itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub text_first_below: Vec<String>,
    /// The files a survey found it built by that changed since, while its text did not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub code_changed: Vec<String>,
}

impl DesignProgress {
    /// Whether what is written and what is built do not go together, and nobody is building it.
    pub(crate) fn is_out_of_step(&self) -> bool {
        match self.progress {
            Progress::PartlyBuilt | Progress::TextFirst => true,
            Progress::Built => !self.text_ahead.is_empty() || !self.code_changed.is_empty(),
            Progress::InWork | Progress::Unchecked => false,
        }
    }
}

/// How far the sections of the design are built.
#[derive(Debug, Default)]
pub(crate) struct Designs {
    /// That of each section that is to be built, by its id.
    pub(crate) sections: HashMap<String, DesignProgress>,
    /// Why nobody can say of a section whether its code or its text changed since it was surveyed.
    pub(crate) not_compared: Vec<NotCompared>,
}

/// Whether `item` is a section of the design.
pub(crate) fn is_design(item: &str) -> bool {
    item.split_once('#')
        .is_some_and(|(source, _)| source == SOURCE)
}

impl States {
    /// How far each section of the design among `items` is built. What is below a section has to be among them.
    pub(crate) fn designs(&self, repo: &Path, items: &[Item]) -> Designs {
        let sections = || items.iter().filter(|item| is_design(&item.id));
        let mut found: HashMap<String, DesignProgress> = sections()
            .filter_map(|item| Some((item.id.clone(), self.design(&item.id)?)))
            .collect();
        let above: HashMap<&str, &[String]> = sections()
            .map(|item| (item.id.as_str(), item.above.as_slice()))
            .collect();
        let text_first: Vec<&str> = sections()
            .map(|item| item.id.as_str())
            .filter(|id| {
                let design = found.get(*id);
                design.is_some_and(|design| design.progress == Progress::TextFirst)
            })
            .collect();
        for id in text_first {
            let mut seen = HashSet::from([id]);
            let mut left = vec![id];
            while let Some(below) = left.pop() {
                for over in above.get(below).copied().unwrap_or_default() {
                    if !seen.insert(over) {
                        continue;
                    }
                    left.push(over);
                    if let Some(design) = found.get_mut(over)
                        && matches!(design.progress, Progress::Built | Progress::PartlyBuilt)
                    {
                        design.progress = Progress::PartlyBuilt;
                        design.text_first_below.push(id.to_string());
                    }
                }
            }
        }
        let not_compared = self.add_changed_code(repo, items, &mut found);
        Designs {
            sections: found,
            not_compared,
        }
    }

    /// Says of each section of `found` that a survey found built last which files of its proof changed since, when its text did
    /// not; gives what could not be read.
    fn add_changed_code(
        &self,
        repo: &Path,
        items: &[Item],
        found: &mut HashMap<String, DesignProgress>,
    ) -> Vec<NotCompared> {
        let sections = || items.iter().filter(|item| is_design(&item.id));
        let shown: Vec<Shown<'_>> = sections()
            .filter(|item| {
                found.get(&item.id).is_some_and(|design| {
                    matches!(design.progress, Progress::Built | Progress::PartlyBuilt)
                })
            })
            .filter_map(|item| self.shown(item))
            .collect();
        let since = code_since::since(repo, shown, &self.design_files);
        for (id, files) in since.changed {
            if let Some(design) = found.get_mut(id) {
                design.code_changed = files;
            }
        }
        let not_known = since.not_known.into_iter();
        not_known
            .map(|reason| NotCompared {
                repository: self.here.clone(),
                source: Some(SOURCE.to_string()),
                work: None,
                reason,
            })
            .collect()
    }

    /// What the last survey was shown of `item`, when nothing has built it since.
    fn shown<'s>(&'s self, item: &'s Item) -> Option<Shown<'s>> {
        let names = self.lines.names(&item.id);
        let row = self.surveyed(&names)?;
        let works = self.about(&names);
        let is_built_since = works
            .iter()
            .any(|about| about.has_code && about.ended_at > row.at);
        if is_built_since {
            return None;
        }
        let path = item.path.as_deref()?;
        let (_, name) = item.id.split_once('#')?;
        let in_file = name.strip_prefix(path);
        Some(Shown {
            id: &item.id,
            name: in_file
                .and_then(|name| name.strip_prefix('/'))
                .unwrap_or(name),
            path,
            commit: row.commit.as_deref()?,
            proof: row.proof.as_deref()?,
        })
    }

    /// How far the section `item` is built, whatever is below it; `None` when it is not to be built.
    fn design(&self, item: &str) -> Option<DesignProgress> {
        if self.is_not_to_build(item) {
            return None;
        }
        let names = self.lines.names(item);
        let works = self.about(&names);
        let built = self.grounds(item, &names, &works);
        let text_ahead = self.text_ahead(item, &names, &built);
        let became = self.lines.became(item);
        let before: Vec<&str> = became.iter().map(|(from, _)| *from).collect();
        let is_building = works
            .iter()
            .chain(&self.about(&before))
            .any(|about| about.is_open && about.builds);
        let is_begun = || {
            let scenarios = self.under(item, &names).scenarios;
            scenarios
                .iter()
                .any(|id| self.scenarios.proof(id).is_some())
        };
        let progress = if is_building {
            Progress::InWork
        } else if !built.is_empty() {
            Progress::Built
        } else if is_begun() {
            Progress::PartlyBuilt
        } else if !text_ahead.is_empty() {
            Progress::TextFirst
        } else {
            Progress::Unchecked
        };
        Some(DesignProgress {
            progress,
            text_ahead,
            text_first_below: Vec::new(),
            code_changed: Vec::new(),
        })
    }

    /// What says that the text of `item`, which stands on `built`, is newer than that. Of a section that stands on something
    /// without a time nobody can say so.
    fn text_ahead(&self, item: &str, names: &[&str], built: &[Ground]) -> Vec<Ground> {
        let works = self.about(names);
        let row = self.surveyed(names);
        let last_built = built
            .iter()
            .filter_map(|ground| match ground {
                Ground::Row { .. } => row?.at,
                _ => self.since(&works, ground),
            })
            .max();
        let is_newer = |at: Option<DateTime<Utc>>| {
            built.is_empty() || last_built.is_some_and(|built| at.is_some_and(|at| at > built))
        };
        let texts = works
            .iter()
            .filter(|about| about.has_delivered && !about.has_code && is_newer(about.ended_at))
            .map(|about| of_work(about));
        let not_built = row
            .filter(|row| row.is_open && is_newer(row.at))
            .map(|row| Ground::Work {
                id: row.work.clone(),
                repository: row.repository.clone(),
            });
        let changed = self
            .change(item, names, built)
            .filter(|line| is_newer(Some(line.envelope.at)))
            .map(Ground::of_line);
        texts.chain(not_built).chain(changed).collect()
    }

    /// The last line that says that the meaning of `item` changed, or that it came from another section; none once somebody has
    /// looked at everything it is built by. What a survey row says is not looked at again, only surveyed again.
    fn change<'s>(
        &'s self,
        item: &'s str,
        names: &[&str],
        built: &[Ground],
    ) -> Option<&'s ItemEvent> {
        let became = self.lines.became(item).into_iter();
        let last = became
            .filter_map(|(_, line)| line)
            .chain(self.lines.changed(item))
            .max_by_key(|line| line.place())?;
        let is_surveyed_only = built
            .iter()
            .all(|ground| matches!(ground, Ground::Row { .. }));
        let is_open = is_surveyed_only || !self.not_looked_at(item, names).is_empty();
        is_open.then_some(last)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::{About, Surveyed};
    use super::*;
    use crate::items::Lines;

    const ITEM: &str = "design#login";

    fn at(time: &str) -> Option<DateTime<Utc>> {
        Some(format!("2026-12-{time}:00Z").parse().unwrap())
    }

    /// A finished build that delivered code.
    fn build(ended: &str) -> About {
        About {
            repository: None,
            id: format!("build-{ended}"),
            is_open: false,
            has_delivered: true,
            builds: true,
            has_code: true,
            opened_at: at("01T00:00"),
            ended_at: at(ended),
        }
    }

    /// A finished documentation that delivered text.
    fn text(ended: &str) -> About {
        About {
            id: format!("text-{ended}"),
            builds: false,
            has_code: false,
            ..build(ended)
        }
    }

    fn open(work: About) -> About {
        About {
            is_open: true,
            has_delivered: false,
            has_code: false,
            ended_at: None,
            ..work
        }
    }

    fn surveyed(is_done: bool, ended: &str) -> Surveyed {
        Surveyed {
            order: 0,
            repository: None,
            work: "survey".into(),
            proof: is_done.then(|| "src/login.rs".into()),
            is_open: !is_done,
            at: at(ended),
            commit: None,
        }
    }

    fn line(time: &str, seq: u32, content: &Value) -> ItemEvent {
        let mut event = json!({
            "schema": 1, "kind": "item_event", "at": at(time), "actor": {"agent_id": "ada"},
            "event_id": ulid::Ulid::new().to_string(), "seq": seq, "item": ITEM
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        serde_json::from_value(event).unwrap()
    }

    fn states(works: Vec<About>, row: Option<Surveyed>, lines: Vec<ItemEvent>) -> States {
        let lines = lines
            .into_iter()
            .fold(Lines::default(), |lines, line| lines.with(line));
        States {
            lines,
            works: HashMap::from([(ITEM.to_string(), works)]),
            rows: row.into_iter().map(|row| (ITEM.to_string(), row)).collect(),
            ..States::default()
        }
    }

    fn progress(states: &States) -> (Progress, usize) {
        let design = states.design(ITEM).unwrap();
        (design.progress, design.text_ahead.len())
    }

    #[test]
    fn works_items_17_what_says_last_how_text_and_build_stand_counts() {
        use Progress::{Built, InWork, TextFirst, Unchecked};
        let changed = || json!({"event": "changed", "decision": "#2"});
        for (said, works, row, lines, wanted) in [
            ("nothing", vec![], None, vec![], (Unchecked, 0)),
            (
                "only text",
                vec![text("02T10:00")],
                None,
                vec![],
                (TextFirst, 1),
            ),
            (
                "a survey found it not built",
                vec![],
                Some(surveyed(false, "02T10:00")),
                vec![],
                (TextFirst, 1),
            ),
            (
                "text, then the build",
                vec![text("02T10:00"), build("03T10:00")],
                None,
                vec![],
                (Built, 0),
            ),
            (
                "the build, then text",
                vec![build("02T10:00"), text("03T10:00")],
                None,
                vec![],
                (Built, 1),
            ),
            (
                "text written of a build, then a survey with a proof",
                vec![build("02T10:00"), text("03T10:00")],
                Some(surveyed(true, "04T10:00")),
                vec![],
                (Built, 0),
            ),
            (
                "built, then marked as changed",
                vec![build("02T10:00")],
                None,
                vec![line("03T10:00", 1, &changed())],
                (Built, 1),
            ),
            (
                "marked as changed, then built",
                vec![build("03T10:00")],
                None,
                vec![line("02T10:00", 1, &changed())],
                (Built, 0),
            ),
            (
                "surveyed with a proof, then marked as changed",
                vec![],
                Some(surveyed(true, "02T10:00")),
                vec![line("03T10:00", 1, &changed())],
                (Built, 1),
            ),
            (
                "written, and somebody builds it",
                vec![text("02T10:00"), open(build("03T10:00"))],
                None,
                vec![],
                (InWork, 1),
            ),
            (
                "somebody writes it, which builds nothing",
                vec![open(text("02T10:00"))],
                None,
                vec![],
                (Unchecked, 0),
            ),
        ] {
            assert_eq!(progress(&states(works, row, lines)), wanted, "{said}");
        }
    }

    #[test]
    fn a_change_somebody_looked_at_is_not_ahead() {
        let changed = line(
            "03T10:00",
            1,
            &json!({"event": "changed", "decision": "#2"}),
        );
        let looked = json!({"event": "looked", "work": "build-02T10:00"});
        let states = states(
            vec![build("02T10:00")],
            None,
            vec![changed, line("04T10:00", 2, &looked)],
        );
        assert_eq!(progress(&states), (Progress::Built, 0));
    }

    #[test]
    fn a_section_that_is_not_to_be_built_has_no_progress() {
        for content in [
            json!({"event": "note", "reason": "it only explains"}),
            json!({"event": "dropped", "decision": "#1"}),
        ] {
            let states = states(
                vec![text("02T10:00")],
                None,
                vec![line("03T10:00", 1, &content)],
            );
            assert_eq!(states.design(ITEM), None, "{content}");
        }
    }

    #[test]
    fn works_items_18_a_built_section_is_partly_built_while_one_below_it_is_only_written() {
        let section = |id: &str, above: &[&str]| Item {
            id: id.into(),
            source: SOURCE.into(),
            title: id.into(),
            above: above.iter().map(ToString::to_string).collect(),
            path: None,
            line: None,
            pointer: None,
        };
        let items = [
            section(ITEM, &[]),
            section("design#codes", &[ITEM]),
            section("design#later-codes", &["design#codes"]),
        ];
        let mut states = states(vec![build("02T10:00")], None, vec![]);
        let later = "design#later-codes";
        states
            .rows
            .insert(later.into(), surveyed(false, "03T10:00"));
        let designs = states.designs(Path::new("."), &items).sections;
        let login = &designs[ITEM];
        assert_eq!(login.progress, Progress::PartlyBuilt);
        assert_eq!(login.text_first_below, [later]);
        assert!(login.is_out_of_step());
        assert_eq!(designs["design#codes"].progress, Progress::Unchecked);
        assert_eq!(designs[later].progress, Progress::TextFirst);
    }
}
