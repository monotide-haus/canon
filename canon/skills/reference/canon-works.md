# canon-works

Find out whether something exists or somebody has it before you start; open, hold, hand over and close a work.

A work is somebody doing something about an item: a section of the design, a scenario, or a standing subject of the repository.

## A small fix: one line to open, one to close

```bash
canon works open "design#login" --actor ada
canon works close --delivered code=3f2a91bc --actor ada
```

A work on one item is a fix unless `--work-kind` says otherwise. Whoever opens it holds it. `close` takes the one work your
session holds; its result is a commit, by 7 or more digits. The session defaults to the variable your harness
sets (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`); leave `--session` and `CANON_SESSION` unset when
your harness sets one (a different value is refused as `INPUT_INVALID`), and keep it the same from opening to closing.

## Find what exists

```bash
canon items list
canon works search login
canon works search login --item "design#login"
canon works get 5ad569a6
```

`items list` shows what a work can be about, each with its state and what the state stands on. `works search` names, for each
word, how many works each repository has, then the works and results themselves. Search with the words of the thing and with
those of its parts, and open what you find: a title alone does not tell whether it is the same.

An item is a `#` heading that ends in an id, in the files `items.sources` of `canon.yaml` names:

```yaml
items:
  sources:
    - {id: design, headings: "docs/design/**/*.md"}
```

`## Login {#login}` is then `design#login`. A scenario is `scenario#<project>/<scenario>`. When nothing fits, take a standing subject:
`standing#tests`, `standing#branches`, `standing#issues` (`canon items list --source standing` has all ten). Never change or
reuse the id of a heading.

An item is also an entry of a list in a JSON file:

```yaml
items:
  sources:
    - {id: design, headings: "docs/design/**/*.md", ids: file}
    - {id: screens, json: docs/screens.json, list: /screens, title: name, retired: retiredScreens}
    - {id: states, json: docs/screens.json, list: /screens/*/states, retired: [retiredStates, renamed]}
```

The entry's `id` member is its name (`item:` names another one), and `parent:` the member that names the entry above.

- `ids: file`, for headings: a name has to be unique in its file only, and the item is `design#docs/design/shelf.md/login`.
  Without it, one name in two files is refused. The path of such a file holds no white space and no `#`.
- One `*` in `list` reads the list inside every entry of the list before it. When that list is a source too (`screens` above), a
  state is below its screen. It goes with no `parent`, and a name is still on one item only, whichever entry holds it. An entry
  without the member is passed over.
- `retired` names the members that hold retired ids, on the entries of the list before the `*` or at the top of the file. A
  member holds a list of ids, a list of entries with an `id`, or an object by id. An id that names another one of the source, as
  its value or under `to`, `movedTo` or `newId`, went there; several, and it is split; none, and it is dropped. Retired ids
  are no items; `items list` counts them. A line of `canon items replace` outweighs what is said here.

A `json` source can say what its entries are built by: `scenarios: <member>` lists the scenarios of an entry, `built_by: scenarios`
lets nothing but their evidence build it (finished works and survey rows are only shown), and `open_while: <member>` keeps it open
while that member says what is still missing. A canon older than 0.68 refuses a `canon.yaml` with these settings.

| state | when |
| --- | --- |
| `dropped`, `note` | a line says that it is not built, or that there is nothing to build |
| `in_work` | an open work is about it |
| `built` | a finished work delivered it (of a section of the design: a build or fix that delivered its code); or every scenario right below it has evidence and a review, and its change shipped; or the last survey says so with a proof |
| `deferred` | a line puts it off, and the day is not over |
| `open` | none of these |

The first that fits counts.

### What is written and what is built

A section of the source `design` also has a `design.progress`, and `canon items list --out-of-step` lists the sections that do
not go together with what is built. `canon board` counts them under `design`. Nothing is written down for it, and nothing is
refused by it:

| progress | when |
| --- | --- |
| `built` | as above |
| `partly_built` | it is built and a section below it is `text_first`, or some of its scenarios are built and not all |
| `in_work` | an open build or fix is about it |
| `text_first` | written and not built: a finished work delivered its text alone, a line says that it changed, or the last survey found it `open` |
| `unchecked` | no record says whether it is built |

A built section can have come apart since:

- `textAhead` names what says that its text changed: a work that delivered text alone, a line, or a later survey.
- `codeChanged` names the files of the last survey's proof that changed since its commit while the text of the section did not.
  A section added below it is not its text, and a file that only got another name did not change. Nothing is said for a survey
  that was opened in another repository.
  So write the files into the proof of a row that is `done`. Somebody looks whether the text still says what is built, and
  the next survey, or a work on the section, takes it off the list.

What is written and not built yet goes under a heading of its own right below the section it belongs to. Canon does not tell
from the texts that a meaning changed: record it with `canon items mark "design#login" changed`, or open the work that writes
it on the section. A `documentation` work closes on its text alone, without a started workflow, and never makes its section
`built`.

## When the design changes

An item that leaves the design says where it went. Record one line for each:

```bash
canon items replace "design#login" --same "design#sign-in" --actor ada
canon items replace "design#login" --changed "design#sign-in" --actor ada
canon items replace "design#login" --split "design#code" --split "design#link" --actor ada
canon items replace "design#login" --dropped --decision "#412" --instead "design#sign-in" --actor ada
canon items replace --source screens --dropped --decision "decision:77" --actor ada
canon items replace "design#login" --same "design#sign-in" --diff 3f2a91bc..HEAD --actor ada
```

`--same` is for a new name or place alone: the item keeps its results. Anything else is another item, and what was finished for
the old one has to be looked at again. A decision is something that can be opened: `decision:<reference>`, an address, `#<number>`,
`<owner/name>#<number>`, a commit or `evidence:<id>`. A later line wins over an earlier one, and `--same` with the old id says that
the item came back.

The old id is read where this branch left the default one. When the default branch has the change already, give the range the item
left in with `--diff <base>..<head>`. `--source` is for a source that is gone: take it out of `items.sources` first. An item that
stands in the design is never dropped by such a line.

A brief that links the old place of an item keeps its scenarios below the item, wherever the item is now. `defer` and `mark` take
only an id that is still there; for any other the refusal names the id it has now.

```bash
canon items defer "design#payment" --until 2027-01-31 --reason "after the first release" --actor ada
canon items mark "design#principles" note --reason "it only explains" --actor ada
canon items mark "design#login" changed --decision "#412" --actor ada
canon items mark "design#login" looked --for 5ad569a6 --actor bo
```

`mark <item> changed` is for an item that keeps its id and means something else now; a better wording needs no line. Its answer lists the
works, scenarios and milestones that name the item. Until whoever works on it has looked, or the scenario is reviewed
again, `items list` names them under `notLookedAtSince`.

## Open a work in four parts

1. **Items:** what it is about, one or more.
2. **Deliverables:** `--deliver <row>=<actor>`, one performer each, or `<row>=none` for a row the work does not need.
3. **What you found:** for each row you deliver, the closest thing there is (`--closest <row>=<place>`), or where you looked and
   with which words (`--looked <row>=<place>` with `--words <row>=<words>`).
4. **A trial**, only when something may already do it: `--able <row>=<place>`, `--tried <row>=<input>`, `--gave <row>=<outcome>`.

A fix may leave the third part out. It is opened, and the answer warns `WORK_SEARCH_NOT_GIVEN` with the rows: say the third part
for a fix too when you looked. `works get` shows such rows (`searchNotGiven`), and `canon works list --search-not-given` lists
the works that lack it, with who delivers each row. Say it later on the open work, with the options of the opening; anybody who
may write in the repository can:

```bash
canon works searched 5ad569a6 --looked code=src --words code=lockout --actor ada
```

| `--work-kind` | rows |
| --- | --- |
| `build` | `text`, `code`, `tests`, `measurement`, `review`, `release` |
| `documentation` | `text`, `review` |
| `research` | `table`, `decision` |
| `survey` | `rows`, `table` |
| `fix` | `code`; it needs none of the parts after the first |

```bash
canon works open "design#lockout" --work-kind build --actor ada --deliver text=none --deliver code=ada --deliver tests=ada --deliver measurement=none --deliver review=bo --deliver release=none --closest code=src/session.rs --looked tests=tests/ --words tests=lockout --looked review=works --words review=lockout
```

## When canon asks

**`WORK_ANSWER_REQUIRED`: an open or a withdrawn work is about the same item.** Open it with `canon works get`. If you do not need a
work of your own, stop here: claim that one when nobody holds it. Otherwise open yours with one answer for each work named:

| `--answer` | you say |
| --- | --- |
| `join:<work>` | we do it together |
| `use:<work>` | I take its result |
| `rest:<work>` | I do only what it leaves |
| `split:<work>` | each does other deliverables |
| `separately:<work>` with `--reason` | mine is another matter; another agent reads this later (`canon works look`) |

**`WORK_REOPEN_REASON_REQUIRED`: the item has a finished result.** Open the result and use it. Only a new reason opens the matter again:
`--because after:<work>` (something happened since), `omitted` (it left a part out), `wrong`, `changed` (a decision it stands on)
or `conflicts` (with another result). Another opinion is no reason. Do only what the reason covers.

An answer is recorded and does not wait for anybody. `see also` lines need no answer.

## Hold it, hand it over

```bash
canon works save 5ad569a6 --file draft.md --actor ada
canon works hand 5ad569a6 --receiver bo --file brief.md --actor ada
canon works claim 5ad569a6 --actor bo
canon works take-over 5ad569a6 --reason "its holder is away until Monday" --actor cy
canon works release 5ad569a6 --note "the day is over; the draft has the rest" --actor cy
```

One session holds a work at a time. Save a draft of the next brief at each step: what is done, what is left, where it stands. Hand over
with a brief that whoever goes on can start from; `claim` prints it with the draft. `take-over` is for a live hold and needs a reason;
the former holder is told in its next answer. A holder that makes no call for 24 hours (`works.silent_after_hours`) can be replaced by a
plain `claim`. Without a server a hold is known in this folder alone, and the answer says so.

When the canon server is away, `claim`, `take-over`, `hand`, `ask` and `close` try again for 5 minutes and are recorded once; let them
run, or say `--no-wait`. `open` and `save` fail at once and lose nothing: your machine keeps them and sends them with a later command.
`canon works get` then shows a work you hold as it was when you last claimed or saved it.

When the work waits, say for what, and end it when it does not:

```bash
canon works ask 5ad569a6 --whom "the owner" --note "Which of the two texts?" --actor ada
canon works settle 5ad569a6 --note "The first one" --actor ada
canon works wait 5ad569a6 --on "the release" --actor ada
```

Add `--until 2027-01-15` when the wait has an end: from then on `canon works list` says that it is over. `settle` needs `--event`
when several stand; `canon works get` lists them. `block --on <what>` says what this work keeps from going on.

Each row of `canon works list --json` has `movedAt`, when something was last said of the work, and `waits`, the questions, waits
and blocks that stand, each with `at`, when it was asked or began. A saved draft, a claim and a release do not move `movedAt`;
`draftAt` says when the last draft was saved, and is absent when there is none. A work brought in from another tool has `at` on
a question when its file said one, and none on a wait, whose time no file says.

Each row also has `version`. Whoever keeps a board reads the list, and then with `works get` only the works whose `version` is
another one than before. It changes with everything `works get` shows you of the work: events, a saved draft, a claim, a
take-over, a release, and what another work or an item did to it. Compare it for being the same; it has no order. The one thing
it leaves out is `holder.seen`, the last call of the holder, which the list shows itself; `holder.silent` does change it. The
`version` of a work that names a branch also changes when the default branch gets a commit, and every one can change with a new
canon.

A row of an open work that nobody holds says `alreadyDone` when it is done already: since it was opened other works delivered
each row it owes, where for `text` an item built since is enough, and for `code` and `tests` too when shipped scenarios built it;
`tests` are also delivered with the `code` of a build or a fix of an item that counts as built (`answer: "yes"`, with `by`). Or canon cannot look at an item
(`answer: "unknown"`, with `items`). `canon works list --already-done` picks the first kind, and `works get` says the same. canon
closes nothing: open what `by` names, then withdraw the work, or claim it and do what is left.

## Close it

`works close` asks for each row somebody delivers: `--delivered <row>=<commit>`, `<row>=<file>`, `<row>=evidence:<id>` or
`<row>=decision:<reference>`; or `--passed <row>=<work>` when another work does it. `HEAD` is no result: give the commit
(`git rev-parse --short HEAD`). For work that is not needed any more, `canon works withdraw <id> --reason "<why>"`.

Closing a work ends no step of a change: evidence, review and the subject's status go on as `canon status` says.

## A work that came from another tool

It keeps its id, and is also found by the ids it had. Its holder, its draft and its brief are those of that tool, so go on
where you were: `save`, `release`, `claim` and `take-over` work as they are. What it is about and delivers nobody asked there, and
`works list` says so. Say it before you hand it over or close it; until then both are refused with `WORK_DESCRIPTION_REQUIRED`:

```bash
canon works describe 5ad569a6 "design#login" --actor ada
```

The kind, the deliverables and the answers are those of `works open`. What you found before is not asked, since the work is
under way.

## Answer a directive

A directive is something the team was asked for from outside. Its ledger is not canon's: canon knows the number alone, and never
what was said. `41/2` is the second thing directive 41 asks for. When your work answers one, give its number at the opening, the
part and not the whole where there are parts:

```bash
canon works open "design#login" --directive 41/1 --actor ada
```

It is `in_work` from then on, and `done` once the work closes with its code or text. A work on the whole finishes no part. What no
work can say is one line:

```bash
canon directives mark 41/2 settled --into "design#login" --into "design#lockout" --actor ada
canon directives mark 41/3 answered --decision "#412" --actor ada
canon directives mark 41/4 nothing --reason "the page has it already" --actor ada
canon directives mark 41/3 open --reason "the answer leaves out the second screen" --actor ada
```

- `settled` names items of the repository you call it in; for those of another repository call it there. It turns into `done` once
  each item, or something below it, was built after the line and nothing of it is open. The answer names an item that was built
  before under `builtBefore`: when that is enough, say `answered` instead.
- `open` takes back every earlier line and every work that finished before.
- `--reason` is your own reason. It stays in the records for good, so never copy into it what somebody said.

Whoever keeps the ledger asks for the state by number, for a long list with `--input` and `{"directives": ["41/1", "42"]}`:

```bash
canon directives list 41/1 41/2 41/3 42 --left --json
canon directives get 41~2 --json
```

`get` takes an id, and an id holds no `/`: write `41~2` for `41/2`, as the list prints it under `id`.

`--left` shows what is `open`, `settled` or `unknown`. `unknown` says that something was not read: never take it for done.
`notRead` of the answer names each such thing once, and `notReadCount` of a line says how many of them concern it.

A number that holds a character no id can hold, such as `#41`, has no `id`. The list then shows everything about it: run
`canon directives list '#41'`.

## Which milestone a work belongs to

`works get` and `works list` name the milestones of a work, each with its repository, id and title. Nobody writes it down: a
milestone of the roadmap names the work in `links.works` or `links.chains`, or it counts an item the work is about, which is
an item it names or anything below it, scenarios included, under the names it has and had. Of an item of another repository
(`<owner/name>:<source>#<item>`) it counts the named one alone. The roadmaps asked are those of the repositories of the work's
items and of the repository that records the work.

```bash
canon works list --milestone first-release
canon works list --milestone acme/shop:first-release
canon works list --milestone none
canon works list --milestone unknown
```

An id alone is a milestone of this repository's roadmap; one of another is named with it. An id the roadmap does not have is
refused (`MILESTONE_NOT_FOUND`), and so is one of a roadmap that was not read (`ROADMAP_UNAVAILABLE`).

`unknown` says that not everything that could name a milestone was read: the roadmap, a source of items or a line about an item
does not read, the server has not read a repository or is reading it, or you may not read it (then only a count is said). What
was found is still named, and `none` means that everything was read and nothing applies. `works get` and `works list` wait for
no other repository; run them again in a moment.

A repository can ask for a reason where no milestone applies:

```yaml
roadmap:
  works: require
```

`works open` on its items, and `works describe` of a brought-in work, are then refused with `WORK_MILESTONE_REQUIRED` when the
work is of no milestone. Name an item a milestone counts, or say why in one line; `works get` shows it:

```bash
canon works open "design#payment" --off-roadmap "a customer waits for it" --actor ada
```

A reason given for a work that a milestone has is not recorded, and the answer warns so (`WORK_OFF_ROADMAP_UNUSED`). When
something was not read, nothing is asked. A work that is open already is not stopped, and claiming, saving, handing over,
closing and withdrawing never ask. Link the milestones to their items before you turn it on, or nearly every work needs a
reason. A canon older than 0.68 refuses a `canon.yaml` with `roadmap.works`: upgrade every checkout and CI first.

## A repository without code

A server can have a repository of records alone, for works of repositories it does not have and for those of none. There
`works open` needs to know whose work it is:

```bash
canon works open "design#login" --for-repository acme/shop --actor ada
canon works open "directive:41" --for-repository none --actor ada
```

An item without a repository is then one of `acme/shop`. When the server does not have that repository, canon compares the
item by its id and says that it could not look at it. A work for several repositories names each with an option of its own and
writes its items whole, `acme/shop:design#login`. A work of none is about the directive that asked for it, or an address. Its
results are a commit, `<owner/name>#<number>` or an address. Once a repository is on the server, open its works there.

An issue or a pull request is one item however you write it: `acme/shop#12`, `https://github.com/acme/shop/issues/12` (or
`/pull/12`) and `acme/shop:issues#12` are the same, and answers show the last. Where no source of items is named `issues`,
canon does not look the number up, and the answer of an opening has it under `notVerified`. A work of no repository still takes the
address and keeps it.

`canon works list --receiver bo` shows what was given to bo, and `--for-repository acme/shop` the works of one repository.

## A work about many things

Give the list as a file, one row a line, with a tab and a version when you know it (canon tells from the version what changed):

```text
src/a.rs	3f2a91bc
src/b.rs	3f2a91bc
```

```bash
canon works open "standing#tests" --work-kind survey --rows files.txt --actor ada --deliver rows=ada --deliver table=ada --looked rows=docs/ --words rows=coverage --looked table=docs/ --words table=coverage
canon works close --rows state.txt --delivered rows=files.txt --delivered table=table.md --actor ada
```

`state.txt` has every row with its state (`done`, `open` or `not_applicable`) and its proof or ground, separated by tabs:

```text
src/a.rs	done	3f2a91bc
src/b.rs	not_applicable	generated
```

The next work on the same list gets the open rows and those that changed since. Half of a list in common with another work is
asked about like the same item.

**Done when:** `canon works list --mine` shows nothing you have finished (it reads `CANON_ACTOR` and your session).
