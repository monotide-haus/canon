---
kind: feature
touches: []
---

# 검증·검토·근거 기록은 세션을 어떻게 알았는지 말한다

Source: 이 저장소의 이슈 #379, #454. 설계: [Identity](docs/design/server.md#identity).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "With a token shared by a host, a false session can be traced, not prevented." ([설계](docs/design/server.md#identity)) | F1. 기록이 세션 id를 하네스에게서 읽었는지, 부른 이가 말한 것인지 함께 남긴다 | 더한다. 지금은 기록만 보고는 둘을 가릴 수 없어 추적이 거기서 끊긴다. 막지는 않는다 |
| "An author does not review their own work: canon refuses the same actor or the same session." ([설계](docs/design/server.md#identity)) | 바꾸지 않는다 | 거절은 더하지도 빼지도 않는다. 세션을 하네스가 주었든 부른 이가 말했든 비교는 지금과 같다 |
| "The client sends the actor and the session of its environment and uploads files." ([설계](docs/design/server.md#client)) | F3. 세션을 어떻게 알았는지도 함께 보내고, 서버의 canon이 그대로 적는다 | 더한다. 보내지 않으면 서버의 canon은 환경 변수 하나만 보아 하네스가 준 세션도 말한 것으로 적게 된다 |

## Intent

`verify: { independent: true }`인 단계에서 canon은 `done`과 `verify`의 actor와 세션을 비교한다. 하네스 변수가 하나도 없는 셸에서는 두 값을 모두 새로 지어 내면 통과하고, 남는 기록은 하네스가 세션을 준 기록과 똑같이 생겼다. 검토와 근거 기록도 같다. 읽는 이는 검토한 세션이 정말 다른 세션이었는지, 이름만 바꾼 같은 셸이었는지 가릴 단서가 없다.

## Desired outcome

==**기록을 읽는 사람이 그 세션 id를 canon이 하네스에게서 읽었는지, 부른 이가 말한 것인지 안다.**==

- 지금 통과하는 호출은 모두 지금처럼 통과한다.
- 앞선 canon이 쓴 기록은 그대로 읽히고, "모른다"로 읽힌다. gate의 판정은 그대로다.
- 팀은 말로만 한 검증이 얼마나 되는지 기록에서 볼 수 있다.

## User flow

1. F1 하는 이가 검증, 검토, 근거를 기록한다 → 기록에 세션 id와 함께 ==**`harness` 또는 `declared`**==가 남는다.
2. F2 읽는 이가 `workflows status`나 `changes get`을 부른다 → 끝난 단계와 그 검증의 세션을 어떻게 알았는지 보인다. 앞선 기록은 `unknown`이다.
3. F3 canon 서버를 쓰는 저장소에서 같은 것을 기록한다 → 로컬과 같은 값이 남는다.

## Step detail

User names: `workflows done`, `workflows skip`, `workflows judge`, `workflows verify`, `workflows waive`, `workflows status`, `reviews scenario`, `reviews change`, `reviews brief`, `evidence add`, `evidence add-all`, `changes get`, `--session`, `--actor`, `CANON_SESSION`, `PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`, `CLAUDE_CODE_SESSION_ID`, `session_origin`, `sessionOrigin`, `--json`, `findings`, `verify.mode: all`, `harness`, `declared`, `unknown`, `verify`, `independent`, `Canon-Session-Origin`, `WORKFLOW_SELF_VERIFY`, `INPUT_INVALID`, `unchanged`

### F1 쓸 때

- 기록의 `actor`에 `session_origin`이 생긴다. 세션 id가 있는 기록에만 있다.
    - `harness`: canon이 `PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID` 가운데 하나에서 id를 읽었거나, `--session`(`CANON_SESSION`)이 그 값과 같다.
    - `declared`: 하네스 변수가 없고 `--session`이나 `CANON_SESSION`이 id를 주었다.
    - 없음: 모른다. 앞선 canon의 기록과, 세션을 이 길로 읽지 않는 쓰기(발견, 사람의 승인 등)가 그렇다.
- `workflows done`, `skip`, `judge`, `verify`, `waive`, `reviews scenario`, `change`, `brief`, `evidence add`, `add-all`은 모두 세션을 한 곳에서 읽고, 그 곳이 두 값을 함께 준다. 같은 길로 세션을 읽는 다른 결정 기록도 함께 갖는다.
- 거절은 바뀌지 않는다. 하네스 변수와 다른 `--session`은 지금처럼 `INPUT_INVALID`고 아무것도 적지 않는다.
- 같은 내용을 다시 부르면 지금처럼 `unchanged`다. 세션을 안 길만 다른 것은 새 기록이 되지 않는다. 앞선 canon의 기록을 같은 내용으로 되풀이해도 새로 쓰지 않는다.
- 하네스가 서브에이전트에게 제 세션 id를 주면(omp가 그렇다) 그 id가 기록의 세션이고 `harness`다. 따로 적을 것이 없다.
- 서브에이전트가 부모의 id를 함께 쓰는 하네스에서는 canon이 둘을 가리지 못한다. canon이 읽는 변수 가운데 부모 세션과 따로 서브에이전트를 말하는 것은 없어서 그런 칸은 만들지 않는다.
- ==**참고 문서는 `independent` 옆에 두 가지를 적는다.**== 부른 이가 말하기만 한 actor와 세션은 새로 지어 낸 것이라도 검사를 통과한다. 서브에이전트가 부모의 id를 함께 쓰면 canon은 작성자와 가리지 못한다.

### F2 읽을 때

- `workflows status`의 글 답은 `done`인 단계마다 `session harness|declared|unknown`을, 통과한 검증이 있으면 `verified harness|declared|unknown`을 적는다. `verify.mode: all`이면 역할마다 적는다.
- `--json`은 사건마다 `session_origin`을, 판정과 은퇴 줄은 `sessionOrigin`을 같은 값으로 준다. 값이 없으면 모르는 것이다.
- `changes get`은 검토·발견·근거 기록을 원문으로 답하므로 `session_origin`이 그대로 있다.

### F3 canon 서버

- 클라이언트는 세션과 함께 `Canon-Session-Origin` 머리글로 `harness` 또는 `declared`를 보낸다. 서버는 그것을 자기가 띄우는 canon에 넘긴다.
- 머리글이 없는 호출(앞선 클라이언트)과 두 값이 아닌 머리글은 모르는 것으로 적는다. 거절하지 않는다.
- 로컬에서는 서버가 넘기는 값을 읽지 않는다.
- 서버는 클라이언트의 말을 확인하지 못한다. 토큰을 가진 이가 `harness`라고 말할 수 있다. 로컬에서 변수를 지어 내는 것과 같은 정도의 믿음이다.

## Acceptance

- F1: `PI_SESSION_ID`를 둔 `workflows verify` 기록은 `harness`고, 하네스 변수 없이 `--session s`를 준 같은 명령의 기록은 `declared`다. ==**지금은 두 기록이 같게 생겼다.**==
- F1: `reviews scenario`, `reviews change`, `reviews brief`, `evidence add`, `evidence add-all`의 기록도 같은 규칙을 따른다. 변수와 같은 `--session`은 `harness`다.
- F1 실패 경로: #379의 재현(지어 낸 actor와 세션의 `verify`)은 지금처럼 exit 0이고, 기록과 `workflows status`가 `declared`를 말한다.
- F1 실패 경로: 하네스 변수와 다른 `--session`은 지금처럼 `INPUT_INVALID`고 아무것도 적히지 않는다.
- F2: `workflows status`의 글 답과 `--json`, `changes get`이 값을 보인다.
- F2 실패 경로: `session_origin`이 없는 앞선 기록은 읽히고 `unknown`으로 보이며, 그 검토를 되풀이해도 `unchanged`다. 이 저장소 원장의 gate 판정은 바뀌지 않는다.
- F3: 서버를 거친 `workflows verify`가 하네스 변수가 있으면 `harness`, 없으면 `declared`로 적힌다.
- F3 실패 경로: 머리글 없이 세션만 보낸 호출은 지금처럼 적히고 `session_origin`이 없다.

## Questions and assumptions

- Assumption: 기록의 종류 세대는 올리지 않는다. 없으면 빠지는 더하기 칸이고, 이 기록들의 `at`은 쓰는 때라 두 세대가 같은 시각으로 겹치지 않는다. 앞선 canon은 모르는 칸을 그대로 두고 읽고, 원문으로 세는 digest도 맞는다.
- Assumption: Claude Code가 셸에 두는 `CLAUDE_CODE_SESSION_ID`는 canon이 지금 읽지 않는 변수다. 그래서 Claude Code에서 `--session`으로 준 세션은 `declared`로 남는다. 이 변수를 읽기 시작하면 그 값과 다른 `--session`이 새로 거절되므로 이 변경에 넣지 않는다.
- Assumption: `harness`는 canon이 어디에서 읽었는지의 말이다. 부른 이가 변수를 직접 두면 `harness`로 남는다. 막으려면 하네스가 서명한 토큰이 있어야 하고, 그런 하네스는 지금 없다.

## Out of scope

`verify:`에 "하네스가 준 세션만" 고르는 설정. 넣지 않는 까닭은 셋이다. 거절을 새로 만드는 설정인데 그것을 쓰겠다는 팀의 말이나 사고가 아직 없고, 이번 표시가 쌓여야 말로만 한 검증이 얼마나 되는지 보인다. 지금 canon이 모르는 하네스(Claude Code 포함)는 모두 막힌다. 그리고 변수 하나를 두면 지나가므로 막는 힘이 없는데 잠긴 워크플로 형식에 칸이 늘어, 앞선 canon이 그 정의를 읽지 못한다. gate나 정책이 이 값을 보고 판정하는 것. 서브에이전트 id를 부른 이가 말하게 하는 새 옵션. 발견(`findings`)과 브리프 승인 기록에 이 칸을 채우는 것. 앞선 기록을 다시 쓰는 것.

Approved: journey 2026-12-27T21:42:38Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAWQ5X2E1B5MS4KZP7R2XVJ1)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAWQ5X2E1B5MS4KZP7R2XVJ1) (code tree 1bb865bb81205d0875de792c7f049907930d3cff) (brief sha256:1a49d0a9b9698b1fa15b19fb463cb001434b87a540da54b924a66220b074bbae)
