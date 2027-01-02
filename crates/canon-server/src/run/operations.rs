//! The operations of the catalog, each call of which is run by canon in the folder of its repository.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use canon_model::paths;
use canon_model::server::{Run, SESSION_ORIGIN_ENV, UPLOAD_MAX_MIB, keeps_no_record};
use canon_model::works_place::{AnswerGround, WORKS_ENV, WorksNote, WorksPlace};
use chrono::Utc;
use serde_json::{Map, Value};

use super::answer::{
    add_notice, finished_brief_review, given, holds_brief_review, incomplete_code, left_to_the_tip,
    name_pull_request, name_the_tip, text, without_folder, without_places,
};
use super::child::{canon_command, finish, own_environment};
use super::idempotency::{Receipt, receipt_of};
use super::kept::{Moves, is_kept};
use super::permit::{check_paths, check_unread, is_about_works, is_full_sha, permit};
use super::refusal::{AGAIN, invalid, no_code, store_refusal};
use super::{
    ARCHIVE_DIR, Acting, Answer, COMMIT_BOUND, Caller, Code, FILE_LIMIT, Folder, Found, Invocation,
    Kind, Output, PULL_REQUEST_OPERATIONS, RUN_TIMEOUT, Records, Repositories, Repository,
    StoreError, Writer, Written, log_problem,
};
use crate::actuals::ActualsReader;
use crate::archive::{Fetched, NoOriginals, Originals, has_moved};
use crate::catalog::{DROPPED_ARGUMENTS, Operation, Served};
use crate::errors::error;
use crate::line::Line;
use crate::store::{at, records_held};
use crate::works::{Others, Running, Works, state_of};

/// The operations of the server, run on its repositories.
pub struct Operations {
    served: Served,
    records: Arc<dyn Records>,
    code: Arc<dyn Code>,
    canon: PathBuf,
    timeout: Duration,
    /// How large a file canon may bind to a record, in MiB: as large as a client may send one.
    file_max_mib: u64,
    /// What a run of canon takes from the server's own environment.
    environment: Vec<(&'static str, OsString)>,
    line: Arc<Line>,
    written: Option<Arc<dyn Written>>,
    /// Where the originals of moved evidence come from, when the settings name a lake.
    originals: Option<Originals>,
    works: Option<Arc<Works>>,
    /// Optional read-only ClickHouse actuals reader for enriching `works.close`.
    actuals: Option<Arc<ActualsReader>>,
}

impl fmt::Debug for Operations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Operations")
            .field("canon", &self.canon)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// The result of a run inside the repository's lock.
type Ran = Result<Run, atip::Error>;

/// What a run printed and what it told the server beside it.
struct Said {
    run: Run,
    /// What an answer of `works get` stands on, and how often something had changed by then; when it may be given again.
    ground: Option<AnswerGround>,
    moves: Option<Moves>,
}

impl Operations {
    /// The operations of a server at `version` that runs the `canon` binary at `canon`.
    pub fn new(
        records: Arc<dyn Records>,
        code: Arc<dyn Code>,
        canon: PathBuf,
        version: &str,
    ) -> Operations {
        Operations {
            served: Served::new(version),
            records,
            code,
            canon,
            timeout: RUN_TIMEOUT,
            file_max_mib: UPLOAD_MAX_MIB,
            environment: own_environment(),
            line: Arc::new(Line::of_this_machine()),
            written: None,
            originals: None,
            works: None,
            actuals: None,
        }
    }

    /// The same, reading measured duration and token actuals on `works.close`.
    #[must_use]
    pub fn with_actuals(mut self, actuals: Arc<ActualsReader>) -> Operations {
        self.actuals = Some(actuals);
        self
    }

    /// The same, telling `written` of every committed write.
    #[must_use]
    pub fn on_write(mut self, written: Arc<dyn Written>) -> Operations {
        self.written = Some(written);
        self
    }

    /// The same, with `originals` for a query of the history of evidence.
    #[must_use]
    pub fn with_originals(mut self, originals: Originals) -> Operations {
        self.originals = Some(originals);
        self
    }

    /// The same, with the works of all repositories in the data folder `data`, and private ones when the settings name the backup
    /// folder `backup`. It takes over how the operations run, so it is called last.
    #[must_use]
    pub fn with_works(mut self, data: &Path, backup: Option<&Path>) -> Operations {
        let running = Running {
            records: Arc::clone(&self.records),
            code: Arc::clone(&self.code),
            canon: self.canon.clone(),
            timeout: self.timeout,
            line: Arc::clone(&self.line),
        };
        let works = Arc::new(Works::new(running, data, backup));
        self.code.on_fetch(&works);
        self.works = Some(works);
        self
    }

