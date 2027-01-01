//! `canon works` on a server that is not always there. An opening and a draft are kept on this machine ([`super::kept`]) before
//! they are sent. One that got no answer stays, and so does a kept one that is refused. The next `works` command that reaches
//! the server sends what waits, the oldest first, each with the key and in the name of its first attempt.

use std::collections::BTreeSet;
use std::process::ExitCode;
use std::time::Duration;

use atip::Hint;
use canon_model::WorkId;
use canon_model::server::Run;
use canon_model::work_event::WorkState;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use super::client::{self, Sending};
use super::http::NoAnswer;
use super::kept::{Call, Copy, Entry, Refusal, Request, Shelf, Shown, Who, is_named};
use super::patience::{self, Patience};
use super::pending::Key;
use crate::cli_error::{CliError, refused, with_message};
use crate::json_out::{self, Warning};
use crate::works::record::work_of_key;
use crate::works::report::{KeptCall, KeptRefusal, WorkReport, WorkWithdrawReport};

/// The refusals of a draft after which the machine may have the only copy that counts: the work is no longer the caller's.
const NO_LONGER_YOURS: [&str; 3] = [
    "WORK_HOLD_REQUIRED",
    "WORK_HOLD_STALE",
    "WORK_STATE_CONFLICT",
];

/// Whether a refusal with `code` is about the call itself, so that sending it again gives the same one.
fn is_final(code: &str) -> bool {
    // the other opening is there to be answered in a moment
    code != "WORK_OPEN_CONFLICT"
        && [
            "ACTOR_",
            "IDEMPOTENCY_",
            "INPUT_",
            "ITEM_",
            "ROLE_",
            "WORK_",
        ]
        .iter()
        .any(|about| code.starts_with(about))
}

/// How long the copy of a work is waited for after the call it follows is done.
const COPY_WAIT: Duration = Duration::from_secs(10);

/// What a command ends with: the run of the server's canon, what was given up here, or the copy of a work.
enum Answer {
    Ran(Run),
    GivenUp(WorkWithdrawReport),
    Copy(Box<WorkReport>),
}

/// One command of `works` against a server.
struct Away<'a> {
    shelf: &'a Shelf,
    call: Sending<'a>,
    /// What this caller has to know beside the answer.
    said: Vec<Warning>,
    /// The kept calls this command has sent: each once.
    sent: BTreeSet<std::path::PathBuf>,
    /// The key of this call, one for all its tries.
    key: Option<Key>,
}

