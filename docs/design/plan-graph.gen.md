<!-- Generated from plan-graph.json by `pack-docs render`. Do not edit by hand. -->

# Tables of the plan graph design

## The three things

| thing | what it is | where it comes from |
| --- | --- | --- |
| <a id="thing-item"></a>item | a section of a design, a screen, a scenario, or a standing subject such as the branches of a repository | read from the files that already hold it; nobody keeps a second list |
| <a id="thing-work"></a>work | targets, deliverables with one performer each, a search record, events | written by whoever opens it |
| <a id="thing-result"></a>result | a commit, evidence, a table, a decision, with what it covers and until when | attached when a work closes, or found by canon from the branch |

## What the server compares

| compared | asks for an answer | is only shown |
| --- | --- | --- |
| <a id="compared-items"></a>items | the same item has an open work, a finished result or a withdrawn work | an item above or below has one |
| <a id="compared-lists"></a>lists | half or more of the shorter list is in the list of another work or result | fewer are shared |
| <a id="compared-deliverables"></a>deliverables | the same kind of deliverable for the same item | the same words in another repository |

## Lines about items

| `event` | names | says |
| --- | --- | --- |
| <a id="item-event-same"></a>`same` | one item | only the name or the place changed; with the id itself, the item came back |
| <a id="item-event-changed-into"></a>`changed_into` | one item | another meaning, so another item |
| <a id="item-event-split"></a>`split` | two or more items | it is several now |
| <a id="item-event-dropped"></a>`dropped` | a decision, and what takes its place | it is not built |
| <a id="item-event-source-dropped"></a>`source_dropped` | a source and a decision | every item of that source is gone; it says nothing of one that stands in the design |
| <a id="item-event-deferred"></a>`deferred` | a day and a reason | it is put off until that day is over |
| <a id="item-event-note"></a>`note` | a reason | there is nothing to build |
| <a id="item-event-changed"></a>`changed` | a decision | it kept its id and means something else |
| <a id="item-event-looked"></a>`looked` | a work | whoever works on it looked at the changed item |

## Lines about directives

| `event` | names | says |
| --- | --- | --- |
| <a id="directive-event-settled"></a>`settled` | one or more items of the repository it is written in | these items are what it asks for |
| <a id="directive-event-answered"></a>`answered` | a decision | an answer ended it, or what there is will do |
| <a id="directive-event-nothing"></a>`nothing` | a reason | there is nothing to do |
| <a id="directive-event-open"></a>`open` | a reason | it is open again: no earlier line and no work that finished earlier counts |

## A directive settled into items

| the items | the directive |
| --- | --- |
| <a id="settled-in-work"></a>one is in work | `in_work` |
| <a id="settled-unknown"></a>of one nobody can say where it went, or it was not read | `unknown` |
| <a id="settled-dropped"></a>all are dropped | `open`, with what takes their place beside it |
| <a id="settled-nothing"></a>all but the dropped ones have nothing to build | `nothing` |
| <a id="settled-done"></a>none is open or put off, and each item the line names was built since, or something below it was | `done` |
| <a id="settled-settled"></a>anything else | `settled` |

## What a milestone is counted from

| basis | the milestone names | done when |
| --- | --- | --- |
| <a id="milestone-basis-items"></a>`items` | `links.items` | every share is earned, and there is at least one |
| <a id="milestone-basis-works"></a>`works` | no item, and works name it or `links.chains` does | there is at least one work that was not withdrawn, and all are closed |
| <a id="milestone-basis-subjects"></a>`subjects` | neither, and `links.canon` or `links.changes` | all subjects and changes are shipped |
| <a id="milestone-basis-release"></a>`release` | none of these, and `links.release` | the tag is there |
| <a id="milestone-basis-nothing"></a>`nothing` | none of these | never: it is `unknown`, `nothing_to_count` |

## What waits for what

