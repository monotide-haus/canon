<!-- Generated from harness-support.json by `pack-docs render`. Do not edit by hand. -->

# What each harness gives the orchestrator

## What each harness gives you

| Harness | In-harness subagents | Isolation | Ask the human | Hooks | Skipped | Last reviewed |
| --- | --- | --- | --- | --- | --- | --- |
| <a id="harness-claude"></a>claude (`.claude`) | yes, a subagent tool; a child shares your environment, so pass the role in the task | a subagent can run in its own git worktree | yes, a question tool | yes, in the harness settings; `scripts/canon-retrieve-pre-dispatch.sh` is a sidecar, not installed | none | 2026-10-21 |
| <a id="harness-codex"></a>codex (`.agents`) | `verify`: none when #39 was filed; start the reviewer as a new `codex exec` run | none from canon: use a separate worktree you create | no in `codex exec`; ask in the chat | `verify` | in-harness spawn, unless a newer version provides it | 2026-10-21 |
| <a id="harness-omp"></a>omp (`.omp`) | yes, the task tool | `verify` | yes, an ask tool | yes | none | 2026-10-21 |
| <a id="harness-pi"></a>pi (`.pi`) | `verify`: assume none; start a new `pi` process | none from canon | `verify` | `verify` | in-harness spawn, isolation | 2026-10-21 |
