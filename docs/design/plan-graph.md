# One graph from plan to hand-over {#works}

- **Status:** the direction is approved. Each stage below gets a brief of its own before it is built.
- **Scope:** what a team plans, who works on it, what came of it, and how the three stay linked, so that nothing is built twice, nothing finished is done again and no part of a design disappears unsaid.
- **Release:** after 0.63.1.

## In one paragraph

canon knows three things: an **item** (what is wanted), a **work** (somebody doing something about it) and a **result** (what came of it). A plan is works under a milestone and their order. A hand-over is an event of a work. A work opens only when it says which items it is about, what it will deliver and where its author looked for what exists already. The server compares it with the open works and the finished results. A finished work opens again only for a new reason. When a design is replaced, every old item says where it went.

## The three things {#works-model}

| thing | what it is | where it comes from |
|---|---|---|
| item | a section of a design, a screen, a scenario, or a standing subject such as the branches of a repository | read from the files that already hold it; nobody keeps a second list |
| work | targets, deliverables with one performer each, a search record, events | written by whoever opens it |
| result | a commit, evidence, a table, a decision, with what it covers and until when | attached when a work closes, or found by canon from the branch |

Links point one way: a work names its items, a result names its work. The other direction is computed. No status is written by hand.

A brief, a scenario, a review, a finding and a workflow stay what they are. A milestone gets a closing condition. The record kind `handoff` is replaced by the events of a work, with no reader for the old form. The adapter that ingested hand-overs and the setting `handoff_templates` go with it.

## Items {#items}

`canon.yaml` names the sources:

```yaml
items:
  sources:
    - {id: design, headings: "docs/design/**/*.md"}
    - {id: screens, json: docs/screens.json, list: /screens, item: id, title: name, parent: section}
```

- A `#` heading is an item when it ends in one id, as in `## Login {#login}`. A heading without one is counted and reported, never given an id by canon.
- Scenarios are items without being named here. A scenario is below the design sections that the brief of its flow step links.
- Each repository has standing subjects: `branches`, `issues`, `design-docs`, `features`, `tests`, `releases`, `records`, `search`, `budget`, `capacity`. A survey or a cleanup is about one of these.
- An id is `<repository>:<source>#<id>`. It is never moved to another item and never used again. Two items with one id are refused. An id that is gone is remembered from stage 3 on; until then canon cannot tell that it is used again.
- The state of an item is computed: built, in work, deferred with a reason and a date, dropped with a decision and a replacement, a note with nothing to build, or **open**, which is none of these. The first that fits counts, in the order `dropped`, `note`, `in_work`, `built`, `deferred`, `open`, and the list names what it stands on. `built` stands on a finished building, documentation or fix that delivered its code or text, on the scenarios right below it when all have evidence and a review and their change shipped, or on the last survey that says done with a proof. An item built before canon knew works reads as open, and the list says so.
- A JSON source can say what its entries are built by:
  ```yaml
  - {id: research, json: research.json, list: /items, item: id, title: title, built_by: scenarios, scenarios: scenarios, open_while: lacks}
  ```
  - `scenarios` names the member that lists the ids of an entry's scenarios, as `items list` shows them, or the short id where there is one root of specs. They are below the entry. With `built_by` or `scenarios`, so are the scenarios of a brief that names `<source>#<id>` in its `Source:` line or its materials.
  - `built_by: scenarios`: the entry is built when there is one or more scenario below it and all of them have evidence, a review and a shipped change. A finished work and the row of a survey are shown beside and are no ground. The last evidence of each role decides: `not_applicable` is none, and neither is evidence that `gate check` refuses as stale. A test the gate only says is missing ([Test targets](test-targets.md)) counts, and the list says so.
  - A retired scenario is left out, and what superseded one counts in its place; the list names both. An id that is no scenario leaves the entry open; the list names it, and `gate check` says so without failing.
  - `open_while` names the member that says what is still missing. While it holds a text, a list or an object that is not empty, the entry is not built. A number or a boolean is refused.
  - A canon older than 0.68 refuses a `canon.yaml` with one of these settings: upgrade every checkout and CI first.

## Opening a work {#opening}

