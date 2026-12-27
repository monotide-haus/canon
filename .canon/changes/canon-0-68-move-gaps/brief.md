---
kind: feature
touches: []
---

# 서버로 옮기는 길의 빈틈 네 가지를 막는다

Source: 이 저장소의 이슈 #446, #447, #448, #449. 설계: [The canon server](docs/design/server.md#server).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "Start the server on an empty volume with the same settings. It fetches the records by itself." (`docs/remote/records-host.md`, The volume is lost) | F1. 가져오는 동안의 모든 호출에 다시 시도할 수 있는 503으로 답한다 | 더한다. 지금은 `REPOSITORY_NOT_FOUND`와 `import`하라는 안내가 나가, 안내를 따른 운영자가 새 기록 위에 옛 기록을 가져오려 한다 |
| "The repository is closed until `canon-server open`: every call on it, a read too, is refused with `MOVING_IN`" ([설계](docs/design/server.md#server-moving)) | F1. 같은 모양으로 거절하고 사유만 따로 둔다 | 맞춘다. 클라이언트가 기다리고 다시 보내는 길이 이미 있다 |
| "It refuses a repository the server already has." ([설계](docs/design/server.md#server-moving)) | F1. git host에 기록이 있는 저장소의 `import`는 폴더가 비어 있어도 거절한다 | 바꾸지 않는다 |
| "The `atip` crate derives routes, methods, errors and the OpenAPI document from canon's operation list. A second, hand-written API was rejected" ([설계](docs/design/server.md#server-http)) | F2. 여러 글 읽기도 `texts get` 한 operation이고 서버 route도 거기서 나온다 | 맞춘다. 새 operation을 만들지 않는다 |
| "Keep the `skills:` block the file had ... Then run `canon init` and `canon skills-install` in the checkout and commit what they change." (`docs/remote/connect.md`, 2) | F3. 커밋한 블록이 저장소의 formatter 검사를 통과하고 다음 `init`이 되돌리지 않는다 | 더한다 |
| "Records in the layout of an earlier canon are moved before the first commit." ([설계](docs/design/server.md#server-moving)) | F4. 옮기면서, 이름만 다른 똑같은 기록은 하나로 둔다. 내용이 다른 것은 두고 이름을 알린다 | 더한다. 지금은 `import`가 `ok`로 답하고 gate에 위반 하나가 는다 |

## Intent

제품 저장소를 서버로 옮기는 예행에서 네 가지가 걸렸다. 잃은 volume을 채우는 동안 저장소가 없다고 답하고, 글 수백 개를 읽으려면 그만큼 호출해야 하고, `init`이 쓴 블록이 formatter 검사에 실패하고, 옮긴 뒤 gate의 위반이 하나 늘어난다.

## Desired outcome

==**옮기는 동안과 옮긴 뒤에, 사람이 까닭을 찾아 헤매거나 해서는 안 될 일을 하지 않는다.**==

- 기록을 가져오는 동안에는 기다리면 된다고 답한다.
- CI는 `.feature` 파일 420개를 한 번의 호출로 읽는다.
- `init` 뒤에 formatter 검사가 그대로 통과한다.
- 옮기기 전과 뒤의 gate 결과가 같거나, 다른 까닭이 답에 있다.

## User flow

1. F1 운영자가 volume을 잃고 빈 `data`로 서버를 켠다 → 서버가 기록을 가져오는 동안 호출이 온다 → ==**git host에서 기록을 가져오는 중이라는 503을 받고, 다 가져온 뒤에는 평소대로 답한다.**==
2. F2 CI가 id 여러 개를 `texts get`에 한 번에 준다 → 물은 순서대로 id마다 결과 하나가 온다.
3. F3 담당자가 `canon init`을 하고 formatter 검사를 돌린다 → 통과한다 → 다시 `init`해도 바뀌는 것이 없다.
4. F4 운영자가 이름만 다른 똑같은 기록이 있는 저장소를 `import`한다 → 한 번만 남고 답이 그 수를 센다.

## Step detail

User names: `canon-server`, `serve`, `import`, `export`, `migrate`, `status`, `texts get`, `texts list`, `texts put`, `canon init`, `AGENTS.md`, `gate check`, `records.repositories`, `data`, `REPOSITORY_NOT_FOUND`, `UPSTREAM_UNAVAILABLE`, `MOVING_IN`, `RECORDS_FETCHING`, `RECORDS_FETCH_FAILED`, `TEXT_NOT_FOUND`, `TEXT_INVALID`, `RECORD_MISNAMED`, `.feature`, `--input`, `--limit`, `--cursor`, `error`, `texts`

### F1 기록을 가져오는 중

- 설정의 `records.repositories`에 있고 폴더가 아직 없는 저장소의 모든 호출은 `UPSTREAM_UNAVAILABLE`, 503, 다시 시도 가능이고 사유는 `RECORDS_FETCHING`이다. 말은 git host에서 가져오는 중이라는 것이고 `import`를 말하지 않는다.
- 가져오기가 실패했으면 사유가 `RECORDS_FETCH_FAILED`이고 역시 다시 시도할 수 있다. 원인은 운영자의 로그에 있고 답에는 없다. 서버는 1분마다 다시 가져온다.
- 클라이언트는 `MOVING_IN`처럼 다룬다. 기다리는 명령은 기다리고, 보관하는 호출은 보관한다.
- 설정에 없는 이름과, git host에 기록이 없다고 확인된 이름은 지금처럼 `REPOSITORY_NOT_FOUND`다.
- git host에 기록이 있는 저장소의 `import`는 지금처럼 거절한다.

### F2 여러 글을 한 번에

- `texts get`은 id 여러 개를 인자로 받거나 `--input`의 배열, NDJSON으로 받는다.
- 답의 `texts`는 물은 순서대로다. 읽지 못한 id는 그 자리에 `error`가 있고 호출은 성공한다. 없는 id는 `TEXT_NOT_FOUND`, UTF-8이 아닌 글은 `TEXT_INVALID`다.
- 한 페이지에는 글의 본문이 8 MiB까지 담긴다. 넘으면 다음 페이지가 있고 다른 목록 읽기처럼 `--cursor`로 잇는다. `--limit`으로 개수를 줄일 수 있다.
- id 하나를 인자로 준 호출의 답과 실패는 지금과 같다.
- 서버를 쓰는 저장소에서도 요청은 한 번이다.

### F3 formatter가 두는 블록

- `init`이 쓰는 canon 블록은 Prettier와 oxfmt가 바꾸지 않는다. 파일을 쓰는 저장소의 블록과 서버를 가리키는 저장소의 블록이 모두 그렇다.
- 옛 블록이 있는 저장소는 `init`이 한 번 다시 쓴다. formatter가 이미 고친 블록은 다시 쓰지 않는다.

### F4 이름만 다른 똑같은 기록

- 이름이 내용과 맞지 않는 파일은 `migrate`와 `import`가, 같은 내용이 제 이름으로 원장에 있을 때만 지우고, 그 기록은 남는다. 지운 것은 다른 겹친 기록과 함께 센다.
- ==**그 내용을 가진 것이 하나뿐인 기록은 지우지 않는다.**==
- 이름이 내용과 맞지 않고 같은 것이 ledger에 없는 evidence 파일은 잘린 파일과 구별할 수 없으므로 `migrate`와 `import`가 멈추고 그 파일을 말한다. 그 밖의 그런 기록은 두고, `RECORD_MISNAMED` 알림이 그 파일을 말한다. `import`의 답에도 있다.

## Acceptance

- F1: 빈 `data`로 켠 서버에 `status`를 물으면 503 `RECORDS_FETCHING`이 오고, 다 가져온 뒤에는 성공한다. ==**지금은 `REPOSITORY_NOT_FOUND`다.**==
- F1 실패 경로: git host가 답하지 않으면 `RECORDS_FETCH_FAILED`이고 로그에 원인이 있다. 설정에 없는 이름은 `REPOSITORY_NOT_FOUND`다. git host에 기록이 있는 동안의 `import`는 거절된다.
- F2: 420개, 2.3 MB를 물으면 한 번에 모두 온다. 지금은 `BATCH_UNSUPPORTED`다.
- F2 실패 경로: 가운데 없는 id가 하나 있어도 호출은 성공하고 그 자리만 `error`다. 8 MiB를 넘게 물으면 다음 cursor가 온다.
- F3: `init`한 `AGENTS.md`를 두 formatter가 그대로 둔다. 다시 `init`하면 바뀌지 않는다.
- F3 실패 경로: 블록 밖의 글은 한 바이트도 바뀌지 않는다.
- F4: 겹친 기록이 있는 저장소를 `import`하면 gate의 위반이 옮기기 전과 같고 답이 지운 수를 센다.
- F4 실패 경로: 내용이 다른 파일과, 같은 내용이 그것 하나뿐인 파일은 남고 답에 이름이 나온다.
- F4 실패 경로: 둘 다 이름이 틀리면 둘 다 남는다. 답에 둘 다 이름이 나오고, 하나도 지우지 않는다.

## Questions and assumptions

- Assumption: #447의 여러 글 읽기는 쓰기의 batch와 답의 모양이 다르다. 쓰기의 batch는 첫 실패에서 멈추는데, 읽기는 없는 id 하나가 나머지를 막지 않아야 한다.
- Assumption: 지금 batch를 받는 읽기는 없다. 여러 id를 받는 목록 읽기처럼 `--limit`과 `--cursor`로 나눈다. 다만 개수의 기본 상한은 두지 않는다. 420개가 한 번에 와야 하기 때문이다.
- Assumption: 다른 저장소의 works 비교에서 아직 가져오지 못한 저장소를 말하는 것은 이 변경이 고치지 않는다.

## Out of scope

가져오기를 더 빠르게 하는 것. `texts put`의 batch를 바꾸는 것. formatter 설정을 canon이 쓰는 것. 이름이 틀린 기록의 이름을 고쳐 주는 것.

Approved: journey 2026-12-27T07:24:50Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAV5MEJXB6S23DPZGNG3BA3N)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAV5MEJXB6S23DPZGNG3BA3N) (code tree 36cd4fd33e94059e0d2ffe97fe378ee3815bcd89) (brief sha256:a90dc6562b2e193ccfa78016d6225b47cb001fd2d2ba78137a290fb41dc739d0)
