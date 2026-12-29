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
| <a id="directive-event-answered"></a>`answered` | a decision, its authority and who took it, `resolution`, `settled_at`, and whether it confirms or overturns the answer before it | an answer ended it, or what there is will do; every stop on that number ends |
| <a id="directive-event-nothing"></a>`nothing` | a reason | there is nothing to do |
| <a id="directive-event-open"></a>`open` | a reason | it is open again: no earlier line and no work that finished earlier counts, and the stops on it stand again |
| <a id="directive-event-looked"></a>`looked` | an item, a work or a milestone | somebody looked at it since the decision was overturned; it changes no state |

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
| <a id="milestone-basis-subjects"></a>`subjects` | no item, and `links.canon` or `links.changes` | all subjects and changes are shipped |
| <a id="milestone-basis-works"></a>`works` | neither, and works name it or `links.chains` does | there is at least one work that was not withdrawn, and all are closed |
| <a id="milestone-basis-release"></a>`release` | none of these, and `links.release` | the tag is there |
| <a id="milestone-basis-nothing"></a>`nothing` | none of these | never: it is `unknown`, `nothing_to_count` |

## What waits for what

| who waits | for whom | written by | a circle of this kind |
| --- | --- | --- | --- |
| <a id="edge-depends-on"></a>a milestone | each milestone of its `dependsOn` | the owner of the roadmap: which thing must come first is a judgement | refused in one roadmap, shown across two |
| <a id="edge-wait"></a>a work | the work, item, milestone or directive of its `wait` | whoever works on it, at the moment he is stuck | refused between works (`DEPENDENCY_CYCLE`), else shown |
| <a id="edge-block"></a>the work that a `block` names | the work that says it | whoever holds the blocking work | refused (`DEPENDENCY_CYCLE`) |
| <a id="edge-requires"></a>a step of a workflow | each step of its `requires` | the author of the workflow | a problem of `workflows check` |
| <a id="edge-hands-to"></a>the step that is handed something | the step whose `handsTo` names it | the author of the workflow | a problem of `workflows check` |
| <a id="edge-member"></a>a milestone | the open works it is counted by, or that are about its items | computed | shown |
| <a id="edge-held-by-order"></a>an open work that nobody holds | each unfinished milestone that its own milestone depends on, unless the work serves that one too | computed | shown |

## What a reference leads to

| it is | when | what follows |
| --- | --- | --- |
| <a id="reference-here"></a>`here` | the thing is there and not over | the edge holds |
| <a id="reference-over"></a>`over` | the work is closed, the milestone done, the item built, the directive answered | nobody waits for it any more |
| <a id="reference-moved"></a>`moved` | a line says where it went, or an imported work had this id before | the edge goes to where it is now, and the answer names both ids |
| <a id="reference-left"></a>`left` | the work was withdrawn, or the item or milestone dropped | the edge holds and is shown with the reason: what was waited for will not come from there |
| <a id="reference-missing"></a>`missing` | the repository was read to its end and has no such id | refused (`REFERENCE_MISSING`) when a file names something of its own repository, and in a new record; else shown under that code |
| <a id="reference-not-read"></a>`not_read` | the repository is not ready, is not on the server, or the caller may not read it | nothing is refused; states that rest on it are `unknown`, and only a count is told |
| <a id="reference-outside"></a>`outside` | it is an address, or `where` and `ref` | canon does not look; a line about that number ends it |

## What ends a stop

| what happened | ends | how it is told |
| --- | --- | --- |
| <a id="stop-end-settled"></a>`works settle` on the stop | that stop | `settled`, with who, when, `resolution` and a reference |
| <a id="stop-end-outside"></a>a line `answered` or `nothing` about the number, not older than the stop | every `ask` and `wait` on that number, in every repository | `settled`, by the line |
| <a id="stop-end-computed"></a>the work it waits for closes and passed nothing on, the item is built, the milestone is done, the directive is done or answered | a `wait` on it | `settled`, by that work, item, milestone or directive |
| <a id="stop-end-blocker"></a>the blocking work closes and passed nothing on, or is withdrawn | its `block`s | the blocked work is freed |
| <a id="stop-end-passed"></a>the work it waits for, or that blocks, closes and passed deliverables on | nothing yet | the stop moves to every work that took one, and ends when all have closed |
| <a id="stop-end-time"></a>`until` passes | a `wait` with a time | `over`: it holds nobody up any more, and is listed until somebody settles it |
| <a id="stop-end-withdrawn"></a>the work it waits for is withdrawn | nothing | `WAITS_FOR_WITHDRAWN` |

