//! The answers of `works get` the server gives again without a run of canon (`docs/design/040-server.md`, "Answers that are kept").
//!
//! canon says what each answer stands on ([`AnswerGround`]) and what each run changed ([`WorksNote`]), so an answer goes when
//! something of its own moved and stays when anything else did:
//!
//! - the records of its repository, which are compared by the names of the files that differ since they were last looked at
//!   ([`Records::differs`]), and the commit of its code;
//! - the works, items and roadmaps it names, in whatever repository. A run that ended without saying what it changed counts as
//!   one that changed everything, and so do records that no run of this server wrote ([`Ends::others`]);
//! - the last call of the holder it shows is filled in at the place canon named, since the server is who tells canon of it;
//! - the day in UTC it was asked on: the times by which canon judges what is done end with a day. Where a policy goes by a finer
//!   one, canon says no ground, and the answer is not kept.
//!
//! An answer goes to a caller with the same rights, role and input alone. A session that may have something to be told, because
//! it holds a work or did, gets its first answer after each such event from canon. Nothing is written to a disk or a log.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use canon_model::layout::work_folder;
use canon_model::server::Run;
use canon_model::works_place::{shown_time, AnswerGround, NamedSession, WorksNote, WorksPlace};
use chrono::{DateTime, NaiveDate, Utc};
use ring::digest::{digest, SHA256};

use super::{Acting, Answer, Ends, Invocation, Output, Records, Repository};

/// The one operation whose answers are kept.
const KEPT: &str = "works.get";
/// How many bytes the answers may have together.
const MOST_BYTES: usize = 64 * 1024 * 1024;
/// What an answer takes beside its texts, more or less.
const BESIDE: usize = 1024;
/// How many names of sessions and works are remembered. Of more, all are forgotten, and canon answers until they are known.
const MOST_NAMES: usize = 50_000;

/// The caller's rights and role, the input and the form of the answer.
type Key = [u8; 32];
/// The folder of a work below the records of its repository.
type Folder = (String, String);

pub(crate) struct Kept {
    held: Mutex<Held>,
    most: usize,
}

impl std::fmt::Debug for Kept {
    // never what is kept: it may tell of a private work
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kept")
            .field("most", &self.most)
            .finish_non_exhaustive()
    }
}

impl Default for Kept {
    fn default() -> Kept {
        Kept {
            held: Mutex::default(),
            most: MOST_BYTES,
        }
    }
}

struct Given {
    here: Repository,
    answer: Answer,
    ground: AnswerGround,
    folder: Folder,
    /// The day it was asked on, in UTC.
    day: NaiveDate,
    /// Where the branches of the code were.
    branches: String,
    /// Why repositories it asked were not read.
    unready: BTreeMap<String, String>,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Held {
    answers: HashMap<Key, Given>,
    bytes: usize,
    uses: u64,
    /// How often something changed that no ref of a repository shows.
    moves: u64,
    /// Where the records and the code of a repository were when its answers were last looked through.
    ends: HashMap<Repository, Ends>,
    /// What the works are about that a write of this server named.
    items: HashMap<Folder, BTreeSet<String>>,
    /// The sessions that hold or held a work; `None` until canon has said who does.
    holding: Option<HashSet<NamedSession>>,
    /// Those of them that canon has told everything, each in the repository it asked there.
    told: HashSet<(Repository, NamedSession)>,
}

impl Held {
    fn drop_where(&mut self, is_over: impl Fn(&Given) -> bool) {
        let bytes = &mut self.bytes;
        self.answers.retain(|_, given| {
            let stays = !is_over(given);
            if !stays {
                *bytes -= given.bytes;
            }
            stays
        });
    }

    /// Anything may have changed, and anybody may hold a work now.
    fn forget(&mut self) {
        self.moves += 1;
        self.holding = None;
        self.answers.clear();
        self.bytes = 0;
        self.items.clear();
        self.told.clear();
    }

    /// The works in `folders` changed, each with what it is about; `None`: only its draft or its holder did.
    fn touched(&mut self, folders: &HashMap<Folder, Option<BTreeSet<String>>>) {
        let recorded = folders.values().any(Option::is_some);
        let items: HashSet<&String> = folders.values().flatten().flatten().collect();
        self.drop_where(|given| {
            folders.contains_key(&given.folder)
                || (recorded && given.ground.all_works)
                || given.ground.items.iter().any(|item| items.contains(item))
        });
    }