    /// The works of [`Operations::with_works`].
    pub fn works(&self) -> Option<&Arc<Works>> {
        self.works.as_ref()
    }

    /// What `call` is told of the works; `None` for one that reads nothing of them. The other repositories are read for it here,
    /// before the lock of its own is taken.
    fn works_place(&self, call: &Invocation<'_>) -> Result<Option<WorksPlace>, atip::Error> {
        if call.operation == "texts.put" {
            return self
                .works
                .as_ref()
                .map(|works| works.place(call.repository, call.caller, Others::AsHeld))
                .transpose()
                .map_err(|problem| store_refusal(&problem));
        }
        // what is said of an item names the works about it, and a milestone is judged from both
        let reads_works = is_about_works(call.operation)
            || call.operation.starts_with("items.")
            || call.operation.starts_with("milestones.")
            || call.operation.starts_with("directives.")
            || call.operation == "roadmap.check"
            || call.operation == "board"
            || call.operation == "graph.audit";
        if !reads_works {
            return Ok(None);
        }
        let works = self
            .works
            .as_ref()
            .ok_or_else(|| error("INTERNAL", "this server keeps no works"))?;
        // what is judged from the works, the lines and the roadmaps of other repositories too. A refusal depends on it for some,
        // so they are waited for; `works get`, `works list`, `board`, and `graph audit` are read too often to be held up
        let others = match call.operation {
            "works.open" | "works.describe" | "works.search" | "works.align"
            | "directives.list" | "directives.get" => Others::Awaited,
            "works.get"
            | "works.list"
            | "works.block"
            | "works.wait"
            | "works.close"
            | "works.settle-released"
            | "works.verify"
            | "works.report"
            | "works.check-dispatch"
            | "works.check-directive"
            | "board"
            | "graph.audit"
            | "roadmap.check"
            | "milestones.list"
            | "milestones.get" => Others::AsHeld,
            _ => Others::Unasked,
        };
        works
            .place(call.repository, call.caller, others)
            .map(Some)
            .map_err(|problem| store_refusal(&problem))
    }

    /// The originals of moved evidence `call` shows; `None` when it shows none. It is fetched before the repository's lock is
    /// taken, so no write waits for the lake. A record moved between the two is missed, and canon then says so.
    fn originals(
        &self,
        call: &Invocation<'_>,
        commit: &str,
    ) -> Result<Option<Fetched>, atip::Error> {
        let asks = call.operation == "query"
            && text(&call.input, "kind") == Some("evidence")
            && call.input.get("history") == Some(&Value::Bool(true));
        let (true, Some(originals)) = (asks, &self.originals) else {
            return Ok(None);
        };
        let mut moved = false;
        self.records
            .read(call.repository, commit, &mut |folder| {
                moved = has_moved(folder.path);
            })
            .map_err(|problem| store_refusal(&problem))?;
        if !moved {
            return Ok(None);
        }
        let since = text(&call.input, "since")
            .and_then(|since| chrono::DateTime::parse_from_rfc3339(since).ok())
            .map(|since| since.to_utc());
        originals
            .fetch(call.repository, since)
            .map(Some)
            .map_err(|problem| {
                log_problem("the originals of old evidence cannot be fetched", &problem);
                let message = match problem {
                    NoOriginals::Taken => "the server is busy: other queries of old evidence have all the places, and this one was not run; without `--history` the query answers",
                    NoOriginals::Store(_) => "the store of old evidence does not answer, so the history would lack records; without `--history` the query answers",
                };
                error("UPSTREAM_UNAVAILABLE", message).retry_after(30)
            })
    }

    /// The gate as the server asks it for itself, for the check it posts: canon's envelope, a failing verdict included.
    ///
    /// # Errors
    /// As [`Operations::call`].
    pub fn gate(
        &self,
        repository: &Repository,
        input: Map<String, Value>,
    ) -> Result<Value, atip::Error> {
        let server = Caller {
            kind: Kind::Person,
            name: "canon-server".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: false,
            ci: None,
        };
        self.call(Invocation {
            repository,
            operation: "gate.check",
            input,
            commit: None,
            caller: &server,
            acting: Acting::Person,
            key: None,
            files: Vec::new(),
            output: Output::Json,
        })?
        .document()
    }

    /// The same with another time for one run, for tests.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Operations {
        self.timeout = timeout;
        self
    }

    /// The same, taking files of up to `mib` MiB.
    #[must_use]
    pub fn with_files_of(mut self, mib: u64) -> Operations {
        self.file_max_mib = mib;
        self
    }

