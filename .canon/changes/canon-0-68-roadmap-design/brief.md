---
kind: feature
touches: []
---
# 마일스톤에 그 일을 설명하는 설계 문서를 적을 수 있게 한다

Source: 같은 로드맵 파일을 읽는 제품판과 맞춘 모양. 설계: [The three things](docs/design/plan-graph.md#works-model).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A milestone gets a closing condition" ([The three things](docs/design/plan-graph.md#works-model)) | F1. `design`은 읽는 이를 위한 설명이다. 상태를 셀 때 보지 않는다 | 없음 |
| "read from the files that already hold it; nobody keeps a second list" (같은 절) | F1. 설계의 글을 옮겨 적지 않고 저장소의 문서를 가리키기만 한다 | 없음 |
| "Told and never refused" ([What a change takes away](docs/design/plan-graph.md#gone)) | F1. 저장소에 없는 문서나 절은 알리기만 한다 | 없음. 문서를 옮겼다고 CI가 실패하지 않는다 |
| "Reading: what a product board needs, in one answer" ([Stages](docs/design/plan-graph.md#stages)의 다섯째) | F1. 파일의 칸과 `canon milestones get`까지 짓는다 | 좁힌다. 설계는 이 칸을 말하지 않는다. 한 번의 답은 그 단계의 브리프에서 짓는다 |

## Intent

마일스톤에는 제목만 있고, 그 일을 설명하는 설계가 어디에 있는지는 적을 곳이 없다. 제품판을 보는 이는 마일스톤에서 설계로 갈 수 없다. 지금 `canon roadmap check`는 `design`을 모르는 키로 거절한다.

## Desired outcome

==**마일스톤에서 그 설계 문서를 바로 알 수 있고, 가리키는 곳이 없어지면 알려 준다.**==

## User flow

1. F1 로드맵을 쓰는 이가 마일스톤에 `design`을 적고 `canon roadmap check`를 부른다 → 통과한다. `canon milestones get`이 적은 것을 보여 준다. ==**모양이 틀리면 실패하고, 저장소에 없는 문서나 절은 알리기만 한다.**==

## Step detail

User names: `canon roadmap check`, `canon milestones get`, `canon milestones list`, `spec/roadmap.json`, `design`, `ROADMAP_INVALID_SCHEMA`, `ROADMAP_DESIGN_NOT_FOUND`, `advisories`

### F1 적고 확인하기

- 마일스톤의 `design`은 문서의 목록이다. 없어도 된다. 적으면 하나 이상이고 같은 것을 두 번 적지 않는다.
- 하나는 저장소의 Markdown 문서다. 뒤에 `#`과 절 이름을 붙일 수 있고 한글도 된다. 빈칸은 없다.
- 폴더와 문서 이름에는 `:`과 빈칸이 없다. `/`로 시작하지 않고, `.`이나 `..` 폴더와 빈 폴더 이름을 거치지 않는다. 그래서 웹 주소는 안 된다. 어기면 `ROADMAP_INVALID_SCHEMA`다.
- 절 이름은 브리프가 설계를 가리킬 때와 같게 찾는다. 서버에서는 판단하는 커밋의 문서를 읽는다.
- 문서나 절이 없거나, 문서를 읽지 못하거나, 저장소 밖으로 이어지면 `advisories`에 `ROADMAP_DESIGN_NOT_FOUND`와 자리가 나오고 종료 코드는 0이다. `canon gate check`는 달라지지 않는다.
- ==**canon은 이 값으로 아무것도 계산하지 않는다.**== `canon milestones list`의 답은 달라지지 않는다. `canon milestones get`은 모양이 맞는 것을 보여 준다.

## Acceptance

- ==**F1 Scenario: 문서와 절을 적은 로드맵이 통과하고, 마일스톤의 답에 적은 것이 나오며 상태는 적기 전과 같다.**==
- F1 Scenario (failure path): 틀린 모양, 빈 목록, 겹친 것은 자리와 함께 거절된다. 없는 문서와 절은 알림에만 나온다.
- F1 Scenario: 한글 절 이름을 찾는다. 커밋을 정해 판단하면 그 커밋의 문서를 읽는다.
- F1 Scenario (failure path): 알림이 있어도 종료 코드는 0이다. `canon gate check`와 `canon milestones list`의 답은 그대로다.

## Questions and assumptions

- 결정: 모양은 같은 파일을 읽는 제품판과 맞춘 것을 그대로 쓴다.
- Assumption: 0.68보다 낮은 canon은 `design`이 있는 로드맵을 거절한다. 변경 기록의 Before you upgrade에 적는다.

## Out of scope

- 제품판과 그것이 읽을 답.
- 설계 문서의 내용을 읽어 보여 주는 일.
- 저장소의 로드맵에 `design`을 적는 일.
- 다른 저장소의 문서를 가리키는 일.

Approved: journey 2026-12-27T09:14:45Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAVAR6QTD04QFFCQC1PV54DK)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAVAR6QTD04QFFCQC1PV54DK) (code tree dee4e9eddb9512a9f58c520f3f29f3d4dc907a83) (brief sha256:e0a92375babf91156d4cb6f4b2134cc4b197818b880a8845fb826f98c1cb69f4)
