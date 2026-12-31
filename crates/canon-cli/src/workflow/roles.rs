//! Who may write the roles of a workflow version (0.62): the `roles` and `separate` keys of `workflow/1`.
//!
//! - `roles.<name>` says what a writer naming that workflow role declares: a canon role (`as`), an actor id (`actor`),
//!   or both. A `done` or `verify` is judged by the rules of its own version and of every version that one extends.
//! - `separate` holds groups of workflow roles no actor or session may hold two of in one change. A group applies to a
//!   change from its first event under a version that has it, and then to the events of every version.
//!
//! Only the events that settle a step now hold a role ([`super::progress::counted`]): what a later event replaced or
//! reopened is not judged, so recording again is the way out of a violation. The canon role, the actor and the session
//! are what the writer declares; none of this proves who wrote.
//!
//! [`compose`] reads the rules of a version for `canon workflows check`, [`Judged::check_write`] refuses an event before
//! it is written, and [`violations`] is what `canon gate check` and the ship guard report.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use canon_model::files::workflow::{StepEntry, WorkflowFile, WriterValues};
use canon_model::{
    Actor, ChangeId, RoleId, SessionId, WorkflowEvent, WorkflowEventId, WorkflowEventKind,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Definitions, Effective, Step};
use super::record::Context;
use crate::cli_error::CliError;
use crate::shell::quote;

// ------------------------------------------------------------------------------------------------ the rules

/// One entry of `roles`: what a writer of a workflow role declares, as one version writes it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleRule {
    /// The workflow role the rule is about.
    pub role: String,
    /// The canon roles a writer may declare; absent: any, or none.
    #[serde(rename = "as", skip_serializing_if = "Vec::is_empty")]
    pub canon_roles: Vec<String>,
    /// The regular expressions one of which matches the whole actor id; absent: any actor.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actor: Vec<String>,
    /// The workflow version the rule comes from.
    pub defined_in: String,
    /// `actor`, compiled to match the whole id.
    #[serde(skip)]
    expressions: Vec<regex::Regex>,
}

impl RoleRule {
    fn fits_canon_role(&self, writer: &Actor) -> bool {
        self.canon_roles.is_empty()
            || writer.role.as_ref().is_some_and(|role| {
                self.canon_roles
                    .iter()
                    .any(|allowed| allowed == role.as_str())
            })
    }

    fn fits_actor(&self, writer: &Actor) -> bool {
        self.expressions.is_empty()
            || self
                .expressions
                .iter()
                .any(|expression| expression.is_match(&writer.agent_id))
    }

    /// What the rule asks for: `as implementer or reviewer, actor impl-.*`.
    pub fn asks(&self) -> String {
        let mut parts = Vec::new();
        if !self.canon_roles.is_empty() {
            parts.push(format!("as {}", self.canon_roles.join(" or ")));
        }
        if !self.actor.is_empty() {
            parts.push(format!("actor {}", self.actor.join(" or ")));
        }
        parts.join(", ")
    }
}

impl fmt::Display for RoleRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`roles.{}` of `{}` ({})",
            self.role,
            self.defined_in,
            self.asks()
        )
    }
}

/// One group of `separate`, as one version writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeparateGroup {
    /// The workflow roles no actor or session may hold two of in one change.
    pub roles: Vec<String>,
    /// The workflow version the group comes from.
    pub defined_in: String,
}

impl SeparateGroup {
    fn holds(&self, role: &str) -> bool {
        self.roles.iter().any(|name| name == role)
    }
}

impl fmt::Display for SeparateGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`separate: [{}]` of `{}`",
            self.roles.join(", "),
            self.defined_in
        )
    }
}

/// A role list no later version of the chain may add a name to.
#[derive(Debug, Clone)]
struct Bound {
    names: Vec<String>,
    /// The version that has the list.
    version: String,
}

