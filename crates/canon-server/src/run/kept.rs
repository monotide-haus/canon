//! The answers of `works get` the server gives again without a run of canon (`docs/design/040-server.md`, "Answers that are kept").
//!
//! canon says what each answer stands on ([`AnswerGround`]) and what each run changed ([`WorksNote`]), so an answer goes when
//! something of its own moved and stays when anything else did:
//!
//! - the records of its repository, which are compared by the names of the files that differ since they were last looked at
//!   ([`Records::differs`]), and the commit of its code;
//! - the works, items and roadmaps it names, in whatever repository. A run that ended without saying what it changed counts as
//!   one that changed everything;
//! - the last call of the holder it shows is filled in at the place canon named, since the server is who tells canon of it.
//!
//! An answer goes to a caller with the same rights, role and input alone. A session that may have something to be told, because
//! it holds a work or did, gets its first answer after each such event from canon. Nothing is written to a disk or a log.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use canon_model::layout::work_folder;
use canon_model::server::Run;
use canon_model::works_place::{shown_time, AnswerGround, NamedSession, WorksNote, WorksPlace};
use chrono::{DateTime, Utc};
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
    /// What the works are about that a run named.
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

    fn forget(&mut self) {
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
                // no run of this server wrote them, so nobody said what they are about or whom they concern
                None => held.forget(),
            }
            return Some(held);
        }
    }

    /// The answer to `call` that is kept, else what [`Kept::keep`] needs for the one canon gives; `None` when nothing can be
    /// said of the repository.
    pub(crate) fn look(
        &self,
        call: &Invocation<'_>,
        place: &WorksPlace,
        records: &dyn Records,
    ) -> Option<Result<Answer, Asked>> {
        let key = key_of(call, place)?;
        // what is wrong with it the run says
        let ends = records.ends(call.repository).ok()?;
        let session = session_of(call.acting);
        let mut held = self.at(call.repository, &ends, records)?;
        let asked = Asked {
            key,
            moves: held.moves,
            session,
            ends,
        };
        if held.must_hear(call.repository, asked.session.as_ref()) {
            return Some(Err(asked));
        }
        held.uses += 1;
        let used = held.uses;
        let now = Utc::now().timestamp();
        let given = held.answers.get_mut(&key).filter(|given| {
            let ground = &given.ground;
            (!ground.branches || given.branches == asked.ends.branches)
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
            held.told.insert((here.clone(), session));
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
        held.learn(&folder, &ground.items);
        let bytes = answer.run.stdout.len() + answer.run.stderr.len() + BESIDE;
        if bytes > self.most / 8 {
            return;
        }
        held.uses += 1;
        let given = Given {
            here: here.clone(),
            answer: answer.clone(),
            folder,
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
            held.moves += 1;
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
        if let Some(holding) = &note.holding {
            held.holding
                .get_or_insert_default()
                .extend(holding.iter().cloned());
        }
        Moves {
            before,
            after: held.moves,
        }
    }

    /// Records were written in `here`. What they end is dropped now: at the next look it would also drop what was computed from
    /// them since.
    pub(crate) fn recorded(&self, here: &Repository, records: &dyn Records) {
        if let Ok(ends) = records.ends(here) {
            drop(self.at(here, &ends, records));
        }
    }

    /// A call of `acting` wrote about works: it may hold one now, and have something to be told of it.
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
    use super::*;

    fn given(n: usize, bytes: usize) -> (Key, Given) {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&n.to_be_bytes());
        let answer = Answer {
            run: Run {
                exit: 0,
                stdout: String::new(),
                stderr: String::new(),
            },
            revision: 1,
            commit: String::new(),
        };
        let given = Given {
            here: Repository::parse("acme/widget").unwrap(),
            answer,
            ground: AnswerGround::default(),
            folder: Folder::default(),
            branches: String::new(),
            unready: BTreeMap::new(),
            bytes,
            used: u64::try_from(n).unwrap(),
        };
        (key, given)
    }

    #[test]
    fn server_reads_07_what_was_not_used_for_longest_goes_first_and_the_bound_holds() {
        let mut held = Held::default();
        for n in 0..10 {
            let (key, given) = given(n, 30);
            held.bytes += given.bytes;
            held.answers.insert(key, given);
            // the first one is read again and again
            held.answers.get_mut(&[0; 32]).unwrap().used = 100;
            held.make_room(100);
            assert!(held.bytes <= 100);
        }
        let mut left: Vec<u64> = held.answers.values().map(|given| given.used).collect();
        left.sort_unstable();
        assert_eq!((left, held.bytes), (vec![8, 9, 100], 90));
    }
}
