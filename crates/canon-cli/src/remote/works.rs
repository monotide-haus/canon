//! Which work a record is about (`canon-0-62-remote-any-worktree`, F3): the changes and subjects a records commit names.
//! A rejected push is judged again only when a record that arrived since the judgement and a record of the write share one.
//!
//! | Record | Is about |
//! | --- | --- |
//! | step, approval, defer, drop, finding, plan or chore review, brief, its authors, task evidence | the change it names |
//! | scenario review, evidence, state or divergence | its subject's changes that its flow tags name, else all of them; the subject, if it has none |
//! | subject | that subject and all its changes |
//! | policy, spec files, workflows, vocabulary and whatever canon cannot place | all work |
//!
//! A bound file and a signature event count with the record that names them. A record canon cannot read or place is about
//! all work, so a doubt always judges again.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::RecordKind;
use canon_store::snapshot::Snapshot;
use serde_json::Value;

use super::copy::Copy;

/// The work some records are about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Works {
    /// All work: a record that touches everything, or one canon cannot place.
    pub all: bool,
    pub changes: BTreeSet<String>,
    pub subjects: BTreeSet<String>,
}

impl Works {
    pub fn everything() -> Works {
        Works {
            all: true,
            ..Works::default()
        }
    }

    fn change(id: &str) -> Works {
        Works {
            changes: BTreeSet::from([id.to_string()]),
            ..Works::default()
        }
    }

    /// Add what `other` is about.
    pub fn add(&mut self, other: Works) {
        self.all |= other.all;
        self.changes.extend(other.changes);
        self.subjects.extend(other.subjects);
    }

    /// Whether the two are about the same work.
    pub fn shares(&self, other: &Works) -> bool {
        self.all
            || other.all
            || !self.changes.is_disjoint(&other.changes)
            || !self.subjects.is_disjoint(&other.subjects)
    }
}

/// One file of the records at some state: its path under `.canon/`, and its bytes when it is there.
#[derive(Debug, Clone)]
pub struct File {
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

/// The files `paths` of the commit `rev`, a missing one without bytes; only the records and the spec files are read (a
/// bound file is known by its name).
pub fn files_at(copy: &Copy, rev: &str, paths: &[String]) -> Vec<File> {
    let read: Vec<&String> = paths.iter().filter(|path| is_text(path)).collect();
    let list: String = read.iter().map(|path| format!("{rev}:{path}\n")).collect();
    let output = copy
        .git()
        .args(["cat-file", "--batch"])
        .stdin(list.as_bytes())
        .tree_listing()
        .run()
        .map_or_default(|output| output.stdout);
    let mut bodies: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    let mut rest = output.as_slice();
    for path in read {
        let Some(end) = rest.iter().position(|byte| *byte == b'\n') else {
            break;
        };
        let header = String::from_utf8_lossy(&rest[..end]).into_owned();
        rest = &rest[end + 1..];
        // `<sha> blob <size>`, or `<name> missing` with no body
        let Some(size) = header
            .rsplit_once(" blob ")
            .and_then(|(_, size)| size.parse::<usize>().ok())
            .filter(|size| rest.len() > *size)
        else {
            continue;
        };
        bodies.insert(path, rest[..size].to_vec());
        rest = &rest[size + 1..];
    }
    paths
        .iter()
        .map(|path| File {
            path: path.clone(),
            bytes: bodies.remove(path.as_str()),
        })
        .collect()
}

fn is_text(path: &str) -> bool {
    record_kind(path).is_some() || path.ends_with(".feature")
}

/// The kind a ledger or archive path holds records of.
fn record_kind(path: &str) -> Option<&str> {
    let rest = path
        .strip_prefix("ledger/")
        .or_else(|| path.strip_prefix("archive/"))?;
    rest.strip_prefix("kind=")?
        .split_once('/')
        .filter(|(_, file)| file.ends_with(".json"))
        .map(|(kind, _)| kind)
}

/// The change whose folder `path` is in.
fn change_folder(path: &str) -> Option<&str> {
    path.strip_prefix("changes/")?
        .split_once('/')
        .map(|(change, _)| change)
}

fn text<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// The change of a task id `<change>#<n>`.
fn task_change(task: &str) -> &str {
    task.split_once('#').map_or(task, |(change, _)| change)
}

/// The changes `path` with the record `body` names itself: its folder's, its `change_id`, its task's.
fn named_change(path: &str, body: Option<&Value>) -> Option<String> {
    if let Some(change) = change_folder(path) {
        return Some(change.to_string());
    }
    let body = body?;
    match record_kind(path)? {
        "change" | "change_state" | "workflow_event" | "finding" | "review" => {
            text(body, "change_id").map(str::to_string)
        }
        "evidence" => text(body, "task_id").map(|task| task_change(task).to_string()),
        _ => None,
    }
}

/// The changes the files name themselves, without asking what a scenario or a subject belongs to: the changes a records
/// branch holds unmerged records of.
pub fn changes_named(files: &[File]) -> BTreeSet<String> {
    files
        .iter()
        .filter_map(|file| {
            let body = file.bytes.as_deref().and_then(|bytes| {
                record_kind(&file.path)?;
                serde_json::from_slice::<Value>(bytes).ok()
            });
            named_change(&file.path, body.as_ref())
        })
        .collect()
}

#[derive(Debug, Default, Clone)]
struct Tags {
    subjects: BTreeSet<String>,
    flows: BTreeSet<String>,
}

/// What places a scenario and a subject: the subjects' changes, joined from both sides, and the scenarios' tags, read once
/// from the repository as the leaf saw it. A record of the write or of the arrivals adds its own links.
#[derive(Debug)]
pub struct Index<'a> {
    root: &'a Path,
    /// The subjects or changes could not be read, so nothing can be placed.
    unread: bool,
    adopted: BTreeMap<String, BTreeSet<String>>,
    scenarios: OnceCell<BTreeMap<String, Tags>>,
}

