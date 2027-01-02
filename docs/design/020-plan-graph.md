# One graph from plan to hand-over {#works}

- **Status:** stages 1 to 5 are built (0.64 to 0.75). Stage 6, [Tracking](#tracking), is a draft. The approval of the direction is provisional: where a later decision or a measurement disagrees with this text, the text changes and says why.
- **Scope:** what a team plans, who works on it, what came of it, when it will be there, and how these stay linked, so that nothing is built twice, nothing finished is done again, no part of a design disappears unsaid, and nobody joins a report by hand.
- **Release:** after 0.63.1; stage 6 is 0.76.

## In one paragraph

canon knows three things: an **item** (what is wanted), a **work** (somebody doing something about it) and a **result** (what came of it). A plan is items under a milestone, the works on them, and their order. A hand-over is an event of a work. A work opens only when it says which items it is about, what it will deliver and where its author looked for what exists already, and which milestone it serves or why none. The server compares it with the open works and the finished results. A finished work opens again only for a new reason. When a design is replaced, every old item says where it went. When a work closes, everything that waited for it moves, since how far a thing is, is computed each time somebody asks.

## The three things {#works-model}

What each is and where it comes from is in [The three things](plan-graph.gen.md#thing-item) (`plan-graph.json`).

Links point one way: a work names its items and, where no item says it, its milestone; a result names its work. What comes later names what was there before, and the other direction is computed. No status is written by hand.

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
- Scenarios are items without being named here. A scenario is below the design sections that the brief of its flow step links. So are the milestones of the roadmap, as `milestone#<id>` ([Tracking](#tracking)).
- Each repository has standing subjects: `branches`, `issues`, `design-docs`, `features`, `tests`, `releases`, `records`, `search`, `budget`, `capacity`. A survey or a cleanup is about one of these.
- An id is `<repository>:<source>#<id>`. It is never moved to another item and never used again. Two items with one id are refused. An id that is gone is remembered from stage 3 on; until then canon cannot tell that it is used again.
- The state of an item is computed: built, in work, deferred with a reason and a date, dropped with a decision and a replacement, a note with nothing to build, or **open**, which is none of these. The first that fits counts, in the order `dropped`, `note`, `in_work`, `built`, `deferred`, `open`, and the list names what it stands on. `built` stands on a finished building, documentation or fix that delivered its code or text, on the scenarios right below it when all have evidence and a review and their change shipped, or on the last survey that says done with a proof. The text of a design is no proof that it is built: a section of the source `design` is built by the works that delivered code, never by a documentation. An item built before canon knew works reads as open, and the list says so.
- How far a section of the design is built beside what is written of it is computed too, from the same records: built, partly built, in work, written and not built (`text_first`), or unchecked when no record says. What was said last counts: text delivered, a line that says that the meaning changed, or a survey that found it not built, against code delivered, scenarios shipped, or a survey with a proof. A text that changed alone says nothing: in a trial the text of 44 of 60 surveyed sections differed two days later, which marks too many to look at. Code that changed alone does: the files a survey's proof names are compared with its commit, and of the same 60 sections 9 had other code under the same text. Both are shown by `items list` and `board` and refuse nothing.
- A JSON source can say what its entries are built by:
  ```yaml
  - {id: research, json: research.json, list: /items, item: id, title: title, built_by: scenarios, scenarios: scenarios, open_while: lacks}
  ```
  - `scenarios` names the member that lists the ids of an entry's scenarios, as `items list` shows them, or the short id where there is one root of specs. They are below the entry. With `built_by` or `scenarios`, so are the scenarios of a brief that names `<source>#<id>` in its `Source:` line or its materials.
  - `built_by: scenarios`: the entry is built when there is one or more scenario below it and all of them have evidence, a review and a shipped change. A finished work and the row of a survey are shown beside and are no ground. The last evidence of each role decides: `not_applicable` is none, and neither is evidence that `gate check` refuses as stale. A test the gate only says is missing ([Test targets](050-test-targets.md)) counts, and the list says so.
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

Every work serves a milestone, or says why it serves none. A work belongs to a milestone in one of two ways, and `works get` and `works list` say which (`bindingSource`):

- `via_item`: the milestone counts an item the work is about. A milestone counts, for this, the items it names and everything below them, scenarios included, though its state leaves scenarios out; renames and splits are followed. Of an item of another repository it counts the named one alone.
- `direct`: the work says so, with `works open --milestone <id>`, or later with `works place <work> --milestone <id>`. An id is one of the repository's own roadmap, `<owner/name>:<id>` one of another's. A work can serve several.

The two are added up. They cannot contradict each other, since neither can say "not this one". What a work says is written in its record alone: the roadmap has no list of works (`links.works` is gone, and `roadmap check` refuses it as an unknown key). `links.chains` names works that another tool began, by their former ids. It is read until those works have said it themselves: `canon milestones adopt` writes one `place` for each, once, and 0.78 refuses the key.

Until 0.75 a work could not name its milestone, so that one fact had one place. The place was wrong. A roadmap lies in the repository of the code and changes by a merge, while a work is opened in a moment and often in another repository. In five repositories with 253 milestones, none named an item, and the 119 that named works did so by ids that somebody had copied into the file.

Stored are `milestones` in the event `open` or `describe`, beside `off_roadmap`, which is there today. The event `place` holds one of the two and takes the place of what was said before. It has to be typed only where no item says it: nothing else in a work tells what it is for.

The question is asked in this way:

- With `roadmap.works: require` in a repository, `works open` on its items is refused with `WORK_MILESTONE_REQUIRED` when no milestone counts them, none is named and no reason is given. The refusal names the three ways on: an item a milestone counts, `--milestone <id>`, or `--off-roadmap <reason>`.
- An id that a roadmap which was read does not have is refused (`MILESTONE_NOT_FOUND`). One of a roadmap that could not be read is recorded, and the answer warns (`WORK_MILESTONE_UNCHECKED`).
- `--milestone` together with `--off-roadmap` is refused (`INPUT_INVALID`). A reason given for a work that a milestone has is not recorded, and the answer says so.
- The answer is `unknown`, never `none`, when a server does not have the repository, the roadmap `canon.yaml` speaks of is missing or does not read, a source of items or a line about an item does not read, or the caller may not read the repository. A milestone found in what was read is still told. A repository the caller may not read is a count and is named nowhere. Nothing is refused then. The work opens, the answer warns, and the work stays in the list below until somebody places it.
- `works describe` of a brought-in work asks what an opening asks. A claim, a save, a hand-over, a closing and a withdrawal never ask. Neither does a work of no repository.
- `works get` and `works list` wait for no other repository and run no git for one: what the server has not read as it is now answers `unknown`, and is read for a later call. An opening, a description and a placing wait, for a bounded time.

`works list --milestone <id|none|unknown>` picks. A list of works tells three kinds without a milestone apart: `offRoadmap` with the reason, `unplaced`, and `unknown` with what was not read. Only the second is somebody's omission.

Example. `shop` holds the code and its roadmap has the milestone `checkout`, which names `design#payment`. A work on `design#payment` belongs to `checkout` by its item. In `records`, a repository without code, ada opens a work on an issue of `shop` that is in no design. It is refused. With `--milestone acme/shop:checkout` it opens. `milestones get checkout` in `shop` shows both works, the first `via_item`, the second `direct`.

### One calculator {#milestone-calculator}

The roadmap file declares; canon computes. The file holds what a person decides: title, order, stage, owner, priority, what it depends on, the items it is made of, the documents that explain it. It holds no state, no share of what is done and no day of an end. `status` is refused today, and `doneAt` is an unknown key: a reader that takes one from the file has a second calculator.

- One function computes the state of a milestone, from one set of readers. `milestones list`, `milestones get`, `board`, `works close` and the audit call it and copy none of it. Two answers about one snapshot, for one caller, are equal milestone by milestone, and a test holds that.
- A client shows what canon answers and computes nothing of it. A file that a generator writes is a declaration like any other. The generator keeps every member that its source has and the schema of canon knows, and puts in no link of its own where there was none: a link that stands for "none" cannot be told from a real one.
- canon publishes the schema of the file. The set of members is closed, so readers are upgraded before the first file that uses a new one: canon and every board first, then the version each repository pins, then the file. Stage 6 adds no member. It adds a form, the id of another repository in `dependsOn`. What people promise and guess is in records, which no reader of the file sees.

What a state is counted from is the first basis in [What a milestone is counted from](plan-graph.gen.md#milestone-basis-items) (`plan-graph.json`) that the milestone has, and the answer names it.

- **Nothing to count is `unknown`**, with the cause `nothing_to_count`. Until 0.75 it read as `planned`, which claims that nobody has begun. A milestone that is still to come names the items it will be made of and is `planned` by them.
- **What was declared goes before what was opened.** Items come first, then subjects and changes, then works. Until 0.75 works went before subjects, so that one small work, opened on a milestone and closed, would have made it `done` while the change it names had not shipped. A basis that is named is kept: when all of its items were dropped, the answer is `unknown`, `nothing_to_count`, and no weaker basis takes its place.
- **A release is the weakest basis.** Its tag proves that something went out, not that it was what the milestone asked for. A roadmap is no release plan: a milestone names a release only to say where it can be seen, and is counted by it only when it has nothing else. The server fetches the tags of the code, under names of its own, and until it has them the state is `unknown`.
- **An item of another repository** is judged by the server from what it noted when that repository was last brought up to date, as for a directive settled there ([Several repositories](#directive-repositories)). Without a server it is `unknown`.
- Each work of a milestone has a `role`. It is `progress_source` when the state is counted from it or from an item it is about, and `related` when it only names a milestone that is counted by its items or its subjects. A related work holds nothing back and finishes nothing. It is listed, so that it is seen.
- `links.directives` is no basis. It says why a milestone is there, and one directive can be the reason for a hundred of them: they would all be done on one day. What a directive asks for is settled into items, and those are counted.
- `unknown` always says why: `nothing_to_count`, `not_read` with each thing, or how many repositories the caller may not read. A list says how many of its milestones could be computed, as "40 of 50", before it says anything else.
- `design` still counts for no state, since a document that explains is not a promise. For a milestone with nothing to count, `roadmap check` names the items that its `design` entries are, ready to be put into `links.items`. Whether they are what it is made of is its owner's to say.

Example. `checkout` names `design#payment` and `design#receipt`, and a release. Payment is built and nobody is at the receipt: the basis is `items` and the state `in_progress`, whatever the tag says. `search` names a release alone: the basis is `release`, the state `done` once the tag is there, and the audit lists it as `MILESTONE_BY_RELEASE_ALONE`. `gift-cards` names a directive and nothing else: `unknown`, `nothing_to_count`.

## What the server compares {#comparison}

What asks for an answer and what is only shown is in [What the server compares](plan-graph.gen.md#compared-items) (`plan-graph.json`).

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
- Asking a person, waiting for something and blocking another work are events too, and so is what ends them ([What a work waits for](#stops)).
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

What each `event` names and says is in [Lines about items](plan-graph.gen.md#item-event-same) (`plan-graph.json`).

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
- Told and never refused: the items a milestone names no more, and of each section that stayed, the sentences and table rows of the base that no item file of the head has; a section is listed only when it lost more than a tenth of its own, and what the others lost is counted. White space, well-formed tags and comments, and the marks of links, emphasis, highlight and code are not compared, so a rewritten sentence is told as one that is gone. A roadmap that does not read costs that notice alone, which says so; its milestones are not compared as items then, and `roadmap check` is what refuses the file.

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

Each such word is a line of the kind `directive_event`, in a file that is never changed. The lines of one directive can lie in several repositories, so they have no counter: the time orders them, then the id. A number can be one of any ledger, as `tickets:41`: a decision that works wait for is told to canon by the same line ([What ends a stop](#stops)), with who took it ([Who decided](#authority)).

What each `event` names and says is in [Lines about directives](plan-graph.gen.md#directive-event-settled) (`plan-graph.json`).

While `settled` is the last word, the items alone decide, whatever ended since: the work on one of two items must not hide the other. An item counts with everything below it, as for a milestone, and is followed to where the design took it. The first row that fits counts:

The rows are in [A directive settled into items](plan-graph.gen.md#settled-in-work) (`plan-graph.json`).

Built since the line means that a work ended after it, or that the change of a scenario shipped after it. A milestone is built since when it became `done` after the line. Evidence that is recorded again and the row of a survey build nothing. So settling into what stands there already is not `done`: the command names such an item and the call that says that it is enough. An item that is dropped or has nothing to build, with all below it, is not asked. A later `settled` line takes the place of the earlier one of its repository, and an item both name keeps the time of the first; those of several repositories count together.

### Several repositories {#directive-repositories}

The works and the lines of every repository are in the database. The state of an item also rests on the files of its repository: lines about items, evidence, reviews, changes, settings. Whoever brings a repository up to date notes that part, for the items its `settled` lines name and what is below them. The works and the day of today are joined when somebody asks. The key of a repository with a `settled` line therefore moves with every kind of record a state can rest on. One without such a line has the key it had.

## Tracking {#tracking}

Who asks how things stand wants four answers: how far it is, what is in the way, when it will be there, and what changed since the last time. They follow from the items, the works and their results, and from a few things only people know: what waits for what, which day was promised, how long somebody thinks it takes, and who decided.

Nothing here is a second graph. A milestone becomes an item, `milestone#<id>`, of a source that canon has built in like the scenarios. That gives it what every item has: `items replace` for one that is renamed, split or dropped, `ITEM_GONE_UNSAID` for one that leaves the roadmap without a word, and `directives mark <n> settled --into milestone#<id>`. Its state as an item is its computed state: `done` is built, `in_progress` in work, `planned` open, and one that is `unknown` counts as not read. A work is not opened on a milestone but on its items, and names it with `--milestone`: `WORK_TARGET_INVALID` says so. What people promise and guess of a milestone is one new kind of record ([Dates](#dates)).

### What waits for what {#plan-edges}

An **edge** says that one thing waits for another: `A → B` means that A cannot be finished, or for a work not go on, before B is. An edge is read from where it was written and stored nowhere else. All of them are in [What waits for what](plan-graph.gen.md#edge-depends-on) (`plan-graph.json`), each with who writes it.

- What is finished waits for nothing. Only unfinished milestones and open works are in the graph, and a workflow is looked at as written.
- No edge: `next` of a workflow, which may lead back to an earlier step; what lies above or below an item; the order of the milestones; a question to a person or a wait for something outside, which has no other end in canon and so can close no circle.
- `dependsOn` names a milestone of the same roadmap by its id, or one of another repository as `<owner/name>:<id>`.

A cycle is a thing that waits for itself along edges. canon finds the groups of things that all wait for one another (the strongly connected components, in time that grows with the edges), and says each group once, as its shortest circle from the smallest id, so that two runs say the same.

An edge is refused by whoever would write it, when it closes a circle of its own kind:

- In one roadmap: `ROADMAP_DEPENDENCY_CYCLE`, as today, by `roadmap check`, `gate check` and when the file is stored.
- Between works: `works wait` and `works block` are refused with `DEPENDENCY_CYCLE` and the whole circle, also for a work that names itself. The way on is to settle one of the stops the refusal names or, when both are stuck, to ask somebody: a question closes no circle. A `block` on something that is no work is refused with `BLOCK_TARGET_NOT_FOUND`.
- In a workflow: a circle along `requires` is a problem of `workflows check`, as one along `handsTo` is. Today it passes, and no step of it can ever be done. For a version that is locked it is a warning, since a published version never changes.

A circle that no single writer closed is shown as `PLAN_CYCLE`, on the board and by the audit, and fails nothing:

- one that came together by a merge, an import, or two writes in two repositories at the same moment;
- one through the roadmaps of two repositories, since a change elsewhere must not fail the check here;
- one through several kinds: a work of one milestone waits for a work of another that depends on the first.

The things in a circle have no forecast, and none of them is ever ready.

What a reference turned out to be is one of the rows in [What a reference leads to](plan-graph.gen.md#reference-here) (`plan-graph.json`). Only `missing` is a mistake. It is said only of a repository that was read to its end, and it is refused in two cases: when a file names something of its own repository, and when a new record is written, whatever repository it names. The code is `REFERENCE_MISSING`, or the narrower one of the command (`MILESTONE_NOT_FOUND`, `BLOCK_TARGET_NOT_FOUND`). A file that names something of another repository is told as an advisory, since what happens there must not fail the check here. When something of another repository goes away later, the reference to it is shown and fails nothing here. `not_read` is a count of what may be fine. A repository that is not there is not told from one the caller may not read.

Example. `checkout` depends on `accounts`, and `accounts` on `acme/id:sign-in`. The work w1 of `accounts` waits for w2 of `checkout`, which nobody holds. Each file is well-formed and each stop was allowed. Together they are a circle: w1 waits for w2, w2 is held up by what its milestone depends on, `accounts`, and that waits for w1. The board shows `PLAN_CYCLE: accounts → w1 → w2 → accounts`. If `acme/id` is a repository the caller may not read, `sign-in` is one of "1 not read". If it was read and has no such milestone, it is `missing`, and `roadmap check` in `shop` tells it as an advisory.

### What a work waits for {#stops}

`ask`, `wait` and `block` are called **stops**. Each names what it is about, in one of three forms:

- **something canon computes**: a work, an item, a milestone or a directive;
- **something outside**: `where`, one word for the tool or ledger that has it, and `ref`, what it is called there;
- **a time**: `until`.

A stop that names none of the three is refused (`WORK_STOP_PLACE_REQUIRED`), a question to a person included, since nothing but a hand could ever end it. The ground is an incident: five works said that they waited for somebody's decision while the tickets of all five were closed. Until 0.75 a `wait` and a `block` take any text for what they are on, and nothing in canon can tell that it is over.

canon knows no tool by name and asks none. `canon.yaml` can say how the references of one are spelled, so that three spellings are one thing:

```yaml
references:
  - {id: tickets, spellings: ["TK-{n}", "ticket#{n}"], open: "https://tracker.example.com/{n}"}
```

With it, `--ref TK-41` alone is `where: tickets`, `ref: 41`. Its one name everywhere is `tickets:41`.

What ends a stop is in [What ends a stop](plan-graph.gen.md#stop-end-settled) (`plan-graph.json`). All rows but the first are computed, and nothing is written into the works they free.

- **An event from outside.** Whoever keeps the tickets tells canon once: `canon directives mark tickets:41 answered --decision <ref> --resolution refused --settled-at <time>`. That is the line a directive has already, and a number of any ledger will do. It ends every ask and wait on `tickets:41` in every repository of the server, since the lines are read together. A tool that wants to push asks first which references anybody waits for: `works list --waiting-on tickets`.
- `settled_at` is when it was decided there, and is the time of the record when nobody says another. A line or a `settle` ends only the stops that were there by then. When the matter is opened again (`mark tickets:41 open`), the stops stand again.
- `resolution` says how it ended: `granted`, `refused`, `answered` or `void`. A line and a `settle` both hold it and `settled_at`. A line without one shows `answered`, and one that says `nothing` shows `void`. A stop that ended with `refused` keeps nobody waiting, but it is not a go: the holder is told, and the work is shown with it until he saves, hands over or withdraws.
- **By hand**, `canon works settle` ends one stop, with `--resolution`, `--ref` and `--note`.

A standing stop can be **stale**. It is marked so, and never ended by that:

- `closed_before`: what it refers to was over before the stop was written, so it waits for something that has happened;
- `silent`: nobody said anything of it for longer than `works.silent_after_hours`, the time after which a holder counts as silent.

A work is **held up** when a stop of its own stands or a standing `block` of another names it. A work that blocks another is not held up by that: it is what the other waits for. For each work and milestone that is held up the answer also names the **root**: the things at the far end of the edges that wait for nothing themselves. Ten works that wait for one another in a row have one root, and that is where somebody has to act. A search for the root visits each thing once; when it comes back to where it was, the circle is the root.

### What moves when a work closes {#moves}

What waited for a work is computed from its closing, so nobody has to go and free it. A server that is killed in between leaves no half of it, a clone that merges later says the same, and a closing that turns out wrong needs no undoing in twenty places. What follows from a closing is in [What moves](plan-graph.gen.md#move-items) (`plan-graph.json`).

- **The closing records what it moved.** The event `close` holds `unblocked`, the works that nothing holds up any more, and `milestones`, each with its state and shares before and after. It is one record in one commit, so there is no work that was freed and does not know it. Of repositories the closer may not read it holds a count alone. A freed work shows it as `unblocked`, with the work that did it and the time, in whatever repository it lies, and its holder is told with his next call. That is history. Whether a work is held up now is always computed.
- The answer of `works close` says the same, and `newlyReadyWorks`: what can now begin.
- A work that is **withdrawn** ends its own `block`s, since it is in nobody's way any more. It does not end a `wait` on it: whoever waited is shown `WAITS_FOR_WITHDRAWN`, since what he needs will not come from there.
- A closing that passed deliverables on (`--passed`) frees nobody yet. Each `wait` on that work, and each `block` it made, moves to every work that took one, and ends when all of them have closed. When one of those is withdrawn, the rule above holds for it.

Ready is a list, not a mark. A work is ready when it is open, nobody holds it or its holder is silent, nothing holds it up, it is not done already, and it serves a milestone whose every dependency is done, or none with a reason. The order is: least room before the promised day ([When it will be there](#forecast)), then priority, then the order of the roadmap, then the oldest. `works list --ready` gives it, and the board gives its head. Beside it stand the open items of such milestones that no work is about (`unstarted`): that is work nobody has taken.

### How far it is {#progress}

Progress has one definition. It is counted in **shares**, and never in works.

- Each entry of `links.items` is one share. What lies below the entry, and what it was split into since, belongs to that one share. An entry that lies below another entry has none of its own.
- A share is `earned` when everything in it is built, `begun` when something in it was begun or built, `deferred` or `open` otherwise. One that is dropped, or has nothing to build, is left out. `unknown` is one that could not be read.
- `named = earned + begun + open + deferred + unknown + left out`. The answer holds every one of these numbers, and they have to add up. A percentage is `earned` of `named` less those left out. It is never given without the two numbers, and never while `unknown` is not zero.
- The state follows from the shares that are not left out, and the first of these that fits counts: `unknown`, when there is none (`nothing_to_count`) or one is `unknown`; `done`, when all are earned; `in_progress`, when one is earned or begun; else `planned`. An answer of `unknown` still gives the numbers of what was read.
- Nothing is averaged. The progress of a stage, a repository or everything is how many of its milestones are done, with those that are unknown beside it.

So a share counts whole or not at all. Splitting a work moves nothing, since works are not counted. Splitting an item moves nothing, since its parts stay in its share. A milestone with many small parts done and the hard one open says "0 of 1, begun", and `milestones get` lists the parts. What does move the number is another list of entries, and that is told as a change of scope with the number of shares added and taken away ([Since when](#since)).

A milestone counted by its works has a weaker count, and says so with its basis. Each work is a share; one that was opened as the `split` or the `rest` of another work of the milestone, or that took a row from it, lies in the share of that one. Whoever opens unrelated works can still make the total grow, which is why such a milestone is in the audit. A closing that names no result, as some brought-in works have, is earned and also counted as `unverified`, beside the number and never inside it unsaid.

Example. `checkout` names three entries: payment, receipt, refunds. The receipt was split in two, and one half is built. Progress: 1 earned (payment), 1 begun (receipt), 1 open (refunds), of 3. The work w7 on the other half closes with its commit, and its record and answer say: `checkout` was 1 of 3 and is 2 of 3; w9, which waited for w7, is unblocked; w9 is ready. Had ada opened five works for that half instead of one, the first four closings would each have said "1 of 3, still 1 of 3".

### Dates {#dates}

What was promised for a milestone is a ledger: records of the kind `milestone_event`, each a file of its own that is never changed, in the repository of the roadmap. Who and when are in each. What each says is in [Milestone events](plan-graph.gen.md#milestone-event-target-set) (`plan-graph.json`).

- `canon milestones target checkout --to 2027-01-15 --reason '…'` writes `target_set` the first time. After that it takes `--from <the present target>` and writes `target_slipped`. `--to` is a day or a moment with its offset; `--to none` takes the promise back. A day ends when it ends in UTC, as for an item that is put off; whoever means another midnight gives a moment.
- When `--from` is absent or no longer the target there is, the call is refused with the present one (`MILESTONE_TARGET_CONFLICT`), so two people who move one day at once do not overwrite each other.
- **A day that is changed in the roadmap file is in the ledger too.** canon reads the history of the file on the default branch: each commit that gave a milestone another `target` is a change, with its time and its author, and with no reason. Nothing is written for it. A commit that writes the day the ledger already has at that time is no change: it only brings the file up to date. The target of a milestone is what the last change says, wherever it was made, and `roadmap check` tells when the file still shows an older day.
- **Moving a day later needs a cause that can be opened.** `because` names what has to end first: a work, an item, a milestone, or something outside by `where` and `ref`. Its other value is the word `estimate`, which says that the guess was wrong. Without either, the call is refused (`MILESTONE_MOVE_CAUSE_REQUIRED`). A later day in the file cannot be refused that way, and is in the audit as `SLIP_WITHOUT_CAUSE`. An earlier day needs only its reason.
- **A first day is held against the forecast.** When the end can be computed at the time a target is set, the event keeps the high end of it (`forecast_at_set`), and the answer says how much later the promise is. One that is a day or more later is in the audit as `TARGET_AFTER_FORECAST`, with its reason, so that a day taken from the rhythm of releases is seen for what it is. It is not refused.
- From the ledger come `initialTarget`, `currentTarget`, `slipCount` and `totalSlipDays`, and the days by cause. So a plan that slips by bad guesses is told from one that waits for somebody.

What became of a promise is the first row that fits in [What became of a promised day](plan-graph.gen.md#promise-never-set) (`plan-graph.json`). Three rules stand behind the rows:

- The promise is the **first** target. A day that was moved and then met is `kept_after_moving`, with the days it moved, and never `kept`.
- A target counts only when it was written before the end of the milestone. The first and the last target in the rows are the first and the last of those, so a day that is moved after the end changes nothing. When all of them were written afterwards it is `set_after_done`, and no list counts it among the kept.
- A target nobody ever set is `never_set`. It is not on time, and a summary says how many there are before it says how many are on time.

`canon milestones health checkout at_risk --note '…'` records `health_declared`: `on_track`, `at_risk` or `off_track`, by whom, when, and one line of ground. It is what the owner thinks, and stands beside the computed risk with its date. It changes no state, no risk and no sum. Once the shares, the target or the computed risk of the milestone have changed since, it is shown as `outdated`. Where the two disagree, the answer says so, since that is worth a question.

Example. `checkout` got the day 15 January on 2 December (`target_set`). On 10 January it is moved to 20 January, `because` the open work w12: one slip, five days, by a work. It is done on 18 January: `kept_after_moving`. `search` was finished in October, and somebody writes its day into the file in December: `set_after_done`. `gift-cards` has no day: `never_set`.

### Planned and actual {#planned-actual}

How long something was thought to take, and how long it took, are kept side by side, so that the next guess is nearer. One number is typed, once, by whoever will do it. Everything else is computed or collected. The fields, where each lives and who writes it are in [Planned and actual](plan-graph.gen.md#measure-estimate-raw) (`plan-graph.json`). They have these names in the records; an answer writes them in camel case.

- **The guess belongs to a work**: `works open --estimate <minutes>`, or `works estimate <id> <minutes>` while it is open. A milestone that has no works yet can have one of its own (`milestones estimate`), of the same fields. It is of the time somebody is at it, without waiting.
- canon turns the raw guess, a whole number above zero (else `INPUT_INVALID`), into a range with a factor (`estimate_scaled_min`, an object `{low, high}` in minutes), and keeps the factor and where it came from beside it. A later factor changes no guess that was made. A second guess is a second record; what is measured against is the last one from before the work was first held, since after that part of the answer is known.
- `confirmed_by` is who agreed to be held to it. It is absent until somebody did, and an answer says how many guesses nobody confirmed.
- **What it took is collected and never typed.** canon knows from its own records when a work was opened and ended, when it was held, and when a stop stood. How long somebody was active, and how many tokens that took, only the tool knows that ran the sessions. It hands that in with `canon works measured --file <ndjson>`, one line for each work. A session that holds or held a work cannot measure it (`MEASURE_SELF_DENIED`).
- Active time is time in which at least one session was at the work. Five sessions side by side for an hour are one hour and five hours' tokens. So active and waiting time add up to the elapsed time, and waiting is told apart into: before anybody took it, while a stop stood, between two holders, and the rest.
- What was not measured is absent, and is counted as `unmeasured` and `unestimated` beside every sum. No guess is made up afterwards from a deadline, and a measurement that was shared out over several works (`attribution: prorated`) is shown and never learned from.

Before anything is measured the factor is 0.1 (`scale_source: default_tenth`): guesses made by habit from the pace of people were about ten times too long. Each finished work that has a raw guess, a direct measurement and a result then gives one ratio. They are put together by the repository and the kind of work, and each such class leans on the kind of work over all repositories, and that on one tenth, by as much as it has too few or too scattered ratios of its own:

```text
r         = actual_active_min / estimate_raw_min        of one work;  y = ln r
n, mean   = how many ratios the class has, and the mean of their y
m         = variance within the class / variance between the classes
            1 when either cannot be computed: what stands above counts like one work
            also 1 when the classes do not differ (variance between = 0)
theta     = (n * mean + m * theta_above) / (n + m)      theta_above of the top: ln 0.1
factor    = exp(theta)
low, high = raw * exp(theta + q),   q = the 25th and the 80th percentile of (y - mean)
```

- `theta_above` is computed without the ratios of the class that asks, so that none counts twice. With one repository measured, what stands above its classes is one tenth.
- A work with no active time measured, or zero, gives no ratio.
- With no ratio the factor is that of the class above, at last one tenth. With each finished work it moves toward what was measured, and no count has to be reached for it to switch. As soon as one ratio went in, `scale_source` is `measured`, and `scale_basis` says of which class and how many.
- With fewer than two ratios of its own a class takes `q` from the class above. When that has fewer than two as well there is no spread: `low` and `high` are equal and the range is marked `insufficient_data`.
- The ratio is taken against the **raw** guess. Against the scaled one, each new factor would change what the next is learned from.
- **It judges guesses and nobody.** The class holds no name. Sums and ratios are given by repository, kind of work, milestone, stage and week. There is no list by person or agent, and a filter by one is refused (`INPUT_INVALID`): who is ranked by a guess makes longer guesses.
- For a milestone, `planned` is the sum of the ranges of its works and `actual` what was measured, with `unestimated` and `unmeasured`. Its **burn-up** (`milestones get --history`) has two lines, the shares there are and those earned, one point for each change, so that a plan that grew is told from one that slowed down. The shares and milestones finished in a week are given with their number, and no forecast rests on them.

Example. A raw guess of 600 minutes for a build in `shop` is 60 to 60, `default_tenth`, `insufficient_data`. Later four builds there have ratios around 0.2. No other repository has measured one, so m is 1 and one tenth stands above. The factor is `exp((4 ln 0.2 + ln 0.1) / 5)`, which is 0.17. With the percentiles -0.3 and +0.4 the same 600 minutes are now 77 to 156, `measured`, 4 works. The guess made before keeps its 60.

### When it will be there {#forecast}

The end of each unfinished milestone M is computed in the order of the edges, once with the low and once with the high end of every range:

```text
left(M)   = the longest way through the open works it is counted from, along their stops, each
            with what is left of its range; or the milestone's own estimate, when it has no work yet;
            unknown, when one of those works has no estimate, or a share that is not earned has no
            open work
ready(M)  = the latest finish(D) over every D that M depends on; now when there is none
finish(M) = done:        the time it was done
            begun:       the latest of now + left(M) and ready(M)
            not begun:   (the latest of now and ready(M)) + left(M)
            unknown:     in a circle, or when left(M) or any finish(D) is unknown
latest(M) = the earliest of target(M) and, over every S that depends on M,
            latest(S) when S is begun, and latest(S) - left(S) when it is not
room(M)   = latest(M) - finish(M)
```

- A begun milestone goes on beside what it depends on and cannot end before it; one that is not begun waits for it. Both directions are computed that way, so the room of a milestone and of what it waits for agree.
- When neither M nor anything after it has a target, there is no `latest` and no `room`.
- Working time becomes time on the clock first: the range divided by `a`, the active minutes of the class over the minutes from first hold to end, both summed over its measured works. Until there is one, `a` is 1 and the answer says `waitingNotIncluded`.
- What is left of a work is that range less the time on the clock since it was first held, and nothing below zero; of a work nobody has held it is the whole range. When more has passed than the high end, the work has overrun, and that is a cause of risk.
- `eta` is that range, with its `basis`: `measured`, `default_tenth` or `insufficient_data`. **What is not known is not zero.** A milestone with an unfinished share that nobody estimated has no end that can be computed, and neither has anything after it. The answer names what lacks an estimate, since that is what somebody can mend, and gives no day.
- The **critical path** of a milestone leads back from it, each time to the dependency that finishes last (`onCriticalPath`). `room` is given for each. With no room, every hour lost there is an hour lost at the end.
- Each answer states what it assumes: a milestone begins when all it depends on is done; works and milestones that do not wait for one another go on side by side; an hour is an hour of the clock, day and night.
- A release has the end of the last milestone that names it. That is a sum, not a plan of releases.

A milestone **at risk** is computed to be so and has a cause, one or more of [What puts a day at risk](plan-graph.gen.md#risk-late-dependency) (`plan-graph.json`). A cause is carried along the edges to everything after it and keeps the name of the milestone where it arose, so that ten milestones at risk show the one that has to be helped. The first three causes need no estimate, so lateness is carried on the first day, before anybody has guessed anything.

Example. `accounts` has one open work, held since 08:00, with 240 minutes. `checkout` depends on it, is not begun, has an estimate of its own of 180 minutes and the target 18:00. At 09:00 `accounts` ends at 12:00, `checkout` at 15:00, and its room is three hours. At 16:00 `accounts` is still open: its work has overrun, nothing is left of its range, and its end is now. `checkout` ends at 19:00, its room is minus one hour, and it is at risk: `forecast_after_target`, from `accounts` (`overrun`).

### Since when {#since}

`canon board --since <time>` compares two answers of the same calculator: the one for now, and the one for then. `--since 7d` is the week.

- The answer begins with three lists, and each can be read alone: what was **finished**; what is **late, moved or held up**, with its root; and what **waits for a decision**, with whom and since when. Everything else is below them.
- **Who has what** comes next (`held`): for each holder the open works he holds, with the milestone, since when, the last sign of life, what holds it up and what is left of its range; then the works nobody holds, split into ready and held up; then `unstarted`. It says how the work is spread now. It holds no sum of how fast anybody was.
- **Then** is computed again and never taken from a saved copy. Of the records, those written by that time count; of the files, the last state of the default branch at that time; and the rules are today's. So a change of canon's rules is not read as progress, nobody can alter last week's picture, and a lost database costs nothing. An answer about the past never changes and may be kept as long as anybody likes.
- What changed is in [What changed](plan-graph.gen.md#change-finished) (`plan-graph.json`). A milestone is in the first row that fits and in no other, so the rows add up. One that was renamed in between is followed by its lines and is the same milestone; one that was split is `dropped`, with those it became, and they are `added`. Earned shares are compared over the entries that are there both times, so another list of entries is never read as progress or as its loss. Moved days, new and ended risks, works held up or unblocked, and health that is outdated are listed beside.
- **To become computable is not progress.** A milestone that was `unknown` then and can be counted now is `now_told`, whatever its state. One that turns out to have been finished within the time is counted there, as `finishedMeanwhile`, and not among the finished. The first week after somebody links a roadmap would otherwise look like the best one ever.
- **A repository that has just begun** its roadmap had none then, or none of whose milestones could be computed. It says `began`, when, and how many of its milestones were done already. It adds nothing to the sums of the week.
- More or fewer shares of a milestone are a change of scope: `scopeAdded` and `scopeDropped`, with the entries. So the reader sees whether 3 of 5 became 4 of 5 or 3 of 4.

`canon board --portfolio` is about all repositories the caller may read, and with `--repository <owner/name>`, once for each, about those. The answer has one moment for all, and one row for each repository, with what it answered in [What a repository answers](plan-graph.gen.md#repository-answer-answered) (`plan-graph.json`).

- One that does not answer within the bounded time an opening waits leaves the others as they are. Its row says why, and when it was last read. Its last numbers are not put in the place of today's.
- Every sum says over how many repositories it goes: "over 4 of 5". `complete` is true only when all of them answered. A comparison counts a repository only when it answered for both moments.
- A work counts once, however many repositories it is for.
- **The works of a repository** are those recorded in it, those that say they are for it, those about its items and those that serve its milestones. Until 0.75 the board takes the first alone, so a repository whose works are recorded in another one shows none.

Example. Five repositories, for the week. `shop`: finished 2, moved 1 day (three days, `because` an open work), scope of `checkout` plus one. `docs`: `began` on Tuesday with 6 milestones, 4 of them done before. `id` did not answer: "not ready in time, last read at 07:10". The two others: nothing changed. The sum says: finished 2, over 3 of 5 repositories; 1 began, 1 did not answer; `complete: false`.

### From what was asked to what went out {#chain}

The whole chain is: a directive, the items it became, the functions built for them, the milestone they serve, the workflow the change goes through, the work, its code, and the release it went out in. Each link, who writes it or how it is derived, and what the audit says when it is not there are in [The links of the chain](plan-graph.gen.md#link-directive-item) (`plan-graph.json`).

Only three links are written by people, since each is a judgement no text decides: which items a directive asks for, which items a milestone is made of, and which milestone a work serves when no item says so. canon links nothing because two texts are alike.

Two links are new, and nobody types them:

- **From a step to the work.** When a session that holds one work records a step of a workflow as done, skipped or verified, canon writes the work into the event (`work`). With none or several held it writes nothing.
- **From the code to the release.** A commit that a work delivered went out with the first tag that contains it. For a squash, canon looks for the merge as a closing does. This needs the tags on the server, as [the basis `release`](#milestone-calculator) does.

So each milestone can say how far what it is made of has come, beside its state: `built`, `released` when every commit it is built by is in a tag, and `seen` when somebody recorded evidence of validation for it after that release. "Done" means built. What a person can use is what was released, and what was looked at in use is what was seen. The three are never one word.

`canon graph audit` walks the chain in both directions and lists each break: what is missing, where, and the call that mends it. `roadmap check` says whether the file is well-formed and fails; the audit says what is not linked and fails nothing, unless `--fail-on <code>` names what a team has decided to hold to. All codes are in [What the audit lists](plan-graph.gen.md#break-milestone-counts-nothing) (`plan-graph.json`). The four flags the board has for works are rows of the same list. The audit answers first with a count for each code, since on a plan that is not linked yet the list is long.

- What was not read is no break. It is counted apart, as `not_read`.
- A directive is audited when its number is given, as everywhere: canon keeps no list of them.
- A result that says `evidence:<id>` has to name evidence that is there, or the closing is refused (`WORK_RESULT_INVALID`). Today any text after `evidence:` passes.

Example. The directive 41 is settled into `design#payment`. Two scenarios stand below that section, by the brief of the change `pay-by-card`. `checkout` counts the section. The change follows `delivery@1.0.0`, whose step `build` was recorded by the session that held w7. w7 closed with a commit, and `v1.4.0` is the first tag that has it. Nobody recorded validation. `checkout` is done and `released`, not `seen`, and the audit has one row for it: `RELEASE_NOT_SEEN`.

### Who decided {#authority}

A decision has an **authority**, one of three:

- `decided`: the person whose decision it is has decided;
- `provisional`: somebody else has allowed it to go on until that person does;
- `assumed`: nobody was asked, and whoever works on it says what he took for granted.

It is said once, at the decision, and looked up from everywhere else. The decision is a number of some ledger, and its line is the one that ends the stops on it: `canon directives mark tickets:41 answered --decision <ref> --authority provisional --by <who>`. A line about an item, a target, an off-roadmap reason or a closing that rests on a decision names it as it does today, and shows its authority by looking it up. A decision nobody said the authority of is `unstated`, and is never shown as decided. Every record from before 0.76 is `unstated`.

- **Who may say `decided`.** The person himself, signed in; or an agent that relays him, with `--by` and `--said-at`, the place where he said it. canon keeps the place, not his words. `--by` has to be somebody the policy lets approve. Without the place, or with anybody else, it is refused (`AUTHORITY_UNPROVEN`).
- **A provisional answer ends the stops** on that decision, since allowing work to go on is what it is for. Everything that rests on it says `provisional`, and a milestone says how many of its shares do.
- **It never becomes the person's.** Where canon asks for a person's approval, of a policy or of a brief, an approval that refers to a decision which is known to be provisional, assumed or taken back is refused (`APPROVAL_NOT_THE_PERSONS`). One that refers to a decision canon knows nothing of is recorded as today, with the person's words, and shows `unstated`. An approval that a policy delegates says that it is delegated, and is not touched by this.
- **It changes in one place.** When the person decides, one line `answered --authority decided` changes what every use shows. A line about a number that is answered already has to say `--confirms` or `--overturns`, else it is refused (`DECISION_CHANGE_UNSAID`): whether two answers agree is a judgement, and the references do not tell. `open` takes the old one back like `--overturns`. What rests on it and was written before then is in the audit as `DECISION_OVERTURNED`: lines about items, targets, off-roadmap reasons, closings, and the works a stop on that number held up. A row goes when somebody says that he looked: `canon directives mark tickets:41 looked --at <item, work or milestone>`. "Overturned" is no fourth authority: it is what happened to a decision, whoever took it.

Example. Ticket 41 asks whether receipts are sent by mail. The deputy says yes for now: `answered`, `provisional`, `--by` the deputy. w9, which waited for `tickets:41`, goes on. `design#receipt` was `changed` with the decision `tickets:41` and shows `provisional`. An agent then tries to record a policy approval with that ticket as its ground, and is refused. In the evening the owner says no. One line, `decided`, `--overturns`. `design#receipt` and w9 are in the audit as `DECISION_OVERTURNED`.

## Where it is stored {#works-storage}

What lies where, and why, is in [Where each thing is stored](plan-graph.gen.md#stored-events) (`plan-graph.json`).

Comparison runs over all repositories of a server. A work over several repositories is one work with a part for each. Its records lie in the repository where it was opened, and the server shows it in the others. In a repository without a server a hold is known in that checkout alone, and the answer says so.

A work of another tool is brought in with one record that says all that tool knew. Its holder and its draft are read from that record like those of a hand-over, so they come back when the database is lost, and whoever brought it in never holds it. The hold keeps its number, and the next one is higher.

canon does not start or wake sessions, and knows no tool of its users by name. A client may keep its own ids: an imported id stays as it is.

A private work is read with a token that may write in its repository. Everybody else sees its id and state, and in the comparison that an overlap exists in its repository; a list of items does not count it for him and says how many private works it did not count. Who opens on a single item can learn that a private work is about it, and nothing else of that work. Its events reach the backup folder before the answer. A server without a backup folder refuses private works, and so does a repository without a server.

## When the server does not answer {#offline}

What stops without the server, and what goes on, is in [What stops and what goes on](plan-graph.gen.md#offline-hold) (`plan-graph.json`).

## How it is built

### One database, one implementation {#works-database}

The child `canon` that runs an operation also opens the database: `works.db` in the server's data folder, or `.canon/works.db` in a repository without a server, where git ignores it. Without a server a run works on a copy of that file in memory and goes on with the file only when it writes, so a refused call leaves nothing behind. A read writes one note alone: that a session which holds a work called, or that one which lost it was told. So the comparison is written once, in the command line. The server gives the child the path, the name of its own repository, and the list of repositories with whether the caller may read each.

The other ways considered, and why not, are in [Databases considered and rejected](plan-graph.gen.md#database-considered-server-database) (`plan-graph.json`).

**The records win.** The database learns of a recorded event only by reading the committed record, never from the run that wrote it.

What happens to each part of the database is in [The database after a loss](plan-graph.gen.md#database-loss-records) (`plan-graph.json`).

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

What each event says is in [Work events](plan-graph.gen.md#work-event-open) (`plan-graph.json`).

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

What each method found is in [Methods tried](plan-graph.gen.md#tried-similar-text) (`plan-graph.json`).

One pair was missed by all of them: the finished table was there, and the searching agent stopped at a similar one next to it. That is why an item has one current table, shown first. The standing subjects and the line for each repository were chosen after seeing the cases, so all of this is measured again on new ones.

## Taken from other fields

Each structure, its field and what was left out are in [Structures from other fields](plan-graph.gen.md#field-new-fact) (`plan-graph.json`). What the chapter Tracking took from standards, tools and methods, and what it did not, is in [What tracking took](plan-graph.gen.md#prior-one-side) there.

## Rejected

- **Warning of similar text.** It showed the earlier work in 3 of 19 cases, and most of its lines were useless.
- **Holds that run out.** A worker that pauses would lose its work to another.
- **A hash of the text as the link.** Every correction would ask for approval again.
- **An id of the work in each commit.** Public repositories would show the ids of private works. A work knows its branches.
- **Writing in two places while moving.** One place decides.
- **A record written into each work that is freed.** Works lie in several repositories, and a kill in between would leave some freed and some not. The closing holds the list once.
- **Declared health as the state.** What somebody thinks of a milestone is worth having, beside what is computed and never in its place.
- **Zero for a missing estimate.** The plan would look on time because nobody had guessed.
- **A forecast from the speed of the last weeks.** Works are of any size and can be split, so their number a week says little of a day. The ends are computed from ranges that are held against what was measured. The speed is shown and nothing rests on it.
- **Story points, sprints of two weeks, months of people.** They rest on a team of a fixed size that works by day. Sessions are started and ended as needed, and most of the time a work lasts is waiting.
- **Three guesses for each task.** Nobody fills them in, and the third is made up. The range comes from what was measured.
- **A list of who guesses best.** Whoever is ranked by it guesses longer.
- **An average of percentages.** Ten milestones at ninety percent are no milestone.
- **A saved picture of each week.** It would be right only for whoever trusts that it was taken, and gone with the database.
- **Refusing what lacks a link.** What is not linked yet is most of an old plan. The audit counts it, and a team chooses which codes hold.

## Stages

1. **Items and works:** sources, opening, the comparison, answers, holding, handing over and closing. canon's own repository uses it first.
2. **Moving in:** import of hand-over chains with their ids, holders and drafts, in one step after a rehearsal.
3. **Replacement and open items:** the line for each old item, and the closing condition of a milestone.
4. **Directives:** their states, and the daily list of those that are open.
5. **Reading:** what a product board needs, in one answer. Ahead of it, each row of `works list` says when the work moved and which questions, waits and blocks stand.
6. **Tracking** is 0.76: [the milestone of a work](#work-milestone), [one calculator](#milestone-calculator), and the chapter [Tracking](#tracking). It is built in this order. Each part can be used before the next is there, and what it lacks until then is said with it:
   1. a work names its milestone; the one calculator, with the tags of the code; what a closing moves, what is ready, and progress; who has what; stops that end by an event from outside, with `resolution` (until part 4, `ready` is ordered without room);
   2. edges, circles and references;
   3. `milestone_event`, and what became of a promise (until part 4, `at_risk` and the comparison with declared health know the causes that need no estimate, and `forecast_at_set` is absent);
   4. estimates and what was measured, the forecast and the risk;
   5. since when, and several repositories;
   6. the links of the chain, who decided, and the audit. The codes of the parts before are shown by `roadmap check` and the board as they come.

   A canon older than 0.76 does not read the new events and says `unknown` where they matter, so every checkout, CI and server is upgraded before the first one is written.
