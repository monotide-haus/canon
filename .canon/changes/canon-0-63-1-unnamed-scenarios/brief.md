---
kind: feature
touches: []
---
# A full test run names the scenarios it did not bind

Source: `monotide-haus/canon#222`.

## Materials

| sentence of the design (place) | this brief | difference and why |
|---|---|---|
| "a completion MUST be backed by the evidence set required by its policy and risk tier; absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure." ([Completion evidence](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1 | none: the gate judges as before; the author sees sooner what will go stale. |

The distance to HEAD is asked from git once for each commit. In this repository the latest evidence of 2,583 scenarios sits on 42 commits; in another, that of 2,544 scenarios sits on 164.

## Intent

User names: `evidence add-all`, `evidence add`, `max_commits_behind`.

`evidence add-all` records evidence for a scenario only when a test case in the report carries its id. A scenario whose tests carry no id is not recorded again, however often they pass. Its evidence ages until it passes the limit of commits (`max_commits_behind`), and then the gate fails for many scenarios at once. The run that left them out says nothing about them.

## Desired outcome

==**After a run, canon names every scenario with evidence that no case named, and says how old that evidence is.**==

## User flow

1. F1 A user records a full test run with `evidence add-all` → canon records as today and ==**lists the scenarios the run did not reach, oldest first.**==
2. F2 The user puts the id in a test's name → the next run records the scenario and no longer lists it.

## Step detail

### F1 The list

- It holds each scenario of the project that has evidence and that no case of any report named. A failed or skipped case names its scenario. A scenario that a brief holds back is already reported, so it is not listed here.
- Each entry says how many commits its latest evidence is behind. When git cannot say, the entry carries no number.
- The readable answer gives how many there are and the ten oldest. The JSON answer gives all of them.
- A run that records nothing new still gives the list. A refused run does not.
- ==**Nothing new is refused and nothing more is recorded.**==

### F2 After the fix

- A scenario leaves the list when a case names it. One recorded with `evidence add` stays listed, with its new distance.

## Acceptance

- F1: two scenarios have evidence and the report names one: the other is listed with its distance. ==**Today the answer does not mention it.**==
- F1 failure path: a scenario with no evidence is not listed.
- F1 failure path: when a case names every scenario with evidence, the list is empty and the readable answer has no line for it.
- F2: after the test carries the id, the next run does not list the scenario.
- F2 failure path: a scenario recorded with `evidence add` and still not named is listed with a distance of zero.

## Questions and assumptions

- Decision: list them; do not record them again from the cases of their last evidence. A test that was renamed or rewritten would then prove a scenario nobody checked against it.
- Assumption: a run of a part of the tests gives a long list, which is why the readable answer stays short.

## Out of scope

- A change to what the gate or `status` reports.
- Scenarios that have no test any more.