`works open` takes four parts. A small fix gives the first alone, and a reason when it touches a finished result.

1. **Targets**: items, and lists where the work is about many things (151 branches, 40 screens). A list is stored as a set.
2. **Deliverables**: one row each, with one performer. The kind of work gives the rows it must have, and a row that is not needed says "none". Building: text, code, tests, measurement, review, release. Documentation: text, review. Research: table, decision. A survey: rows, table. A fix: code. A row without a performer is a gap, a row with two is an overlap. Both are refused, so an order to two people cannot open unclear.
3. **The search record**: for each deliverable, the closest thing that exists, or the places searched and the words used. "There is none" without places and words is refused.
4. **The trial**, only when the search found something that may already do it: the same input given to it, and what came back.

A fix that says nothing of what there is already is opened all the same, and it is not silent: the answer warns (`WORK_SEARCH_NOT_GIVEN`) and names the rows, `works get` shows them, and `works list --search-not-given` picks such works, so that a team sees how often it happens and whose works they are. Nothing new is recorded for that: they are the rows somebody delivers that have no search record. A brought-in work is not asked, and is not counted.

The record can be said later. `works searched` adds to an open work what `--closest`, or `--looked` with `--words`, say, as an event of its own (`search`); whoever may write in the repository can, holding the work or not. `works get` shows the whole record. A row it names that the work does not deliver, or places without words, is refused, so that nothing is dropped unsaid.

`works search` prepares the third part. For the given words it answers one line per repository the server knows, and the matching works and results. It answers with places to open, not with a verdict: in a trial, words alone found mostly noise, and a reader who opened the places found what was there.

### The milestone of a work {#work-milestone}

A work belongs to a milestone when the milestone names it, in `links.works` or `links.chains`, former ids included, or counts an item it is about. A work never names its milestone: that would write one fact in two places. A milestone counts, for this, the items it names and everything below them, scenarios included, though its state leaves scenarios out; renames and splits are followed. Of an item of another repository it counts the named one alone. The roadmaps asked are those of the repositories of the work's items and of the repository that records the work, for names and for items alike. A work of several milestones says them all. `works list` and `works get` name each with its repository, id and title, and `works list --milestone <id|none|unknown>` picks: an id is one of this repository's roadmap, `<owner/name>:<id>` one of another's. An id the roadmap does not have is refused, and so is one of a roadmap that was not read.

- The answer is `unknown`, never `none`, when a server does not have the repository, the roadmap `canon.yaml` speaks of is missing or does not read, a source of items or a line about an item does not read, or the caller may not read the repository. A milestone found in what was read is still told. A repository the caller may not read is a count and is named nowhere.
- With `roadmap.works: require` in a repository, `works open` on its items is refused with `WORK_MILESTONE_REQUIRED` when the answer is `none`. The refusal names both ways on: an item a milestone counts, or `--off-roadmap <reason>`, which opens it. The reason is kept in the opening and `works get` shows it, also once a milestone counts the item.
- Nothing is asked when the answer is `unknown`, of a work of no repository, or without the setting. `works describe` of a brought-in work asks what an opening asks. A claim, a save, a hand-over, a closing and a withdrawal never ask.
- A reason given for a work that a milestone has is not recorded, and the answer says so.
- `works get` and `works list` wait for no other repository and run no git for one: what the server has not read as it is now answers `unknown`, and is read for a later call. An opening and a description wait, for a bounded time, since their refusal depends on it.
- Turn the setting on once the milestones are linked to their items. A canon older than 0.68 refuses it.

## What the server compares {#comparison}

| compared | asks for an answer | is only shown |
|---|---|---|
| items | the same item has an open work, a finished result or a withdrawn work | an item above or below has one |
| lists | half or more of the shorter list is in the list of another work or result | fewer are shared |
| deliverables | the same kind of deliverable for the same item | the same words in another repository |

The same deliverable always has the same item, so the third line never asks alone. It is shown as the reason.

One issue is one item, however it is spelled: `<owner/name>#<number>` and the address of the issue or pull request on github.com are the item `issues#<number>` of that repository, since the two share one number space. That holds at opening, describing, searching and in filters; answers show that one spelling; a record that holds another is compared as the same item and is not rewritten. An address of another host stays an address. So does, in its record, the address a work of no repository is about, which is compared as the item all the same. canon does not ask the host: where no source of the repository is `issues`, an `issues#<number>` of it is taken as an item nobody could look at, also by the milestones.