impl Bound {
    /// What `given`, the list a later version leaves on the step, does to this one; `None` when it adds no name. An
    /// absent list stands for every name.
    fn broken_by(&self, step: &str, field: &str, given: &[String]) -> Option<String> {
        let list = format!(
            "the `{field}` list of `{}` ({}), which holds a name under `roles` or `separate`",
            self.version,
            self.names.join(", ")
        );
        if given.is_empty() {
            return Some(format!(
                "step `{step}` is left without `{field}`, which drops {list}: a version that extends another may take names off such a list, never open it"
            ));
        }
        let added: Vec<String> = given
            .iter()
            .filter(|name| !self.names.contains(name))
            .map(|name| format!("`{name}`"))
            .collect();
        (!added.is_empty()).then(|| {
            format!(
                "step `{step}`: `{field}` adds {} to {list}: a version that overrides the step or adds it again may take names off such a list, never add one",
                added.join(", ")
            )
        })
    }
}

/// The bounds of one step id, kept after a version removes the step.
#[derive(Debug, Clone, Default)]
struct Bounds {
    role: Option<Bound>,
    verify: Option<Bound>,
}

/// The rules of an effective definition: those of every version of its chain, the root ancestor's first.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub roles: Vec<RoleRule>,
    pub separate: Vec<SeparateGroup>,
    bounds: BTreeMap<String, Bounds>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.roles.is_empty() && self.separate.is_empty()
    }

    /// Whether a rule or a group names `role`.
    fn names(&self, role: &str) -> bool {
        self.roles.iter().any(|rule| rule.role == role)
            || self.separate.iter().any(|group| group.holds(role))
    }

    /// The canon roles every `as` list of `role` holds; `None` when no rule of it has one.
    fn canon_roles(&self, role: &str) -> Option<Vec<&str>> {
        let mut lists = self
            .roles
            .iter()
            .filter(|rule| rule.role == role && !rule.canon_roles.is_empty())
            .map(|rule| &rule.canon_roles);
        let mut common: Vec<&str> = lists.next()?.iter().map(String::as_str).collect();
        for list in lists {
            common.retain(|name| list.iter().any(|other| other.as_str() == *name));
        }
        Some(common)
    }

    /// The rules of `role` that `writer` does not fit.
    fn broken_by(&self, role: &str, writer: &Actor) -> Vec<&RoleRule> {
        self.roles
            .iter()
            .filter(|rule| {
                rule.role == role && !(rule.fits_canon_role(writer) && rule.fits_actor(writer))
            })
            .collect()
    }

    /// Raise the bounds to the lists `steps` have in `version`.
    fn bound(&mut self, version: &str, steps: &[Step]) {
        if self.is_empty() {
            return;
        }
        for step in steps {
            let mut bounds = self.bounds.remove(&step.id).unwrap_or_default();
            for (slot, names) in [
                (&mut bounds.role, step.role.clone()),
                (&mut bounds.verify, step.verify_roles()),
            ] {
                if names.iter().any(|name| self.names(name))
                    && slot.as_ref().is_none_or(|bound| bound.names != names)
                {
                    *slot = Some(Bound {
                        names,
                        version: version.to_string(),
                    });
                }
            }
            if bounds.role.is_some() || bounds.verify.is_some() {
                self.bounds.insert(step.id.clone(), bounds);
            }
        }
    }
}