| who waits | for whom | written by | a circle of this kind |
| --- | --- | --- | --- |
| <a id="edge-depends-on"></a>a milestone | each milestone of its `dependsOn` | the owner of the roadmap: which thing must come first is a judgement | refused in one roadmap, shown across two |
| <a id="edge-wait"></a>a work | the work, item, milestone or directive of its `wait` | whoever works on it, at the moment he is stuck | refused between works, else shown |
| <a id="edge-block"></a>the work that a `block` names | the work that says it | whoever holds the blocking work | refused |
| <a id="edge-requires"></a>a step of a workflow | each step of its `requires` | the author of the workflow | a problem of `workflows check` |
| <a id="edge-hands-to"></a>the step that is handed something | the step whose `handsTo` names it | the author of the workflow | a problem of `workflows check` |
| <a id="edge-member"></a>a milestone | the open works it is counted by, or that are about its items | computed | shown |
| <a id="edge-held-by-order"></a>an open work | each unfinished milestone that its own milestone depends on, unless the work serves that one too | computed | shown |

## What a reference leads to

| it is | when | what follows |
| --- | --- | --- |
| <a id="reference-here"></a>`here` | the thing is there and not over | the edge holds |
| <a id="reference-over"></a>`over` | the work is closed, the milestone done, the item built, the directive answered | nobody waits for it any more |
| <a id="reference-moved"></a>`moved` | a line says where it went, or an imported work had this id before | the edge goes to where it is now, and the answer names both ids |
| <a id="reference-left"></a>`left` | the work was withdrawn, or the item or milestone dropped | the edge holds and is shown with the reason: what was waited for will not come from there |
| <a id="reference-missing"></a>`missing` | the repository was read to its end and has no such id | refused in the repository's own files and in a new line; else shown (`REFERENCE_MISSING`) |
| <a id="reference-not-read"></a>`not_read` | the repository is not ready, is not on the server, or the caller may not read it | nothing is refused; states that rest on it are `unknown`, and only a count is told |
| <a id="reference-outside"></a>`outside` | it is an address, or `where` and `ref` | canon does not look; a line about that number ends it |

## What ends a stop

| what happened | ends | how it is told |
| --- | --- | --- |
| <a id="stop-end-settled"></a>`works settle` on the stop | that stop | `settled`, with who, when, `resolution` and a reference |
| <a id="stop-end-outside"></a>a line `answered` or `nothing` about the number, not older than the stop | every `ask` and `wait` on that number, in every repository | `settled`, by the line |
| <a id="stop-end-computed"></a>the work it waits for closes, the item is built, the milestone is done, the directive is done or answered | a `wait` on it | `settled`, by that work, item, milestone or directive |
| <a id="stop-end-blocker"></a>the blocking work closes or is withdrawn | its `block`s | the blocked work is freed |
| <a id="stop-end-time"></a>`until` passes | a `wait` with a time | `over`: it holds nobody up any more, and is listed until somebody settles it |
| <a id="stop-end-withdrawn"></a>the work it waits for is withdrawn | nothing | `WAITS_FOR_WITHDRAWN` |

## What moves

| what waited | moves when | to |
| --- | --- | --- |
| <a id="move-items"></a>an item of the work | the work delivered its code or text | `built`, unless another open work is about it |
| <a id="move-shares"></a>a share of a milestone | the last of its items is built | `earned` |
| <a id="move-milestone"></a>the milestone | its last share is earned | `done`, with the time of the last thing it is built by |
| <a id="move-works"></a>a work that waited for this one | this one closed | held up no more, unless another stop stands |
| <a id="move-dependents"></a>a milestone that depends on that milestone | that one is done | its works can be next, and its forecast is computed anew |
| <a id="move-directives"></a>a directive settled into the items | each item was built since | `done` |

## Where each thing is stored

| what | where | why |
| --- | --- | --- |
| <a id="stored-events"></a>opening, answers, handing over, asking, waiting, blocking, closing | the records of the repository, one record each | they are the history, and a lost database must not forget a question put to a person |
| <a id="stored-drafts"></a>the holder, last activity, drafts | the server's database | drafts are saved every few minutes and would bury the records |
| <a id="stored-private-work"></a>a work not everyone may read | the server's database and its backup folder; the records hold its id, its state and the time, with `private` as the actor | whoever reads the repository reads its records |
| <a id="stored-no-repository"></a>a work of no repository | a records' repository without code | it is compared like any other |

## What stops and what goes on