## What moves

| what waited | moves when | to |
| --- | --- | --- |
| <a id="move-items"></a>an item of the work | the work delivered its code or text | `built`, unless another open work is about it |
| <a id="move-shares"></a>a share of a milestone | the last of its items is built | `earned` |
| <a id="move-milestone"></a>the milestone | its last share is earned | `done`, with the time of the last thing it is built by |
| <a id="move-works"></a>a work that waited for this one | this one closed and passed nothing on, or all that took from it closed | held up no more, unless another stop stands; the closing names it in `unblocked` |
| <a id="move-dependents"></a>a milestone that depends on that milestone | that one is done | its works can be next, and its forecast is computed anew |
| <a id="move-directives"></a>a directive settled into the items | each item was built since | `done` |

## What became of a promised day

| it reads | when | counted among the kept |
| --- | --- | --- |
| <a id="promise-never-set"></a>`never_set` | no target was ever set, whether it is done or not | no; counted by itself |
| <a id="promise-set-after-done"></a>`set_after_done` | it is done, and every target was written after its end | no |
| <a id="promise-undated"></a>`unknown` | the state of the milestone is `unknown`, or the history of the roadmap file was not read and no event says a day | no |
| <a id="promise-taken-back"></a>`taken_back` | the last word before its end, or until now, takes the promise back | no |
| <a id="promise-kept"></a>`kept` | done by the first target | yes |
| <a id="promise-kept-after-moving"></a>`kept_after_moving` | done by the last target written before its end, and after the first | no; with how far and how often it moved |
| <a id="promise-missed"></a>`missed` | done after the last target written before its end | no; with how late |
| <a id="promise-late"></a>`late` | not done, and the last target has passed | no |
| <a id="promise-at-risk"></a>`at_risk` | not done, not late, and there is a cause | not yet |
| <a id="promise-on-course"></a>`on_course` | not done, and none of these | not yet |

## What puts a day at risk

| cause | when | needs an estimate |
| --- | --- | --- |
| <a id="risk-late-dependency"></a>`late_dependency` | something it depends on, near or far, is late | no |
| <a id="risk-dependency-due-later"></a>`dependency_due_later` | something it depends on is promised for a later day than it is itself | no |
| <a id="risk-held-up"></a>`held_up` | one of the works it is counted by, or that are about its items, is held up | no |
| <a id="risk-forecast-after-target"></a>`forecast_after_target` | the high end of `eta` is after its target; `likely` when the low end is too | yes |
| <a id="risk-estimate-spent"></a>`overrun` | one of its works has been held for longer than the high end of its range | yes |
| <a id="risk-circle"></a>`circle` | it is in a circle | no |

## What changed

| row | then | now |
| --- | --- | --- |
| <a id="change-finished"></a>`finished` | counted, and not done | done |
| <a id="change-reopened"></a>`reopened` | done | counted, and not done |
| <a id="change-now-told"></a>`now_told` | there, and `unknown` | counted; those done since are `finishedMeanwhile` |
| <a id="change-no-longer-told"></a>`no_longer_told` | counted | `unknown` |
| <a id="change-added"></a>`added` | not there | there; those done already are told apart |
| <a id="change-dropped"></a>`dropped` | there | dropped, with the decision |
| <a id="change-gone"></a>`gone` | there | not there, and no line says where it went |
| <a id="change-begun"></a>`begun` | planned | in progress |
| <a id="change-went-back"></a>`went_back` | in progress | planned, or in progress with fewer shares earned |
| <a id="change-further"></a>`further` | in progress | in progress, and more shares are earned |
| <a id="change-same"></a>`same` | anything | none of these |

## What a repository answers

| it says | when | in the sums |
| --- | --- | --- |
| <a id="repository-answer-answered"></a>`answered` | it was read, for every moment that was asked | yes |
| <a id="repository-answer-began"></a>`began` | it was read; then it had no roadmap or none that could be computed | in the sums of now, not in those of the change |
| <a id="repository-answer-no-roadmap"></a>`no_roadmap` | it was read and has none | its works alone |
| <a id="repository-answer-not-answered"></a>`not_answered` | it was not ready in time, or does not read; with the reason and when it was last read | no |
| <a id="repository-answer-closed"></a>a count alone | the caller may not read it | no |

## The links of the chain