/// The rules of `version`, whose file is `def` and whose effective steps are `steps`: `parent`'s, those of the version it
/// extends, and its own. With them every problem `canon workflows check` reports about them, as JSON Pointer and message.
pub fn compose(
    version: &str,
    def: &WorkflowFile,
    parent: Option<Rules>,
    steps: &[Step],
) -> (Rules, Vec<(String, String)>) {
    let mut rules = parent.unwrap_or_default();
    let mut problems = Vec::new();
    check_bounds(&rules, def, steps, &mut problems);
    let verifiers: Vec<String> = steps.iter().flat_map(Step::verify_roles).collect();
    let listed: BTreeSet<&str> = steps
        .iter()
        .flat_map(|step| &step.role)
        .chain(&verifiers)
        .map(String::as_str)
        .collect();
    let unlisted = |name: &str| {
        (!listed.contains(name)).then(|| {
            format!(
                "`{name}` is on no step's `role` or `verify.role` list; the lists hold: {}",
                if listed.is_empty() {
                    "none".to_string()
                } else {
                    listed.iter().copied().collect::<Vec<_>>().join(", ")
                }
            )
        })
    };
    for (role, rule) in &def.roles {
        let at = format!("/roles/{}", super::define::escape(role));
        problems.extend(unlisted(role).map(|message| (at.clone(), message)));
        if rule.canon_role.is_none() && rule.actor.is_none() {
            problems.push((
                at,
                format!("the rule of `{role}` is empty: give `as`, `actor` or both"),
            ));
            continue;
        }
        let mut own = RoleRule {
            role: role.clone(),
            canon_roles: Vec::new(),
            actor: Vec::new(),
            defined_in: version.to_string(),
            expressions: Vec::new(),
        };
        for (pointer, value) in values(rule.canon_role.as_ref(), &format!("{at}/as")) {
            if is_canon_role(value) {
                own.canon_roles.push(value.to_string());
            } else {
                problems.push((
                    pointer,
                    format!(
                        "`{value}` is not a canon role: {}",
                        crate::role::ALL
                            .iter()
                            .map(|known| known.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
        for (pointer, value) in values(rule.actor.as_ref(), &format!("{at}/actor")) {
            match whole(value) {
                Ok(expression) => {
                    own.actor.push(value.to_string());
                    own.expressions.push(expression);
                }
                Err(error) => {
                    problems.push((pointer, format!("not a regular expression: {error}")));
                }
            }
        }
        rules.roles.push(own);
        if rules
            .canon_roles(role)
            .is_some_and(|common| common.is_empty())
        {
            problems.push((
                format!("{at}/as"),
                format!(
                    "no canon role is on every `as` list of `{role}`, so nobody could write it: {}",
                    rules
                        .roles
                        .iter()
                        .filter(|rule| rule.role == *role)
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
            ));
        }
    }
    for (i, group) in def.separate.iter().enumerate() {
        let at = format!("/separate/{i}");
        let mut roles: Vec<String> = Vec::new();
        for (j, name) in group.0.iter().enumerate() {
            problems.extend(unlisted(&name.0).map(|message| (format!("{at}/{j}"), message)));
            if !roles.contains(&name.0) {
                roles.push(name.0.clone());
            }
        }
        if roles.len() < 2 {
            problems.push((
                at,
                "a group of `separate` names at least two different roles".to_string(),
            ));
            continue;
        }
        rules.separate.push(SeparateGroup {
            roles,
            defined_in: version.to_string(),
        });
    }
    rules.bound(version, steps);
    (rules, problems)
}

/// The steps of `def` that add a name to a list `inherited` bounds: by an override, or by adding the step again after
/// this version or an earlier one removed it.
fn check_bounds(
    inherited: &Rules,
    def: &WorkflowFile,
    steps: &[Step],
    problems: &mut Vec<(String, String)>,
) {
    for step in steps {
        let Some(bounds) = inherited.bounds.get(&step.id) else {
            continue;
        };
        if let Some(message) = bounds
            .role
            .as_ref()
            .and_then(|bound| bound.broken_by(&step.id, "role", &step.role))
        {
            problems.push((
                entry_pointer(def, &step.id, "role", |entry| entry.role.is_some()),
                message,
            ));
        }
        if let Some(message) = bounds
            .verify
            .as_ref()
            .and_then(|bound| bound.broken_by(&step.id, "verify.role", &step.verify_roles()))
        {
            problems.push((
                entry_pointer(def, &step.id, "verify/role", |entry| entry.verify.is_some()),
                message,
            ));
        }
    }
}

/// The pointer of `field` in the last entry of `def` that sets it on `step`, else of the entry that adds the step.
fn entry_pointer(
    def: &WorkflowFile,
    step: &str,
    field: &str,
    sets: impl Fn(&StepEntry) -> bool,
) -> String {
    let added = def
        .steps
        .iter()
        .rposition(|entry| entry.id == step && entry.override_ != Some(true))
        .unwrap_or(0);
    match def
        .steps
        .iter()
        .rposition(|entry| entry.id == step && sets(entry))
    {
        Some(i) if i >= added => format!("/steps/{i}/{field}"),
        _ => format!("/steps/{added}"),
    }
}

/// The values of one key of a writer rule, each with its pointer.
fn values<'v>(given: Option<&'v WriterValues>, at: &str) -> Vec<(String, &'v str)> {
    match given {
        None => Vec::new(),
        Some(WriterValues::One(value)) => vec![(at.to_string(), value.as_str())],
        Some(WriterValues::Many(values)) => values
            .iter()
            .enumerate()
            .map(|(i, value)| (format!("{at}/{i}"), value.0.as_str()))
            .collect(),
    }
}

/// `pattern` compiled to match a whole actor id. It is compiled on its own first, so that no pattern closes the group.
fn whole(pattern: &str) -> Result<regex::Regex, regex::Error> {
    regex::Regex::new(pattern)?;
    regex::Regex::new(&format!("^(?:{pattern})$"))
}

fn is_canon_role(name: &str) -> bool {
    crate::role::ALL.iter().any(|known| known.as_str() == name)
}

// ------------------------------------------------------------------------------------------------ judging a change

/// An event that settles a step now and names a workflow role.
#[derive(Debug, Clone, Copy)]
struct Held<'c> {
    event: &'c WorkflowEvent,
    effective: &'c Effective,
    role: &'c str,
}

impl Held<'_> {
    fn writer(&self) -> &Actor {
        &self.event.envelope.actor
    }

    fn step(&self) -> &str {
        self.event.step.as_deref().unwrap_or_default()
    }

    /// The step's place in the canonical order of its workflow.
    fn place(&self) -> Option<usize> {
        self.effective
            .steps
            .iter()
            .position(|step| step.id == self.step())
    }

    /// Whether this record, not `other`, is the one to record again when both are in conflict: the verification, which
    /// reopens nothing, else the later step of one workflow, else the later record.
    fn yields_to(&self, other: &Held<'_>) -> bool {
        let verifies = |held: &Held<'_>| held.event.event == WorkflowEventKind::Verify;
        match (verifies(self), verifies(other)) {
            (true, false) => true,
            (false, true) => false,
            _ if self.effective.workflow == other.effective.workflow
                && self.place() != other.place() =>
            {
                self.place() > other.place()
            }
            _ => super::progress::order(self.event) > super::progress::order(other.event),
        }
    }
}

impl fmt::Display for Held<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "event {} (`{}` by the {} of step `{}` in `{}`)",
            self.event.event_id,
            self.role,
            self.event.event.as_str(),
            self.step(),
            self.effective.workflow
        )
    }
}

/// What two writers have in common: the actor, the session, or both.
#[derive(Debug, Clone, Copy)]
struct Shared<'a> {
    actor: Option<&'a str>,
    session: Option<&'a str>,
}

