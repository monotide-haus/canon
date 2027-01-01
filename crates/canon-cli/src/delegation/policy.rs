//! The `delegation` key of the policy: its entries, what each may approve, and why an entry is refused.

use super::{Act, KEY, Requires};
use crate::role::Role;
use canon_model::RecordKind;
use canon_model::files::brief::{Kind, Touch};
use canon_model::files::policy_yaml::ReviewHolds;
use canon_policy::{BindingSet, CompiledPolicy};

/// The keys every entry has.
const REQUIRED_KEYS: [&str; 4] = ["approver", "to", "acts", "requires"];
/// The keys an entry may add to limit what it takes (0.53).
const SCOPE_KEYS: [&str; 3] = ["kinds", "untouched", "when"];
/// The key that says what a plan review counts for (0.68).
const HOLDS_KEY: &str = "review_holds";

/// What an entry limits (0.53): every key it has must hold for a brief, and a key it lacks limits nothing.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// The kinds of brief the entry takes.
    pub kinds: Option<Vec<Kind>>,
    /// What a brief must not declare in `touches`; a brief that declares nothing is outside the entry.
    pub untouched: Option<Vec<Touch>>,
    /// The expression the brief's `Change` record must satisfy.
    pub when: Option<CompiledPolicy>,
}

impl Scope {
    /// Whether the entry limits nothing: every brief is inside it, as under 0.52.1.
    pub fn is_empty(&self) -> bool {
        self.kinds.is_none() && self.untouched.is_none() && self.when.is_none()
    }
}

/// One valid entry of `delegation:`.
#[derive(Debug, Clone)]
pub struct Grant {
    /// The entry's position in the list, from 0.
    pub index: usize,
    /// Who delegates.
    pub approver: String,
    /// The role that may act.
    pub to: Role,
    /// What the role may do.
    pub act: Act,
    /// What a brief needs before the role may approve it; `approver-reading` for every other act.
    pub requires: Requires,
    /// What the entry limits.
    pub scope: Scope,
    /// What an approving plan review counts for (0.68).
    pub review_holds: ReviewHolds,
}

/// One thing wrong with the key: the entry's position (`field`), or the key itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub field: String,
    pub message: String,
    /// `canon policy approve` refuses the policy (0.62): the entry asks for keys or a condition its act does not take.
    pub refuses_approval: bool,
}

/// What `delegation:` of a policy text declares.
#[derive(Debug, Default, Clone)]
pub struct Declared {
    /// The key's value, as written; `None` without the key.
    pub value: Option<serde_yaml::Value>,
    /// The entries that give authority (while the policy is approved).
    pub grants: Vec<Grant>,
    /// The entries, or the key, that give none.
    pub problems: Vec<Problem>,
}

impl Declared {
    /// Whether the policy declares anything: an entry, valid or not, or a key that is not a list. An empty list declares nothing.
    pub fn declares(&self) -> bool {
        !self.grants.is_empty() || !self.problems.is_empty()
    }
}

/// The `delegation:` of policy text.
pub fn declared_in(raw: &str) -> Declared {
    let Ok(serde_yaml::Value::Mapping(top)) = serde_yaml::from_str::<serde_yaml::Value>(raw) else {
        return Declared::default();
    };
    let Some(value) = top.get(KEY) else {
        return Declared::default();
    };
    let (grants, problems) = parse(value);
    Declared {
        value: Some(value.clone()),
        grants,
        problems,
    }
}

/// Why an entry gives no authority.
struct Rejected {
    message: String,
    refuses_approval: bool,
}

impl From<String> for Rejected {
    fn from(message: String) -> Self {
        Self {
            message,
            refuses_approval: false,
        }
    }
}

