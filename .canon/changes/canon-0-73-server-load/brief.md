---
kind: feature
touches: []
---

# 바뀌지 않은 일은 서버가 다시 계산하지 않고, 들여오기는 커밋을 한꺼번에 받는다

Source: 이 저장소의 이슈 #476, #488.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "The server never opens the file. The `canon` it runs does, so the comparison exists once." ([저장소 전체의 일](docs/design/040-server.md#server-works)) | F1. 답은 여전히 canon이 만들고, 서버는 그 답을 간직했다가 다시 준다 | 없음 |
| "Every call of a session counts as a sign of life" (같은 절) | F1. 간직한 답을 받은 호출도 살아 있다는 표시로 남는다 | 없음 |
| "No bundle and no log holds their content" (같은 절, 비공개 일) | F1. 간직한 답은 서버의 메모리에만 있다 | 없음 |
| "Whoever keeps a board reads again only the works whose `movedAt` changed. A saved draft moves nothing." ([맡고 넘기기](canon/skills/reference/canon-works.md)) | F2. 초안, 맡기, 넘겨받기, 놓기에도 움직이는 값을 따로 둔다 | 다르다. `movedAt`만 보면 이 넷을 놓친다. 이 문장을 고치고 `movedAt`의 뜻은 그대로 둔다 |
| "`canon-server import` takes the settings and records of one commit and the commits those records name" ([들여오고 내보내기](docs/design/040-server.md#server-moving)) | F3. 가져오는 것은 같고, 한 번에 여러 개를 청한다 | 없음 |

| 남들의 방식 | 따르는가 |
|---|---|
| HTTP의 조건부 요청: 가진 답의 `ETag`를 보내면 304로 답한다 ([RFC 9110 15.4.5](https://www.rfc-editor.org/rfc/rfc9110#section-15.4.5)) | 따르지 않는다. 일마다 한 번인 요청이 그대로 남는다 |
| Kubernetes의 `resourceVersion`: 목록과 낱개에 비교할 값을 둔다 ([API Concepts](https://kubernetes.io/docs/reference/using-api/api-concepts/#resource-versions)) | F2가 따른다. 목록의 줄마다 값을 둔다 |
| git의 `fetch`: 한 번에 여러 커밋을 이름으로 청한다. 없는 이름이 있으면 전부 거절하고 그 이름을 말한다 ([git-fetch](https://git-scm.com/docs/git-fetch)) | F3이 따른다. 거절에 적힌 이름만 빼고 다시 청한다 |

## Intent

서버는 일을 읽을 때마다 canon을 새로 띄운다. 일이 약 3,500개인 서버에서 78분에 30,345번을 읽는 동안 쓰기는 약 300번이었고, 서버는 내내 프로세서 1.3개를 썼다. 초안이나 맡기는 목록에 표시가 없어, 클라이언트는 전부 다시 읽는다.

들여오기는 증거가 이름을 적은 커밋을 하나씩 받아, 2,204개에 1,096초가 걸렸다. GitHub App의 토큰은 한 시간이면 끝나서 더 큰 저장소는 들여올 수 없다.

## Desired outcome

==**답이 바뀌었을 리 없는 읽기는 canon을 띄우지 않고 같은 바이트로 답한다.**==

- 많은 일을 따라가는 클라이언트는 목록을 한 번 묻고, 값이 움직인 일만 읽는다.
- 들여오기는 커밋을 한 번에 여러 개씩 받고, 도중에 토큰이 끝나도 이어진다.

## User flow

1. F1 에이전트가 일을 읽는다 → 그 사이 바뀐 것이 없다 → 서버가 간직한 답을 준다
2. F2 여러 일을 따라가는 클라이언트가 목록을 읽는다 → 줄마다 있는 값을 전에 본 값과 비교한다 → ==**값이 다른 일만 읽는다**==
3. F3 운영자가 저장소를 들여온다 → 서버가 커밋을 묶어서 받는다 → 저장소가 온전히 생긴다

## Step detail

User names: `works.get`, `works.list`, `version`, `draftAt`, `movedAt`, `holder.seen`, `silent`, `missingCommits`

### F1 간직한 답

- 대상은 `works.get`의 성공한 답이다. 목록은 맡은 이가 부를 때마다 달라져 간직하지 않는다.
- 답이 무엇에 달렸는지는 canon이 말하고, 그것이 달라졌을 때만 canon을 띄운다.

| 답이 달린 것 | 다루는 법 |
|---|---|
| 그 일, 같은 항목의 다른 일, 물어본 마일스톤 | 쓰기마다 canon이 무엇을 바꿨는지 말하고, 거기 달린 답만 버린다 |
| 그 저장소의 항목, 시나리오, 설정, 코드 | 하나라도 달라지면 그 저장소의 답을 버린다. 리뷰나 지적은 뺀다 |
| 밖에서 온 기록, 말없이 끊긴 canon | 모두 버린다 |
| 날짜로 끝나는 권고 기간과 미룬 항목 | UTC로 날이 바뀌면 주지 않는다. 정책이 기록의 나이로 판정한 답은 간직하지 않는다 |
| 부른 이의 권한과 역할, 물은 내용, 출력 형식, 읽지 못한 저장소 | 모두 같을 때만 준다 |
| 맡은 이가 마지막으로 부른 때 | canon이 알려 준 자리에 서버가 채운다. 조용해진 초부터는 주지 않는다 |
| 한 세션에 한 번 하는 말: 일을 빼앗김, 항목이 바뀜 | 간직하지 않는다. 들을 말이 있을 세션의 첫 읽기는 canon이 답한다 |

- ==**비공개 일은 읽을 수 없는 이에게 답하지 않는다.**==
- 다시 뜬 서버는 비어 있다. 간직한 답은 합쳐 64 MiB까지다. 넘으면 오래 안 쓴 것부터 버린다.

### F2 움직임을 알려 주는 값

- 목록의 줄마다 `version`이 있다. 두 값이 다르면 `works.get`이 보여 주는 것이 달라졌다.
- 사건, 초안 저장, 맡기, 넘겨받기, 놓기에 움직인다. 다른 일이나 항목이 바뀌어 그 일의 답이 달라질 때도 움직인다.
- `holder.seen`은 저절로 움직이므로 값을 움직이지 않는다. 조용해졌다는 `silent`는 움직인다.
- 브랜치를 적은 일은 기본 브랜치에 커밋이 오기만 해도 움직이고, canon의 버전이 바뀌면 모든 값이 움직일 수 있다.
- 줄마다 `draftAt`도 있다. `works.get`이 보여 주는 초안의 시각이고, 초안이 없으면 빠진다.
- 새 기록은 없고 `movedAt`은 그대로다.

### F3 커밋을 묶어 받는 들여오기

- 아직 없는 커밋을 한 번에 256개까지 청한다. 없는 이름은 그것만 빼고 나머지를 묶은 채 다시 청한다. 이름 없이 거절하면 반씩 나눈다.
- `missingCommits`는 지금과 같다.
- 자격 증명은 코드 호스트에 말을 걸 때마다 새로 얻는다.

## Acceptance

- F1: 바뀐 것이 없으면 두 번째 읽기에 canon이 0번 뜨고, 답은 첫 번째와 바이트까지 같다. 78분의 요청 기록을 다시 돌리면 읽기의 80% 이상에 canon이 뜨지 않는다. ==**일에 관한 쓰기마다 그 뒤의 답이 새로 뜬 서버의 답과 같다.**==
- F1 실패 경로: 쓸 수 있는 이가 비공개 일을 읽은 뒤 읽기만 하는 이가 읽으면 제목이 없다. 맡은 이가 조용해지는 초에도 새로 뜬 서버와 답이 같다. 밖에서 기록이 와도, 날이 바뀌어도 같다.
- F2: 사건, 초안, 맡기, 넘겨받기, 놓기마다 그 일의 `version`이 움직이고 다른 일의 값은 그대로다. 초안을 저장하면 그 일의 `draftAt`도 움직이고 `movedAt`은 그대로다.
- F2 실패 경로: 맡은 이가 부르기만 하면 `version`은 그대로다.
- F3: 브랜치에 없는 커밋 300개를 적은 저장소가 다섯 번 이하의 요청으로 들어온다.
- F3 실패 경로: 둘이 코드 호스트에 없으면 `missingCommits`가 그 둘만 말한다. 도중에 토큰이 바뀌어도 끝난다. 코드 호스트가 답을 멈추면 저장소가 생기지 않고, 다시 하면 들어온다.

## Questions and assumptions

- 가정: 권한이 같은 토큰은 답을 함께 쓴다.
- 가정: 0.72로 돌아갈 때 옮길 것은 없다.

## Out of scope

- 클라이언트가 답을 간직하는 일, 바뀐 일만 고르는 거르개, 서버가 먼저 알리는 일.
- `works.get`이 아닌 읽기.
- 들여온 뒤 요청 하나가 이름을 적은 커밋.

Approved: journey 2026-12-29T06:58:35Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB00N7J3YA79HJ5X1V1BZWAD)" (delegated to orchestrator secretariat under policy sha256:deb3548354b1e366fd199674793adec3bd9305cd469e0430e4a0f80323a06f23 after review 01MB00N7J3YA79HJ5X1V1BZWAD) (code tree 1b096fd202c17571e05e20d8a0bec8cf0f4cae53) (brief sha256:08874a1f439bae537f7ae2fe84fd466ea97cfbdbca9e8214db8e18e664c94f68)