| from | to | how canon knows | typed, and why | when it is not there |
| --- | --- | --- | --- | --- |
| <a id="link-directive-item"></a>a directive | the items it became, or the works on it | a line `settled`, or `--directive` of a work | by whoever reads it: what words ask for is a judgement | `DIRECTIVE_NOT_TAKEN_UP` |
| <a id="link-item-function"></a>an item | the scenarios of a function | the brief of the change links the item, and its scenarios carry a step of its flow | no: the brief needs the link anyway | `ITEM_WITHOUT_SCENARIO` |
| <a id="link-item-milestone"></a>an item | the milestone it serves | `links.items` | by the owner of the roadmap: what a milestone is made of is the plan itself | `ITEM_WITHOUT_MILESTONE`, `MILESTONE_COUNTS_NOTHING` |
| <a id="link-function-milestone"></a>a function | its milestone | through the item its scenarios are below | no | that of the item |
| <a id="link-milestone-workflow"></a>a milestone | the workflows its changes go through, and the steps left | through the changes of its scenarios | no | `CHANGE_WITHOUT_WORKFLOW` |
| <a id="link-work-milestone"></a>a work | its milestone | through its items, else `--milestone` | only where no item says it | `WORK_UNPLACED` |
| <a id="link-workflow-work"></a>a step of a workflow | the work it was done in | canon writes `work` into the event when the session holds one | no | `STEP_WITHOUT_WORK` |
| <a id="link-work-code"></a>a work | its commits | the results of its closing; for a merged branch canon offers the commit | confirmed by whoever closes it | `WORK_CLOSED_UNVERIFIED` |
| <a id="link-code-release"></a>a commit | the release it went out in | the first tag that contains it | no | `CODE_NOT_RELEASED` |
| <a id="link-release-seen"></a>a release | that somebody saw it in use | evidence of validation, younger than the tag | by whoever looked: canon has no eyes | `RELEASE_NOT_SEEN` |

## What the audit lists

| code | it says | who mends it |
| --- | --- | --- |
| <a id="break-milestone-counts-nothing"></a>`MILESTONE_COUNTS_NOTHING` | it names nothing a state can be counted from; with the items its `design` names | the owner of the milestone |
| <a id="break-milestone-by-works"></a>`MILESTONE_BY_WORKS_ALONE` | it is counted by works, so its total grows with each | the owner of the milestone |
| <a id="break-milestone-by-release"></a>`MILESTONE_BY_RELEASE_ALONE` | only a tag says that it is done | the owner of the milestone |
| <a id="break-promise-never-set"></a>`TARGET_NEVER_SET` | it is not done and nobody promised a day | the owner of the milestone |
| <a id="break-slip-without-cause"></a>`SLIP_WITHOUT_CAUSE` | its day was moved later in the roadmap file, and nobody said why | whoever moved it |
| <a id="break-target-after-forecast"></a>`TARGET_AFTER_FORECAST` | its first day was set a day or more after the high end of the forecast at that time; with the reason | the owner of the milestone |
| <a id="break-estimate-missing"></a>`ESTIMATE_MISSING` | an open work of the milestone, or a milestone without works, has no estimate, so nothing after it has a computed end | whoever will do it |
| <a id="break-work-unplaced"></a>`WORK_UNPLACED` | an open work serves no milestone and says no reason | whoever holds it |
| <a id="break-item-without-milestone"></a>`ITEM_WITHOUT_MILESTONE` | an item is in work, or a directive was settled into it, and no milestone counts it | the owner of the roadmap |
| <a id="break-item-without-scenario"></a>`ITEM_WITHOUT_SCENARIO` | an item is built by a work alone, and nothing tests it | the owner of the item |
| <a id="break-directive-not-taken-up"></a>`DIRECTIVE_NOT_TAKEN_UP` | a number that was given is `open` | whoever keeps the directives |
| <a id="break-directive-one-sided"></a>`DIRECTIVE_ONE_SIDED` | a work names a directive that is settled into other items, or the other way round | whoever holds the work |
| <a id="break-change-without-workflow"></a>`CHANGE_WITHOUT_WORKFLOW` | a change of the milestone follows no workflow, in a repository that has some | the owner of the change |
| <a id="break-step-without-work"></a>`STEP_WITHOUT_WORK` | a step was recorded by a session that held no work, or several | nobody; it is counted |
| <a id="break-stop-stale"></a>`STOP_STALE` | a stop is `closed_before` or `silent` | whoever holds the work |
| <a id="break-waits-for-withdrawn"></a>`WAITS_FOR_WITHDRAWN` | a work waits for one that was withdrawn | whoever holds the waiting work |
| <a id="break-plan-cycle"></a>`PLAN_CYCLE` | a circle that no check could refuse | the owners of the things in it |
| <a id="break-reference-missing"></a>`REFERENCE_MISSING` | a reference to something a repository does not have | whoever wrote it |
| <a id="break-work-closed-unproven"></a>`WORK_CLOSED_UNVERIFIED` | a closed work names no result | whoever closed it |
| <a id="break-code-not-released"></a>`CODE_NOT_RELEASED` | a commit of a done milestone is in no tag, in a repository that has tags | whoever releases |
| <a id="break-release-not-seen"></a>`RELEASE_NOT_SEEN` | a released milestone has no evidence of validation since | the owner of the milestone |
| <a id="break-decision-unstated"></a>`DECISION_UNSTATED` | something rests on a decision nobody said the authority of | whoever recorded it |
| <a id="break-decision-provisional"></a>`DECISION_PROVISIONAL` | something rests on a provisional decision or an assumption | the person whose decision it is |
| <a id="break-decision-overturned"></a>`DECISION_OVERTURNED` | something rests on a decision that was taken otherwise since | the owner of what rests on it |