For an open or a withdrawn work the answer is one of five, with a reference that can be opened: **join** the other work, **use** its result, do only the **rest**, **split** the deliverables, or do it **separately** with a reason. Another agent than the author reads the last one later; the work does not wait for it. No person's approval is needed.

A finished result is closed. It opens again for one of five reasons: something happened **after** it, a part was **omitted**, it is **wrong**, a decision it stands on **changed**, or it **conflicts** with another result. A question, or another opinion on the same facts, is not a reason. The new work covers that reason only. The reason and the result it is about are the whole answer.

The same words are those of the search record, or of the title without one. A work in another repository counts when it has all of them; the last three are shown, and how many more there are.

The comparison covers the repositories the caller may read. In the others it says how many there are, and that an overlap exists, not with what. When one of them cannot be read at that moment, the work opens and records what was not compared. When its own repository cannot be read, it waits.

A work about a list has a state for each row, done, open or not applicable, with its proof. Closing stamps the time and the commit it was true for. The next work on that list gets the open rows and the rows that changed since, whichever finished work did the others; of a row in several, the last one counts. canon sees a change by the version a row may carry, for example its commit. Without versions it gives the open rows and says so.

## Holding and handing over {#holding}

- One holder at a time. A hold does not run out while its holder is at work. The server ends it when the session has ended or has gone silent, and says so. A session has ended when its client says so. It is silent when no call came from it for a time that is a setting, 24 hours by default. A silent hold is free for another; a holder who comes back first goes on.
- Another agent may take over a live hold with a reason. The reason is recorded, and the former holder is told in the next answer it gets.
- Which of two events is later is told by their times, so between two clones whose clocks differ it can be told wrongly.
- Each hold has a number that only grows. A late save with an older number is refused.
- The draft of the next brief is saved while the work is held. A client keeps a copy on its machine.
- Handing over is an event with a brief. Closing names the result of each deliverable, or says who took it over. For a merged branch canon offers the commit, or says that it found none. It asks no code host: it looks for the merge, and for a squash compares the whole change of the branch with the commits of the default branch. A branch that came in by a fast-forward looks like one without a commit of its own, and nothing is offered.
- A hand-over names which of `Next`, `Facts`, `Changes` and `References` its brief has neither as a heading with text nor as a filled front-matter member, in English or in the language of the repository. It is made either way.
- Asking a person, waiting for something and blocking another work are events too, and so is what ends them.
- An open work that nobody holds, a silent holder counting as nobody, can be done already. `works list` and `works get` say so (`alreadyDone`), and `works list --already-done` picks such works, so that a leftover does not look like a work that waits for its receiver. It is done when, for each of its items, every deliverable somebody owes was delivered by another work that ended since; for `text`, which building delivers, it is enough that the item was built since. A text alone builds neither `code` nor `tests`: `code` takes a work that delivered `code`, and `tests` one that delivered `tests`, or, where the item counts as built, a build or a fix that delivered `code`; where shipped scenarios built the item since, that is enough for all three. A measurement, a review, a release, a table, a decision and the rows of a survey take the same deliverable from another work: that an item was built says nothing of them. "Built since" is what it is for a directive ([What decides](#directive-state)): a delivering work ended, or the change of a scenario shipped; an item built before the work was opened is what a fix is about. Of a work brought in, "since" is since it was described: the time another tool gave it says nothing of what it is about. What the work answered with `separately`, `rest` or `split` counts for neither, nor does the work it reopens (`--because`), and a list has to be finished too: a row done at another version is not finished. An item of another repository, an issue no source holds and an item whose lines do not read cannot be looked at, so for them it is never "built": where the answer hangs on that, it is `unknown`. It is computed from the records each time, and canon closes nothing.

## Replacing a design {#replacement}

When an edition of a design is replaced, or something is built anew, canon lists every item of the old one. Its author says of each: same, changed, split into others, or dropped. "Same" keeps its result and is not done again. "Dropped" names the decision. A merge that makes an item disappear without a line is refused.

A decision that changes an item lists the places that name the item, and their holders are told. So are they when an item is dropped. A session is told once of each such line, in the answer of its next command; `works open` and `works list` say nothing of it, and read lines about items only to judge which milestones a work belongs to. `works get` names the changed items that nobody looked at for the work. For a work recorded in another repository of the server, which reads no line of this one, what there is to say is kept when the line is written, and whoever holds the work then or later is told with his next call, if he may still read the repository of the item. A `retired` mark there is told to nobody.

A brief lists the decisions it replaces under `Decisions this replaces`, one a line, as `<record>: <the answer then>`, the record as `items replace --decision` takes it. A line without a record or an answer is shown to whoever reviews and approves, and the record of the approval keeps it. It blocks nothing.

A changed wording asks for nothing. A changed meaning is marked by whoever changes it, and the works and scenarios of that item show "not looked at since" until somebody looks.

### The lines {#lines}

Each such word is a record of its own, a line of the kind `item_event`, in a file that is never changed:

```text
kind=item_event/<source>_<item>_<event>_<digest>.json
```

| `event` | names | says |
|---|---|---|
| `same` | one item | only the name or the place changed; with the id itself, the item came back |
| `changed_into` | one item | another meaning, so another item |
| `split` | two or more items | it is several now |
| `dropped` | a decision, and what takes its place | it is not built |
| `source_dropped` | a source and a decision | every item of that source is gone; it says nothing of one that stands in the design |
| `deferred` | a day and a reason | it is put off until that day is over |
| `note` | a reason | there is nothing to build |
| `changed` | a decision | it kept its id and means something else |
| `looked` | a work | whoever works on it looked at the changed item |

Lines are followed to their end, so an item renamed twice is found under each of its names, and a scenario whose brief links one of its old places stays below it. A word about an id that went elsewhere is refused with the id it has now. The order is the counter of the item, then the time, then the id, as for the events of a work. What a source says of the ids it has retired is followed in the same way, without a line; a line outweighs it. A mark that drops an id names no other id: where its `to`, `movedTo` or `newId` names one that is no item and that nothing says more of, canon does not know where the item is, and never counts it dropped. A plain value is an id when it is on an item or a line knows it, and else a reason. A command refuses a line that would lead back to where it began. When two checkouts each wrote one half of such a circle, canon says that it does not know where the item is. A later line that names one of them again ends it.

### What a change takes away {#gone}

`canon gate check --diff <base>..<head>` compares the items of two commits, each read with the `canon.yaml` it has. The first is the last one the two sides of the range share (`git merge-base`), with `..` as with `...`, and `HEAD` takes the other side when the range ends in the working tree. So what the default branch gained or lost after a branch left it is not the branch's loss, and a push is judged from the commit before it. Scenarios are not compared. A check without a range compares nothing.

- An id of the base that is gone needs a line that says where it went, or a retired mark in the file (`ITEM_GONE_UNSAID`).
- Which line counts: the last one about the id that says where it went, when it takes the id elsewhere or drops it. A later `same` of the id to itself, or a split that keeps it, asks for a new one. Following the lines and marks from it has to end at items that are there, or at a drop: an id nobody has, or a circle, says nothing.
- A line need not be new in the change that removes the item. A section can be said to be dropped while it still stands, and be deleted by a later change: it was said. And where a server keeps the records, the base of a change already holds the line that the change itself wrote before it was merged. So the order of the lines decides, never which change wrote one.
- An id that was gone and is on an item again is refused (`ITEM_ID_REUSED`) until `items replace <id> --same <id>` says that it came back.
- A line that drops a source speaks for its items only while the settings do not name the source. When a source none of whose items was there at the base is on items again, each of those ids was gone: `items replace --source <id> --back` says of all of them at once that they are back, one `same` line each. From then on the old line is spent: a new item of the source is new, and one that leaves needs its own word.
- `items replace --moved` writes the `same` line of every section that stands at exactly one place at the head: a new id with the same name and title, the same file before any other, and of the same source unless that source left. A section whose name and title also stand under an id that was there and still is has no such place. When the lines lead from that place back to the old id, as for a chapter that moves back, it first writes that the id there came back. The others are named.
- A source that does not read at the head fails the check. One that does not read at the base is named and passed over.
- Told and never refused: the items a milestone names no more, and of each section that stayed, the sentences and table rows of the base that no item file of the head has; a section is listed only when it lost more than a tenth of its own, and what the others lost is counted. White space, well-formed tags and comments, and the marks of links, emphasis, highlight and code are not compared, so a rewritten sentence is told as one that is gone. A roadmap that does not read costs that notice alone, which says so.

## Directives {#directives}

A directive from outside, for example a message of the owner, is a reference with a state: in work, done, settled into an item, answered, nothing to do with a reason, or **open**. canon stores the reference and the state, never the text. A directive can ask for several things; each is followed on its own.

Whoever keeps the directives keeps the list of them. canon answers for the numbers it is given, and never lists what it knows: a directive nobody touched is in no record, and would be missing from the list that is read to find it. A number is taken letter for letter, whatever tool gave it. `<number>/<n>`, with `n` from 1, is the `n`th thing a directive asks for.

### What decides {#directive-state}

In work, done and open are computed, and written by nobody. The first of these is the state:

1. `in_work`, when an open work names the number, as its target or with `--directive`.
2. What the last thing that happened says: a line about the number or about the whole it is a part of, or a work that names the number and ended with a result. The line says its own state, and the work makes it `done`.
3. `open`, when nothing happened.

- Ended with a result means what it means for an item: a building, documentation or fix that delivered its code or text and did not pass it on. A study, a survey, a withdrawn work and one that another tool finished are shown beside.
- A finished work on the whole finishes no part, since nobody can say that it did them all. An open one makes the parts that are open `in_work`.
- A whole is as far as the least of the parts canon knows: the first of `open`, `unknown`, `settled` and `in_work` that one is in. It is judged by itself only when none is in one of them.
- When something was not read, every state but `in_work` is `unknown`, with what was read beside it. Each line says how many things that concerns, and the answer names each of them once. A repository the caller may not read counts so only when a work or a line there names the number, its whole or a part of it; the answer says how many there are and names none.

### What no work can say {#directive-lines}

Each such word is a line of the kind `directive_event`, in a file that is never changed. The lines of one directive can lie in several repositories, so they have no counter: the time orders them, then the id.

| `event` | names | says |
|---|---|---|
| `settled` | one or more items of the repository it is written in | these items are what it asks for |
| `answered` | a decision | an answer ended it, or what there is will do |
| `nothing` | a reason | there is nothing to do |
| `open` | a reason | it is open again: no earlier line and no work that finished earlier counts |

While `settled` is the last word, the items alone decide, whatever ended since: the work on one of two items must not hide the other. An item counts with everything below it, as for a milestone, and is followed to where the design took it. The first row that fits counts:

| the items | the directive |
|---|---|
| one is in work | `in_work` |
| of one nobody can say where it went, or it was not read | `unknown` |
| all are dropped | `open`, with what takes their place beside it |
| all but the dropped ones have nothing to build | `nothing` |
| none is open or put off, and each item the line names was built since, or something below it was | `done` |
| anything else | `settled` |

Built since the line means that a work ended after it, or that the change of a scenario shipped after it. Evidence that is recorded again and the row of a survey build nothing. So settling into what stands there already is not `done`: the command names such an item and the call that says that it is enough. An item that is dropped or has nothing to build, with all below it, is not asked. A later `settled` line takes the place of the earlier one of its repository, and an item both name keeps the time of the first; those of several repositories count together.

### Several repositories {#directive-repositories}

The works and the lines of every repository are in the database. The state of an item also rests on the files of its repository: lines about items, evidence, reviews, changes, settings. Whoever brings a repository up to date notes that part, for the items its `settled` lines name and what is below them. The works and the day of today are joined when somebody asks. The key of a repository with a `settled` line therefore moves with every kind of record a state can rest on. One without such a line has the key it had.

## Where it is stored {#works-storage}

| what | where | why |
|---|---|---|
| opening, answers, handing over, asking, waiting, blocking, closing | the records of the repository, one record each | they are the history, and a lost database must not forget a question put to a person |
| the holder, last activity, drafts | the server's database | drafts are saved every few minutes and would bury the records |
| a work not everyone may read | the server's database and its backup folder; the records hold its id, its state and the time, with `private` as the actor | whoever reads the repository reads its records |
| a work of no repository | a records' repository without code | it is compared like any other |

Comparison runs over all repositories of a server. A work over several repositories is one work with a part for each. Its records lie in the repository where it was opened, and the server shows it in the others. In a repository without a server a hold is known in that checkout alone, and the answer says so.

A work of another tool is brought in with one record that says all that tool knew. Its holder and its draft are read from that record like those of a hand-over, so they come back when the database is lost, and whoever brought it in never holds it. The hold keeps its number, and the next one is higher.

canon does not start or wake sessions, and knows no tool of its users by name. A client may keep its own ids: an imported id stays as it is.

A private work is read with a token that may write in its repository. Everybody else sees its id and state, and in the comparison that an overlap exists in its repository; a list of items does not count it for him and says how many private works it did not count. Who opens on a single item can learn that a private work is about it, and nothing else of that work. Its events reach the backup folder before the answer. A server without a backup folder refuses private works, and so does a repository without a server.

## When the server does not answer {#offline}

| stops | goes on |
|---|---|
| taking a hold, handing over, after the client tried again for five minutes | writing and committing code of a work already held; its brief and draft are read from a copy on the machine |
| the comparison | writing a new work down: the client keeps it, sends it later, and is asked then |
| checks that ask the server | opening a pull request; the work is attached later |
| new states for readers | saving drafts on the machine; they are refused later if somebody took over |

## How it is built

### One database, one implementation {#works-database}

The child `canon` that runs an operation also opens the database: `works.db` in the server's data folder, or `.canon/works.db` in a repository without a server, where git ignores it. Without a server a run works on a copy of that file in memory and goes on with the file only when it writes, so a refused call leaves nothing behind. A read writes one note alone: that a session which holds a work called, or that one which lost it was told. So the comparison is written once, in the command line. The server gives the child the path, the name of its own repository, and the list of repositories with whether the caller may read each.

| considered | why not |
|---|---|
| a database owned by the server process | the comparison would exist twice, or the server would have to link canon's storage, which it does not do |
| a file for each work | no search in the text, and half-made states after a kill |
| a database server | everybody who runs a canon server would have to run one more thing |

**The records win.** The database learns of a recorded event only by reading the committed record, never from the run that wrote it.

| part of the database | after a loss |
|---|---|
| works, targets, lists, results, items, lines about directives, text index | read again from the records and the code |
| holds since the last hand-over, drafts, last activity | gone; the client still has its own drafts |
| the content of private works | read again from the backup folder |

A server that is killed leaves either a committed record, which the next reader indexes, or none. The backup copies the database before the records, so the records may be newer than it and never older.

A write normally keeps what it printed next to the records, for a repeat after a lost answer. A write to a work keeps only a hash there, and names no actor or session in the commit. Otherwise a private work could be read in the history.

### Comparing over all repositories {#works-across}

Each repository has a key: the state of its works, of its lines about directives and about items, of its scenarios and settings, and the commit of its default branch. Before a search, an opening or a question about directives the server compares the keys and indexes the repositories that moved. This happens before the lock of a repository is taken. A repository that is not ready in time counts as not read. `works get` and `works list` compare no key and wait for none: a write has its repository read again, and once a minute the server reads those that moved without a write, as by a fetch of their code. A source of items that cannot be read is left out with its reason: the answer names it, a target in it is refused, and the works of the other sources are compared. The records of a work that cannot be read are named in the same way, since that work could be the one that overlaps.

- Lists are compared as sets of rows. Half counts as half: 75 shared rows of 150 ask, 74 do not. A row that names its repository (`<owner/name>:…`, `<owner/name>#…`) or is an address with `://` is the same everywhere; any other row is the same only in the repository where the work was opened. A row that is an item is written as the id of the item.
- Words are looked for one by one, also those of two characters.
- Two openings at the same time in two repositories would not see each other's records. So an opening first notes its targets in the database. The second one is told to ask again in a moment. The note loses its force after five minutes.

### The records {#work-records}

One kind, `work_event`, takes the place of `handoff`. Each event is a file:

```
kind=work_event/work=<work>/<work>_<event>_<digest>.json
```

| event | says |
|---|---|
| `open` | kind, title, targets, list, deliverables, search record, trial, directives, branches, what was not compared, and for a finished result the reason to open it again |
| `answer` | the other work, one of the five answers, a reference, a reason |
| `look` | what the second reader of a "separately" found |
| `import` | everything another tool knew of a work: title, former ids, repositories, holder, number, draft, brief, questions, waits, how it ended |
| `describe` | of a work that was brought in: what `open` says, without the search record |
| `search` | what was looked for, said after the opening: notes of the search record |
| `hand_over` | to whom, the brief, the rows left, the number of the hold; for a take-over the reason |
| `ask`, `wait`, `block`, and `settle`, which ends one | whom or what, a reference |
| `close` | the result of each deliverable, the state of each row, the time and commit it was true for, and whether it is the current result |
| `withdraw` | the reason |

An event never replaces another. The id of a work is any short word, so an imported one stays as it is.

Two clones may write at the same time. Their files have different names, so git merges them. The order is a counter, then the time, then the id of the event, as for the steps of a workflow. Of two closings the first counts, the results of both stay, and the second is reported. Two works opened on one item stay open and are shown as unanswered.

### Holding {#hold-numbers}

- A hold is taken in one transaction, so of two at once one gets it, and the other is told who has it.
- The next number is one more than the highest in the database and in the records. A save must match the number, the actor and the session. So a number that an old backup makes the server give twice lets nobody in.
- Taking, saving and letting go make no commit.
- The client writes a draft on its machine first and then sends it. A refused draft stays there.
- A work written down while the server was away has its id and its key already. It is sent with the next command that reaches the server, and opens once. If it needs an answer it stays on the machine until it has one.

## What was tried

On 19 real pairs of works that overlapped, and 342 pairs that did not:

| method | overlaps found | unrelated pairs hit |
|---|---|---|
| similar text | 3 of 19 | measured another way |
| the same item | 9 of 19 | 3.2% |
| the same item or one above or below | 12 of 19 | 8.2% |
| of the 7 left: a search record written by an agent that did not know | 4 of 7 | asks nothing by itself |
| of the 3 left: lists compared as sets | 1 of 3 | not measured |
| of the 2 left: one line for each repository | 1 of 2 | not measured |
| new names in the code compared with other repositories | 0 of 7 | 1.7% of commits |

One pair was missed by all of them: the finished table was there, and the searching agent stopped at a similar one next to it. That is why an item has one current table, shown first. The standing subjects and the line for each repository were chosen after seeing the cases, so all of this is measured again on new ones.

## Taken from other fields

| structure | field | left out |
|---|---|---|
| a finished matter needs a new fact to be opened again | courts | deadlines; binding only the parties |
| the record of a search, also when it found nothing | patent examination | long duties of disclosure; cutting by class |
| the same thing is known by its parts, not its name | registries of substances | a central authority |
| try what exists on the same input first | health insurance | a committee for each case |
| a state for each row, and a stamp | aircraft maintenance | certificates |
| one performer for each deliverable | construction | silence as acceptance |
| where every old article went | codification of law | dates of commencement |

## Rejected

- **Warning of similar text.** It showed the earlier work in 3 of 19 cases, and most of its lines were useless.
- **Holds that run out.** A worker that pauses would lose its work to another.
- **A hash of the text as the link.** Every correction would ask for approval again.
- **An id of the work in each commit.** Public repositories would show the ids of private works. A work knows its branches.
- **Writing in two places while moving.** One place decides.

## Stages

1. **Items and works:** sources, opening, the comparison, answers, holding, handing over and closing. canon's own repository uses it first.
2. **Moving in:** import of hand-over chains with their ids, holders and drafts, in one step after a rehearsal.
3. **Replacement and open items:** the line for each old item, and the closing condition of a milestone.
4. **Directives:** their states, and the daily list of those that are open.
5. **Reading:** what a product board needs, in one answer. Ahead of it, each row of `works list` says when the work moved and which questions, waits and blocks stand.