impl<'a> Shared<'a> {
    fn between(one: &'a Actor, other: &Actor) -> Option<Self> {
        let distinct_sessions = matches!(
            (&one.session_id, &other.session_id),
            (Some(a), Some(b)) if a != b
        );
        if distinct_sessions {
            return None;
        }
        let shared = Self {
            actor: (one.agent_id == other.agent_id).then_some(one.agent_id.as_str()),
            session: one
                .session_id
                .as_ref()
                .filter(|session| other.session_id.as_ref() == Some(*session))
                .map(SessionId::as_str),
        };
        (shared.actor.is_some() || shared.session.is_some()).then_some(shared)
    }
}

impl fmt::Display for Shared<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.actor, self.session) {
            (Some(actor), Some(session)) => write!(f, "actor `{actor}` and session `{session}`"),
            (Some(actor), None) => write!(f, "actor `{actor}`"),
            (None, Some(session)) => write!(f, "session `{session}`"),
            (None, None) => Ok(()),
        }
    }
}

/// What a writer declared: its canon role, its actor and its session.
fn declaration(writer: &Actor) -> String {
    format!(
        "{}, actor `{}` and {}",
        writer.role.as_ref().map_or_else(
            || "no canon role".to_string(),
            |role| format!("canon role `{role}`")
        ),
        writer.agent_id,
        writer.session_id.as_ref().map_or_else(
            || "no session".to_string(),
            |session| format!("session `{session}`")
        )
    )
}