    fn learn(&mut self, folder: &Folder, items: &BTreeSet<String>) {
        if self.items.len() >= MOST_NAMES {
            self.items.clear();
        }
        let known = self.items.entry(folder.clone()).or_default();
        known.extend(items.iter().cloned());
    }

    fn must_hear(&self, here: &Repository, session: Option<&NamedSession>) -> bool {
        session.is_some_and(|session| {
            self.holding
                .as_ref()
                .is_none_or(|holding| holding.contains(session))
                && !self.told.contains(&(here.clone(), session.clone()))
        })
    }

    fn holds(&mut self, session: NamedSession) {
        if let Some(holding) = &mut self.holding {
            holding.insert(session);
            if holding.len() > MOST_NAMES {
                self.holding = None;
                self.told.clear();
            }
        }
    }

    fn heard(&mut self, here: &Repository, session: NamedSession) {
        if self.told.len() >= MOST_NAMES {
            self.told.clear();
        }
        self.told.insert((here.clone(), session));
    }

    fn make_room(&mut self, most: usize) {
        while self.bytes > most {
            let oldest = self.answers.iter().min_by_key(|(_, given)| given.used);
            let Some(oldest) = oldest.map(|(key, _)| *key) else {
                return;
            };
            if let Some(gone) = self.answers.remove(&oldest) {
                self.bytes -= gone.bytes;
            }
        }
    }
}

/// How often something had changed before what a run said of itself was taken in, and after.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moves {
    before: u64,
    after: u64,
}

/// A question canon has to answer, and what was there before.
pub(crate) struct Asked {
    key: Key,
    ends: Ends,
    moves: u64,
    day: NaiveDate,
    session: Option<NamedSession>,
}