impl<'a> Index<'a> {
    /// The index of the repository at `root`, with the links of `files` added.
    pub fn new(root: &'a Path, files: &[File]) -> Index<'a> {
        let mut index = Index {
            root,
            unread: false,
            adopted: BTreeMap::new(),
            scenarios: OnceCell::new(),
        };
        let records = Snapshot::new(&root.join(canon_store::storage::LEDGER_ROOT));
        for kind in [RecordKind::Subject, RecordKind::Change] {
            match records.ledger(kind) {
                Ok(read) => {
                    for raw in &read.records {
                        index.link(kind.as_str(), &raw.0);
                    }
                }
                Err(_) => index.unread = true,
            }
        }
        for file in files {
            let (Some(kind), Some(bytes)) = (record_kind(&file.path), &file.bytes) else {
                continue;
            };
            if let Ok(body) = serde_json::from_slice::<Value>(bytes) {
                index.link(kind, &body);
            }
        }
        index
    }

    fn link(&mut self, kind: &str, body: &Value) {
        let listed = |key: &str| -> Vec<String> {
            body.get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        };
        if kind == "subject" {
            if let Some(subject) = text(body, "subject_id") {
                self.adopted
                    .entry(subject.to_string())
                    .or_default()
                    .extend(listed("change_ids"));
            }
        } else if kind == "change" {
            if let Some(change) = text(body, "change_id") {
                for subject in listed("subject_ids") {
                    self.adopted
                        .entry(subject)
                        .or_default()
                        .insert(change.to_string());
                }
            }
        }
    }

    fn subject(&self, id: &str) -> Works {
        Works {
            all: false,
            changes: self.adopted.get(id).cloned().unwrap_or_default(),
            subjects: BTreeSet::from([id.to_string()]),
        }
    }

    fn tags(&self) -> &BTreeMap<String, Tags> {
        self.scenarios.get_or_init(|| {
            let mut tags: BTreeMap<String, Tags> = BTreeMap::new();
            for path in crate::inventory::load_spec_roots(&self.root.join("canon.yaml"))
                .unwrap_or_default()
                .iter()
                .flat_map(|root| canon_fmt::util::feature_files(&root.root).collect::<Vec<_>>())
            {
                if let Some(file) = crate::inventory::feature_file_scan(&path) {
                    collect_tags(&file.scan, &mut tags);
                }
            }
            tags
        })
    }

    /// A scenario's work. The project is not compared: two spec roots that share an id only widen the answer.
    fn scenario(&self, id: &str) -> Works {
        let Some(tags) = self.tags().get(id).filter(|tags| !tags.subjects.is_empty()) else {
            return Works::everything();
        };
        let mut works = Works::default();
        for subject in &tags.subjects {
            let adopted = self.adopted.get(subject).cloned().unwrap_or_default();
            if adopted.is_empty() {
                works.subjects.insert(subject.clone());
                continue;
            }
            let named: BTreeSet<String> = adopted.intersection(&tags.flows).cloned().collect();
            works
                .changes
                .extend(if named.is_empty() { adopted } else { named });
        }
        works
    }

    fn record(&self, path: &str, body: Option<&Value>) -> Works {
        if let Some(change) = named_change(path, body) {
            return Works::change(&change);
        }
        let (Some(kind), Some(body)) = (record_kind(path), body) else {
            return Works::everything();
        };
        match kind {
            "subject" => text(body, "subject_id").map(|id| self.subject(id)),
            "review" | "evidence" | "scenario_state" | "divergence" => {
                text(body, "scenario_id").map(|id| self.scenario(id))
            }
            "preservation_event" => self.signature_event(body),
            _ => None,
        }
        .unwrap_or_else(Works::everything)
    }

    /// The event of a signature check is about the evidence it names (`evidence:<task or scenario id>`); any other event is
    /// about a policy or the whole repository.
    fn signature_event(&self, body: &Value) -> Option<Works> {
        let mut works = Works::default();
        let objects = body.get("objects")?.as_array()?;
        for object in objects {
            let id = text(object, "ref")?.strip_prefix("evidence:")?;
            works.add(if id.contains('#') {
                Works::change(task_change(id))
            } else {
                self.scenario(id)
            });
        }
        (!objects.is_empty()).then_some(works)
    }

    /// What `files` are about, together.
    pub fn works(&self, files: &[File]) -> Works {
        let mut works = Works {
            all: self.unread,
            ..Works::default()
        };
        let mut bound = Vec::new();
        for file in files {
            if let Some(digest) = file.path.strip_prefix("artifacts/sha256/") {
                bound.push(digest);
                continue;
            }
            let body = file
                .bytes
                .as_deref()
                .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
            works.add(self.record(&file.path, body.as_ref()));
        }
        // a bound file no record of these names is about nobody knows what
        let named = |digest: &str| {
            files.iter().any(|file| {
                file.bytes.as_deref().is_some_and(|bytes| {
                    record_kind(&file.path).is_some()
                        && bytes
                            .windows(digest.len().max(1))
                            .any(|part| part == digest.as_bytes())
                })
            })
        };
        if !works.all && !bound.into_iter().all(named) {
            works.all = true;
        }
        works
    }
}

fn collect_tags(scan: &canon_fmt::gherkin::FeatureScan, into: &mut BTreeMap<String, Tags>) {
    for scenario in &scan.scenarios {
        let tags = into.entry(scenario.scenario_id.clone()).or_default();
        tags.subjects.extend(scenario.subject_tags.iter().cloned());
        tags.flows.extend(
            scenario
                .flow_tags
                .iter()
                .filter_map(|tag| tag.rsplit_once('.').map(|(change, _)| change.to_string())),
        );
    }
}

/// The changes the flow tags of `scenario` name in the spec roots that lie outside `.canon/`, in the product tree.
pub fn product_flow_changes(root: &Path, scenario: &str) -> BTreeSet<String> {
    let copy = root.join(".canon");
    let mut tags = BTreeMap::new();
    for path in crate::inventory::load_spec_roots(&root.join("canon.yaml"))
        .unwrap_or_default()
        .iter()
        .filter(|spec| !spec.root.starts_with(&copy))
        .flat_map(|spec| canon_fmt::util::feature_files(&spec.root).collect::<Vec<_>>())
    {
        if let Some(file) = crate::inventory::feature_file_scan(&path) {
            collect_tags(&file.scan, &mut tags);
        }
    }
    tags.remove(scenario).map_or_default(|tags| tags.flows)
}

/// The changes the flow tags of `scenario` name in `files`.
pub fn flow_changes(files: &[File], scenario: &str) -> BTreeSet<String> {
    let mut tags = BTreeMap::new();
    for file in files.iter().filter(|file| file.path.ends_with(".feature")) {
        if let Some(text) = file
            .bytes
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
        {
            collect_tags(&canon_fmt::gherkin::scan(text), &mut tags);
        }
    }
    tags.remove(scenario).map_or_default(|tags| tags.flows)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const FEATURE: &str = "Feature: cart\n\n  @cart.add.01 @subject:cart @flow:add-item.F1\n  Scenario: One\n    When a\n    Then b\n\n  @cart.add.02 @subject:cart\n  Scenario: Two\n    When a\n    Then b\n\n  @cart.add.03 @subject:empty\n  Scenario: Three\n    When a\n    Then b\n\n  @cart.add.04\n  Scenario: Four\n    When a\n    Then b\n";

    fn file(path: &str, body: &Value) -> File {
        File {
            path: path.to_string(),
            bytes: Some(body.to_string().into_bytes()),
        }
    }

    fn works(changes: &[&str], subjects: &[&str]) -> Works {
        let set = |ids: &[&str]| ids.iter().map(|id| (*id).to_string()).collect();
        Works {
            all: false,
            changes: set(changes),
            subjects: set(subjects),
        }
    }

    /// remote.any-worktree.22 (F3 Step 2): the table of what each record is about, one row at a time.
    #[test]
    fn remote_any_worktree_22_each_record_is_about_the_work_the_table_names() {
        let dir = tempfile::tempdir().expect("a repository");
        std::fs::write(
            dir.path().join("canon.yaml"),
            "specs:\n  roots:\n    - id: root\n      root: .canon/specs\n",
        )
        .expect("canon.yaml");
        let specs = dir.path().join(".canon/specs/kind=feature/area=cart");
        std::fs::create_dir_all(&specs).expect("specs");
        std::fs::write(specs.join("add.feature"), FEATURE).expect("the feature");
        let subjects = [
            file(
                "ledger/kind=subject/cart_1.json",
                &json!({"subject_id": "cart", "change_ids": ["add-item", "drop-item"]}),
            ),
            file(
                "ledger/kind=change/late_1.json",
                &json!({"change_id": "late", "subject_ids": ["cart"]}),
            ),
        ];
        let index = Index::new(dir.path(), &subjects);
        let about = |path: &str, body: Value| index.works(&[file(path, &body)]);

        for (path, body) in [
            (
                "ledger/kind=workflow_event/a.json",
                json!({"change_id": "add-item"}),
            ),
            (
                "ledger/kind=change_state/a.json",
                json!({"change_id": "add-item"}),
            ),
            (
                "ledger/kind=finding/a.json",
                json!({"change_id": "add-item", "scenario_ids": ["cart.add.02"]}),
            ),
            (
                "ledger/kind=review/a.json",
                json!({"change_id": "add-item"}),
            ),
            (
                "ledger/kind=evidence/a.json",
                json!({"task_id": "add-item#1.2"}),
            ),
            ("changes/add-item/brief.md", json!("prose")),
            ("changes/add-item/authors.jsonl", json!({})),
            (
                "ledger/kind=review/b.json",
                json!({"scenario_id": "cart.add.01"}),
            ),
            (
                "archive/kind=evidence/b.json",
                json!({"scenario_id": "cart.add.01"}),
            ),
            (
                "ledger/kind=preservation_event/b.json",
                json!({"objects": [{"ref": "evidence:cart.add.01"}]}),
            ),
        ] {
            assert_eq!(about(path, body), works(&["add-item"], &[]), "{path}");
        }
        let all_of_cart = ["add-item", "drop-item", "late"];
        assert_eq!(
            about(
                "ledger/kind=evidence/c.json",
                json!({"scenario_id": "cart.add.02"})
            ),
            works(&all_of_cart, &[]),
            "no flow tag: all the subject's changes"
        );
        assert_eq!(
            about(
                "ledger/kind=scenario_state/c.json",
                json!({"scenario_id": "cart.add.03"})
            ),
            works(&[], &["empty"]),
            "a subject without changes"
        );
        assert_eq!(
            about("ledger/kind=subject/c.json", json!({"subject_id": "cart"})),
            works(&all_of_cart, &["cart"])
        );
        for (path, body) in [
            ("policy.yaml", json!("policy")),
            ("specs/kind=feature/area=cart/add.feature", json!("spec")),
            ("workflows.lock", json!("lock")),
            (
                "ledger/kind=evidence/d.json",
                json!({"scenario_id": "cart.add.04"}),
            ),
            (
                "ledger/kind=evidence/e.json",
                json!({"scenario_id": "nobody.knows.01"}),
            ),
            ("ledger/kind=strategy_item/f.json", json!({"id": "x"})),
            ("ledger/kind=workflow_event/g.json", json!("not a record")),
            (
                "ledger/kind=preservation_event/h.json",
                json!({"objects": [{"ref": ".canon/policy.yaml"}]}),
            ),
        ] {
            assert!(about(path, body).all, "{path}");
        }
        // a bound file counts with the record that names it
        let digest = "ab".repeat(32);
        let blob = File {
            path: format!("artifacts/sha256/{digest}"),
            bytes: None,
        };
        let evidence = file(
            "ledger/kind=evidence/i.json",
            &json!({"task_id": "add-item#1", "attachments": [{"sha256": digest}]}),
        );
        assert_eq!(
            index.works(&[blob.clone(), evidence]),
            works(&["add-item"], &[])
        );
        assert!(index.works(&[blob]).all, "a bound file alone");

        assert!(works(&["a"], &["s"]).shares(&works(&["b"], &["s"])));
        assert!(!works(&["a"], &["s"]).shares(&works(&["b"], &["t"])));
        assert!(Works::everything().shares(&works(&["b"], &[])));
    }
}
