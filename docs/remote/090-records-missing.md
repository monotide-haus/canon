# Records are missing after the git host was put back

When a canon server keeps the records on a git host, the host's state counts. If somebody puts the host back to an older state, writes that were answered as done are no longer in the records. The server keeps them aside, and every answer says so until the server's operator ends it.

```sh
canon records missing
canon records missing --json
```

Everybody who may read the repository can run it. It changes nothing.

## What it lists

`data.writes` has the missing writes, oldest first, each with the records it wrote. A record that could have stopped a change has a `mark`:

| `mark` | the record |
|---|---|
| `refusedReview` | a review that asked for a revision, or did not sign |
| `blockingFinding` | an open blocker |
| `withdrawnApproval` | a change that was deferred, dropped or reopened |
| `failingEvidence` | evidence, a divergence or a verification that says the behavior is not there |
| `rulesEdit` | an edit of the policy or the settings |

`data.kept` names the commits the server keeps the writes in. Without missing records every list is empty.

## What stops

`canon gate check` answers `unverifiable`, which fails, for each change that a missing record belongs to. Other changes are judged as usual. A missing record that belongs to no change, such as an edit of the policy, stops every change. `data.stopped` says which.

A delegated decision on such a change (`canon briefs approve --delegated`, and `findings settle` and `workflows retire` by a role) is refused with `RECORD_CORRUPT` until the server's operator has ended it. A person's own decision is not.

A pull request counts as linked to a change when only a missing write holds the link.

## How it ends

1. Have the records in `data.open` written again. These are the marked records of changes that are still open and have no newer one of their kind:
   - a review: any newer review of the same scenario, change or brief;
   - a finding: a newer one of the same change with the same severity and summary. Another finding does not count;
   - a withdrawn approval: a newer decision that defers, drops or reopens the change;
   - evidence, a divergence or a verification: a newer one of the same scenario, task or step, by the same role for evidence.
2. Look at the edits of the rules yourself. They are never in `data.open`, because they belong to no change.
3. The server's operator [ends it](070-records-host.md#the-host-was-put-back), with the commit that `data.kept` names. The server refuses while `data.open` has a record of that commit.

If the change itself is among the missing records, create it again first. If nobody wants it any more, drop it.
