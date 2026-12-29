---
kind: feature
touches: []
---

# 버린 안이 그것을 버린 결정을 말하지 않으면 알려 준다

Source: 이 저장소의 이슈 #486. 설계: [모든 일에는 의도가 있다](ARCHITECTURE.md#1-every-work-has-intent).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "사실인 기록의 과정이나 모양이 모자란 것만 린트다." (.canon/changes/canon-0-72-lint/brief.md) | F1. 버린 안의 줄은 브리프의 모양이라 린트 규칙이다 | 없음 |
| "새로 더하는 규칙의 기본값은 `warn` 이하로 낸다." (.canon/changes/canon-0-72-lint/brief.md) | F1. 기본값은 `warn`이다 | 없음 |
| "one regular expression per evidence kind the repository declares" ([워크플로 안내](canon/skills/reference/canon-workflows.md)) | F1. 결정의 참조는 이 패턴으로 알아본다 | 다르다. 증거에 쓰던 패턴을 브리프의 참조에도 쓴다. 설정을 새로 두지 않는다 |

## Intent

브리프에 버린 안을 적어 두면 같은 안을 떠올린 사람이 뒤에 읽는다. 어느 결정이 버렸는지, 또는 무엇을 버렸는지가 없으면 같은 질문이 다시 열린다. 지금은 아무것도 작성자에게 알려 주지 않는다.

## Desired outcome

==**버린 안의 줄에 결정의 참조나 버린 것이 빠지면 `canon briefs check`가 작성자에게 알려 준다.**==

- 저장소가 참조의 꼴을 하나도 적지 않았으면 묻지 않는다. 판정은 지금과 같다.
- 경고일 뿐이라 종료 값과 승인은 그대로다.

## User flow

1. F1 작성자가 버린 안을 적고 `canon briefs check`를 부른다 → ==**빠진 것이 있는 줄마다 경고와 고칠 말을 본다**== → 참조와 버린 것을 채우면 경고가 사라진다.

## Step detail

User names: `canon briefs check`, `canon briefs approve`, `canon.yaml`, `workflows.patterns`, `brief.set-aside`, `lint.rules`, `warn`, `error`, `off`, `waive`, `Rejected:`

### F1 버린 안의 줄

- 버린 안의 줄은 `Rejected:`로 시작하는 줄이다. 목록 표시와 강조는 떼고 본다.
- 저장소의 언어가 한국어면 「버린 안:」, 일본어면 「却下案:」으로 시작하는 줄도 같다.
- 이어지는 줄은 한 줄로 본다. 콜론 뒤가 비고 아래에 목록이 있으면 항목마다 본다.
- 표의 칸, 인용, 코드 블록의 줄과 「없음」은 보지 않는다.
- ==**참조는 `workflows.patterns`의 어느 패턴과 맞는 낱말이다.**== 뒤에 붙은 조사는 떼고 맞춘다.
- 참조가 없으면 경고한다. 참조와 주소 말고 남는 말이 없어도 경고한다.
- 규칙 `brief.set-aside`는 다른 브리프 규칙처럼 `lint.rules`에서 수준을 정하고 `waive`로 면제한다. 적지 않으면 `warn`이다.
- 초안은 언제나 본다. 이 판이 나오기 전에 승인한 브리프는 보지 않는다.

## Acceptance

- F1: 참조와 버린 것이 있는 줄은 아무것도 내지 않는다. 채운 뒤에 다시 부르면 경고가 없다.
- F1 실패 경로: ==**참조가 없는 줄과 참조만 있는 줄은 저마다 경고 하나이고 종료 값은 0이다.**== 수준을 `error`로 정하면 같은 줄이 승인을 막고, `off`면 묻지 않는다.
- F1: 패턴을 적지 않은 저장소에서는 같은 브리프에 경고가 없다.

## Questions and assumptions

- 가정: 버린 안의 줄을 알아보는 말은 셋이다. 다른 말로 적은 줄은 지나간다.
- 버린 안: 참조의 꼴을 정책의 새 옵션으로 받는 안. `canon.yaml`의 패턴과 두 벌이 된다 (#486).
- 버린 안: 빠진 줄을 처음부터 막는 안. canon을 올린 저장소의 승인이 멈춘다 (#486).

## Out of scope

- 참조가 가리키는 결정이 실제로 있는지 확인하는 일.
- 「대신하는 결정」 절의 줄. 그 줄은 지금의 규칙이 본다.

Approved: journey 2026-12-29T06:58:49Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB09DDKN2527H3H76HC2WC3X)" (delegated to orchestrator secretariat under policy sha256:deb3548354b1e366fd199674793adec3bd9305cd469e0430e4a0f80323a06f23 after review 01MB09DDKN2527H3H76HC2WC3X) (code tree 1b096fd202c17571e05e20d8a0bec8cf0f4cae53) (brief sha256:e7169f0510eaa88031baae52813264eed0aa5f0eddefcc07eab70e5ef84a65a1)