## Milestone events

| event | holds | says |
| --- | --- | --- |
| <a id="milestone-event-target-set"></a>`target_set` | `to`, `reason`, a decision, and `forecast_at_set` when there was one | the first day that was promised |
| <a id="milestone-event-target-slipped"></a>`target_slipped` | `from`, `to`, `reason`, `because`, a decision | another day, later or earlier, or none; one that is earlier counts no slip |
| <a id="milestone-event-health-declared"></a>`health_declared` | `health`, `note` | what the owner thinks of it: `on_track`, `at_risk`, `off_track` |
| <a id="milestone-event-estimated"></a>`estimated` | the fields of an estimate | how long a milestone will take that has no works yet |

## Planned and actual

| field | where it is | who writes it |
| --- | --- | --- |
| <a id="measure-estimate-raw"></a>`estimate_raw_min` | `open` or `estimate` of a work, `estimated` of a milestone | whoever will do it, once: only he can say what he thinks |
| <a id="measure-estimate-scaled"></a>`estimate_scaled_min` with `low` and `high` | the same record | canon |
| <a id="measure-scale-factor"></a>`scale_factor` | the same record | canon |
| <a id="measure-scale-source"></a>`scale_source`: `default_tenth` or `measured` | the same record, with `scale_basis`: the class and how many works | canon |
| <a id="measure-confirmed-by"></a>`confirmed_by` | the same record, or a later `estimate` with the same guess | whoever takes it on |
| <a id="measure-actual-active"></a>`actual_active_min` | `measured` of the work | the tool that ran the sessions |
| <a id="measure-tokens-total"></a>`tokens_total` | `measured` of the work | the tool that ran the sessions: fresh input, read and written cache and output, each once |
| <a id="measure-attribution"></a>`attribution`: `direct` or `prorated` | `measured` of the work | the tool that ran the sessions |
| <a id="measure-actual-elapsed"></a>`actualElapsedMin` | in no record: from the opening to the end | computed |
| <a id="measure-actual-wait"></a>`actualWaitMin`, with its parts | in no record: elapsed less active, laid over holds and stops | computed |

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
| <a id="work-event-open"></a>`open` | kind, title, targets, list, deliverables, search record, trial, directives, branches, the milestones it names or why none, the estimate, what was not compared, and for a finished result the reason to open it again |
| <a id="work-event-answer"></a>`answer` | the other work, one of the five answers, a reference, a reason |
| <a id="work-event-look"></a>`look` | what the second reader of a "separately" found |
| <a id="work-event-import"></a>`import` | everything another tool knew of a work: title, former ids, repositories, holder, number, draft, brief, questions, waits, how it ended |
| <a id="work-event-describe"></a>`describe` | of a work that was brought in: what `open` says, without the search record |
| <a id="work-event-search"></a>`search` | what was looked for, said after the opening: notes of the search record |
| <a id="work-event-place"></a>`place` | the milestones the work serves, or why none; it takes the place of what was said before |
| <a id="work-event-estimate"></a>`estimate` | a raw guess in minutes, the factor and where it came from, the range, and who confirmed it |
| <a id="work-event-hand-over"></a>`hand_over` | to whom, the brief, the rows left, the number of the hold; for a take-over the reason |
| <a id="work-event-ask-wait-block"></a>`ask`, `wait`, `block`, and `settle`, which ends one | whom, or what canon computes, or `where` and `ref` for something outside, or `until`; `settle` adds `settled_at`, `resolution`, a reference and a note |
| <a id="work-event-close"></a>`close` | the result of each deliverable, the state of each row, the time and commit it was true for, whether it is the current result, the works it unblocked, and each milestone it moved, before and after |
| <a id="work-event-measured"></a>`measured` | active minutes and tokens, up to when, whether they were measured for this work alone, and the tool that measured |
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