impl From<&str> for Rejected {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

/// One entry as read, or why it gives no authority.
type ParsedEntry = Result<Grant, Rejected>;

fn parse(value: &serde_yaml::Value) -> (Vec<Grant>, Vec<Problem>) {
    let serde_yaml::Value::Sequence(list) = value else {
        return (
            Vec::new(),
            vec![Problem {
                field: KEY.to_string(),
                message: format!("`{KEY}` is not a list of entries"),
                refuses_approval: false,
            }],
        );
    };
    let mut parsed: Vec<(usize, ParsedEntry)> = list
        .iter()
        .enumerate()
        .map(|(index, entry)| (index, entry_of(index, entry)))
        .collect();
    // Two entries that give one role the same act are both invalid: which one the owner meant is not for canon to guess.
    let held: Vec<(Role, Act)> = parsed
        .iter()
        .filter_map(|(_, entry)| entry.as_ref().ok().map(|grant| (grant.to, grant.act)))
        .collect();
    for (_, entry) in &mut parsed {
        let Ok(Grant { to, act, .. }) = entry else {
            continue;
        };
        let (to, act) = (*to, *act);
        if held.iter().filter(|pair| **pair == (to, act)).count() > 1 {
            *entry = Err(format!(
                "another entry gives `{to}` the same act `{}`; keep one",
                act.as_str()
            )
            .into());
        }
    }
    let mut grants = Vec::new();
    let mut problems = Vec::new();
    for (index, entry) in parsed {
        match entry {
            Ok(grant) => grants.push(grant),
            Err(rejected) => problems.push(Problem {
                field: index.to_string(),
                message: format!("entry {index}: {}", rejected.message),
                refuses_approval: rejected.refuses_approval,
            }),
        }
    }
    (grants, problems)
}

/// The entries of the policy text `raw` that `canon policy approve` refuses (0.62, [`Problem::refuses_approval`]).
pub fn refused_in(raw: &str) -> Vec<Problem> {
    let mut problems = declared_in(raw).problems;
    problems.retain(|problem| problem.refuses_approval);
    problems
}

/// The entry at `index`, or what is wrong with it.
fn entry_of(index: usize, entry: &serde_yaml::Value) -> ParsedEntry {
    let serde_yaml::Value::Mapping(map) = entry else {
        return Err("not a mapping of `approver`, `to`, `acts` and `requires`, and optionally `kinds`, `untouched`, `when` and `review_holds`".into());
    };
    for key in map.keys() {
        match key.as_str() {
            Some(name)
                if REQUIRED_KEYS.contains(&name)
                    || SCOPE_KEYS.contains(&name)
                    || name == HOLDS_KEY => {}
            Some(name) => {
                return Err(format!(
                    "unknown key `{name}` (the keys are {}, and optionally {}, {HOLDS_KEY})",
                    REQUIRED_KEYS.join(", "),
                    SCOPE_KEYS.join(", ")
                )
                .into());
            }
            None => return Err("a key is not a string".into()),
        }
    }
    let get = |name: &str| {
        map.get(name).ok_or_else(|| {
            format!(
                "`{name}` is missing; all of {} are required",
                REQUIRED_KEYS.join(", ")
            )
        })
    };
    let approver = get("approver")?
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains(['\n', '\r']) && !name.contains(" — "))
        .ok_or("`approver` is not one non-blank line of text")?;
    let to = get("to")?
        .as_str()
        .and_then(|name| {
            crate::role::ALL
                .iter()
                .copied()
                .find(|role| role.as_str() == name)
        })
        .ok_or("`to` is not one canon role (planner, implementer, reviewer, orchestrator)")?;
    let acts = match get("acts")? {
        serde_yaml::Value::Sequence(acts) if !acts.is_empty() => acts,
        _ => return Err("`acts` is not a non-empty list".into()),
    };
    let [act] = acts.as_slice() else {
        return Err(
            "`acts` holds more than one act: an entry holds one, so a role holds one entry per act"
                .into(),
        );
    };
    let act = act.as_str().and_then(Act::parse).ok_or_else(|| {
        format!(
            "`acts` holds an act this release does not know (the values are {})",
            Act::ALL.map(|act| format!("`{}`", act.as_str())).join(", ")
        )
    })?;
    let requires = get("requires")?
        .as_str()
        .and_then(Requires::parse)
        .ok_or_else(|| {
            format!(
                "`requires` is not a condition this release knows ({})",
                Requires::ALL
                    .map(|one| format!("`{}`", one.as_str()))
                    .join(", ")
            )
        })?;
    let review_holds = map
        .get(HOLDS_KEY)
        .map(|value| {
            value.as_str().and_then(ReviewHolds::parse).ok_or_else(|| {
                format!(
                    "`{HOLDS_KEY}` is not one of {}",
                    ReviewHolds::ALL.map(ReviewHolds::as_str).join(", ")
                )
            })
        })
        .transpose()?;
    // No plan review reads a settlement or a retirement, and the scope keys limit briefs, which a lost change lacks.
    let not_taken = if act != Act::BriefApprove && requires == Requires::CleanPlanReview {
        Some(format!(
            "`{}` takes `requires: {}` alone",
            act.as_str(),
            Requires::ApproverReading.as_str()
        ))
    } else if act == Act::FindingSettle && SCOPE_KEYS.iter().any(|key| map.contains_key(*key)) {
        Some(format!(
            "`{}` takes none of {}: they limit briefs, and a lost change has none",
            act.as_str(),
            SCOPE_KEYS.join(", ")
        ))
    } else if requires == Requires::ApproverReading && review_holds.is_some() {
        Some(format!(
            "`{HOLDS_KEY}` says what a plan review counts for, and `requires: {}` asks for none",
            requires.as_str()
        ))
    } else {
        None
    };
    if let Some(message) = not_taken {
        return Err(Rejected {
            message,
            refuses_approval: true,
        });
    }
    Ok(Grant {
        index,
        approver: approver.to_string(),
        to,
        act,
        requires,
        scope: scope_of(map)?,
        review_holds: review_holds.unwrap_or_default(),
    })
}

