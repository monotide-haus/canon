---
kind: feature
touches: []
---

# 다른 변경이 대신한 변경을 사람 이름으로 닫지 않고 적는다

Source: 이 저장소의 이슈 #450. 설계: [Links and the gate](docs/design/server.md#change-links).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A link can also name another change, the one that replaced this one, with the reason." ([Links and the gate](docs/design/server.md#change-links)) | F1, F2. `changes link`와 `changes unlink`가 다른 변경도 대상으로 받는다 | 없음 |
| "The human-only rule" (`crates/canon-cli/src/change_state.rs`의 모듈 설명): `defer`, `drop`, `reopen`은 사람의 결정이다 | F1. 대신했다는 사실만 적고 닫지 않는다 | 없음. 닫는 일은 지금처럼 `changes drop`이다 |
| 링크의 대상은 풀 리퀘스트, 브랜치, 커밋의 URL이다 (`crates/canon-cli/src/links.rs`) | F1. 대상이 변경인 것은 같은 `links.json`의 `replacedBy` 목록에 둔다 | `links` 목록에는 넣지 않는다. `gate check --pull-request`, 잃은 쓰기를 찾는 `records missing`, 링크를 보여 주는 화면이 그 목록의 항목을 모두 URL로 읽는다. 새 기록 종류는 만들지 않는다 |

## Intent

승인받은 변경의 설계를 나중에 승인받은 변경이 통째로 바꾸면, 앞의 변경은 끝없이 열린 일로 남는다. `changes drop`과 `defer`는 사람의 결정을 적는 명령이라 그런 결정을 내린 사람이 없으면 적을 것이 없다. 또 승인이 그대로 선다는 경고와 승인이 무효라는 거절이 같은 코드라, 경고를 거절로 읽는 일이 생겼다.

## Desired outcome

==**에이전트가 어느 변경이 이 변경을 대신했는지 까닭과 함께 적고, 승인과 게이트의 판정은 그대로다.**== 승인이 서는 경고는 이름만 보아도 거절과 구별된다.

## User flow

1. F1 에이전트가 변경 B가 변경 A를 대신한 것을 안다 → `changes link A --replaced-by B --reason <까닭>`을 부른다 → ==**A와 B 양쪽을 읽는 곳에 그 사실이 보인다.**==
2. F2 잘못 적었다 → `changes unlink A --replaced-by B`를 부른다 → 두 쪽에서 사라진다.
3. F3 승인받은 브리프의 문구를 고친 뒤 증거를 적는다 → 증거는 적히고 `BRIEF_APPROVAL_CARRIED` 경고가 고친 절을 말한다.

## Step detail

User names: `changes link`, `changes unlink`, `--replaced-by`, `--reason`, `replacedBy`, `replaces`, `replacedChanges`, `changes get`, `changes list`, `status`, `gate check`, `changes drop`, `links.json`, `CHANGE_NOT_FOUND`, `CHANGE_CONFLICT`, `SELF_REPLACE`, `CYCLE`, `BRIEF_APPROVAL_CARRIED`, `BRIEF_APPROVAL_STALE`, `approval_carried`, `evidence add`, `movedSinceApproval`

### F1 적고 보인다

- `changes link`는 `--url`과 `--replaced-by` 가운데 하나만 받는다. `--replaced-by`에는 까닭 한 줄(`--reason`)이 있어야 한다. 적는 이는 에이전트의 `--actor`와 `--session`으로 남고, 사람의 이름은 받지 않는다.
- 한 변경을 여럿이 나누어 대신할 수 있다. 같은 대상을 같은 사람이 같은 까닭으로 다시 적으면 `unchanged`고, 까닭이나 적는 이가 다르면 그 줄을 고친다.
- `changes get`과 `changes list`는 A에 `replacedBy`, B에 `replaces`를 보여 준다. 링크가 이미 보이는 자리다.
- `status`는 그 변경을 채택한 subject에 두 쪽을 보여 준다(`replacedChanges`). A가 닫히지 않았고 출하되지도 않았으면 사람이 닫을 때 쓰는 `changes drop` 명령을 함께 적는다. 다음 할 일(`next`)에는 넣지 않는다. 닫지 않아도 일이 끝날 수 있어야 한다.
- ==**`gate check`의 판정과 위반은 그대로고, A의 승인도 그대로 선다.**== 브리프 파일은 건드리지 않는다. 링크를 쓴 일이므로 승인 뒤에 움직인 쓰기 목록(`movedSinceApproval`)에는 지금의 링크처럼 보인다.
- 실패 경로: 없는 변경은 `CHANGE_NOT_FOUND`, 자기 자신은 `CHANGE_CONFLICT`(`SELF_REPLACE`), 돌아오는 고리는 `CHANGE_CONFLICT`(`CYCLE`)다. 거절하면 아무것도 적지 않는다.

### F2 뗀다

- `changes unlink`는 `--url`처럼 없는 대상을 떼라고 하면 `unchanged`로 답한다.

### F3 경고의 이름

- 승인이 서는 경고는 `BRIEF_APPROVAL_CARRIED`, 승인이 무효라는 거절은 지금처럼 `BRIEF_APPROVAL_STALE`다. 옛 이름을 함께 내지 않는다.
- 그 사이에 적는 기록의 `approval_carried`도 새 이름을 쓴다. 이미 적힌 기록은 그대로 두고, 그 코드를 다시 읽어 판단하는 곳은 없다.
- 사용자 흐름, 범위 밖, 브리프의 종류를 고치면 지금처럼 `BRIEF_APPROVAL_STALE`로 거절한다. 권고 모드가 그 거절을 통과시킬 때의 경고도 거절의 코드 그대로다.

## Acceptance

- F1: A와 B를 승인한 뒤 명령 하나로 적으면 `changes get A`와 `changes list`가 보여 주고, A의 승인은 서 있고, `gate check`의 종료 코드와 위반이 전과 같다. 서버에 둔 저장소에서도 같은 명령이 된다.
- F1 실패 경로: 없는 변경, 자기 자신, 고리는 거절되고 ==**`links.json`이 그대로다.**==
- F2: 뗀 뒤에는 `changes get`과 `status` 어디에도 없다.
- F3: 문구를 고친 뒤 `evidence add`는 `BRIEF_APPROVAL_CARRIED`를 말하고, 사용자 흐름을 고친 뒤에는 `BRIEF_APPROVAL_STALE`로 거절한다.

## Questions and assumptions

- 가정: 옛 canon이 `changes link`나 `unlink`로 `links.json`을 다시 쓰면 `replacedBy`가 지워진다. 읽기는 옛 canon도 그대로 된다. 쓴 기록(`.canon/writes.jsonl`)은 남는다.

## Out of scope

- 새 브리프를 승인하는 사람에게 앞의 변경을 닫을지 함께 묻는 일. 이슈가 낸 생각이지만 승인은 브리프 하나에 묶인다.
- `changes drop`, `defer`, `reopen`의 동작과 사람만 할 수 있다는 규칙.

Approved: journey 2026-12-27T21:46:16Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAWQ5VWWA3AF8CH02D38YG8Q)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAWQ5VWWA3AF8CH02D38YG8Q) (code tree 1bb865bb81205d0875de792c7f049907930d3cff) (brief sha256:a3daa0cf4ef8437eef9d6fba8760e2dd3b49f2185353efa58d8dd39479c0f7cc)