/// Records of one change in which one actor or session holds two roles a version keeps apart.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleConflict {
    /// The event to record again from another actor and session, which removes the conflict.
    pub event: String,
    /// The events it is in conflict with.
    pub with: Vec<String>,
    /// The roles kept apart.
    pub separate: Vec<String>,
    /// The workflow version that keeps them apart.
    pub defined_in: String,
    /// The command that replaces `event`, with the writer to fill in.
    pub command: String,
    /// The steps the replacement reopens.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reopens: Vec<String>,
    /// The conflict in words.
    pub message: String,
}

/// A record to replace, and those it is in conflict with under one group.
struct Conflict<'c> {
    group: &'c SeparateGroup,
    again: Held<'c>,
    others: Vec<Held<'c>>,
}

/// How a record that breaks a rule is replaced.
struct Remedy {
    command: String,
    reopens: Vec<String>,
    /// What replacing it costs, `""` for nothing: `; the new done reopens …`.
    cost: String,
}

/// One change under the rules of the versions it has events under, the ones it released (`canon workflows retire`) left out.
#[derive(Debug)]
pub struct Judged<'c> {
    /// The change's events, in `seq` order.
    events: &'c [WorkflowEvent],
    groups: Vec<&'c SeparateGroup>,
    held: Vec<Held<'c>>,
}

impl<'c> Judged<'c> {
    /// `events`, all of one change in `seq` order; `None` when no version they name has a rule. The records of a version in
    /// `released` hold no role: nothing asks for them, and a retired version takes no record that could replace one.
    pub fn of(
        defs: &'c Definitions,
        events: &'c [WorkflowEvent],
        released: &BTreeSet<String>,
    ) -> Option<Self> {
        let named: BTreeSet<&str> = events
            .iter()
            .filter_map(|event| event.workflow.as_deref())
            .filter(|key| !released.contains(*key))
            .collect();
        let followed: Vec<&'c Effective> = named
            .into_iter()
            .filter_map(|key| defs.effective.get(key))
            .collect();
        if followed.iter().all(|effective| effective.rules.is_empty()) {
            return None;
        }
        let mut groups: Vec<&'c SeparateGroup> = Vec::new();
        for effective in followed.iter().copied() {
            for group in &effective.rules.separate {
                if !groups.contains(&group) {
                    groups.push(group);
                }
            }
        }
        let held = followed
            .into_iter()
            .flat_map(|effective| {
                super::progress::counted(effective, events)
                    .into_iter()
                    .filter_map(move |event| {
                        let role = event.workflow_role.as_deref().filter(|r| !r.is_empty())?;
                        Some(Held {
                            event,
                            effective,
                            role,
                        })
                    })
            })
            .collect();
        Some(Self {
            events,
            groups,
            held,
        })
    }