    /// The file of `repository` with this SHA-256 that a record names, as it lies in the folder; `None` when it is not there.
    ///
    /// # Errors
    /// When the folder cannot be read.
    pub fn attached(
        &self,
        repository: &Repository,
        sha256: &str,
    ) -> Result<Option<(File, u64)>, atip::Error> {
        if !crate::uploads::is_sha256(sha256) {
            return Ok(None);
        }
        let mut found = Ok(None);
        self.records
            .read(repository, "", &mut |folder| {
                let path = folder.path.join(paths::ARTIFACTS_SHA256_DIR).join(sha256);
                // no link leads out of the folder, and a pointer into git LFS is not the file
                let is_file = path
                    .symlink_metadata()
                    .is_ok_and(|held| held.file_type().is_file());
                if !is_file {
                    return;
                }
                found = crate::lfs::is_pointer(&path).and_then(|pointer| {
                    if pointer {
                        return Ok(None);
                    }
                    let file = at("read", &path, File::open(&path))?;
                    let size = at("read", &path, file.metadata())?.len();
                    Ok(Some((file, size)))
                });
            })
            .map_err(|problem| store_refusal(&problem))?;
        found.map_err(|problem| store_refusal(&problem))
    }

    /// The same with another line for its runs, for tests.
    #[must_use]
    pub fn with_line(mut self, line: Line) -> Operations {
        self.line = Arc::new(line);
        self
    }

    /// The catalog of the served operations.
    pub fn served(&self) -> &Served {
        &self.served
    }

    /// The repositories the server holds.
    pub fn repositories(&self) -> Result<Vec<Repository>, atip::Error> {
        self.records
            .repositories()
            .map_err(|problem| store_refusal(&problem))
    }

    /// The refusal of every call to `repository` while the server still fetches its records; `None` else.
    pub(crate) fn awaited(&self, repository: &Repository) -> Option<atip::Error> {
        let problem = self.records.awaited(repository)?;
        Some(store_refusal(&problem))
    }

