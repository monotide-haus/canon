---
kind: feature
touches: []
---

# 검색 기록 없이 연 일은 그렇다고 알리고, 한 이슈는 한 항목이다

Source: 이 저장소의 이슈 #453(F1, F2). 같은 이슈의 일이 두 번 열린 것을 본 일(F3). 설계: [Opening a work](docs/design/plan-graph.md#opening), [What the server compares](docs/design/plan-graph.md#comparison).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A small fix gives the first alone, and a reason when it touches a finished result." ([설계](docs/design/plan-graph.md#opening)) | F1. 검색 기록 없는 fix는 지금처럼 열린다. 거절을 더하지 않고 알리기만 한다 | 바꾸지 않는다 |
| "**The search record**: for each deliverable, the closest thing that exists, or the places searched and the words used." ([설계](docs/design/plan-graph.md#opening)) | F1, F2. 기록이 빠진 행이 있는 일은 답, `works get`, `works list`가 그렇다고 말한다 | 더한다. 지금은 빠졌다는 것이 어디에도 나오지 않는다 |
| "of a work that was brought in: what `open` says, without the search record" ([설계](docs/design/plan-graph.md#works-storage), `describe`) | F1. `works describe`는 알리지 않고, 그렇게 적은 일은 세지 않는다 | 맞춘다. `describe`에는 검색을 적는 옵션이 없어, 알려도 적을 길이 없다 |
| "A row without a performer is a gap, a row with two is an overlap. Both are refused" ([설계](docs/design/plan-graph.md#opening)) | 바꾸지 않는다 | 빠진 행은 `WORK_DELIVERABLE_REQUIRED`, 맡는 이가 빈 행은 `WORK_PERFORMER_REQUIRED`로 지금도 거절한다. `none`은 필요 없다고 적은 행이라 검색을 묻지 않는다 |
| "the same item has an open work, a finished result or a withdrawn work" ([설계](docs/design/plan-graph.md#comparison)) | F3. 한 이슈의 여러 표기를 한 항목으로 읽는다 | 맞춘다. 지금은 표기마다 다른 항목이라 같은 이슈의 일이 또 열린다 |
| `items.sources[].id`의 무늬 `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$` ([스키마](crates/canon-model/schemas/canon-yaml.schema.json)) | F3. `<owner/name>#<number>`를 `<owner/name>`이라는 원천의 항목으로 읽지 않는다 | 바꾸지 않는다. 원천 이름에는 `/`를 쓸 수 없고, `canon init-check`와 입구 검사가 그런 `canon.yaml`을 거절한다 |

## Intent

fix로 연 일은 무엇이 이미 있는지 적지 않아도 열리고, 그랬다는 말이 어디에도 없다. 새 일을 fix라고 부르면 물음을 건너뛰고, 팀은 그런 일이 얼마나 되고 누구 것인지 볼 수 없다.

한 이슈를 `acme/shop#12`, `acme/shop:issues#12`, 이슈 주소 가운데 무엇으로 적느냐에 따라 다른 항목이 되어, 같은 이슈의 일이 또 열린다.

## Desired outcome

==**검색 기록 없이 일을 연 것이 그 자리에서 보이고, 나중에도 셀 수 있다.**==

- 여는 사람은 어느 행에 기록이 없는지와 적는 법을 답에서 본다.
- 팀은 그런 일만 골라 누가 맡은 행인지 본다.
- 한 이슈의 일은 어떻게 적어도 서로를 만난다.

## User flow

1. F1 하는 이가 검색 기록 없이 fix를 연다 → 일은 열린다 → 답이 ==**어느 행에 기록이 없는지와 여는 때에 적는 법을 말한다.**==
2. F2 일을 나눠 주는 이가 `works list --search-not-given`을 부른다 → 그런 일만 나오고, 줄마다 누가 맡은 어느 행인지 있다.
3. F3 `acme/shop:issues#12`의 일이 있는 이슈를 다른 이가 `acme/shop#12`나 이슈 주소로 열려 한다 → `WORK_ANSWER_REQUIRED`가 그 일을 보인다.

## Step detail

User names: `works open`, `works describe`, `works get`, `works list`, `works search`, `--work-kind`, `--closest`, `--looked`, `--words`, `--search-not-given`, `searchNotGiven`, `sameWords`, `WORK_SEARCH_NOT_GIVEN`, `WORK_SEARCH_REQUIRED`, `WORK_DELIVERABLE_REQUIRED`, `WORK_PERFORMER_REQUIRED`, `WORK_ANSWER_REQUIRED`, `INPUT_INVALID`, `ITEM_NOT_FOUND`, `about`, `directive:`, `acme/shop#12`, `acme/shop#13`, `acme/shop:issues#12`, `<owner/name>#<number>`, `<owner/name>:issues#<number>`, `issues#<number>`, `issues#abc`, `notVerified`, `github.com`, `--rows`, `--item`, `fix`, `none`

### F1 열 때 알린다

- 맡는 이가 있는 행 가운데 검색 기록(`--closest`, 또는 `--looked`와 `--words`, 또는 `--able`)이 없는 것이 있으면 `works open`의 답에 경고 `WORK_SEARCH_NOT_GIVEN`이 있다. 그런 일은 fix만 열린다. 다른 종류는 지금처럼 `WORK_SEARCH_REQUIRED`로 거절한다.
- 경고는 행의 이름과, 여는 때에 적는 옵션을 말한다. 비교가 낱말(행에 준 `--words`, 없으면 제목의 낱말)로 찾은 다른 저장소의 일(`sameWords`)이 있으면 그 번호도 말한다. 이 저장소의 일은 낱말로 찾지 않으므로 말하지 않는다.
- ==**따로 저장하는 것은 없다. 여는 기록의 `deliverables`와 `search`로 안다.**== 앞선 canon도 준 것은 모두 적었으므로, 비어 있으면 주지 않은 것이다.
- `works describe`는 알리지 않는다. 옮겨 온 일은 이미 하고 있는 일이라 검색을 묻지 않는다.

### F2 나중에 본다

- `works get`은 그런 일에 `searchNotGiven`을 `<행>=<맡는 이>`로 답한다.
- `works list`는 줄마다 같은 `searchNotGiven`을 답하고, `--search-not-given`은 그런 일만 고른다. 글로 보는 답은 이 옵션을 쓴 때에 줄마다 그것을 함께 적는다.
- 옮겨 온 일(`undescribed`이거나 `describe`로 적은 것)과, 부르는 이가 볼 수 없는 private 일은 세지 않는다.

### F3 한 이슈는 한 항목이다

- `<owner/name>#<number>`와 github.com의 이슈·PR 주소는 그 저장소의 항목 `issues#<number>`로 읽는다. 이슈와 PR은 번호가 하나로 이어진다. 열 때, 옮겨 온 일을 적을 때, 검색, 필터에서 같다.
- 답은 한 표기(`<owner/name>:issues#<number>`, 그 저장소의 일에서는 `issues#<number>`)로 보인다.
- 기록은 다시 쓰지 않는다. 다른 표기로 적힌 일도 같은 항목으로 비교하고 색인한다.
- canon이 읽는 저장소라도 `issues`라는 원천이 없으면 `issues#<number>`는 git 호스트의 이슈다. 있는지 보지 못한 항목으로 받고(`notVerified`), 마일스톤도 그렇게 센다. 원천이 있으면 지금처럼 거기서 찾는다.
- 다른 호스트의 주소와 `directive:`는 그대로다. 저장소 없는 일은 주소를 지금처럼 받아 기록에 두고 비교만 같은 항목으로 하며, 그 이슈가 있는지는 묻지 않는다.

## Acceptance

- F1: 검색 기록 없이 fix를 열면 열리고, 답의 경고가 `code`를 말한다. `--closest code=<자리>`를 주고 열면 경고가 없다. ==**지금은 둘의 답이 같다.**==
- F1 실패 경로: 검색 기록 없는 documentation 일은 지금처럼 `WORK_SEARCH_REQUIRED`로 거절되고 아무것도 적히지 않는다.
- F1: 옮겨 온 일을 `works describe`로 적으면 경고가 없다.
- F2: `works list --search-not-given`은 기록 없이 연 일만 답하고 줄에 `code=<맡는 이>`가 있다. 기록을 준 일, 옮겨 온 일은 나오지 않는다.
- F2: 앞선 canon이 적은 기록만 있어도 같은 답이 나온다.
- F1: 일부 행에만 기록을 주면 경고는 빠진 행만 말하고, 같은 낱말의 다른 저장소 일이 있으면 그 번호를 말한다.
- F2: `works get`은 그런 일에 `searchNotGiven`을 답하고, 글로 보는 `works list --search-not-given`도 줄마다 그것을 적는다. 볼 수 없는 private 일은 나오지 않는다.
- F3: `acme/shop#12`로 연 일이 있으면 `acme/shop:issues#12`, 이슈 주소, PR 주소로 여는 것이 `WORK_ANSWER_REQUIRED`다. 지금은 열린다.
- F3: 다른 표기로 이미 기록된 일도 `works list --item`과 `works search --item`이 찾고, `about`은 `acme/shop:issues#12`다.
- F3: 서버가 가진 저장소의 이슈도 세 표기 모두로 열리고, 검색과 목록이 찾고, 옮겨 온 일에 적고 닫힌다. `issues#abc`와, `issues` 원천이 있는 저장소의 없는 번호는 `ITEM_NOT_FOUND`다.
- F3: 저장소 없는 일은 이슈 주소로 지금처럼 열리고 적히고 닫힌다. `acme/shop#13`처럼 저장소의 항목을 주면 `INPUT_INVALID`다.

## Questions and assumptions

- Assumption: 경고의 "적는 법"은 여는 때의 옵션이다. 열린 일에 검색 기록을 더하는 길은 지금 없고, 이 변경이 만들지 않는다.
- Assumption: `--looked`만 주고 `--words`를 빼면 지금도 fix에서는 버려진다. 그 행은 기록이 없는 것이라 알린다.
- Assumption: canon은 git 호스트에 묻지 않는다. 그래서 없는 번호의 이슈로 연 일도 받는다.

## Out of scope

열린 일에 검색 기록을 나중에 더하는 것(`works describe`는 옮겨 온 일에만 쓰고 검색을 받지 않는다. 지금 길은 일을 거두고 다시 여는 것뿐이다). 검색 기록 없는 fix를 거절하는 것. 이 저장소의 일을 제목의 낱말로 찾아 경고에 적는 것(지금 비교는 이 저장소는 항목으로, 다른 저장소만 낱말로 찾는다. 조회를 더해야 한다). 모든 행이 `none`인 일에 검색을 묻는 것. 이슈가 있는지 호스트에 묻는 것. 목록(`--rows`)의 행 표기를 바꾸는 것.

Approved: journey 2026-12-27T12:43:56Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAVRCW8G827ZWADVJDXYST1J)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAVRCW8G827ZWADVJDXYST1J) (code tree 6a474f471004ee8a7619ce735599002b9046a02e) (brief sha256:392a3ad09d24dd0c174bc99d95e408757985d81a753fc8ba9f86c44bd812c088)