    /// The refusal of `event`, the last of the change's events and not written yet, when its writer does not fit the
    /// rules of the role it names under `effective`, or holds a role a group keeps apart from it. The events `event`
    /// replaces or reopens hold no role any more.
    pub fn check_write(
        &self,
        effective: &Effective,
        event: &WorkflowEvent,
    ) -> Result<(), CliError> {
        let Some(role) = event.workflow_role.as_deref().filter(|r| !r.is_empty()) else {
            return Ok(());
        };
        let writer = &event.envelope.actor;
        let step = event.step.as_deref().unwrap_or_default();
        let from = event.from.as_ref().map(ToString::to_string);
        let command = command(&effective.rules, event, role, from.as_deref());
        let broken = effective.rules.broken_by(role, writer);
        if !broken.is_empty() {
            let refusal = super::define::refusal(
                "WORKFLOW_ROLE_DENIED",
                "WORKFLOW_WRITER_MISMATCH",
                format!(
                    "step `{step}` of `{}`: a writer of `{role}` must fit {}, and this writer declares {}; nothing was written",
                    effective.workflow,
                    listing(&broken),
                    declaration(writer)
                ),
            )
            .hint(atip::Hint::text(format!(
                "have the {role} record it: `{command}`"
            )));
            return Err(if broken.iter().all(|rule| rule.fits_canon_role(writer)) {
                refusal.field("/actor")
            } else {
                refusal.field("/as").expected(
                    effective
                        .rules
                        .canon_roles(role)
                        .into_iter()
                        .flatten()
                        .map(str::to_string),
                )
            });
        }
        for group in self.groups.iter().filter(|group| group.holds(role)) {
            let holding: Vec<(&Held<'_>, Shared<'_>)> = self
                .held
                .iter()
                .filter(|held| {
                    held.event.event_id != event.event_id
                        && held.role != role
                        && group.holds(held.role)
                })
                .filter_map(|held| Some((held, Shared::between(writer, held.writer())?)))
                .collect();
            if holding.is_empty() {
                continue;
            }
            let same_actor = holding.iter().any(|(_, shared)| shared.actor.is_some());
            return Err(super::define::refusal(
                "WORKFLOW_ROLE_DENIED",
                "WORKFLOW_ROLE_SEPARATION",
                format!(
                    "step `{step}` of `{}`: {group} lets no actor or session hold two of these roles in one change; this writer declares {} and names `{role}`, but {}; nothing was written",
                    effective.workflow,
                    declaration(writer),
                    holding
                        .iter()
                        .map(|(held, shared)| format!("{shared} already wrote {held}"))
                        .collect::<Vec<_>>()
                        .join(", and ")
                ),
            )
            .field(if same_actor { "/actor" } else { "/session" })
            .hint(atip::Hint::text(format!(
                "have an actor and a session that hold no other role of the group record it: `{command}`"
            ))));
        }
        Ok(())
    }

    /// The conflicts among the change's records, for the report of a write that did not cause them.
    pub fn role_conflicts(&self, ctx: &Context<'_>) -> Vec<RoleConflict> {
        self.conflicts()
            .iter()
            .map(|conflict| {
                let remedy = self.remedy(ctx, &conflict.again);
                RoleConflict {
                    event: conflict.again.event.event_id.to_string(),
                    with: conflict
                        .others
                        .iter()
                        .map(|other| other.event.event_id.to_string())
                        .collect(),
                    separate: conflict.group.roles.clone(),
                    defined_in: conflict.group.defined_in.clone(),
                    message: conflict.describe(&remedy),
                    command: remedy.command,
                    reopens: remedy.reopens,
                }
            })
            .collect()
    }

