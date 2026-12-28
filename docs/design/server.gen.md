<!-- Generated from server.json by `pack-docs render`. Do not edit by hand. -->

# Tables of the server design

## Before and now

| before (0.51 to 0.62) | now | why |
| --- | --- | --- |
| <a id="replaces-checkout-copy"></a>Each checkout holds a copy of the records, synced and published with git | the server keeps the records, and no checkout has a copy | a client without a checkout could do nothing, and copies went stale |
| <a id="replaces-records-branch"></a>A records branch per product branch, and `canon remote land` after a merge | links on a change, no landing | a missed landing lost records |
| <a id="replaces-git-host"></a>Records in a git host beside a thin token server | the server stores and judges records itself, and can keep them on a git host | clients no longer speak git; the host is where the records are safe, and it judges nothing |
| <a id="replaces-token-exchange"></a>Exchanging an identity token for a git token | the identity itself is checked on each request | there is no git token to hand out |
| <a id="replaces-guides"></a>the guides under `docs/remote/` | [rewritten](../remote/README.md) for this design | they described the removed mode |

## What was taken and left out

| system | taken | left out, and why |
| --- | --- | --- |
| <a id="prior-art-attachments"></a>Linear attachments, Jira remote links | a link is keyed by record and URL; adding it twice updates it | free-form metadata: nobody reads it yet |
| <a id="prior-art-jira-edits"></a>Jira edits | 409 when two edits meet | last writer wins: a brief is approved word for word |
| <a id="prior-art-github-checks"></a>GitHub Checks and Apps | a verdict is posted on a commit from outside git; an app is created from a manifest | one shared app: each installation owns its own |
| <a id="prior-art-gerrit"></a>Gerrit | record history as git commits on the server; a vote outlives a commit that leaves the code alone | its "same diff" test: canon compares the code itself |
| <a id="prior-art-sonarqube"></a>SonarQube | the state of processing is apart from the verdict; "none" is not a pass | a queue to poll |
| <a id="prior-art-buildkite-lfs"></a>Buildkite, Git LFS | a report's bytes travel with the commit's name; a file is `PUT` under its hash | skipping invalid results: it can hide a failure |

## Gate verdicts

| verdict | when |
| --- | --- |
| <a id="verdict-pass-fail"></a>`pass`, `fail` | the commit and the records could be read |
| <a id="verdict-unverifiable"></a>`unverifiable` | a commit is not there or the code host does not answer; it fails |
| <a id="verdict-none"></a>`none` | no change is linked, and the range, when one is given, raises no workflow trigger: nothing was judged, and nothing is blocked |

## What a commit gets as an answer

| the commit | answer |
| --- | --- |
| <a id="commit-answer-present"></a>present or fetched | judged |
| <a id="commit-answer-missing"></a>GitHub says it does not exist | `COMMIT_NOT_FOUND`, nothing recorded; old evidence naming it keeps its verdict, and the gate warns |
| <a id="commit-answer-no-answer"></a>not on the mirror, or no answer | 503, ask again, nothing recorded; a mirror may lag, so it proves no absence |

## Callers and their proof

| caller | proof | may |
| --- | --- | --- |
| <a id="caller-agent"></a>agent | a token per host, stored hashed, made for named repositories, read-only or not; a write needs actor and role, a read neither | everything but a direct approval, within the token's repositories; it relays a person's answer |
| <a id="caller-person"></a>person | the ID token of a single sign-on in front of the server: signature, issuer, audience and expiry are checked on each request | read; approve if their `sub` is on the approvers list |
| <a id="caller-ci"></a>CI | GitHub's identity token | read, add evidence and ask for the gate, for its own repository |
| <a id="caller-pod"></a>pod | the identity token its platform binds to it, of an issuer and a namespace the settings list | what an agent may but `purge --kind run`, for the repositories of its namespace |
