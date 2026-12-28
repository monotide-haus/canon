---
kind: feature
touches: []
---

# 변경을 잇지 않은 PR이 워크플로를 비켜 가지 못하게 한다

Source: 이 저장소의 이슈 #480.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "asks each requirement a trigger raises once of the pull request" ([트리거와 PR](canon/skills/reference/canon-workflows.md#triggers-and-pull-requests)) | F1. 이은 변경이 없어도 PR에 묻는다 | 없음. 지금은 이 문장과 어긋난다 |
| "no change is linked: nothing was judged, and nothing is blocked" ([판정](docs/design/server.json)) | F1. 트리거에 걸린 PR은 막는다 | 다르다. 링크를 빼는 것이 워크플로를 피하는 길이 되므로 이 문장을 고친다 |
| "the server posts the verdict on the head commit" ([GitHub App](docs/design/040-server.md#github-app)) | F2. 그 판정에 트리거도 넣는다 | 지금은 바뀐 파일을 묻지 않아 트리거가 한 번도 걸리지 않는다 |

## Intent

저장소는 어떤 경로를 고치면 어떤 워크플로를 거치라고 트리거로 정한다. PR에 변경을 이으면 그 단계가 끝날 때까지 관문이 막는다. 그런데 변경을 잇지 않으면 관문은 판정할 것이 없다며 통과시킨다. 서버가 GitHub에 올리는 검사는 변경을 이어도 트리거를 묻지 않는다.

## Desired outcome

==**트리거에 걸리는 파일을 고친 PR은 열린 변경을 잇기 전에는 관문과 GitHub의 검사를 통과하지 못한다.**==

- 트리거에 걸리지 않는 PR은 지금처럼 변경 없이 지나간다.
- 트리거가 없는 저장소는 답도, GitHub의 검사도 그대로다.

## User flow

1. F1 에이전트나 CI가 `--pull-request`와 `--diff`로 관문을 부른다 → 열린 변경을 잇지 않았고 트리거에 걸리면 ==**`fail`과 함께 트리거, 걸린 파일, 변경을 잇는 명령을 본다**== → 변경을 잇고 다시 부른다.
2. F2 PR을 연 사람이 GitHub에서 검사 `canon`을 본다 → 실패한 검사가 트리거와 잇는 방법을 말한다 → 변경을 이으면 검사가 다시 돈다

## Step detail

User names: `canon gate check`, `--pull-request`, `--diff`, `--one-pr`, `canon changes link`, `fail`, `none`, `unverifiable`, `canon.yaml`

### F1 관문

- 걸린 트리거마다 위반 하나다. 트리거 이름, 걸린 파일 몇 개, `canon changes link <change> --url <address>`를 담는다.
- 걸린 것이 없으면 `none`이고 통과한다. `--diff` 없이 부르면 지금과 같다.
- 트리거가 있는 저장소에서 범위를 읽지 못하면 통과시키지 않고 거절한다.
- 이은 변경이 모두 닫힌 PR도 같은 위반을 받는다. 닫힌 변경은 트리거에 답하지 못하므로 열린 변경을 이으라고 말한다.
- 닫힌 변경만 이었어도 범위가 열린 변경의 브리프나 단계 기록을 고치면 그 변경에 단계를 묻는다. 지금은 묻고도 답에서 빼서 통과한다.
- advisory mode가 켜져 있으면 다른 절차 문제처럼 경고로만 보인다.

### F2 GitHub의 검사

- 서버는 PR이 갈라진 자리부터 머리까지를 본다. 기본 브랜치를 PR에 합친 것은 더해지지 않는다.
- PR의 바탕 커밋을 얻지 못하면 `unverifiable`이고 검사는 통과가 아니다. 서버가 뒤에 다시 묻는다.
- 검사에는 트리거 이름과 잇는 명령만 적는다. 기록의 글과 위반의 글은 적지 않는다.
- PR의 바탕 브랜치를 바꾸면 다시 판정한다.
- ==**변경을 이은 PR도 이제 트리거의 단계가 끝나야 통과한다.**== 열려 있는 PR의 초록 검사가 빨갛게 바뀔 수 있다.

## Acceptance

- F1: 트리거 둘에 걸리고 변경이 없는 PR은 `fail`이고 위반이 둘이다. 하나도 걸리지 않으면 `none`이고 종료 코드가 0이다.
- F1 실패 경로: 이은 변경이 폐기된 것뿐인 PR도 `fail`이고, 열린 변경을 이으라는 같은 위반을 본다. 없는 커밋으로 범위를 적으면 거절되고, `none`으로 지나가지 않는다.
- F2: ==**변경 없이 트리거에 걸린 PR의 검사가 실패로 올라가고, 요약에 트리거 이름과 잇는 명령이 있다.**==
- F2 실패 경로: 바탕 커밋이 없는 PR의 검사는 통과가 아니다. 트리거가 없는 저장소에서는 그런 PR도 전과 같은 검사를 받는다.
- 트리거가 없는 저장소의 검사는 글자까지 같아, 새 서버가 열린 PR에 검사를 다시 올리지 않는다.

## Questions and assumptions

- 가정: 서버가 가진 기록은 PR의 파일에 없으므로, PR이 무엇을 기록했는지 알 수 없다. 그래서 서버의 검사에서는 이은 변경마다 스스로 답하고, `--one-pr` 면제는 세지 않는다. 그때는 `--one-pr` 없이 면제를 적으라고 말한다.
- 가정: `canon.yaml`에 트리거를 새로 적으면, 이미 통과한 PR은 다음 판정 때 바뀐다. 늦어도 여섯 시간 안이다.

## Out of scope

- 링크 없이 PR의 파일에서 변경을 짐작해 잇는 일.
- 트리거를 면제하는 규칙.

Approved: journey 2026-12-28T16:31:42Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAYQVC1W6KM4PK7B925BANY9)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAYQVC1W6KM4PK7B925BANY9) (code tree 52b48b42487f07e0151810a23fdd08f014787175) (brief sha256:dc8421f7186636ffb3e6fc1efd87f9b9fa49aee0a91593ca67bed70569d1d980)