/// The session of a call, when it names one and its actor.
fn session_of(acting: Acting<'_>) -> Option<NamedSession> {
    let Acting::Agent { actor, session, .. } = acting else {
        return None;
    };
    let given = |text: Option<&str>| {
        text.map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    Some(NamedSession {
        actor: given(actor)?,
        session: given(session)?,
    })
}

fn key_of(call: &Invocation<'_>, place: &WorksPlace) -> Option<Key> {
    let role = match call.acting {
        Acting::Agent { role, .. } => role,
        Acting::Person => None,
    };
    let rights: Vec<_> = place
        .repositories
        .iter()
        .map(|held| (&held.name, held.readable, held.writable, held.without_code))
        .collect();
    let input: BTreeMap<_, _> = call.input.iter().collect();
    let is_text = call.output == Output::Text;
    let asked = serde_json::to_vec(&(&place.here, input, is_text, role, rights)).ok()?;
    digest(&SHA256, &asked).as_ref().try_into().ok()
}

/// Why repositories that `ground` asked were not read, as `place` says.
fn unready(ground: &AnswerGround, place: &WorksPlace) -> BTreeMap<String, String> {
    let asked = place
        .repositories
        .iter()
        .filter(|held| ground.all_works || ground.roadmaps.contains(&held.name));
    asked
        .filter_map(|held| Some((held.name.clone(), held.not_ready.clone()?)))
        .collect()
}

/// Whether answers to `call` are kept.
pub(crate) fn is_kept(call: &Invocation<'_>) -> bool {
    call.operation == KEPT
        && call.commit.is_none()
        && call.files.is_empty()
        && !call.input.contains_key("rev")
}

impl Kept {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is held once the answers of `here` were looked through for `ends`.
    fn at(
        &self,
        here: &Repository,
        ends: &Ends,
        records: &dyn Records,
    ) -> Option<MutexGuard<'_, Held>> {
        loop {
            let from = {
                let mut held = self.held();
                match held.ends.get(here) {
                    Some(from) if from.others != ends.others => {
                        // nobody said what these records are about or whom they concern
                        held.forget();
                        held.ends.insert(here.clone(), ends.clone());
                        return Some(held);
                    }
                    Some(from) if from.records == ends.records && from.code == ends.code => {
                        return Some(held)
                    }
                    Some(from) => from.clone(),
                    None => {
                        held.ends.insert(here.clone(), ends.clone());
                        return Some(held);
                    }
                }
            };
            // git runs without the lock, and another call may have been here meanwhile
            let differs = records.differs(here, &from.records, &ends.records).ok()?;
            let mut held = self.held();
            if held.ends.get(here) != Some(&from) {
                continue;
            }
            held.ends.insert(here.clone(), ends.clone());
            if differs.grounds || from.code != ends.code {
                // an item may mean something else now
                held.told.clear();
                held.drop_where(|given| given.here == *here);
            }
            if differs.evidence {
                held.drop_where(|given| given.here == *here && given.ground.all_works);
            }
            let folders: Option<HashMap<_, _>> = differs
                .works
                .into_iter()
                .map(|folder| {
                    let folder = (here.to_string(), folder);
                    let items = held.items.get(&folder)?.clone();
                    Some((folder, Some(items)))
                })
                .collect();
            match folders {
                Some(folders) if folders.is_empty() => {}
                Some(folders) => held.touched(&folders),
                // the names were too many to remember
                None => held.forget(),
            }
            if from.records != ends.records {
                let stay = held.answers.values_mut();
                for given in stay.filter(|given| given.here == *here) {
                    given.answer.revision = differs.revision;
                }
            }
            return Some(held);
        }
    }

    /// The answer to `call` that is kept, else what [`Kept::keep`] needs for the one canon gives; `None` when nothing can be
    /// said of the repository. It is asked at `now`.
    pub(crate) fn look(
        &self,
        call: &Invocation<'_>,
        place: &WorksPlace,
        records: &dyn Records,
        now: DateTime<Utc>,
    ) -> Option<Result<Answer, Asked>> {
        let key = key_of(call, place)?;
        // what is wrong with it the run says
        let ends = records.ends(call.repository).ok()?;
        let session = session_of(call.acting);
        let mut held = self.at(call.repository, &ends, records)?;
        let asked = Asked {
            key,
            moves: held.moves,
            day: now.date_naive(),
            session,
            ends,
        };
        if held.must_hear(call.repository, asked.session.as_ref()) {
            return Some(Err(asked));
        }
        held.uses += 1;
        let used = held.uses;
        let now = now.timestamp();
        let given = held.answers.get_mut(&key).filter(|given| {
            let ground = &given.ground;
            given.day == asked.day
                && (!ground.branches || given.branches == asked.ends.branches)
                && given.unready == unready(ground, place)
                && ground
                    .holder
                    .as_ref()
                    .is_none_or(|holder| holder.is_silent(now) == holder.silent)
        });
        Some(match given {
            Some(given) => {
                given.used = used;
                Ok(given.filled())
            }
            None => Err(asked),
        })
    }

    /// Keeps `answer`, which canon gave to `asked` and which stands on `ground`, unless something moved meanwhile. `moves` is
    /// what [`Kept::changed`] gave for that run, and `last_call` says when a session last called.
    pub(crate) fn keep(
        &self,
        asked: Asked,
        call: &Invocation<'_>,
        place: &WorksPlace,
        records: &dyn Records,
        (answer, ground, moves): (&Answer, Option<AnswerGround>, Moves),
        last_call: impl Fn(&NamedSession) -> Option<DateTime<Utc>>,
    ) {
        let here = call.repository;
        if moves.before != asked.moves || records.ends(here).ok().as_ref() != Some(&asked.ends) {
            return;
        }
        let mut held = self.held();
        let is_there =
            |ends: &Ends| ends.records == asked.ends.records && ends.code == asked.ends.code;
        if held.moves != moves.after || !held.ends.get(here).is_some_and(is_there) {
            return;
        }
        if let Some(session) = asked.session {
            held.heard(here, session);
        }
        let Some(mut ground) = ground else {
            return;
        };
        if let Some(holder) = &mut ground.holder {
            let is_shown = |(from, to): (usize, usize)| {
                let seen = DateTime::from_timestamp(holder.seen, 0).map(shown_time);
                seen.as_deref() == answer.run.stdout.get(from..to)
            };
            // the server's own changes to the text may have moved it
            if call.output == Output::Json && !holder.place.is_some_and(is_shown) {
                return;
            }
            let last = last_call(&holder.session).map(|at| at.timestamp());
            holder.seen = holder.seen.max(last.unwrap_or(holder.seen));
        }
        let folder = (ground.repository.clone(), work_folder(&ground.id));
        let bytes = answer.run.stdout.len() + answer.run.stderr.len() + BESIDE;
        if bytes > self.most / 8 {
            return;
        }
        held.uses += 1;
        let given = Given {
            here: here.clone(),
            answer: answer.clone(),
            folder,
            day: asked.day,
            unready: unready(&ground, place),
            branches: asked.ends.branches,
            ground,
            bytes,
            used: held.uses,
        };
        held.bytes += bytes;
        if let Some(before) = held.answers.insert(asked.key, given) {
            held.bytes -= before.bytes;
        }
        held.make_room(self.most);
    }

    /// Takes in what a run in `here` said it changed; `None` when it was cut off before it said so.
    pub(crate) fn changed(&self, here: &Repository, note: Option<&WorksNote>) -> Moves {
        let mut held = self.held();
        let before = held.moves;
        let Some(note) = note.filter(|note| !note.everything) else {
            held.forget();
            return Moves {
                before,
                after: held.moves,
            };
        };
        let folders: HashMap<Folder, Option<BTreeSet<String>>> = note
            .works
            .iter()
            .map(|work| {
                let folder = (work.repository.clone(), work_folder(&work.id));
                (folder, work.items.clone())
            })
            .collect();
        if !folders.is_empty() {
            held.moves += 1;
            for (folder, items) in &folders {
                if let Some(items) = items {
                    held.learn(folder, items);
                }
            }
            held.touched(&folders);
        }
        if note.roadmap {
            held.moves += 1;
            let here = here.to_string();
            held.drop_where(|given| given.ground.roadmaps.contains(&here));
        }
        if note.anybody {
            held.moves += 1;
            held.told.clear();
        }
        if !note.waiting.is_empty() {
            held.moves += 1;
            let waiting: HashSet<&NamedSession> = note.waiting.iter().collect();
            held.told.retain(|(_, session)| !waiting.contains(session));
            for session in &note.waiting {
                held.holds(session.clone());
            }
        }
        Moves {
            before,
            after: held.moves,
        }
    }

    /// How often something had changed until now, for [`Kept::learned`].
    pub(crate) fn moves(&self) -> u64 {
        self.held().moves
    }

    /// `holding` are all who hold a work or have something to be told, as a run says that began when there had been `since` moves
    /// and that changed what `moves` says. Where nobody was known, a list that may be older than a move is not taken.
    pub(crate) fn learned(&self, since: u64, moves: Moves, holding: &[NamedSession]) {
        let mut held = self.held();
        if held.holding.is_none() && (moves.before != since || held.moves != moves.after) {
            return;
        }
        held.holding.get_or_insert_default();
        for session in holding {
            held.holds(session.clone());
        }
    }

    /// Whether it is known who holds a work.
    pub(crate) fn knows_the_holders(&self) -> bool {
        self.held().holding.is_some()
    }

    /// Records were written in `here`. What they end is dropped now: at the next look it would also drop what was computed from
    /// them since.
    pub(crate) fn recorded(&self, here: &Repository, records: &dyn Records) {
        if let Ok(ends) = records.ends(here) {
            drop(self.at(here, &ends, records));
        }
    }

    /// A call of `acting` changed something of works: it may hold one now, and have something to be told of it.
    pub(crate) fn wrote(&self, acting: Acting<'_>) {
        if let Some(session) = session_of(acting) {
            let mut held = self.held();
            held.told.retain(|(_, told)| *told != session);
            held.holds(session);
        }
    }

    /// The session `session` called at `at`: the answers that show it as a holder say so from now on.
    pub(crate) fn called(&self, session: &NamedSession, at: DateTime<Utc>) {
        for given in self.held().answers.values_mut() {
            if let Some(holder) = &mut given.ground.holder {
                if holder.session == *session {
                    holder.seen = holder.seen.max(at.timestamp());
                }
            }
        }
    }
}