    /// Whether the call judges a brief the server holds and no code: a brief review, or a finding that names one. It may
    /// leave the commit to the default branch's tip, if the server has one.
    fn may_take_the_tip(&self, call: &Invocation<'_>) -> Result<bool, atip::Error> {
        let review = match call.operation {
            "reviews.brief" => None,
            // a resolution commit is about code, so such a finding names both
            "findings.create" if text(&call.input, "resolutionRev").is_none() => {
                match text(&call.input, "review") {
                    Some(review) => Some(review),
                    None => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let Some(tip) = self
            .code
            .tip(call.repository)
            .map_err(|problem| store_refusal(&problem))?
        else {
            return Ok(false);
        };
        let Some(review) = review else {
            return Ok(true);
        };
        let mut held = false;
        self.records
            .read(call.repository, &tip, &mut |folder| {
                held = [paths::LEDGER_DIR, ARCHIVE_DIR].iter().any(|records| {
                    holds_brief_review(&folder.path.join(records).join("kind=review"), review)
                });
            })
            .map_err(|problem| store_refusal(&problem))?;
        Ok(held)
    }

    /// The commit the call is judged at, with every commit it names in the clone.
    fn commit(&self, call: &Invocation<'_>, facts: &Operation) -> Result<String, atip::Error> {
        let from_ci = call.input.get("fromCi") == Some(&Value::Bool(true));
        let ci_sha = from_ci
            .then(|| call.caller.ci.as_ref().map(|ci| ci.sha.as_str()))
            .flatten();
        let rev = text(&call.input, "rev").or(ci_sha);
        let resolution = text(&call.input, "resolutionRev");
        let collection = call.operation.split_once('.').map(|(name, _)| name);
        if facts.writes {
            let bound = collection.is_some_and(|name| COMMIT_BOUND.contains(&name));
            if bound && facts.takes_rev && rev.is_none() && !self.may_take_the_tip(call)? {
                if self.code.is_without(call.repository) {
                    return Err(no_code(call.repository));
                }
                let refused =
                    error("COMMIT_REQUIRED", "name the commit this was made on").field("/rev");
                return Err(if call.operation == "reviews.brief" {
                    refused.hint(atip::Hint::text(finished_brief_review(&call.input)))
                } else {
                    refused
                });
            }
            if call.operation == "findings.close"
                && text(&call.input, "disposition") == Some("fixed")
                && resolution.is_none()
            {
                return Err(error("COMMIT_REQUIRED", "name the commit that fixed it")
                    .field("/resolutionRev"));
            }
        }
        let judged = call.commit.or(rev).or(resolution);
        // the gate answers `unverifiable` itself for a commit nobody has
        let gate = call.operation == "gate.check";
        let named = [
            ("rev", call.commit.or(rev)),
            ("resolutionRev", resolution),
            ("introducedRev", text(&call.input, "introducedRev")),
        ];
        for (name, sha) in named {
            let Some(sha) = sha else {
                continue;
            };
            if !is_full_sha(sha) {
                if gate {
                    continue;
                }
                return Err(invalid(name, "name the commit by its full 40-character id"));
            }
            let found = self
                .code
                .ensure(call.repository, sha)
                .map_err(|problem| store_refusal(&problem))?;
            match found {
                Found::Found => {}
                _ if gate => {}
                Found::NotThere if self.code.is_without(call.repository) => {
                    return Err(no_code(call.repository).field(format!("/{name}")));
                }
                Found::NotThere => {
                    return Err(
                        error("COMMIT_NOT_FOUND", format!("there is no commit {sha}"))
                            .field(format!("/{name}")),
                    );
                }
                Found::Unreachable(why) => {
                    log_problem("a commit cannot be looked for", &why);
                    return Err(error(
                        "UPSTREAM_UNAVAILABLE",
                        format!("the commit {sha} cannot be fetched now; nothing was recorded"),
                    )
                    .retry_after(30));
                }
            }
        }
        if let Some(sha) = judged {
            return Ok(sha.to_string());
        }
        self.code
            .tip(call.repository)
            .map_err(|problem| store_refusal(&problem))?
            .ok_or_else(|| {
                error(
                    "UPSTREAM_UNAVAILABLE",
                    "the repository's code was not fetched yet",
                )
                .retry_after(30)
            })
    }

    /// Runs one operation: the permission, the commit, the lock and the binary.
    ///
    /// # Errors
    /// A refusal or failure of the server's own, without an answer of canon's: nothing was written.
    pub fn call(&self, call: Invocation<'_>) -> Result<Answer, atip::Error> {
        self.call_noting(call, &mut None)
    }

    /// [`Operations::call`]. Of a call whose answers are kept, `kept` says whether this one was kept or canon computed it; it
    /// stays `None` for any other call, and for one that got no answer.
    ///
    /// # Errors
    /// As [`Operations::call`].
    pub(crate) fn call_noting(
        &self,
        mut call: Invocation<'_>,
        kept: &mut Option<bool>,
    ) -> Result<Answer, atip::Error> {
        let facts = self
            .served
            .operation(call.operation)
            .ok_or_else(|| error("OPERATION_NOT_FOUND", "the server has no such operation"))?;
        if let Some(name) = DROPPED_ARGUMENTS
            .into_iter()
            .find(|name| call.input.contains_key(*name))
        {
            return Err(
                error("INPUT_INVALID", format!("{name} is no argument here"))
                    .reason("UNKNOWN_ARGUMENT")
                    .field(format!("/{name}")),
            );
        }
        permit(&call, facts)?;
        check_paths(&call, facts)?;
        if let (Some(works), Acting::Agent { actor, session, .. }) = (&self.works, call.acting) {
            works.saw(actor, session);
        }
        if let Some(problem) = self.records.awaited(call.repository) {
            return Err(store_refusal(&problem));
        }
        let is_closed = self.records.is_closed(call.repository);
        if is_closed.map_err(|problem| store_refusal(&problem))? {
            return Err(error(
                "UPSTREAM_UNAVAILABLE",
                format!("{} is being moved in and is closed until all of it is there; nothing was read or written", call.repository),
            )
            .reason("MOVING_IN")
            .hint(atip::Hint::text(AGAIN))
            .retry_after(30));
        }
        if PULL_REQUEST_OPERATIONS.contains(&call.operation) {
            name_pull_request(call.repository, &mut call.input)?;
        }
        let mut place = None;
        let mut asked = None;
        let mut may_be_kept = false;
        if let Some(works) = self.works.as_ref().filter(|_| is_kept(&call)) {
            may_be_kept = true;
            let told = self.works_place(&call)?;
            if let Some(told) = &told {
                match works.kept.look(&call, told, &*self.records, Utc::now()) {
                    Some(Ok(answer)) => {
                        *kept = Some(true);
                        return Ok(self.with_notice(answer, &call));
                    }
                    Some(Err(question)) => asked = Some(question),
                    None => {}
                }
            }
            place = told;
        }
        let commit = self.commit(&call, facts)?;
        if call.operation == "gate.check"
            && call.input.get("pullRequest").is_some_and(|v| !v.is_null())
            && call.input.get("diff").is_none_or(Value::is_null)
        {
            let mut has_triggers = false;
            let _ = self.records.read(call.repository, &commit, &mut |folder| {
                has_triggers = std::fs::read_to_string(folder.path.join("canon.yaml"))
                    .ok()
                    .and_then(|text| serde_yaml::from_str::<serde_yaml::Value>(&text).ok())
                    .is_some_and(|settings| {
                        settings["workflows"]["triggers"]
                            .as_sequence()
                            .is_some_and(|triggers| !triggers.is_empty())
                    });
            });
            if has_triggers && let Err(problem) = self.code.refresh(call.repository) {
                log_problem(
                    "branch tips could not be refreshed for pull request gate check",
                    &problem,
                );
            }
        }
        if !facts.takes_key {
            call.input.remove("idempotencyKey");
        } else if let Some(key) = call.key {
            call.input
                .insert("idempotencyKey".to_string(), Value::from(key));
        }
        let dry = call.input.get("dryRun") == Some(&Value::Bool(true));
        // who holds a work is in the database: such a call is made like a read, by whoever may write
        let writes = facts.writes && !dry && !keeps_no_record(call.operation);
        let originals = self.originals(&call, &commit)?;
        let place = match place {
            Some(place) => Some(place),
            None => self.works_place(&call)?,
        };
        if call.operation == "works.close" && writes {
            self.enrich_close_actuals(&mut call, &commit, place.as_ref());
        }
        let mut ran: Option<Ran> = None;
        let mut grounds = None;
        // a read with files takes the writer's lock too: the files are placed for it alone. A call that only the database hears
        // of reads them where they were uploaded, so it holds up nobody
        let in_folder = !call.files.is_empty() && !keeps_no_record(call.operation);
        let done = if writes || in_folder {
            self.write(&call, &commit, writes, place.as_ref(), &mut ran)
        } else {
            // a run at a commit of the call's choice may judge by other items than those of that commit's state
            let is_plain = call.commit.is_none() && !call.input.contains_key("rev");
            self.records.read(call.repository, &commit, &mut |folder| {
                // no write runs now, so this is what the run finds
                let place = place.clone().map(|place| WorksPlace {
                    state: is_plain
                        .then(|| state_of(&*self.records, call.repository, folder))
                        .flatten(),
                    ..place
                });
                ran = Some(
                    check_unread(folder.path, &call.input, &call.files)
                        .and_then(|()| {
                            self.spawn(folder, &call, false, originals.as_ref(), place.as_ref())
                        })
                        .map(|said| {
                            grounds = Some((said.ground, said.moves));
                            said.run
                        }),
                );
            })
        };
        if let (Some(works), Some(place)) = (&self.works, &place) {
            if matches!(&ran, Some(Ok(run)) if run.exit == 0) {
                works.noted(&place.seen);
                if facts.writes && !dry {
                    works.kept.wrote(call.acting);
                }
            }
            // the run read its own repository, perhaps with records that are not kept or at a commit of the call's choice
            if writes || call.commit.is_some() || call.input.contains_key("rev") {
                works.moved(call.repository);
            }
        }
        let revision = done.map_err(|problem| store_refusal(&problem))?;
        let run = ran.unwrap_or_else(|| Err(error("INTERNAL", "canon did not run")))?;
        if may_be_kept {
            *kept = Some(false);
        }
        if writes
            && run.exit != 0
            && let Some(code) = incomplete_code(&run)
        {
            return Err(error(
                "WRITE_UNAVAILABLE",
                format!("canon stopped part-way ({code}); the server kept nothing of it"),
            ));
        }
        if let (true, 0, Some(written)) = (writes, run.exit, &self.written) {
            written.wrote(call.repository, call.operation, &call.input);
        }
        // a write that said nothing of works may still have moved an item a milestone counts, or a line about one
        if let (true, 0, Some(works)) = (writes, run.exit, &self.works) {
            works.kept.recorded(call.repository, &*self.records);
            if place.is_none() {
                works.wrote(call.repository);
            }
        }
        let answer = Answer {
            run,
            revision,
            commit,
        };
        if let (Some(works), Some(place), Some(asked), Some((ground, Some(moves))), 0) =
            (&self.works, &place, asked, grounds, answer.run.exit)
        {
            let last_call = |session: &_| works.last_call(session);
            let given = (&answer, ground, moves);
            works
                .kept
                .keep(asked, &call, place, &*self.records, given, last_call);
        }
        Ok(self.with_notice(answer, &call))
    }

    /// `answer` with what everybody who works in the repository has to know of its records now.
    fn with_notice(&self, mut answer: Answer, call: &Invocation<'_>) -> Answer {
        if let Some(notice) = self.records.notice(call.repository) {
            add_notice(&mut answer.run, &notice, call.output);
        }
        answer
    }

    /// Enrich `works.close` input with measured ClickHouse actuals when configured and not
    /// supplied by the caller. Always fails open so closing a work is never blocked.
    fn enrich_close_actuals(
        &self,
        call: &mut Invocation<'_>,
        commit: &str,
        place: Option<&WorksPlace>,
    ) {
        let Some(actuals) = &self.actuals else {
            return;
        };
        if call.input.contains_key("actualActiveMin")
            || call.input.contains_key("attributionMethod")
        {
            return;
        }
        let Some(work_id) = text(&call.input, "work").map(str::to_string) else {
            return;
        };
        let mut get_input = Map::new();
        get_input.insert("id".to_string(), Value::String(work_id.clone()));
        let get_call = Invocation {
            repository: call.repository,
            operation: "works.get",
            input: get_input,
            commit: Some(commit),
            caller: call.caller,
            acting: call.acting,
            key: None,
            files: Vec::new(),
            output: Output::Json,
        };
        let mut fetched: Option<Result<Run, atip::Error>> = None;
        if let Err(problem) = self.records.read(call.repository, commit, &mut |folder| {
            fetched = Some(
                self.spawn(folder, &get_call, false, None, place)
                    .map(|said| said.run),
            );
        }) {
            log_problem("actuals enrichment could not read work metadata", &problem);
            return;
        }
        let Some(Ok(run)) = fetched else {
            return;
        };
        if run.exit != 0 {
            return;
        }
        let Ok(doc) = serde_json::from_str::<Value>(&run.stdout) else {
            return;
        };
        let data = &doc["data"];
        let Some(opened_str) = data["openedAt"].as_str() else {
            return;
        };
        let Ok(opened_at) = chrono::DateTime::parse_from_rfc3339(opened_str) else {
            return;
        };
        let mut handoff_ids = vec![work_id];
        if let Some(canonical_id) = data["id"].as_str() {
            handoff_ids.push(canonical_id.to_string());
        }
        if let Some(former) = data["formerIds"].as_array() {
            for item in former {
                if let Some(s) = item.as_str() {
                    handoff_ids.push(s.to_string());
                }
            }
        }
        match actuals.measure(&handoff_ids, opened_at.to_utc(), Utc::now()) {
            Ok(Some(measured)) => {
                call.input
                    .entry("actualActiveMin".to_string())
                    .or_insert_with(|| Value::from(measured.actual_active_min));
                call.input
                    .entry("actualWaitMin".to_string())
                    .or_insert_with(|| Value::from(measured.actual_wait_min));
                call.input
                    .entry("tokensIn".to_string())
                    .or_insert_with(|| Value::from(measured.tokens_in));
                call.input
                    .entry("tokensTotal".to_string())
                    .or_insert_with(|| Value::from(measured.tokens_total));
                call.input
                    .entry("attributionMethod".to_string())
                    .or_insert_with(|| Value::from(measured.attribution_method));
            }
            Ok(None) => {}
            Err(problem) => {
                log_problem(
                    "actuals enrichment skipped after telemetry query error",
                    &problem,
                );
            }
        }
    }

    /// The call in the repository alone. `keep`: whether a successful run is committed.
    fn write(
        &self,
        call: &Invocation<'_>,
        commit: &str,
        keep: bool,
        place: Option<&WorksPlace>,
        ran: &mut Option<Ran>,
    ) -> Result<u64, StoreError> {
        let (actor, session, role) = match call.acting {
            Acting::Agent {
                actor,
                session,
                role,
                ..
            } => (actor, session, role),
            Acting::Person => (Some(call.caller.name.as_str()), None, None),
        };
        // without a key a repeat after a lost answer could not be told from a write of its own
        if keep
            && call.key.is_none()
            && matches!(call.acting, Acting::Agent { .. })
            && self.records.on_host(call.repository)
        {
            *ran = Some(Err(error(
                "INPUT_INVALID",
                "the records of this repository live on a git host: send an idempotency key with each write",
            )
            .reason("MISSING_ARGUMENT")
            .field("/idempotencyKey")));
            return Ok(0);
        }
        let receipt = call
            .key
            .filter(|_| keep)
            .map(|key| receipt_of(call, role, key))
            .transpose();
        let receipt = match receipt {
            Ok(receipt) => receipt,
            Err(refusal) => {
                *ran = Some(Err(refusal));
                return Ok(0);
            }
        };
        // the history names nobody for a work, which may be private
        let (actor, session) = match place {
            Some(_) => (None, None),
            None => (actor, session),
        };
        let writer = Writer {
            token: &call.caller.name,
            actor: actor.unwrap_or_default(),
            session: session.unwrap_or_default(),
            call: receipt.as_ref().map_or("", |(key, _)| key.as_str()),
        };
        let mut run = |folder: &Folder<'_>| {
            if let Some((key, fingerprint)) = &receipt {
                match Receipt::read(folder.path, key) {
                    Ok(None) => {}
                    Ok(Some(held)) => {
                        *ran = Some(if held.fingerprint != *fingerprint {
                            Err(error(
                                "IDEMPOTENCY_KEY_CONFLICT",
                                "this key was used for another request, or for this one answered in another form",
                            )
                            .field("/idempotencyKey"))
                        } else if let Some(run) = held.run {
                            Ok(run)
                        } else {
                            let place = place.map(|place| WorksPlace {
                                repeat: true,
                                ..place.clone()
                            });
                            self.spawn(folder, call, false, None, place.as_ref())
                                .map(|said| said.run)
                        });
                        return false;
                    }
                    Err(refusal) => {
                        *ran = Some(Err(refusal));
                        return false;
                    }
                }
            }
            let mut answered = check_unread(folder.path, &call.input, &call.files)
                .and_then(|()| self.spawn(folder, call, keep, None, place))
                .map(|said| said.run);
            if let Ok(run) = &mut answered
                && run.exit == 0
                && left_to_the_tip(call)
            {
                name_the_tip(run, folder.commit, call.output);
            }
            let mut commit = keep && answered.as_ref().is_ok_and(|run| run.exit == 0);
            if let (true, Some((key, fingerprint)), Ok(run)) = (commit, &receipt, &answered) {
                let held = Receipt {
                    fingerprint: fingerprint.clone(),
                    run: place.is_none().then(|| run.clone()),
                };
                if let Err(problem) = held.write(folder.path, key) {
                    log_problem("a receipt cannot be written", &problem);
                    answered = Err(error("INTERNAL", "the write cannot be kept"));
                    commit = false;
                }
            }
            *ran = Some(answered);
            commit
        };
        let (repository, operation, files) = (call.repository, call.operation, &call.files);
        if keep {
            self.records
                .write(repository, commit, &writer, operation, files, &mut run)
        } else {
            self.records.try_out(
                repository,
                commit,
                &writer,
                operation,
                files,
                &mut |folder| {
                    run(folder);
                },
            )
        }
    }

    /// Runs `canon <operation words> <options> --repo . --input -` in the folder, when its turn comes. The time of the run
    /// counts from its start. `writes`: the call takes the lock to commit what it writes. `originals`: the file with the
    /// originals of moved evidence, for a query that shows them; the wait for them counts as waiting for the turn. `works`: what
    /// a call about works is told.
    fn spawn(
        &self,
        folder: &Folder<'_>,
        call: &Invocation<'_>,
        writes: bool,
        originals: Option<&Fetched>,
        works: Option<&WorksPlace>,
    ) -> Result<Said, atip::Error> {
        let broken = |what: &str, problem: &dyn fmt::Display| {
            log_problem(what, problem);
            error("INTERNAL", "canon could not run; nothing was written")
        };
        // canon takes a control argument as an option alone and refuses it in a document
        let mut controls = Map::new();
        let mut document = BTreeMap::new();
        for (name, value) in &call.input {
            if atip::step::is_control(name) {
                controls.insert(name.clone(), value.clone());
            } else {
                document.insert(name.as_str(), value);
            }
        }
        // canon's own limit is for a checkout; here what a client may send is what counts
        let largest = Value::from(self.file_max_mib);
        let takes_files = self
            .served
            .operation(call.operation)
            .is_some_and(|facts| facts.takes_files);
        if takes_files && given(&call.input, FILE_LIMIT).is_none() {
            document.insert(FILE_LIMIT, &largest);
        }
        // the words and the options, each value in one `--name=value`, without the `--json` that ends them
        let mut words = atip::Step::new(call.operation, controls).to_argv();
        words.pop();
        let mut command = canon_command(&self.canon, &self.environment);
        command
            .args(words)
            .args(["--repo", ".", "--input", "-"])
            .current_dir(folder.path)
            .env("CANON_CODE_COMMIT", folder.commit)
            .env("CANON_RECORDS_REF", folder.history)
            .env("CANON_SERVED", "1")
            .stdin(Stdio::piped());
        if let Some(ci) = &call.caller.ci {
            command
                .env("GITHUB_ACTIONS", "true")
                .env("GITHUB_RUN_ID", &ci.run_id)
                .env("GITHUB_RUN_ATTEMPT", &ci.run_attempt)
                .env("GITHUB_SERVER_URL", &ci.server_url)
                .env("GITHUB_REPOSITORY", &ci.repository)
                .env("GITHUB_SHA", &ci.sha);
            if let Some(workflow) = &ci.workflow {
                command.env("GITHUB_WORKFLOW", workflow);
            }
            if let Some(event_name) = &ci.event_name {
                command.env("GITHUB_EVENT_NAME", event_name);
            }
        }
        if let Some(originals) = originals {
            command.env("CANON_MOVED_EVIDENCE", originals.path());
        }
        if let Some(works) = works {
            let told = serde_json::to_string(works)
                .map_err(|problem| broken("the works do not serialize", &problem))?;
            command.env(WORKS_ENV, told);
        }
        if call.output == Output::Json {
            command.arg("--json");
        }
        if let Acting::Agent {
            actor,
            session,
            session_origin,
            role,
        } = call.acting
        {
            for (name, value) in [
                ("CANON_ACTOR", actor),
                ("CANON_SESSION", session),
                (SESSION_ORIGIN_ENV, session_origin),
                ("CANON_ROLE", role),
                ("CANON_TOKEN_NAME", Some(call.caller.name.as_str())),
            ] {
                if let Some(value) = value {
                    command.env(name, value);
                }
            }
        }
        if !call.files.is_empty() {
            let apart = keeps_no_record(call.operation);
            let sent: BTreeMap<&str, PathBuf> = call
                .files
                .iter()
                .map(|file| {
                    let lies = if apart {
                        std::path::absolute(&file.source)?
                    } else {
                        PathBuf::from(&file.path)
                    };
                    Ok((file.path.as_str(), lies))
                })
                .collect::<std::io::Result<_>>()
                .map_err(|problem| broken("a file of the call has no path", &problem))?;
            command.env("CANON_REQUEST_FILES", serde_json::json!(sent).to_string());
        }
        let since = originals.map_or_else(Instant::now, Fetched::asked);
        let _place = self
            .line
            .enter(records_held(folder.path), since)
            .map_err(|waited| {
                let message = format!(
                    "the server is busy: this call waited {} seconds for its turn and was not run",
                    waited.as_secs()
                );
                error("UPSTREAM_UNAVAILABLE", message)
                    .hint(atip::Hint::text("run the same command again"))
                    .retry_after(5)
            })?;
        // written out only now: a call that waits holds its document once
        let document = serde_json::to_vec(&document)
            .map_err(|problem| broken("the input does not serialize", &problem))?;
        let deadline = Instant::now() + self.timeout;
        let mut child = command
            .spawn()
            .map_err(|problem| broken("canon does not start", &problem))?;
        if let Some(mut pipe) = child.stdin.take() {
            // a child that ends without reading its input says why on its output
            std::thread::spawn(move || {
                let _ = pipe.write_all(&document);
            });
        }
        let ended = finish(&mut child, deadline);
        let mut stderr = String::new();
        if let Ok(Some((_, said, _))) = &ended {
            stderr = String::from_utf8_lossy(said).into_owned();
        }
        // taken in before anything can fail, and before a write is committed: a run that was stopped may have changed anything
        let note = works.and_then(|_| WorksNote::take(&mut stderr));
        let moves = match (works, &self.works) {
            (Some(_), Some(held)) => Some(held.kept.changed(call.repository, note.as_ref())),
            _ => None,
        };
        let (stdout, _, status) = ended
            .map_err(|problem| broken("canon's output cannot be read", &problem))?
            .ok_or_else(|| {
                error(
                    "CANON_TIMEOUT",
                    "canon did not answer in time and was stopped; nothing was written",
                )
            })?;
        let exit = status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .filter(|code| *code <= atip::EXIT_REFUSED)
            .ok_or_else(|| broken("canon broke", &status))?;
        // a write says what it did; a read in text prints what it found, which may be nothing (an empty list, file or text)
        if writes && exit == 0 && stdout.is_empty() && stderr.is_empty() {
            log_problem("canon printed nothing", &status);
            return Err(error(
                "INTERNAL",
                "canon printed nothing; nothing was written",
            ));
        }
        if call.output == Output::Json {
            let answered = serde_json::from_slice::<Value>(&stdout)
                .ok()
                .and_then(|envelope| envelope["ok"].as_bool());
            if answered != Some(exit == 0) {
                return Err(broken("canon printed no answer", &status));
            }
        }
        let printed = |text: String| {
            let text = without_folder(text, folder.path);
            match works {
                Some(works) => without_places(text, works),
                None => text,
            }
        };
        Ok(Said {
            run: Run {
                exit,
                stdout: printed(String::from_utf8_lossy(&stdout).into_owned()),
                stderr: printed(stderr),
            },
            ground: note.and_then(|note| note.answer),
            moves,
        })
    }
}
