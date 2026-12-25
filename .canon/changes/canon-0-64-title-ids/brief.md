---
kind: feature
touches: []
---
# A test proves every scenario its title starts with

Source: monotide-haus/canon#426.

## Intent

One test can prove several scenarios, and its author puts all their ids at the start of its title. `canon evidence add-all` reads the first id alone. The others get no record and no line in the output, so their older records go stale and the gate stays red without saying why.

## Desired outcome

==**Every scenario id a test's title starts with gets a record, and each one that gets none is named.**==

## User flow

1. F1 A user runs `canon evidence add-all` on a report with a test whose title starts with several ids → ==**each of these scenarios gets a record of that test**==, and an id that is not indexed is named as skipped.
2. F2 A title starts with one id and mentions another one later → only the first one gets a record, as today.

## Step detail

### F1 Several ids

- The ids stand next to each other, with only spaces and commas between them. The second and later ones are written with dots.
- A Cucumber scenario with a tag for each of several scenarios counts for all of them.
- ==**A failure of the test counts against every scenario it names.**==
- `canon evidence add --scenario` finds the test by any of the ids.

### F2 A mention

- Any other word between two ids makes the second one a mention.

## Acceptance

- F1: ==**a title with three ids, separated by a space and by a comma, gives three records.**== Failure: an id in the list that is not indexed is named and skipped, and the others are recorded.
- F2: Failure: a passing or failing test that only mentions a scenario leaves it without a record.

## Questions and assumptions

- Decision: a record for each id. Rejected: naming the ids that were read and not recorded, because the author then has to split a test that proves both.
- Decision: a later id written with underscores, as in the name of a test function, stays a mention. There a number after two words looks the same as an id.
- A title that already has two ids side by side now counts for both. If that test fails, the second scenario turns red as well.

## Out of scope

- Records already written.

## Materials

| The design says | This brief | Difference, and why |
|---|---|---|
| [Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence) | a scenario gets the evidence of each test that names it as its own | none |
| `evidence.add.22`: a case binds only to its own leading id, never to one it mentions | the ids at the start of a title are all its own | wider: the scenario said nothing of several ids at the start |

Approved: journey 2026-12-25T09:38:45Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAP55WMRQW94BPFY4YMZCQRW)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAP55WMRQW94BPFY4YMZCQRW) (code tree 56a09b3803323e4954a2606fcddcab2f11e077bd) (brief sha256:8e6fde837fa3798066484e64ffe5475124c09085ec668053d194046669c52501)
