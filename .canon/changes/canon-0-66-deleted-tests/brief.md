---
kind: feature
touches: []
---
# 지우거나 이름을 바꾼 시험을 gate check가 알아본다

Source: monotide-haus/canon#417. 설계: [The test behind a record](docs/design/test-targets.md#test-targets).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| 낡은 증거는 gate의 실패로 보여야 한다 ([Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence)) | 기본은 알림, 저장소가 켜면 실패 | 올리자마자 빨개지지 않게 단계를 둔다 |
| 0.58의 `canon-0-58-scenario-lifecycle`: 파일이 없는 기록은 말없이 건너뛴다 | 이름으로 찾고, 못 찾으면 센다 | 말없이 건너뛰면 통과로 읽힌다 |
| 같은 브리프: 매크로가 만든 이름은 다루지 않는다 | 판단 못 함으로 센다 | 없음 |
| #417의 요청: 기록할 때 시험을 정의한 곳이 하나면 파일을 채운다 | ==**짓지 않는다.**== | 파일을 채우면 같은 이름이 다른 모듈에 남은 경우까지 잡는다. 대신 시험을 고치지 않고 옮기기만 해도 낡은 기록이 된다. 옮기는 일이 더 잦아서 이름으로만 찾는다 |

## Intent

`cargo nextest`의 보고서에는 파일 이름이 없다. 그래서 그 시험을 지워도 gate check는 모른다. canon 저장소의 커밋 `690a4af929`를 이름으로 세면 증거가 있는 시나리오 가운데 79개의 시험이 없다. 76개는 남은 시험이 하나도 없고 3개는 일부만 남았다. 37개는 알 수 없다.

## Desired outcome

==**없는 시험에 기댄 시나리오는 이름이 나오고, canon이 알 수 없는 것은 수로 나온다.**==

## User flow

1. F1 시험을 지우거나 이름을 바꾼 뒤 `canon gate check`를 돌린다 → 그 시나리오와 없는 시험 이름이 알림에 나온다. 판단할 수 없는 것은 한 줄에 수로 나온다.
2. F2 ==**저장소가 목록을 비운 뒤 정책에 `test_targets: {mode: require}`를 적는다 → 그 뒤로 없는 시험은 실패다.**==

## Step detail

User names: `canon gate check`, `canon evidence add`, `test_targets`, `mode`, `warn`, `require`, `missing_tests`, `untold_tests`, `stale-evidence`, `--test-file`, `canon scenarios retire`, `rstest`, `test_case`, `fn`

### F1 알아보기

- 최신의 통과한 증거에서, 파일 이름이 없는 시험만 이름으로 찾는다. 저장해 둔 보고서가 말하는 패키지의 Rust 파일에서 시험 속성이 붙은 `fn`을 찾는다. 주석과 문자열 속의 `fn`은 세지 않는다.
- `rstest`와 `test_case`가 만든 사례는 그 속성이 붙은 함수가 있으면 있는 것이다.
- ==**판단 못 함은 실패시키지 않고, 통과로 치지도 않는다.**== 매크로 인자나 문자열에만 있는 이름, 시험 속성이 없는 함수가 그렇다. 이름을 조립하는 패키지, 다른 패키지로 옮긴 함수도 그렇다. Rust가 아닌 보고서와 읽을 수 없는 트리도 여기에 든다.
- 다른 패키지의 매크로가 조각으로 만든 이름은 없다고 나온다. 새 증거에 `--test-file`을 주면 벗어난다.
- 같은 패키지에 이름이 같은 시험이 남아 있으면 있는 것으로 본다. 시험 이름을 적지 않은 증거는 세지 않는다.
- 문서 시험은 nextest가 돌리지 않는다.
- 파일 이름이 있는 증거가 지금 실패하는 것은 그대로 실패한다.
- Rust 파일에서는 함수 이름을 낱말 전체로도 맞춘다. 끝에 말을 덧붙여 바꾼 이름이 여기서 드러난다. 지금 검사는 통과시키는 것이라 `missing_tests`로 알리고, `require`에서만 실패다.
- 트리는 한 번 실행에 한 번만 읽는다.

### F2 켜기

- 기본값은 `warn`이다. `require`면 시나리오마다 `stale-evidence`가 된다.
- 값이 틀리면 gate check가 실패한다. 옛 판은 이 키를 모르므로, 모든 체크아웃과 CI를 올린 뒤에 적는다.
- 옮겨 가는 길: 알림의 목록을 읽는다 → 시험이 있으면 새 증거를 남기고, 동작을 없앴으면 `canon scenarios retire`를 한다 → 켠다.

## Acceptance

- ==**F1 Scenario: 이름만 있는 증거의 시험을 지우거나 이름을 바꾸면 `missing_tests` 알림에 시나리오와 이름이 나오고 종료 코드는 0이다.**==
- F1 Scenario (failure path): 판단할 수 없는 기록은 `untold_tests` 알림에 수로 나오고 실패가 아니다.
- F2 Scenario: `require`에서 없는 시험은 `stale-evidence`로 실패한다.
- F2 Scenario (failure path): 모르는 값은 gate check를 실패시킨다.

## Questions and assumptions

- 결정: 없는 시험은 일부든 전부든 `warn`으로 시작한다. 위 커밋에서 79개가 여기에 해당하고, 바로 `require`면 79개가 실패한다.
- Assumption: 이름으로 찾는 것은 Rust만 한다. bun과 vitest의 보고서는 파일을 말한다.
- Assumption: bun과 vitest의 옛 기록에는 파일 이름이 빠진 것이 있다. 그런 저장소에는 `untold_tests`가 길게 나온다. 두 저장소에서 85개와 504개를 보았다. 실패는 아니다.

## Out of scope

- `canon evidence add`와 `add-all`이 파일을 채우는 일.
- 다른 gate 검사, 서버, 워크플로.
- 이미 있는 증거를 고치는 일.

Approved: journey 2026-12-26T02:20:10Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAR254BXR6JN0G24GW841VD3)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAR254BXR6JN0G24GW841VD3) (code tree 10544c99ef134d3c3944e831a8b5bc6ecffafd81) (brief sha256:307a82ce7f861e5fc410305da3e41ea8b9da2af52d40436b25170514becb023c)