| stops | goes on |
| --- | --- |
| <a id="offline-hold"></a>taking a hold, handing over, after the client tried again for five minutes | writing and committing code of a work already held; its brief and draft are read from a copy on the machine |
| <a id="offline-comparison"></a>the comparison | writing a new work down: the client keeps it, sends it later, and is asked then |
| <a id="offline-checks"></a>checks that ask the server | opening a pull request; the work is attached later |
| <a id="offline-states"></a>new states for readers | saving drafts on the machine; they are refused later if somebody took over |

## Databases considered and rejected

| considered | why not |
| --- | --- |
| <a id="database-considered-server-database"></a>a database owned by the server process | the comparison would exist twice, or the server would have to link canon's storage, which it does not do |
| <a id="database-considered-file-per-work"></a>a file for each work | no search in the text, and half-made states after a kill |
| <a id="database-considered-database-server"></a>a database server | everybody who runs a canon server would have to run one more thing |

## The database after a loss

| part of the database | after a loss |
| --- | --- |
| <a id="database-loss-records"></a>works, targets, lists, results, items, lines about directives, text index | read again from the records and the code |
| <a id="database-loss-holds"></a>holds since the last hand-over, drafts, last activity | gone; the client still has its own drafts |
| <a id="database-loss-private-works"></a>the content of private works | read again from the backup folder |

## Work events

| event | says |
| --- | --- |
| <a id="work-event-open"></a>`open` | kind, title, targets, list, deliverables, search record, trial, directives, branches, the milestones it names or why none, what was not compared, and for a finished result the reason to open it again |
| <a id="work-event-answer"></a>`answer` | the other work, one of the five answers, a reference, a reason |
| <a id="work-event-look"></a>`look` | what the second reader of a "separately" found |
| <a id="work-event-import"></a>`import` | everything another tool knew of a work: title, former ids, repositories, holder, number, draft, brief, questions, waits, how it ended |
| <a id="work-event-describe"></a>`describe` | of a work that was brought in: what `open` says, without the search record |
| <a id="work-event-search"></a>`search` | what was looked for, said after the opening: notes of the search record |
| <a id="work-event-place"></a>`place` | the milestones the work serves, or why none; it takes the place of what was said before |
| <a id="work-event-hand-over"></a>`hand_over` | to whom, the brief, the rows left, the number of the hold; for a take-over the reason |
| <a id="work-event-ask-wait-block"></a>`ask`, `wait`, `block`, and `settle`, which ends one | whom, or what canon computes, or `where` and `ref` for something outside, or `until`; `settle` adds `settled_at`, `resolution`, a reference and a note |
| <a id="work-event-close"></a>`close` | the result of each deliverable, the state of each row, the time and commit it was true for, and whether it is the current result |
| <a id="work-event-withdraw"></a>`withdraw` | the reason |

## Methods tried

| method | overlaps found | unrelated pairs hit |
| --- | --- | --- |
| <a id="tried-similar-text"></a>similar text | 3 of 19 | measured another way |
| <a id="tried-same-item"></a>the same item | 9 of 19 | 3.2% |
| <a id="tried-above-or-below"></a>the same item or one above or below | 12 of 19 | 8.2% |
| <a id="tried-search-record"></a>of the 7 left: a search record written by an agent that did not know | 4 of 7 | asks nothing by itself |
| <a id="tried-lists-as-sets"></a>of the 3 left: lists compared as sets | 1 of 3 | not measured |
| <a id="tried-repository-line"></a>of the 2 left: one line for each repository | 1 of 2 | not measured |
| <a id="tried-new-names"></a>new names in the code compared with other repositories | 0 of 7 | 1.7% of commits |

## Structures from other fields

| structure | field | left out |
| --- | --- | --- |
| <a id="field-new-fact"></a>a finished matter needs a new fact to be opened again | courts | deadlines; binding only the parties |
| <a id="field-search-record"></a>the record of a search, also when it found nothing | patent examination | long duties of disclosure; cutting by class |
| <a id="field-known-by-parts"></a>the same thing is known by its parts, not its name | registries of substances | a central authority |
| <a id="field-try-first"></a>try what exists on the same input first | health insurance | a committee for each case |
| <a id="field-row-stamp"></a>a state for each row, and a stamp | aircraft maintenance | certificates |
| <a id="field-one-performer"></a>one performer for each deliverable | construction | silence as acceptance |
| <a id="field-old-article"></a>where every old article went | codification of law | dates of commencement |