    fn conflicts(&self) -> Vec<Conflict<'c>> {
        let mut found: Vec<Conflict<'c>> = Vec::new();
        for group in self.groups.iter().copied() {
            let members: Vec<Held<'c>> = self
                .held
                .iter()
                .copied()
                .filter(|held| group.holds(held.role))
                .collect();
            for (i, one) in members.iter().enumerate() {
                for other in &members[i + 1..] {
                    if one.role == other.role
                        || Shared::between(one.writer(), other.writer()).is_none()
                    {
                        continue;
                    }
                    let (again, kept) = if one.yields_to(other) {
                        (*one, *other)
                    } else {
                        (*other, *one)
                    };
                    match found.iter_mut().find(|conflict| {
                        conflict.group == group
                            && conflict.again.event.event_id == again.event.event_id
                    }) {
                        Some(conflict) => conflict.others.push(kept),
                        None => found.push(Conflict {
                            group,
                            again,
                            others: vec![kept],
                        }),
                    }
                }
            }
        }
        found
    }

    /// How `held` is replaced: the command that records it again, with the record's own evidence, handoff and verdict.
    fn remedy(&self, ctx: &Context<'_>, held: &Held<'_>) -> Remedy {
        let from = held
            .event
            .from
            .as_ref()
            .and_then(|from| current_handing(ctx, self.events, from));
        let command = command(
            &held.effective.rules,
            held.event,
            held.role,
            from.as_deref(),
        );
        if held.event.event != WorkflowEventKind::Done {
            return Remedy {
                command,
                reopens: Vec::new(),
                cost: String::new(),
            };
        }
        let reopens = super::progress::reopened_by_done(held.effective, self.events, held.step());
        let mut cost = String::new();
        if !reopens.is_empty() {
            cost.push_str(&format!("; the new `done` reopens {}", reopens.join(", ")));
        }
        if held
            .effective
            .step(held.step())
            .is_some_and(|step| step.verify.is_some())
        {
            cost.push_str("; the step then needs verifying again");
        }
        Remedy {
            command,
            reopens,
            cost,
        }
    }
}

impl Conflict<'_> {
    fn describe(&self, remedy: &Remedy) -> String {
        let with = self
            .others
            .iter()
            .filter_map(|other| {
                let shared = Shared::between(self.again.writer(), other.writer())?;
                Some(format!("{shared} with {other}"))
            })
            .collect::<Vec<_>>()
            .join(", and ");
        format!(
            "{} shares {with}, and {} lets no actor or session hold two of these roles in one change (WORKFLOW_ROLE_SEPARATION) — have an actor and a session that hold no other role of the group record it again: `{}`{}",
            self.again, self.group, remedy.command, remedy.cost
        )
    }
}

fn listing(rules: &[&RoleRule]) -> String {
    rules
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" and ")
}

/// The command that records `event` again as `role` (empty where it names none) from a writer that fits `rules`: the
/// event's own call with another `--as`, `--actor` and `--session`. The canon role it declared is kept where the rules
/// allow it.
pub(crate) fn command(
    rules: &Rules,
    event: &WorkflowEvent,
    role: &str,
    from: Option<&str>,
) -> String {
    let declared = event.envelope.actor.role.as_ref().map(RoleId::as_str);
    let canon_role = match rules.canon_roles(role) {
        Some(allowed) => declared
            .filter(|name| allowed.contains(name))
            .or_else(|| allowed.first().copied())
            .map(str::to_string),
        None => declared
            .filter(|name| is_canon_role(name))
            .map(str::to_string),
    };
    let verb = match event.event {
        WorkflowEventKind::Verify => "verify",
        WorkflowEventKind::Skip => "skip",
        _ => "done",
    };
    let mut call = format!(
        "canon workflows {verb} {} --workflow {} --step {}",
        event.change_id.as_str(),
        quote(event.workflow.as_deref().unwrap_or_default()),
        quote(event.step.as_deref().unwrap_or_default())
    );
    if let Some(verdict) = event.verdict {
        call.push_str(&format!(" --result {}", verdict.as_str()));
    }
    if let Some(evidence) = &event.evidence {
        call.push_str(&format!(" --evidence {}", quote(evidence)));
    }
    if let Some(rationale) = &event.rationale {
        call.push_str(&format!(" --rationale {}", quote(rationale)));
    }
    if let Some(from) = from {
        call.push_str(&format!(" --from {from}"));
    }
    let mut who = String::new();
    if !role.is_empty() {
        call.push_str(&format!(" --workflow-role {}", quote(role)));
        who = format!("{role} ");
    }
    if let Some(canon_role) = canon_role {
        call.push_str(&format!(" --as {canon_role}"));
    }
    call.push_str(&format!(
        " --actor <{who}actor id> --session <{who}session id>"
    ));
    call
}