/// The scope keys of an entry (0.53): each optional, each checked on its own.
fn scope_of(map: &serde_yaml::Mapping) -> Result<Scope, String> {
    let kinds = map
        .get("kinds")
        .map(|value| closed_list(value, "kinds", Kind::parse, &["feature", "chore", "fix"]))
        .transpose()?;
    let untouched = map
        .get("untouched")
        .map(|value| {
            closed_list(
                value,
                "untouched",
                Touch::parse,
                &Touch::ALL.map(Touch::as_str),
            )
        })
        .transpose()?;
    let when = map.get("when").map(when_of).transpose()?;
    Ok(Scope {
        kinds,
        untouched,
        when,
    })
}

/// A non-empty list of the closed values `parse` reads.
fn closed_list<T>(
    value: &serde_yaml::Value,
    key: &str,
    parse: fn(&str) -> Option<T>,
    values: &[&str],
) -> Result<Vec<T>, String> {
    let serde_yaml::Value::Sequence(items) = value else {
        return Err(format!("`{key}` is not a non-empty list"));
    };
    if items.is_empty() {
        return Err(format!("`{key}` is not a non-empty list"));
    }
    items
        .iter()
        .map(|item| item.as_str().and_then(parse))
        .collect::<Option<Vec<T>>>()
        .ok_or_else(|| {
            format!(
                "`{key}` holds a value that is not one of {}",
                values.join(", ")
            )
        })
}

/// `when`: a mapping with the one key `cel`, an expression that compiles against a `Change` record.
fn when_of(value: &serde_yaml::Value) -> Result<CompiledPolicy, String> {
    let shape = "`when` is not a mapping with the one key `cel` holding an expression";
    let serde_yaml::Value::Mapping(map) = value else {
        return Err(shape.to_string());
    };
    let (1, Some(source)) = (
        map.len(),
        map.get("cel").and_then(serde_yaml::Value::as_str),
    ) else {
        return Err(shape.to_string());
    };
    static BINDINGS: std::sync::LazyLock<BindingSet> = std::sync::LazyLock::new(|| {
        canon_policy::bindings_for(RecordKind::Change, &canon_policy::SchemaRegistry::load())
    });
    let bindings = &*BINDINGS;
    canon_policy::compile(source, bindings).map_err(|diagnostics| {
        format!(
            "`when` does not compile against a `Change` record: {}",
            diagnostics
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        )
    })
}
