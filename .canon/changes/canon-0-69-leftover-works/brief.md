---
kind: feature
touches: []
---

# 끝난 일로 남은 열린 일을 알리고, 연 일에 검색 기록을 나중에 더한다

Source: 이 저장소의 이슈 #452(F1, F2), #458(F3). 설계: [Holding and handing over](docs/design/plan-graph.md#holding), [Opening a work](docs/design/plan-graph.md#opening), [The records](docs/design/plan-graph.md#work-records).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "One holder at a time." 아무도 쥐지 않은 열린 일이 그 뒤 어떻게 되었는지는 말하지 않는다 ([설계](docs/design/plan-graph.md#holding)) | F1, F2. 맡은 이가 없는 열린 일이 이미 된 것이면 목록과 `works get`이 말한다 | 더한다. 지금은 받는 이를 기다리는 일과 똑같이 보인다 |
| "The state of an item is computed" ([설계](docs/design/plan-graph.md#items)) | F1. 지어졌는지는 그 계산을 다시 쓴다. 저장하는 것은 없다 | 열린 일 자신은 빼고 읽는다. 상태는 열린 일이 있으면 `in_work`라 그대로는 답이 없다 |
| "Built since the line means that a work ended after it, or that the change of a scenario shipped after it." ([설계](docs/design/plan-graph.md#directive-lines)) | F1. 항목이 지어졌다는 것은 **이 일을 연 뒤에** 지어졌다는 뜻이다 | 이슈 #452의 "every item it is about is built"를 그대로 읽으면, 지어진 것을 고치려고 연 fix가 손을 놓는 순간 끝난 일로 보인다. 지시가 쓰는 "그 뒤에 지어졌다"를 그대로 쓴다 |
| "**join** the other work, **use** its result, do only the **rest**, **split** the deliverables, or do it **separately** with a reason" ([설계](docs/design/plan-graph.md#comparison)) | F1. 이 일이 `rest`, `split`, `separately`로 답한 일이 낸 것은 이 일이 된 것으로 세지 않는다 | 더한다. 그 일과 다른 몫을 한다고 스스로 적었다. 세면 남은 몫을 끝난 일로 말한다 |
| "A private work is read with a token that may write in its repository." ([설계](docs/design/plan-graph.md#works-storage)) | F1, F2. 볼 수 없는 private 일은 표시하지 않고, 근거로도 대지 않고 세지도 않는다 | 바꾸지 않는다 |
| "A fix that says nothing of what there is already is opened all the same, and it is not silent" ([설계](docs/design/plan-graph.md#opening)) | F3. 연 뒤에도 적는 길을 연다 | 더한다. 지금은 일을 거두고 다시 여는 것뿐이다 |
| "Nothing new is recorded: the rows somebody delivers that have no search record in the opening." ([설계](docs/design/plan-graph.md#opening)) | F3. 기록이 없는 행은 여는 때와 그 뒤 어느 쪽에도 검색 기록이 없는 행이다 | 바꾼다. 나중에 적은 행이 계속 없는 것으로 남지 않게 한다. 설계 문장도 같이 고친다 |
| `describe`: "of a work that was brought in: what `open` says, without the search record" ([설계](docs/design/plan-graph.md#work-records)) | F3. `describe`를 넓히지 않고 `works searched`를 더한다 | `describe`는 항목을 반드시 받고, 이미 무엇에 대한 일인지 적힌 일은 거절한다. 한 옵션에 두 모양을 두면 다른 인자가 모두 조건부가 된다 |
| "An event never replaces another." ([설계](docs/design/plan-graph.md#work-records)) | F3. 새 이벤트 `search`를 더한다. 여는 기록은 고치지 않는다 | 바꾸지 않는다 |

## Intent

없애려는 것은 「이미 끝난 일을 끝난지 모르고 또 하는 현상」이다. 열린 일은 누가 쥐거나 거두기 전에는 목록에 남는다. 그 사이 다른 일이 같은 것을 냈어도 목록은 받는 이를 기다리는 일과 똑같이 보여 주고, 받는 이는 끝난 일을 다시 시작한다.

검색 기록 없이 연 fix는 그렇다고 경고를 받지만 나중에 적을 길이 없다. 경고를 보고도 그대로 두게 된다.

## Desired outcome

==**끝난 일이 남아 있으면 목록에서 보이고, 검색 기록은 연 뒤에도 적을 수 있다.**==

- 일을 받는 이는 시작하기 전에 이미 된 일인지와 무엇이 했는지를 본다.
- 일을 나눠 주는 이는 그런 일만 골라 거두거나 맡긴다. canon은 아무것도 닫지 않는다.
- 경고를 본 이는 무엇을 찾아봤는지 그 일에 적는다.

## User flow

1. F1 일을 받는 이가 `works list`나 `works get`을 부른다 → 맡은 이가 없는 열린 일이 이미 된 것이면 ==**된 일이라고, 무엇이 했는지와 함께 말한다.**==
2. F2 일을 나눠 주는 이가 `works list --already-done`을 부른다 → 그런 일만 나온다.
3. F3 경고를 본 이가 `works searched <id> --closest code=<자리>`를 부른다 → 그 일에 검색 기록이 남고, 검색 기록 없는 일에서 빠진다.

## Step detail

User names: `works list`, `works get`, `works open`, `works searched`, `works describe`, `works withdraw`, `works claim`, `--already-done`, `--search-not-given`, `--closest`, `--looked`, `--words`, `--idempotency-key`, `alreadyDone`, `answer`, `yes`, `unknown`, `by`, `items`, `search`, `searchNotGiven`, `WORK_SEARCH_NOT_GIVEN`, `WORK_STATE_CONFLICT`, `WORK_DESCRIPTION_REQUIRED`, `WORK_NOT_FOUND`, `INPUT_INVALID`, `issues#<number>`, `directive:`, `design#login`, `separately`, `split`, `rest`, `code`, `tests`, `text`, `measurement`, `review`, `release`, `table`, `decision`, `rows`

### F1 이미 된 일이라고 말한다

- 대상은 열려 있고, 맡은 이가 없고, 무엇에 대한 일인지와 산출물이 적힌 일이다. 조용해진 지 오래인 맡은 이(silent)는 없는 것으로 친다. 누구나 `works claim`할 수 있기 때문이다.
- 모든 항목에서 맡는 이가 있는 산출물이 하나하나 다음 가운데 하나로 채워지면 `alreadyDone`이 `{"answer": "yes", "by": [...]}`다.
  - 다른 일이 같은 항목에 그 산출물의 결과를 냈고 그 일이 이 일을 연 뒤에 끝났다. 다른 일에 넘긴 결과(passed)는 그 일이 낸 것이 아니다.
  - 산출물이 `text`, `code`, `tests` 가운데 하나이고, 그 항목이 이 일을 연 뒤에 지어졌다. 코드나 글을 낸 build, fix, documentation 일이 그 뒤에 끝났거나, 항목 아래 시나리오의 change가 그 뒤에 나갔다. 다시 적은 증거와 survey의 행은 아무것도 짓지 않는다.
  - 글만 낸 일은 `code`와 `tests`를 채우지 않는다. `code`는 `code`를 낸 일, `tests`는 `tests`를 낸 일이나 `code`를 낸 build, fix 일이 있어야 한다. 항목 아래 시나리오의 change가 그 뒤에 나갔으면 셋 다 채워진다.
- ==**짓는 일이 내지 않는 산출물(`measurement`, `review`, `release`, `table`, `decision`, `rows`)은 같은 산출물을 낸 다른 일이 있어야 한다.**==
- 이 일이 `rest`, `split`, `separately`로 답한 일과, `--because`로 다시 연다고 한 일은 위의 어느 쪽에도 세지 않는다.
- 가져온 일의 "연 뒤"는 `describe`한 뒤다. 다른 도구가 적은 시각에는 무엇에 대한 일인지가 없다.
- 목록(`--rows`)이 있는 일은 그 목록의 모든 행도 그 뒤에 끝난 일들이 done이나 not applicable로 적었어야 한다. 다른 버전에서 끝낸 행은 끝난 것으로 치지 않는다.
- `by`는 그렇게 한 일의 번호(다른 저장소의 것은 저장소 이름과 함께)와 시나리오의 id다.
- 그 항목이 지어졌는지에 답이 달려 있는데 canon이 그 항목을 들여다보지 못하면 `{"answer": "unknown", "items": [...]}`다. 다른 저장소의 항목, `issues` 원천이 없는 `issues#<number>`, 그 항목의 선이 읽히지 않는 때다. 들여다보지 못한 항목을 지어졌다고 하지 않는다. 산출물마다 결과가 있는 것은 기록이라 그대로 센다.
- 그 밖의 일에는 `alreadyDone`이 없다. `directive:`나 주소를 대상으로 하는 일은 산출물 쪽으로만 본다.
- 따로 저장하는 것은 없다. 기록에서 계산한다. canon은 닫지도 거두지도 않는다.

### F2 그런 일만 고른다

- `works list --already-done`은 `yes`인 일만 답한다. `unknown`은 나오지 않는다. 글로 보는 답은 줄마다 된 일이라고 적는다.
- 볼 수 없는 private 일은 나오지 않고, 다른 일의 `by`에도 없다.

### F3 연 일에 검색 기록을 더한다

- `works searched <id>`는 `works open`의 `--closest`, `--looked`, `--words`를 받는다. 저장소에 쓸 수 있으면 누구나 적는다. 맡은 이가 아니어도 된다.
- 답은 다른 이벤트 명령처럼 일의 번호와 적힌 이벤트다. 아직 기록이 없는 산출물이 남으면 `WORK_SEARCH_NOT_GIVEN`이 그 행을 말한다.
- `works get`은 여는 때와 나중에 적은 기록을 `search`로 보이고, 기록이 있는 행은 `searchNotGiven`에서 빠진다.
- 아무것도 주지 않거나, `--looked`와 `--words` 가운데 하나만 주거나, 그 일이 내지 않는 산출물을 주면 `INPUT_INVALID`다. 열려 있지 않은 일은 `WORK_STATE_CONFLICT`, 옮겨 와 아직 적지 않은 일은 `WORK_DESCRIPTION_REQUIRED`다. 거절은 아무것도 적지 않는다.
- private 일의 기록은 다른 이벤트처럼 저장소에는 자리표만 남는다.
- `WORK_SEARCH_NOT_GIVEN`의 안내는 `works searched`를 말한다.

## Acceptance

- F1: 일 A를 항목에 열어 넘긴 뒤, 같은 항목에 `separately`로 일 B를 열어 결과와 함께 닫으면 `works list`의 A에 `alreadyDone`이 있고 `by`에 B가 있다. ==**지금은 A가 전과 똑같이 보인다.**==
- F1 실패 경로: A를 누가 쥐고 있으면 `alreadyDone`이 없다.
- F1 실패 경로: B가 산출물을 다 내지 않았고 항목도 지어지지 않았으면 없다.
- F1 실패 경로: A가 X의 `release`를 맡고 B가 X의 `code`를 냈으면, X가 지어졌어도 A는 된 일이 아니다.
- F1 실패 경로: B가 A를 열기 전에 끝났으면 없다. 지어진 것을 고치려고 연 fix가 그렇다.
- F1 실패 경로: A가 `split`이나 `rest`로 답한 일이 닫혀도 A는 된 일이 아니다.
- F1 실패 경로: 볼 수 없는 private 일이 낸 것은 A를 된 일로 만들지 않고, 그 번호가 어디에도 나오지 않는다.
- F1: 다른 저장소의 항목에 대한 일은 산출물이 다 나오기 전에는 `unknown`이고 `yes`가 아니다.
- F2: `works list --already-done`은 A만 답한다.
- F2 실패 경로: B가 끝나기 전에는 `works list --already-done`이 비어 있다.
- F3: 기록 없이 연 fix에 `works searched <id> --closest code=<자리>`를 부르면 `works get`이 `search`를 보이고 `works list --search-not-given`에서 빠진다. 지금은 이 명령이 없다.
- F3 실패 경로: 쓸 수 없는 호출자는 다른 쓰기처럼 거절되고 아무것도 적히지 않는다. 내지 않는 산출물, 낱말 없는 `--looked`, 닫힌 일도 거절되고 아무것도 적히지 않는다.

## Questions and assumptions

- Assumption: silent인 맡은 이는 "맡은 이 없음"이다. `works withdraw`와 `works describe`가 이미 그렇게 본다.
- Assumption: documentation 일이 글을 내면 항목 상태로는 지어진 것이지만, 남은 `code`나 `tests`를 된 일로 말하지 않는다. 빚진 일을 놓치는 것이 두 번 짓는 것보다 나쁘다. 항목 상태의 뜻은 바꾸지 않는다. 시나리오의 증거로 지어졌고 어느 일도 `code`를 적지 않은 항목은 지어진 것으로 친다.
- Assumption: `--able`, `--tried`, `--gave`는 `works searched`에 두지 않는다. 시험은 여는 때의 물음이다.
- Assumption: 앞선 canon은 `search` 기록 한 파일을 읽지 못한다고 말한다. 저장소에 쓰기 전에 서버와 checkout을 먼저 올린다.

## Out of scope

canon이 스스로 닫거나 거두는 것. 된 일을 새로 여는 것을 거절하는 것. 다른 저장소의 파일을 읽어 그 항목이 지어졌는지 보는 것. 이미 있는 검색 기록을 고치거나 지우는 것. 옮겨 온 일에 검색을 묻는 것.

Approved: journey 2026-12-27T22:59:41Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAWVM30J0KDY3HJQJRWVR6D2)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAWVM30J0KDY3HJQJRWVR6D2) (code tree f0cdf5019b0a0e3a8c627668ddb4731027bc8ed8) (brief sha256:a5d8370c4eb8c78953ce1ceafea80cd9db85b36780654e4c2cc9f3d8e33262ac)