## What tracking took

| from | taken | not taken, and why |
| --- | --- | --- |
| <a id="prior-one-side"></a>[OSLC link guidance](https://docs.oasis-open-projects.org/oslc-op/link-guidance/v1.0/pn01/link-guidance.pdf) | a link is stored on one side, by what comes later, and the other side is a query | RDF and its protocols: there is one server and one format here |
| <a id="prior-cpm"></a>[Critical path method](https://en.wikipedia.org/wiki/Critical_path_method) | earliest and latest finish, the room between them, the longest path | sharing out of people and machines; a duration of zero where none is known |
| <a id="prior-pert"></a>PERT | a range in place of one number | three guesses for each task: nobody has them, so the range comes from what was measured |
| <a id="prior-reference-class"></a>[Reference class forecasting](https://en.wikipedia.org/wiki/Reference_class_forecasting) and [empirical Bayes](https://en.wikipedia.org/wiki/Empirical_Bayes_method) | a guess is corrected by how such guesses came out before; a class with few cases leans on the one above | a fixed number of cases from which on it counts |
| <a id="prior-burn-up"></a>Burn-down and velocity of agile teams | the burn-up, with scope and work done as two lines | story points, sprints and the burn-down: with one line, a plan that grew looks like a team that slowed down |
| <a id="prior-flow"></a>Kanban and Little's law | working and waiting are told apart; how old an open work is | limits for each person |
| <a id="prior-earned-value"></a>[Earned value](https://en.wikipedia.org/wiki/Earned_value_management), the 0/100 rule | no credit for a share until it is finished; all shares add up to the total | budgets and money; the 50/50 rule, which pays for beginning |
| <a id="prior-linear"></a>[Linear, milestones](https://linear.app/docs/project-milestones) and its project graph | a task is put on a milestone when it is made; not begun, begun and done told apart; growth of scope shown by itself; health declared with a date, beside the computed state, and marked when it is old | credit for what was only begun; a forecast from speed |
| <a id="prior-jira"></a>Jira plans | how many things have no estimate is said beside the number | levels each team renames; two formulas for one progress |
| <a id="prior-beads"></a>[Beads](https://github.com/steveyegge/beads) | a list of what can begin now, computed from what blocks | a database of its own |
| <a id="prior-paperclip"></a>Paperclip | one holder, no circles, silence is noticed | a default goal where none was given: it hides the gap |
| <a id="prior-factory"></a>Factory Workstreams | what waits for a person is computed and shown first | states that only a prompt asks an agent to keep |
| <a id="prior-hermes"></a>Hermes Agent | a change of the plan is a record and nothing is deleted | an agent that rewrites its own baseline |
| <a id="prior-grilling"></a>pstack and grill-me | a decision is written with its ground and what rests on it, before the work | decisions that live in a conversation alone |
| <a id="prior-requirements"></a>ISO/IEC/IEEE 29148, by its [public summary](https://sebokwiki.org/wiki/System_Requirements) | each requirement has an id, a source, a rationale and a way to verify it | its documents and their form |
| <a id="prior-life-cycle"></a>ISO/IEC/IEEE 15288, by public summaries | verified and validated are two things (`built`, `seen`); a baseline is kept when it changes | its processes |
| <a id="prior-configuration"></a>ISO 10007 and ISO 15489, by public summaries | a baseline is never overwritten: each change is a record with who, when and why | their forms |
| <a id="prior-reqif"></a>[ReqIF 1.2](https://www.omg.org/spec/ReqIF/About-ReqIF/) | nothing; an export can be added at the edge when somebody has to hand requirements over | as the form of the records: it carries snapshots between firms and knows no work, code or release |
| <a id="prior-formal"></a>TLA+ | the rules above are written so that they can be checked: a circle, a sum that adds up, one state for one snapshot; each is a property test | a model checker that every build needs |
| <a id="prior-postponement"></a>Last Planner | a day that moves is recorded with from, to and the reason, and the reasons are counted | meetings and weekly promises by crews |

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