/// Answers `call`, and sends what `shelf` keeps.
pub(crate) fn ask(shelf: &Shelf, call: Sending<'_>) -> Result<ExitCode, CliError> {
    let shows_kept =
        call.operation == "works.list" && call.document.get("mine") == Some(&Value::Bool(true));
    let mut away = Away {
        shelf,
        call,
        said: Vec::new(),
        sent: BTreeSet::new(),
        key: None,
    };
    let answer = match away.call.operation {
        "works.open" | "works.save" => away.keep_and_send(),
        "works.withdraw" => away.withdraw(),
        "works.get" => away.get(),
        _ => away.patiently(),
    };
    let mut said = shelf.told(away.call.who);
    said.append(&mut away.said);
    let kept = if shows_kept { shelf.all() } else { Vec::new() };
    match answer {
        Ok(Answer::Ran(run)) if run.exit == 0 => {
            // one that was asked for some of the members, or for a later page, gets them alone
            let is_whole = ["fields", "cursor"]
                .iter()
                .all(|cut| !away.call.document.contains_key(*cut));
            let kept = if is_whole { kept } else { Vec::new() };
            let exit = show(run, away.call.output, &said, &kept)?;
            if let Some(key) = away.key.take() {
                super::pending::finish(key);
            }
            Ok(exit)
        }
        Ok(Answer::Ran(run)) => {
            said.extend(kept.iter().map(waiting));
            let exit = show(run, away.call.output, &said, &[])?;
            if let Some(key) = away.key.take() {
                super::pending::finish(key);
            }
            Ok(exit)
        }
        Ok(Answer::GivenUp(report)) => {
            say(said);
            json_out::set_repo_unused();
            if away.call.output == "json" {
                json_out::data("works withdraw", &report);
            } else {
                crate::say!(
                    false,
                    "gave up {}, which this machine alone kept; nothing is recorded",
                    report.id
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Ok(Answer::Copy(work)) => {
            say(said);
            json_out::set_repo_unused();
            if away.call.output == "json" {
                json_out::data("works get", &*work);
            } else {
                crate::works::get::say(&work, &away.call.address.repository);
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            said.extend(kept.iter().map(waiting));
            say(said);
            Err(error)
        }
    }
}

fn say(warnings: Vec<Warning>) {
    for warning in warnings {
        if let Some(info) = crate::cli_error::warning_info(&warning.code) {
            json_out::warn(info.code, warning.message);
        }
    }
}

impl Away<'_> {
    /// Tells `who` at once when this call is theirs, else with their next one.
    fn tell(&mut self, who: &Who, warning: Warning) {
        if who.is(self.call.who) {
            self.said.push(warning);
        } else {
            self.shelf.tell(who, &warning);
        }
    }

    /// The call of this command, of which nothing is kept but its key, after what waits.
    fn after_the_kept(&mut self) -> Result<Answer, CliError> {
        if let Some(error) = self.send_kept(&|_| false) {
            return Err(error);
        }
        self.once()
    }

    /// The call of this command, again and again while the server is away for a moment.
    fn patiently(&mut self) -> Result<Answer, CliError> {
        let Some(mut patience) = Patience::of(&self.call) else {
            return self.after_the_kept();
        };
        loop {
            let answer = self.after_the_kept();
            let why = match &answer {
                Err(error) if patience::is_passing(error) => error.message().to_string(),
                Ok(Answer::Ran(run)) if run.exit != 0 => {
                    let refusal = refusal_of(run, self.call.output);
                    // the server's records, not those of this folder: it migrates them itself
                    if refusal.code != "MIGRATION_REQUIRED" {
                        return answer;
                    }
                    format!("the canon server migrates its records: {}", refusal.message)
                }
                _ => return answer,
            };
            if !patience.wait(&why) {
                return answer.map_err(|error| {
                    let waited = patience.waited().unwrap_or_default();
                    with_message(
                        &error,
                        format!("{}. canon tried again for {waited}", error.message()),
                    )
                });
            }
            // what is kept goes first in each try: a claim does not come before the opening of its work
            self.sent.clear();
        }
    }

    /// `works get`: of a work the caller holds, the copy on this machine while the server is away.
    fn get(&mut self) -> Result<Answer, CliError> {
        let answer = self.after_the_kept();
        let Err(error) = &answer else {
            return answer;
        };
        // a server that says that a repository is on its way is there, and an old copy says nothing of the new repository
        if !patience::is_passing(error)
            || error.reason_name() == Some("MOVING_IN")
            || self.call.document.get("events") == Some(&Value::Bool(true))
        {
            return answer;
        }
        let who = self.call.who;
        let given = client::text(&self.call.document, "id").unwrap_or_default();
        let Some(copy) = self.shelf.copy(who, &given) else {
            return answer;
        };
        let id = &copy.work.work.id;
        self.said.push(Warning::new(
            "WORK_COPY",
            format!(
                "{}. This is the copy of {id} on this machine, from {}: what others did since is not in it",
                error.message(),
                copy.at
            ),
        ));
        let drafts = self.shelf.all();
        let newer = drafts.iter().filter(|kept| {
            !kept.call.is_opening() && kept.call.who.is(who) && is_named(id, &kept.call.work)
        });
        self.said.extend(newer.map(waiting));
        Ok(Answer::Copy(Box::new(copy.work)))
    }

    /// Keeps the work `id` as it is now for `who`, who holds it.
    fn copy(&mut self, who: &Who, id: &str) {
        let files = std::collections::BTreeMap::new();
        let reading = Sending {
            address: self.call.address,
            operation: "works.get",
            document: Map::from_iter([("id".to_string(), Value::from(id))]),
            files: &files,
            who,
            output: "json",
            is_hasty: true,
            wait: COPY_WAIT,
        };
        // the call itself is done: without an answer the copy stays the one before
        let Ok(run) = client::post(&reading, None) else {
            return;
        };
        // the server told this read what waited for `who`, and says it no second time
        for warning in warnings_of(&run, "json") {
            if crate::works::notices::is_notice(&warning) {
                self.tell(who, warning);
            }
        }
        if run.exit != 0 {
            return;
        }
        let work = serde_json::from_str::<Value>(&run.stdout)
            .ok()
            .and_then(|mut envelope| serde_json::from_value(envelope["data"].take()).ok());
        if let Some(work) = work {
            let at = crate::works::view::time(chrono::Utc::now());
            self.shelf.keep_copy(who, &Copy { at, work });
        }
    }

    fn once(&mut self) -> Result<Answer, CliError> {
        if self.key.is_none() {
            self.key = client::key_of(&self.call);
        }
        let run = client::once(&self.call, self.key.as_ref()).map_err(NoAnswer::into_error)?;
        self.learn(self.call.operation, self.call.who, self.call.output, &run);
        Ok(Answer::Ran(run))
    }

    /// Whether an opening of `work` is still kept, so that nothing can be said of the work yet.
    fn waits_to_open(&self, work: &str) -> bool {
        self.shelf
            .all()
            .iter()
            .any(|kept| kept.call.is_opening() && is_named(&kept.call.work, work))
    }

    /// Sends what waits and is not `left_out`, the oldest first. Gives the error of a server nothing could be sent to.
    fn send_kept(&mut self, left_out: &dyn Fn(&Shown) -> bool) -> Option<CliError> {
        for shown in self.shelf.all() {
            if shown.call.refused.is_some()
                || left_out(&shown)
                || self.sent.contains(&shown.dir)
                || (!shown.call.is_opening() && self.waits_to_open(&shown.call.work))
            {
                continue;
            }
            let Some(mut entry) = shown.take() else {
                continue;
            };
            if entry.call.refused.is_some() {
                continue;
            }
            if self.shelf.is_outdated(&shown) {
                self.replace(entry);
                continue;
            }
            self.sent.insert(shown.dir);
            match self.send(&mut entry) {
                Ok(run) if run.exit == 0 => self.landed(entry, &run),
                Ok(run) => {
                    let refusal = refusal_of(&run, &entry.call.output);
                    // a refused run has told what waited as well
                    for warning in warnings_of(&run, &entry.call.output) {
                        self.tell(&entry.call.who, warning);
                    }
                    if is_final(&refusal.code) {
                        self.keep_refused(&mut entry, refusal);
                    }
                }
                Err(NoAnswer::Refused(error)) if is_final(error.code()) => {
                    self.keep_refused(&mut entry, refusal_in(&error));
                }
                // what keeps this one from being sent, a missing token say, is said of the command itself
                Err(NoAnswer::Refused(_) | NoAnswer::Away { sent: true, .. }) => return None,
                Err(NoAnswer::Away {
                    error, sent: false, ..
                }) => return Some(error),
            }
        }
        None
    }

    /// Sends the kept call `entry` as its first attempt was sent.
    fn send(&self, entry: &mut Entry) -> Result<Run, NoAnswer> {
        let files = entry.files().map_err(|error| {
            NoAnswer::Refused(refused(
                "WORK_FILE_INVALID",
                format!("a file that this machine kept cannot be read: {error}"),
            ))
        })?;
        let was_taken = entry.call.maybe_taken;
        if !was_taken {
            // a process that is killed meanwhile does not come back to say it
            entry.note(|call| call.maybe_taken = true);
        }
        let answer = self.post(&entry.call, &files);
        let is_unsent = matches!(answer, Err(NoAnswer::Away { sent: false, .. }));
        if is_unsent && !was_taken {
            entry.note(|call| call.maybe_taken = false);
        }
        answer
    }

    fn post(
        &self,
        call: &Call,
        files: &std::collections::BTreeMap<String, client::Upload>,
    ) -> Result<Run, NoAnswer> {
        let sending = Sending {
            address: self.call.address,
            operation: &call.operation,
            document: call.document.clone(),
            files,
            who: &call.who,
            output: &call.output,
            is_hasty: true,
            wait: super::http::wait(),
        };
        client::post(&sending, Some(&Key::given(&call.key)))
    }

    /// The server took a call that was kept: its owner is told.
    fn landed(&mut self, entry: Entry, run: &Run) {
        let call = &entry.call;
        let hold = self.learn(&call.operation, &call.who, &call.output, run);
        let work = &call.work;
        let message = if call.is_opening() {
            let held = hold.map_or_default(|number| format!("; you hold it (number {number})"));
            format!(
                "the work {work} is open now: this machine kept its opening until the server answered{held}"
            )
        } else {
            self.saved(&entry, run);
            format!(
                "the draft of {work} from {} is saved now: this machine kept it until the server answered",
                call.at
            )
        };
        let who = call.who.clone();
        self.tell(&who, Warning::new("WORK_KEPT_SENT", message));
        // what the server said to that caller is said once
        for warning in warnings_of(run, &call.output) {
            self.tell(&who, warning);
        }
        entry.remove();
    }

    /// Forgets a draft for a newer one of the same caller, who is told.
    fn replace(&mut self, entry: Entry) {
        let call = &entry.call;
        let message = format!(
            "the draft of {} from {}, which this machine kept, is given up for the newer one you saved",
            call.work, call.at
        );
        let who = call.who.clone();
        self.tell(&who, Warning::new("WORK_KEPT_REPLACED", message));
        entry.remove();
    }

    /// The server took the draft `entry`.
    fn saved(&mut self, entry: &Entry, run: &Run) {
        let work = saved_in(run, &entry.call.output);
        // it becomes the name of a file
        if let Some(work) = work.filter(|work| WorkId::parse(work).is_ok()) {
            self.shelf.saved(entry, &work);
            self.copy(&entry.call.who, &work);
        }
    }

    fn keep_refused(&mut self, entry: &mut Entry, refusal: Refusal) {
        let said = format!("{}: {}", refusal.code, refusal.message);
        entry.note(|call| {
            call.maybe_taken = false;
            call.refused = Some(refusal);
        });
        let (call, id) = (&entry.call, entry.id());
        let message = if call.is_opening() {
            format!(
                "the opening of {id} is still on this machine, and the work is not open: {said}. Say it again with what is asked for: {}. Or give it up: canon works withdraw {id} --reason <why>",
                again(call, entry.document_here())
            )
        } else {
            format!(
                "your draft of {} is still at {}: {said}. To give it up: canon works withdraw {id} --reason <why>",
                call.work,
                entry.file("file").display()
            )
        };
        let who = call.who.clone();
        self.tell(&who, Warning::new("WORK_KEPT_REFUSED", message));
    }

    /// Remembers what `run` says of a hold: the number the caller has.
    fn learn(&mut self, operation: &str, who: &Who, output: &str, run: &Run) -> Option<u64> {
        if run.exit != 0 {
            return None;
        }
        match operation {
            "works.open" | "works.claim" | "works.take-over" => {
                let (work, number) = hold_in(run, output)?;
                // it becomes the name of a file
                WorkId::parse(&work).ok()?;
                self.shelf.remember(who, &work, number);
                self.copy(who, &work);
                Some(number)
            }
            "works.release" | "works.hand" | "works.close" | "works.withdraw" => {
                let named = ["id", "work"]
                    .iter()
                    .find_map(|name| client::text(&self.call.document, name));
                self.shelf.forget(who, named.as_deref());
                None
            }
            _ => None,
        }
    }

    /// `works open` and `works save`: on this machine first, then sent.
    fn keep_and_send(&mut self) -> Result<Answer, CliError> {
        let is_opening = self.call.operation == "works.open";
        let who = self.call.who;
        let fingerprint = client::fingerprint(&self.call);
        let earlier = self
            .shelf
            .all()
            .into_iter()
            // a refused draft is a new one when it is saved again: the hold has another number by then
            .find(|kept| {
                kept.call.fingerprint == fingerprint
                    && (is_opening
                        || (kept.call.refused.is_none() && !self.shelf.is_outdated(kept)))
            })
            .and_then(|kept| kept.take());
        let was_kept = earlier.is_some();
        let kept = match earlier {
            Some(entry) => Ok(entry),
            None => self.keep(&fingerprint),
        };
        let Ok(mut entry) = kept else {
            // no directory takes it: then it is a write like any other
            return self.after_the_kept();
        };
        let work = entry.call.work.clone();
        // an opening that is said again takes the place of the one that was kept under its id, a draft that of the earlier ones
        let replaced = |kept: &Shown| {
            if is_opening {
                return kept.call.is_opening() && kept.call.work == work;
            }
            !kept.call.is_opening()
                && kept.call.who.is(who)
                && (is_named(&kept.call.work, &work) || is_named(&work, &kept.call.work))
                && (kept.call.refused.is_none() || kept.call.fingerprint == fingerprint)
        };
        let unreachable = self.send_kept(&replaced);
        let is_early = !is_opening && self.waits_to_open(&work);
        let answer = match unreachable {
            Some(error) => Err(NoAnswer::Away {
                error,
                sent: false,
                retry_after: None,
                transient_http: false,
            }),
            None if is_early => {
                entry.note(|call| call.maybe_taken = false);
                self.said
                    .push(waiting_of(&entry.call, &entry.id(), &entry.file("file")));
                return Err(refused(
                    "WORK_NOT_FOUND",
                    format!("the work {work} is not open yet: this machine keeps its opening, and now this draft too"),
                )
                .hint(Hint::text(
                    "`canon works list --mine` shows what the opening waits for; the draft is sent after it",
                )));
            }
            None => self.send(&mut entry),
        };
        match answer {
            Ok(run) if run.exit == 0 => {
                self.learn(self.call.operation, who, self.call.output, &run);
                if !is_opening {
                    self.saved(&entry, &run);
                }
                entry.remove();
                self.drop_kept(&replaced, &fingerprint);
                // drafts of a work that is open only now
                self.send_kept(&|_| false);
                Ok(Answer::Ran(run))
            }
            Ok(run) => {
                let refusal = refusal_of(&run, &entry.call.output);
                if !is_opening && NO_LONGER_YOURS.contains(&refusal.code.as_str()) {
                    self.drop_kept(&replaced, &fingerprint);
                }
                self.refused_now(entry, refusal, was_kept);
                Ok(Answer::Ran(run))
            }
            Err(NoAnswer::Refused(error)) => {
                self.refused_now(entry, refusal_in(&error), was_kept);
                Err(error)
            }
            Err(NoAnswer::Away { error, sent, .. }) => {
                if !sent && !was_kept {
                    entry.note(|call| call.maybe_taken = false);
                }
                self.drop_kept(&replaced, &fingerprint);
                Err(not_yet(&error, &entry))
            }
        }
    }

    /// What becomes of the call of this command after a refusal. The caller has the answer, so an opening is kept only when it
    /// was before; a draft stays when the work is no longer the caller's, or when the refusal is not about the draft.
    fn refused_now(&mut self, mut entry: Entry, refusal: Refusal, was_kept: bool) {
        let is_opening = entry.call.is_opening();
        let code = refusal.code.as_str();
        if is_final(code) {
            if was_kept || (!is_opening && NO_LONGER_YOURS.contains(&code)) {
                self.keep_refused(&mut entry, refusal);
            } else {
                entry.remove();
            }
        } else if was_kept || !is_opening {
            let place = entry.file("file");
            self.said.push(waiting_of(&entry.call, &entry.id(), &place));
        } else {
            entry.remove();
        }
    }

    /// Forgets the kept calls that the one with `fingerprint` takes the place of. One that another process is sending stays: a
    /// draft of those is found to be outdated when its turn comes.
    fn drop_kept(&mut self, which: &dyn Fn(&Shown) -> bool, fingerprint: &str) {
        for shown in self.shelf.all().iter().filter(|shown| which(shown)) {
            let Some(entry) = shown.take() else {
                continue;
            };
            if entry.call.is_opening() || entry.call.fingerprint == fingerprint {
                entry.remove();
            } else {
                self.replace(entry);
            }
        }
    }

    /// Writes the call of this command down, with the id of the work it opens or the number of the hold it saves under.
    fn keep(&self, fingerprint: &str) -> std::io::Result<Entry> {
        let mut document = self.call.document.clone();
        let key = client::text(&document, "idempotencyKey")
            .unwrap_or_else(|| ulid::Ulid::new().to_string());
        let work = if self.call.operation == "works.open" {
            let work = client::text(&document, "work")
                .unwrap_or_else(|| work_of_key(&self.call.address.repository, &key));
            document.insert("work".into(), Value::from(work.as_str()));
            work
        } else {
            let work = client::text(&document, "id").unwrap_or_default();
            if let (None, Some(hold)) = (
                document.get("number"),
                self.shelf.hold(self.call.who, &work),
            ) {
                document.insert("number".into(), Value::from(hold.number));
            }
            work
        };
        self.shelf.keep(&Request {
            operation: self.call.operation,
            work: &work,
            at: crate::works::view::time(chrono::Utc::now()),
            key: &key,
            fingerprint,
            document: &document,
            files: self.call.files,
            who: self.call.who,
            output: self.call.output,
        })
    }

    /// `works withdraw` of what this machine keeps, else of a work of the server.
    fn withdraw(&mut self) -> Result<Answer, CliError> {
        let given = client::text(&self.call.document, "id").unwrap_or_default();
        let kept = self.shelf.all().into_iter().find(|kept| {
            kept.id == given || (kept.call.is_opening() && is_named(&kept.call.work, &given))
        });
        let Some((shown, entry)) = kept.and_then(|kept| {
            let entry = kept.take()?;
            Some((kept, entry))
        }) else {
            return self.after_the_kept();
        };
        let given_up = || {
            Ok(Answer::GivenUp(WorkWithdrawReport {
                id: shown.id.clone(),
                event: None,
                state: WorkState::Withdrawn,
            }))
        };
        if !entry.call.is_opening() || entry.call.refused.is_some() || !entry.call.maybe_taken {
            entry.remove();
            return given_up();
        }
        // the server may have opened it without this machine hearing of it: then it is withdrawn there
        self.call
            .document
            .insert("id".into(), Value::from(shown.id.as_str()));
        let answer = self.after_the_kept();
        match &answer {
            Ok(Answer::Ran(run)) if run.exit == 0 => entry.remove(),
            Ok(Answer::Ran(run)) if refusal_of(run, self.call.output).code == "WORK_NOT_FOUND" => {
                entry.remove();
                return given_up();
            }
            _ => {}
        }
        answer
    }
}

/// The error of a call the server did not take, which is kept.
fn not_yet(error: &CliError, entry: &Entry) -> CliError {
    let (call, id) = (&entry.call, entry.id());
    let (kept, sends) = if call.is_opening() {
        (
            format!("the opening is kept on this machine as {id}, and the work is not open yet"),
            "sends it, and only then it is compared with the other works",
        )
    } else {
        let place = entry.file("file");
        (
            format!("the draft is kept on this machine at {}", place.display()),
            "sends it",
        )
    };
    with_message(error, format!("{}. {kept}", error.message())).hint(Hint::text(format!(
        "go on with your work: the next `canon works` command that reaches the server {sends}. `canon works list --mine` shows what is kept; `canon works withdraw {id} --reason <why>` gives it up"
    )))
}

/// The command line that says a kept call again.
fn again(call: &Call, document: Map<String, Value>) -> String {
    crate::next::command_line(&atip::Step::new(call.operation.clone(), document))
}

fn waiting_of(call: &Call, id: &str, draft: &std::path::Path) -> Warning {
    let what = if call.is_opening() {
        format!("the opening of {id} from {}", call.at)
    } else {
        format!(
            "the draft of {} from {} ({})",
            call.work,
            call.at,
            draft.display()
        )
    };
    Warning::new(
        "WORK_KEPT",
        format!("this machine keeps {what}: the server did not take it yet"),
    )
}

/// What there is to know of a kept call beside an answer that has no place for it.
fn waiting(shown: &Shown) -> Warning {
    match &shown.call.refused {
        None => waiting_of(&shown.call, &shown.id, &shown.place()),
        Some(refusal) => Warning::new(
            "WORK_KEPT_REFUSED",
            format!(
                "this machine keeps {} ({}), which was refused: {}: {}",
                shown.id,
                shown.place().display(),
                refusal.code,
                refusal.message
            ),
        ),
    }
}

fn refusal_in(error: &CliError) -> Refusal {
    Refusal {
        code: error.code().to_string(),
        message: error.message().to_string(),
        hint: error.hint_value().and_then(|hint| hint.text.clone()),
    }
}

/// The refusal a run printed: its envelope, or the text [`atip::Error::human`] makes.
fn refusal_of(run: &Run, output: &str) -> Refusal {
    if output == "json" {
        let envelope: Value = serde_json::from_str(&run.stdout).unwrap_or_default();
        let error = &envelope["error"];
        let text = |value: &Value| value.as_str().map(str::to_string);
        return Refusal {
            code: text(&error["code"]).unwrap_or_default(),
            message: text(&error["message"]).unwrap_or_default(),
            hint: text(&error["hint"]["text"]),
        };
    }
    let said = run.stderr.lines().find_map(|line| {
        line.strip_prefix(json_out::TOOL)?
            .strip_prefix(": ")?
            .split_once(": ")
    });
    let hint = run
        .stderr
        .lines()
        .find_map(|line| line.strip_prefix("  hint: "));
    let (code, message) = said.unwrap_or_default();
    Refusal {
        code: code.to_string(),
        message: message.to_string(),
        hint: hint.map(str::to_string),
    }
}

/// The work and the number of the hold a run says the caller has.
fn hold_in(run: &Run, output: &str) -> Option<(String, u64)> {
    if output == "json" {
        let envelope: Value = serde_json::from_str(&run.stdout).ok()?;
        let data = &envelope["data"];
        return Some((data["id"].as_str()?.to_string(), data["hold"].as_u64()?));
    }
    // `opened <id>  <title> (<kind>). You hold it (number 1)`, `you hold <id>  <title> (number 1)`
    let line = run.stdout.lines().next()?;
    let rest = line
        .strip_prefix("opened ")
        .or_else(|| line.strip_prefix("you hold "))?;
    let (_, number) = rest.rsplit_once("(number ")?;
    let (number, _) = number.split_once(')')?;
    Some((
        rest.split_whitespace().next()?.to_string(),
        number.parse().ok()?,
    ))
}

/// The work whose draft a run says it saved.
fn saved_in(run: &Run, output: &str) -> Option<String> {
    if output == "json" {
        let envelope: Value = serde_json::from_str(&run.stdout).ok()?;
        return envelope["data"]["id"].as_str().map(str::to_string);
    }
    let rest = run.stdout.strip_prefix("saved the draft of ")?;
    rest.split_whitespace().next().map(str::to_string)
}

/// The warnings beside an answer.
fn warnings_of(run: &Run, output: &str) -> Vec<Warning> {
    if output == "json" {
        return serde_json::from_str::<Value>(&run.stdout)
            .ok()
            .and_then(|envelope| serde_json::from_value(envelope["meta"]["warnings"].clone()).ok())
            .unwrap_or_default();
    }
    // what a run about works says beside its answer is what its caller was told
    run.stderr
        .lines()
        // the error of a refusal comes after them
        .take_while(|line| {
            !line
                .strip_prefix(json_out::TOOL)
                .is_some_and(|rest| rest.starts_with(": "))
        })
        .map(|line| crate::works::notices::warning_of(line.to_string()))
        .collect()
}

/// The envelope of a run, whose data stays as it was printed.
#[derive(Deserialize, Serialize)]
struct Envelope {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<Box<RawValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<Box<RawValue>>,
    meta: Map<String, Value>,
}

/// Prints the answer of the server with what this machine adds: `said`, and what it keeps.
fn show(
    mut run: Run,
    output: &str,
    said: &[Warning],
    kept: &[Shown],
) -> Result<ExitCode, CliError> {
    if said.is_empty() && kept.is_empty() {
        return client::print(&run);
    }
    let kept: Vec<KeptCall> = kept.iter().map(of_kept).collect();
    if output == "json" {
        if let Some(whole) = with_added(&run.stdout, said, &kept) {
            run.stdout = whole;
        }
    } else {
        for warning in said {
            run.stderr.push_str(&warning.message);
            run.stderr.push('\n');
        }
        for call in &kept {
            run.stdout.push_str(&text_of(call));
        }
    }
    client::print(&run)
}

fn with_added(stdout: &str, said: &[Warning], kept: &[KeptCall]) -> Option<String> {
    let mut envelope: Envelope = serde_json::from_str(stdout).ok()?;
    if !said.is_empty() {
        let warnings = envelope
            .meta
            .entry("warnings")
            .or_insert_with(|| json!([]))
            .as_array_mut()?;
        for warning in said {
            warnings.push(serde_json::to_value(warning).ok()?);
        }
    }
    if !kept.is_empty() {
        let data = envelope.data.as_ref()?.get();
        let whole = format!(
            "{},\"kept\":{}}}",
            data.strip_suffix('}')?,
            serde_json::to_string(kept).ok()?
        );
        envelope.data = Some(RawValue::from_string(whole).ok()?);
    }
    Some(atip::line(&envelope) + "\n")
}

fn of_kept(shown: &Shown) -> KeptCall {
    let call = &shown.call;
    KeptCall {
        id: shown.id.clone(),
        operation: call.operation.clone(),
        work: call.work.clone(),
        at: call.at.clone(),
        actor: call.who.actor.clone(),
        session: call.who.session.clone(),
        place: shown.place().display().to_string(),
        refused: call.refused.as_ref().map(|refusal| KeptRefusal {
            code: refusal.code.clone(),
            message: refusal.message.clone(),
            hint: refusal.hint.clone(),
        }),
        again: again(call, shown.document_here()),
    }
}

fn text_of(kept: &KeptCall) -> String {
    let what = if kept.operation == "works.open" {
        "an opening"
    } else {
        "a draft"
    };
    let mut text = format!(
        "kept on this machine: {}  {what} of {}, {}{}\n",
        kept.id,
        kept.work,
        kept.at,
        kept.actor
            .as_ref()
            .map_or_default(|actor| format!(", by {actor}"))
    );
    match &kept.refused {
        None => text.push_str("  not sent yet\n"),
        Some(refusal) => {
            text.push_str(&format!(
                "  refused: {}: {}\n",
                refusal.code, refusal.message
            ));
            if let Some(hint) = &refusal.hint {
                text.push_str(&format!("  hint: {hint}\n"));
            }
        }
    }
    text.push_str(&format!(
        "  place: {}\n  again: {}\n",
        kept.place, kept.again
    ));
    text
}
