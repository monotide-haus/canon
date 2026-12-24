# One graph from plan to hand-over

- **Status:** the direction is approved. Each stage below gets a brief of its own before it is built.
- **Scope:** what a team plans, who works on it, what came of it, and how the three stay linked, so that nothing is built twice, nothing finished is done again and no part of a design disappears unsaid.
- **Release:** after 0.63.1.

## In one paragraph

canon knows three things: an **item** (what is wanted), a **work** (somebody doing something about it) and a **result** (what came of it). A plan is works under a milestone and their order. A hand-over is an event of a work. A work opens only when it says which items it is about, what it will deliver and where its author looked for what exists already. The server compares it with the open works and the finished results. A finished work opens again only for a new reason. When a design is replaced, every old item says where it went.

## The three things

| thing | what it is | where it comes from |
|---|---|---|
| item | a section of a design, a screen, a scenario, or a standing subject such as the branches of a repository | read from the files that already hold it; nobody keeps a second list |
| work | targets, deliverables with one performer each, a search record, events | written by whoever opens it |
| result | a commit, evidence, a table, a decision, with what it covers and until when | attached when a work closes, or found by canon from the branch |

Links point one way: a work names its items, a result names its work. The other direction is computed. No status is written by hand.

A brief, a scenario, a review, a finding and a workflow stay what they are. A milestone gets a closing condition. The record kind `handoff` is replaced by the events of a work, with no reader for the old form.

## Items

`canon.yaml` names the sources:

```yaml
items:
  sources:
    - {id: design, headings: "docs/design/**/*.md"}
    - {id: screens, json: docs/screens.json, list: /screens, item: id, title: name, parent: section}
```

- A heading is an item when it carries an id, as in `## Login {#login}`. A heading without one is counted and reported, never given an id by canon.
- Scenarios are items without being named here. A scenario that names a design section is below it.
- Each repository has standing subjects: `branches`, `issues`, `design-docs`, `features`, `tests`, `releases`, `records`, `search`, `budget`, `capacity`. A survey or a cleanup is about one of these.
- An id is `<repository>:<source>#<id>`. It is never moved to another item and never used again.
- The state of an item is computed: built, in work, deferred with a reason and a date, dropped with a decision and a replacement, a note with nothing to build, or **open**, which is none of these.

## Opening a work

`works open` takes four parts. A small fix gives the first alone.

1. **Targets**: items, and lists where the work is about many things (151 branches, 40 screens). A list is stored as a set.
2. **Deliverables**: one row each, with one performer. The kind of work gives the rows it must have; for building: text, code, tests, measurement, review, release. A row without a performer is a gap, a row with two is an overlap. Both are refused, so an order to two people cannot open unclear.
3. **The search record**: for each deliverable, the closest thing that exists, or the places searched and the words used. "There is none" without places and words is refused.
4. **The trial**, only when the search found something that may already do it: the same input given to it, and what came back.

`works search` prepares the third part. For the given words it answers one line per repository the server knows, and the matching works and results. It answers with places to open, not with a verdict: in a trial, words alone found mostly noise, and a reader who opened the places found what was there.

## What the server compares

| compared | asks for an answer | is only shown |
|---|---|---|
| items | the same item has an open work, a finished result or a withdrawn work | an item above or below has one |
| lists | half or more of the shorter list is in the list of another work or result | fewer are shared |
| deliverables | the same kind of deliverable for the same item | the same words in another repository |

The answer is one of five, with a reference that can be opened: **join** the other work, **use** its result, do only the **rest**, **split** the deliverables, or do it **separately** with a reason. Another agent than the author reads the last one. No person's approval is needed.

A finished result is closed. It opens again for one of five reasons: something happened **after** it, a part was **omitted**, it is **wrong**, a decision it stands on **changed**, or it **conflicts** with another result. A question, or another opinion on the same facts, is not a reason. The new work covers that reason only.

A work about a list has a state for each row, done, open or not applicable, with its proof. Closing stamps the time and the commit it was true for. The next work on that list gets the open rows and the rows that changed since.

## Holding and handing over

- One holder at a time. A hold does not run out while its holder is at work. The server ends it when the session has ended or has gone silent, and says so.
- Each hold has a number that only grows. A late save with an older number is refused.
- The draft of the next brief is saved while the work is held. A client keeps a copy on its machine.
- Handing over is an event with a brief. Closing names the result of each deliverable, or says who took it over.
- Asking a person, waiting for something and blocking another work are events too.

## Replacing a design

When an edition of a design is replaced, or something is built anew, canon lists every item of the old one. Its author says of each: same, changed, split into others, or dropped. "Same" keeps its result and is not done again. "Dropped" names the decision. A merge that makes an item disappear without a line is refused.

A decision that changes an item lists the places that name the item, and their holders are told.

A changed wording asks for nothing. A changed meaning is marked by whoever changes it, and the works and scenarios of that item show "not looked at since" until somebody looks.

## Directives

A directive from outside, for example a message of the owner, is a reference with a state: in work, done, settled into an item, answered, nothing to do with a reason, or **open**. canon stores the reference and the state, never the text. A directive can ask for several things; each is followed on its own.

## Where it is stored

| what | where | why |
|---|---|---|
| opening, handing over, answers, closing | the records of the repository, one record each | they are the history |
| the holder, last activity, drafts, waiting | the server's database | drafts are saved every few minutes and would bury the records |
| a work not everyone may read | the server's database; the records hold its id and state | whoever reads the repository reads its records |
| a work of no repository | a records' repository without code | it is compared like any other |

Comparison runs over all repositories of a server. A work over several repositories is one work with a part for each. In a repository without a server a hold is known in that checkout alone, and the answer says so.

canon does not start or wake sessions, and knows no tool of its users by name. A client may keep its own ids: an imported id stays as it is.

## When the server does not answer

| stops | goes on |
|---|---|
| taking a hold, handing over | writing and committing code of a work already held |
| the comparison | writing a new work down: the client keeps it, sends it later, and is asked then |
| checks that ask the server | opening a pull request; the work is attached later |
| new states for readers | saving drafts on the machine; they are refused later if somebody took over |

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
5. **Reading:** what a product board needs, in one answer.
