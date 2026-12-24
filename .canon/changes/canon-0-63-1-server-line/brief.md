---
kind: feature
touches: []
---
# Calls to a busy canon server wait in line, and each is answered

Source: a measurement of 0.63.0-rc.1 with a generated repository of 26,000 record files, 2,600 branches and 82,000 files. Design: [Storage](docs/design/server.md#storage).

## Intent

The server starts one canon for each call, however many calls come. In a large repository one `canon status` is six seconds of one CPU. Ten at once on one CPU each reached the 60 seconds a run gets, and none of the ten was answered. Ten `canon changes get` held 1.6 GiB of the pod's 2 GiB. People who move a large repository to the server would meet this on the first busy morning.

## Desired outcome

==**Calls that come together are answered one after the other instead of all failing together, and a call the server cannot take in time says that the server is busy.**==

- The server runs only as many calls at once as its container carries.
- A call that waits keeps its full time to run.
- Nothing has to be set for it.

## User flow

1. F1 Several agents call the server at once → the first ones run and the others wait in the order they came → ==**each gets its answer.**==
2. F2 A call waits longer than a minute for its turn → the server refuses it and says how long it waited → the agent runs the same command again.
3. F3 An operator chooses the size of the pod → the install page names measured times for the number of record files → the operator sets CPUs and memory.

## Step detail

### F1 The line

- ==**As many calls run at once as the container has CPUs.**== Where its memory limit does not hold that many at 256 MiB each, with one share left for the server and git, fewer run. At least one runs.
- The server reads both limits when it starts.
- There is one line for all repositories of a server. Who came first runs first.
- The 60 seconds of a run count from its start and no longer from the call's arrival.
- Writes to one repository still run one at a time, and reads of it share.
- Gate checks run beside other reads. Until now one gate ran at a time because it was thought to need much more memory; it holds 165 MiB, as `canon changes get` does.

### F2 The refusal

- A call waits in line for 60 seconds at most. With the 60 seconds of a run this is the two minutes the settings page asks a proxy to wait.
- The code is `UPSTREAM_UNAVAILABLE`, retryable, HTTP 503 with `Retry-After`.
- The message: `the server is busy: this call waited 60 seconds for its turn and was not run`. The hint: `run the same command again`.
- Nothing was run, so nothing was written.

### F3 The sizes

- The install page has a table: record files, limits, and the time of the last of ten reads and of ten writes.

## Acceptance

- F1: ==**four calls that come together to a server with one place, each a second long and with three seconds to run, are all answered.**== Failure: with the time counted from the arrival, the last one would be stopped.
- F1: a container with 32 CPUs and 2 GiB runs seven calls at once. Failure: a container with less memory than one share still runs one.
- F2: with one place taken for longer than the wait, the second call is refused with the message, the hint and `retryable`. Failure: a call that gave up leaves the line, and the next one gets the place.
- F3: the install page names the times for 10,000 and 26,000 record files.

## Questions and assumptions

- Should callers that ask the same at the same time share one run? Assumption: no. An answer may depend on role, actor and session, so ten agents would share nothing.
- Should the number of places be a setting? Assumption: no, the container's limits say it.
- Should a waiting client show that it waits? Assumption: no, not in this release; the refusal says it.
- Assumption: a client waits 150 seconds for every call, which 0.63.0 brings.

## Out of scope

- Making one run of canon faster.
- More than one server for the same records.
- A line for writes that is fair between repositories.

Approved: journey 2026-12-24T02:25:05Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAJXS1WWSEM9JDGM4P8C7MSE)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJXS1WWSEM9JDGM4P8C7MSE) (code tree b029ab4f864057689f1130506cb84ea330e1f303) (brief sha256:0127ed51a30ea4f2ef2bf994fddff61a1e581fc73867e8dd39dfc6ba650e8ad9)
