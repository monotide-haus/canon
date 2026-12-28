---
kind: feature
touches: []
---

# 잃은 변경과 잃은 리뷰로 좁히는 옵션에 제 이름을 준다

Source: 이 저장소의 이슈 #445에 남은 마지막 baseline 두 곳. `cli-design` 검사가 `--change`와 `--review`의 모양이 명령마다 다르다고 한다.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "across leaves an option name keeps one value name, arity, meaning and value set" ([명령의 옵션](docs/design/000-cli-commands-0-28.md#how-to-read-the-tables)) | F1. 뜻과 개수가 다른 두 옵션의 이름을 가른다 | 없음. 지금은 `findings settle`만 이 규칙과 어긋난다 |
| "When canon findings settle previews, whole and narrowed by --change or --review" ([시나리오](.canon/specs/kind=feature/area=finding/settle.feature) `finding.settle.01`) | F1. 좁히는 옵션의 이름만 바꾼다 | 문장의 두 옵션 이름을 새 이름으로 고친다 |
| "narrow to one missing change (--review narrows to a review)" ([리뷰 안내](canon/skills/reference/canon-review.md), `findings settle`) | F1 | 안내의 예를 새 이름으로 고친다 |

## Intent

`--change`와 `--review`는 다른 명령에서 있는 변경 하나, 있는 리뷰 하나를 가리킨다. `findings settle`에서만 없어진 것을 가리키고 여러 번 쓸 수 있다. 뜻과 모양이 다른데 이름이 같아, 다른 명령에서 익힌 대로 쓰면 `SOURCE_PRESENT`로 거절된다.

## Desired outcome

==**없어진 것을 가리키는 두 옵션은 `--missing-change`와 `--missing-review`다.**==

- 하는 일, 답, 기록은 그대로다. 옛 이름은 받지 않는다.
- 스크립트에 옛 이름을 적은 곳은 올릴 때 이름을 바꾼다. 거절이 새 이름을 말한다. 설정과 기록은 바뀌지 않는다.
- 기존 시나리오는 미리보기를 좁히는 하나에서 옵션 이름만 고친다.

## User flow

1. F1 에이전트가 없어진 변경의 지적을 정리하려 한다 → ==**`canon findings settle --missing-change <변경>`을 부른다**== → 그 변경을 가리키는 지적만 목록에 나온다.

## Step detail

User names: `canon findings settle`, `--missing-change`, `--missing-review`, `--change`, `--review`, `--input`, `missingChange`, `missingReview`, `UNKNOWN_ARGUMENT`

### F1 좁히기

- 두 옵션은 지금처럼 여러 번 쓸 수 있다. `--missing-review`는 짧은 번호 여덟 자리도 받는다.
- `--input`의 이름은 `missingChange`와 `missingReview`다.
- ==**이 명령에 `--change`나 `--review`를 주면 `UNKNOWN_ARGUMENT`이고, 거절이 새 이름을 말한다.**==
- 다른 명령의 `--change`와 `--review`는 그대로다.

## Acceptance

- F1: 없어진 변경 하나와 없어진 리뷰 하나를 가리키는 지적이 있을 때, 두 옵션이 각각 그 지적만 낸다. ==**목록의 내용은 옛 이름으로 부르던 때와 같다.**==
- F1 실패 경로: `--change`로 부르면 거절되고 아무것도 적히지 않으며 거절에 `--missing-change`가 있다. 여러 건을 한 번에 넣는 `--input`도 같다.

## Questions and assumptions

- 가정: 옛 이름을 함께 받는 기간을 두지 않는다. 이 명령은 사람이 드물게 부르고, 거절이 새 이름을 말한다.

## Out of scope

- `findings settle`이 정리하는 것과 승인의 규칙.
- 다른 명령의 옵션 이름.

Approved: journey 2026-12-28T06:20:55Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAXMVZQ11JP7PKZ7VQVP9BJ1)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAXMVZQ11JP7PKZ7VQVP9BJ1) (code tree 410bb28524103a95af2ac3f406444cd7b5842a6e) (brief sha256:9217fcd122bd222ed776d07743c0d84e92183b39448d9933b5f19ede239f0b8f)