/// The `done` that settles the handing step of `from` now: what a new `done` may name with `--from`. `events` are those of
/// the change judged, which `ctx` may not hold in full yet. `None` when nothing settles it; a later `done` of the
/// receiving step needs no `--from`.
pub(crate) fn current_handing(
    ctx: &Context<'_>,
    events: &[WorkflowEvent],
    from: &WorkflowEventId,
) -> Option<String> {
    let source = ctx.events.iter().find(|event| event.event_id == *from)?;
    let effective = ctx.defs.effective.get(source.workflow.as_deref()?)?;
    let elsewhere;
    let events = if events
        .first()
        .is_some_and(|event| event.change_id == source.change_id)
    {
        events
    } else {
        elsewhere = ctx.change_events(&source.change_id);
        elsewhere.as_slice()
    };
    let counted = super::progress::counted(effective, events);
    counted
        .iter()
        .find(|event| event.event == WorkflowEventKind::Done && event.step == source.step)
        .map(|event| event.event_id.to_string())
}

// ------------------------------------------------------------------------------------------------ the gate

/// The records of each change `judges` takes that settle a step now and break a rule of the versions the change has
/// events under, those in `released` left out.
pub fn violations(
    ctx: &Context<'_>,
    judges: impl Fn(&ChangeId) -> bool,
    prefix: &str,
    released: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<canon_gate::Violation> {
    let ruled: BTreeSet<&ChangeId> = ctx
        .events
        .iter()
        .filter(|event| {
            event
                .workflow
                .as_deref()
                .and_then(|key| ctx.defs.effective.get(key))
                .is_some_and(|effective| !effective.rules.is_empty())
        })
        .map(|event| &event.change_id)
        .filter(|change| judges(change))
        .collect();
    if ruled.is_empty() {
        return Vec::new();
    }
    let mut by_change: BTreeMap<&ChangeId, Vec<WorkflowEvent>> = BTreeMap::new();
    for event in &ctx.events {
        if ruled.contains(&event.change_id) {
            by_change
                .entry(&event.change_id)
                .or_default()
                .push(event.clone());
        }
    }
    let mut out = Vec::new();
    let none = BTreeSet::new();
    for (change, mut events) in by_change {
        events.sort_by_key(super::progress::order);
        let released = released.get(change.as_str()).unwrap_or(&none);
        let Some(judged) = Judged::of(&ctx.defs, &events, released) else {
            continue;
        };
        let violation = |held: &Held<'_>, detail: String| {
            canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!(
                    "workflow {}:{}:{}",
                    change.as_str(),
                    held.effective.workflow,
                    held.step()
                ),
                detail,
            )
        };
        for held in &judged.held {
            let broken = held.effective.rules.broken_by(held.role, held.writer());
            if broken.is_empty() {
                continue;
            }
            let remedy = judged.remedy(ctx, held);
            out.push(violation(
                held,
                format!(
                    "{prefix}workflow_{held} does not fit {}: its writer declares {} (WORKFLOW_WRITER_MISMATCH) — have the {} record it again: `{}`{}",
                    listing(&broken),
                    declaration(held.writer()),
                    held.role,
                    remedy.command,
                    remedy.cost
                ),
            ));
        }
        for conflict in judged.conflicts() {
            let remedy = judged.remedy(ctx, &conflict.again);
            out.push(violation(
                &conflict.again,
                format!("{prefix}workflow_{}", conflict.describe(&remedy)),
            ));
        }
    }
    out
}
