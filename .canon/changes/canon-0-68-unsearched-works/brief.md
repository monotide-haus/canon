---
kind: feature
touches: []
---

# 검색 기록 없이 연 일은 그렇다고 알린다

Source: 이 저장소의 이슈 #453. 설계: [Opening a work](docs/design/plan-graph.md#opening).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A small fix gives the first alone, and a reason when it touches a finished result." ([설계](docs/design/plan-graph.md#opening)) | F1. 검색 기록 없는 fix는 지금처럼 열린다. 거절을 더하지 않고 알리기만 한다 | 바꾸지 않는다 |
| "**The search record**: for each deliverable, the closest thing that exists, or the places searched and the words used." ([설계](docs/design/plan-graph.md#opening)) | F1, F2. 기록이 빠진 행이 있는 일은 답, `works get`, `works list`가 그렇다고 말한다 | 더한다. 지금은 빠졌다는 것이 어디에도 나오지 않는다 |
| "of a work that was brought in: what `open` says, without the search record" ([설계](docs/design/plan-graph.md#works-storage), `describe`) | F1. `works describe`는 알리지 않고, 그렇게 적은 일은 세지 않는다 | 맞춘다. `describe`에는 검색을 적는 옵션이 없어, 알려도 적을 길이 없다 |
| "A row without a performer is a gap, a row with two is an overlap. Both are refused" ([설계](docs/design/plan-graph.md#opening)) | 바꾸지 않는다 | 빠진 행은 `WORK_DELIVERABLE_REQUIRED`, 맡는 이가 빈 행은 `WORK_PERFORMER_REQUIRED`로 지금도 거절한다. `none`은 필요 없다고 적은 행이라 검색을 묻지 않는다 |

## Intent

fix로 연 일은 무엇이 이미 있는지 적지 않아도 열리고, 그랬다는 말이 어디에도 없다. 새 일을 fix라고 부르면 물음을 건너뛰고, 팀은 그런 일이 얼마나 되고 누구 것인지 볼 수 없다.

## Desired outcome

==**검색 기록 없이 일을 연 것이 그 자리에서 보이고, 나중에도 셀 수 있다.**==

- 여는 사람은 어느 행에 기록이 없는지와 적는 법을 답에서 본다.
- 팀은 그런 일만 골라 누가 맡은 행인지 본다.

## User flow

1. F1 하는 이가 검색 기록 없이 fix를 연다 → 일은 열린다 → 답이 ==**어느 행에 기록이 없는지와 여는 때에 적는 법을 말한다.**==
2. F2 일을 나눠 주는 이가 `works list --search-not-given`을 부른다 → 그런 일만 나오고, 줄마다 누가 맡은 어느 행인지 있다.

## Step detail

User names: `works open`, `works describe`, `works get`, `works list`, `works search`, `--work-kind`, `--closest`, `--looked`, `--words`, `--search-not-given`, `searchNotGiven`, `sameWords`, `WORK_SEARCH_NOT_GIVEN`, `WORK_SEARCH_REQUIRED`, `WORK_DELIVERABLE_REQUIRED`, `WORK_PERFORMER_REQUIRED`, `fix`, `none`

### F1 열 때 알린다

- 맡는 이가 있는 행 가운데 검색 기록(`--closest`, 또는 `--looked`와 `--words`, 또는 `--able`)이 없는 것이 있으면 `works open`의 답에 경고 `WORK_SEARCH_NOT_GIVEN`이 있다. 그런 일은 fix만 열린다. 다른 종류는 지금처럼 `WORK_SEARCH_REQUIRED`로 거절한다.
- 경고는 행의 이름과, 여는 때에 적는 옵션을 말한다. 비교가 제목의 낱말로 찾은 다른 저장소의 일(`sameWords`)이 있으면 그 번호도 말한다. 이 저장소의 일은 낱말로 찾지 않으므로 말하지 않는다.
- ==**따로 저장하는 것은 없다. 여는 기록의 `deliverables`와 `search`로 안다.**== 앞선 canon도 준 것은 모두 적었으므로, 비어 있으면 주지 않은 것이다.
- `works describe`는 알리지 않는다. 옮겨 온 일은 이미 하고 있는 일이라 검색을 묻지 않는다.

### F2 나중에 본다

- `works get`은 그런 일에 `searchNotGiven`을 `<행>=<맡는 이>`로 답한다.
- `works list`는 줄마다 같은 `searchNotGiven`을 답하고, `--search-not-given`은 그런 일만 고른다. 글로 보는 답은 이 옵션을 쓴 때에 줄마다 그것을 함께 적는다.
- 옮겨 온 일(`undescribed`이거나 `describe`로 적은 것)과, 부르는 이가 볼 수 없는 private 일은 세지 않는다.

## Acceptance

- F1: 검색 기록 없이 fix를 열면 열리고, 답의 경고가 `code`를 말한다. `--closest code=<자리>`를 주고 열면 경고가 없다. ==**지금은 둘의 답이 같다.**==
- F1 실패 경로: 검색 기록 없는 documentation 일은 지금처럼 `WORK_SEARCH_REQUIRED`로 거절되고 아무것도 적히지 않는다.
- F1: 옮겨 온 일을 `works describe`로 적으면 경고가 없다.
- F2: `works list --search-not-given`은 기록 없이 연 일만 답하고 줄에 `code=<맡는 이>`가 있다. 기록을 준 일, 옮겨 온 일은 나오지 않는다.
- F2: 앞선 canon이 적은 기록만 있어도 같은 답이 나온다.

## Questions and assumptions

- Assumption: 경고의 "적는 법"은 여는 때의 옵션이다. 열린 일에 검색 기록을 더하는 길은 지금 없고, 이 변경이 만들지 않는다.
- Assumption: `--looked`만 주고 `--words`를 빼면 지금도 fix에서는 버려진다. 그 행은 기록이 없는 것이라 알린다.

## Out of scope

열린 일에 검색 기록을 나중에 더하는 것(`works describe`는 옮겨 온 일에만 쓰고 검색을 받지 않는다. 지금 길은 일을 거두고 다시 여는 것뿐이다). 검색 기록 없는 fix를 거절하는 것. 이 저장소의 일을 제목의 낱말로 찾아 경고에 적는 것(지금 비교는 이 저장소는 항목으로, 다른 저장소만 낱말로 찾는다. 조회를 더해야 한다). 모든 행이 `none`인 일에 검색을 묻는 것.