impl Given {
    /// The answer with the last call of its holder in its place.
    fn filled(&self) -> Answer {
        let Answer {
            run,
            revision,
            commit,
        } = &self.answer;
        let shown = self.ground.holder.as_ref().and_then(|holder| {
            let (from, to) = holder.place?;
            let seen = shown_time(DateTime::from_timestamp(holder.seen, 0)?);
            let (before, after) = (run.stdout.get(..from)?, run.stdout.get(to..)?);
            Some([before, &seen, after].concat())
        });
        Answer {
            run: Run {
                exit: run.exit,
                stdout: shown.unwrap_or_else(|| run.stdout.clone()),
                stderr: run.stderr.clone(),
            },
            revision: *revision,
            commit: commit.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Caller, Folder as Place, Kind, Placed, Repositories, StoreError, Writer};
    use super::*;

    /// Records in which nothing moves.
    struct Still;

    impl Records for Still {
        fn repositories(&self) -> Result<Vec<Repository>, StoreError> {
            Ok(vec![here()])
        }

        fn read(
            &self,
            _: &Repository,
            _: &str,
            _: &mut dyn FnMut(&Place<'_>),
        ) -> Result<u64, StoreError> {
            Ok(1)
        }

        fn write(
            &self,
            _: &Repository,
            _: &str,
            _: &Writer<'_>,
            _: &str,
            _: &[Placed],
            _: &mut dyn FnMut(&Place<'_>) -> bool,
        ) -> Result<u64, StoreError> {
            Ok(1)
        }

        fn ends(&self, _: &Repository) -> Result<Ends, StoreError> {
            Ok(Ends::default())
        }
    }

    fn here() -> Repository {
        Repository::parse("acme/widget").unwrap()
    }

    fn place() -> WorksPlace {
        serde_json::from_str(r#"{"db":"","here":"acme/widget","repositories":[]}"#).unwrap()
    }

    fn answer() -> Answer {
        Answer {
            run: Run {
                exit: 0,
                stdout: String::new(),
                stderr: String::new(),
            },
            revision: 1,
            commit: String::new(),
        }
    }

    /// `ask` with a `works get` of the session `session`.
    fn asking<T>(session: &str, ask: impl FnOnce(&Invocation<'_>) -> T) -> T {
        let caller = Caller {
            kind: Kind::Agent,
            name: "host-a".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: false,
            ci: None,
        };
        ask(&Invocation {
            repository: &here(),
            operation: KEPT,
            input: serde_json::Map::new(),
            commit: None,
            caller: &caller,
            acting: Acting::Agent {
                actor: Some("dee"),
                session: Some(session),
                session_origin: None,
                role: None,
            },
            key: None,
            files: Vec::new(),
            output: Output::Text,
        })
    }

    /// Whether canon had to answer the session `session` at `now`; its answer is then kept when it has a `ground`.
    fn runs(kept: &Kept, session: &str, now: &str, ground: Option<AnswerGround>) -> bool {
        asking(session, |call| {
            let looked = kept.look(call, &place(), &Still, now.parse().unwrap());
            let Err(asked) = looked.unwrap() else {
                return false;
            };
            let moves = kept.changed(&here(), Some(&WorksNote::default()));
            let given = (&answer(), ground, moves);
            kept.keep(asked, call, &place(), &Still, given, |_| None);
            true
        })
    }

    const NOON: &str = "2026-12-29T12:00:00Z";

    #[test]
    fn server_reads_07_the_names_that_are_remembered_have_a_bound_too() {
        let kept = Kept::default();
        let named = |n: usize| NamedSession {
            actor: "dee".to_string(),
            session: n.to_string(),
        };
        // nobody has said yet who holds a work, so each session is asked for once
        for n in 0..=MOST_NAMES {
            assert!(runs(&kept, &n.to_string(), NOON, None));
        }
        assert!(kept.held().told.len() <= MOST_NAMES);
        let since = kept.moves();
        let moves = kept.changed(&here(), Some(&WorksNote::default()));
        let all: Vec<_> = (0..=MOST_NAMES).map(named).collect();
        kept.learned(since, moves, &all);
        let held = kept.held();
        let remembered = held.holding.as_ref().map_or(0, HashSet::len);
        assert!(remembered <= MOST_NAMES);
        assert!(held.must_hear(&here(), Some(&named(0))));
    }

    #[test]
    fn server_reads_08_who_holds_a_work_is_asked_again_after_everything_was_forgotten() {
        let kept = Kept::default();
        let named = |session: &str| NamedSession {
            actor: "dee".to_string(),
            session: session.to_string(),
        };
        let hears = |session: &str| kept.held().must_hear(&here(), Some(&named(session)));
        // the first reading of a repository changes everything and says who holds a work
        let since = kept.moves();
        let everything = WorksNote {
            everything: true,
            ..WorksNote::default()
        };
        let moves = kept.changed(&here(), Some(&everything));
        kept.learned(since, moves, &[named("holder")]);
        assert!(hears("holder") && !hears("another"));

        // a run that was cut off may have given anybody a work, and a list from before it does not say to whom
        let since = kept.moves();
        kept.changed(&here(), None);
        assert!(hears("another"));
        let moves = kept.changed(&here(), Some(&WorksNote::default()));
        kept.learned(since, moves, &[named("holder")]);
        assert!(hears("another") && !kept.knows_the_holders());
        kept.learned(kept.moves(), moves, &[named("holder")]);
        assert!(!hears("another"));
    }

    #[test]
    fn server_reads_09_an_answer_ends_with_the_day_in_utc() {
        let kept = Kept::default();
        let ground = || Some(AnswerGround::default());
        assert!(runs(&kept, "a", "2026-12-29T23:59:50Z", ground()));
        assert!(!runs(&kept, "a", "2026-12-29T23:59:59Z", ground()));
        assert!(runs(&kept, "a", "2026-12-30T00:00:00Z", ground()));
        assert!(!runs(&kept, "a", "2026-12-30T00:00:01Z", ground()));
    }

    fn asking_work<T>(work: &str, ask: impl FnOnce(&Invocation<'_>) -> T) -> T {
        let mut input = serde_json::Map::new();
        input.insert("id".to_string(), serde_json::json!(work));
        let caller = Caller {
            kind: Kind::Agent,
            name: "host-a".to_string(),
            repositories: Repositories::All,
            may_approve: false,
            may_write: false,
            ci: None,
        };
        ask(&Invocation {
            repository: &here(),
            operation: KEPT,
            input,
            commit: None,
            caller: &caller,
            acting: Acting::Agent {
                actor: Some("dee"),
                session: Some("reader"),
                session_origin: None,
                role: None,
            },
            key: None,
            files: Vec::new(),
            output: Output::Text,
        })
    }

    fn runs_work(kept: &Kept, work: &str) -> bool {
        asking_work(work, |call| {
            let looked = kept.look(call, &place(), &Still, NOON.parse().unwrap());
            let Err(asked) = looked.unwrap() else {
                return false;
            };
            let moves = kept.changed(&here(), Some(&WorksNote::default()));
            let given = (&answer(), Some(AnswerGround::default()), moves);
            kept.keep(asked, call, &place(), &Still, given, |_| None);
            true
        })
    }

    #[test]
    fn server_reads_07_what_was_not_used_for_longest_goes_first_and_the_bound_holds() {
        let kept = Kept {
            held: Mutex::default(),
            most: BESIDE * 8,
        };
        for n in 0..12 {
            let work = format!("w-{n}");
            assert!(runs_work(&kept, &work), "{work} is computed on first read");
            // the first one is read again and again through `Kept::look`
            assert!(!runs_work(&kept, "w-0"), "w-0 stays hot after {work}");
            assert!(kept.held().bytes <= kept.most);
        }
        assert_eq!(kept.held().bytes, BESIDE * 8);
        // the hot work and the seven newest stay kept without recomputing
        for n in [0, 5, 6, 7, 8, 9, 10, 11] {
            let work = format!("w-{n}");
            assert!(!runs_work(&kept, &work), "{work} should still be kept");
        }
        // an answer that was dropped is computed again, then kept while the bound holds
        assert!(
            runs_work(&kept, "w-1"),
            "dropped w-1 must be computed again"
        );
        assert!(!runs_work(&kept, "w-1"), "recomputed w-1 is kept again");
        assert!(kept.held().bytes <= kept.most);
    }
}
