---
kind: feature
touches: []
---
# 로드맵에 제품의 단계와 마일스톤에 모자란 것을 적을 수 있게 한다

Source: 제품판이 보여 주는 세 칸. 다른 도구 둘이 같은 모양을 읽는다. 설계: [The three things](docs/design/plan-graph.md#works-model).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| 로드맵 파일: "A milestone gets a closing condition" ([The three things](docs/design/plan-graph.md#works-model)) | F1. 끝나는 조건은 그대로 두고, 파일에 적을 수 있는 칸 셋을 더한다 | 더한다. 설계는 이 셋을 말하지 않는다. 지금은 `canon roadmap check`가 모르는 키로 거절한다 |
| "No status is written by hand" (같은 절) | F1. `held`와 `lacks`는 사람이 적는 설명이고 상태가 아니다 | 없음. 상태는 계속 계산만 한다 |
| "Reading: what a product board needs, in one answer" ([Stages](docs/design/plan-graph.md#stages)의 다섯째) | F1, F2. 파일에 적고 검사하는 데까지 짓는다 | 좁힌다. 한 번의 답은 그 단계의 브리프에서 짓는다 |

## Intent

`canon roadmap check`는 모르는 키를 거절한다. 그래서 제품판에 단계를 보이려고 이 칸들을 적은 저장소는 CI가 실패한다.

## Desired outcome

==**세 칸을 적은 로드맵이 `canon roadmap check`를 통과하고, 잘못 적은 칸은 자리와 함께 거절된다.**==

## User flow

1. F1 로드맵을 쓰는 이가 `stages`를 적고 마일스톤에 `stage`와 `lacks`를 적은 뒤 `canon roadmap check`를 부른다 → 통과한다. 셋을 적지 않은 파일의 판단은 전과 같다.
2. F2 단계를 잘못 적고 `canon roadmap check`를 부른다 → ==**그 자리와 코드가 답에 나오고 실패한다.**==

## Step detail

User names: `canon roadmap check`, `canon milestones list`, `canon milestones get`, `spec/roadmap.json`, `schemaVersion`, `stages`, `stage`, `lacks`, `held`, `basis`, `id`, `title`, `ROADMAP_INVALID_SCHEMA`, `ROADMAP_DUPLICATE_ID`, `ROADMAP_UNKNOWN_STAGE`, `ROADMAP_UNKNOWN_DEPENDENCY`, `dependsOn`

### F1 받는 모양

```json
{"schemaVersion": 2,
 "stages": [{"id": "s1", "title": "Come in and talk", "held": {"basis": "why it stands still"}}],
 "milestones": [{"id": "m1", "stage": "s1", "lacks": "one line", "title": "M1", "order": 1, "links": {"canon": ["billing"]}}]}
```

- 셋 다 없어도 되고 `held`도 없어도 된다. `schemaVersion`은 2 그대로다.
- `stages`는 빈 목록이어도 된다. `id`는 마일스톤의 `id`와 같은 모양이고, `title`과 `basis`는 비지 않은 글이다. `lacks`는 비지 않은 한 줄이다.
- ==**canon은 이 값으로 아무것도 계산하지 않는다.**== `canon milestones list`와 `canon milestones get`의 답은 한 글자도 달라지지 않는다.

### F2 거절

| 잘못 적은 것 | 코드 |
|---|---|
| `stages`의 어느 `id`도 아닌 `stage`. `stages`가 없을 때도 같다 | `ROADMAP_UNKNOWN_STAGE` |
| 같은 `id`의 단계 둘 | `ROADMAP_DUPLICATE_ID` |
| 빈 `lacks`, 두 줄인 `lacks` | `ROADMAP_INVALID_SCHEMA` |
| `basis` 하나만 있는 묶음이 아닌 `held`, 모르는 키, 틀린 타입 | `ROADMAP_INVALID_SCHEMA` |

## Acceptance

- ==**F1 Scenario: 세 칸을 모두 적은 로드맵과 하나도 적지 않은 로드맵이 통과하고, 마일스톤의 답은 같다.**==
- F1 Scenario (failure path): 세 칸이 아닌 새 키는 지금처럼 거절된다.
- F2 Scenario (failure path): 없는 단계를 부르는 `stage`와 겹치는 단계 `id`는 거절된다.
- F2 Scenario (failure path): 빈 `lacks`, 두 줄인 `lacks`, 틀린 `held`는 거절된다.

## Questions and assumptions

- 결정: 새 코드 하나 `ROADMAP_UNKNOWN_STAGE`를 더한다. 없는 단계를 부르는 `stage`는 가리키는 대상이 없는 것이다. `dependsOn`의 `ROADMAP_UNKNOWN_DEPENDENCY`처럼, 이 파일의 다른 없는 대상도 따로 코드가 있다. 모양 오류와 같은 코드로 답하면 부르는 쪽이 파일이 깨진 것으로 읽고, 릴리스 뒤에 코드를 바꾸면 호환이 깨진다.
- Assumption: 빈칸만 있는 글은 빈 것으로 본다. 이 파일의 다른 글 칸과 같다.
- Assumption: 어느 마일스톤도 부르지 않는 단계는 받는다.
- Assumption: 0.66보다 낮은 canon은 세 칸이 있는 로드맵을 거절한다. 변경 기록의 Before you upgrade에 적는다.

## Out of scope

- 제품판과 그것이 읽을 답.
- 이 값으로 상태나 순서를 계산하는 일.
- 저장소의 로드맵에 단계를 적는 일.
- 출력의 모양.

Approved: journey 2026-12-26T16:58:04Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MASMHNQW5BRS33RXMMPPBH67)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MASMHNQW5BRS33RXMMPPBH67) (code tree cbabd35adb9480add9e138f5aa2fef3e5bff993c) (brief sha256:6d2e8fed7f2b2dd9cebe0b9086f549c22341bbc12147db71d2a63b2e64c6dc84)
