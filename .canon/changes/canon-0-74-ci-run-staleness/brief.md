---
kind: feature
touches: []
---

# CI의 최근 전체 실행으로 증거의 낡음을 가린다

Source: [Links and the gate](docs/design/040-server.md#change-links), [Code facts](docs/design/040-server.md#code-facts), [The test behind a record](docs/design/050-test-targets.md#test-targets).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "Old evidence whose commit is not there is judged as in local mode" ([Links and the gate](docs/design/040-server.md#change-links)) | F2. 최근 전체 실행에서 시험이 통과하면 옛 커밋이 밀려도 낡지 않는다 | 다르다. 커밋 거리 대신 최근 전체 실행의 통과 여부로 가린다 |
| "Facts sent by CI were rejected: the server could not check them" ([Code facts](docs/design/040-server.md#code-facts)) | F1. CI의 전체 시험 결과는 `ci_run` 한 건으로 남기고 커밋은 서버가 확인한다 | 다르다. 시나리오마다 쓰지 않고 실행 한 건만 받는다 |
| "The gate reads the stored report, takes the package from the case's `classname`" ([The test behind a record](docs/design/050-test-targets.md#test-targets-names)) | F2. 실행 기록과 증거의 시험 이름 맞대기에 기존 패키지·마지막 마디 규칙을 쓴다 | 없음 |
| "Old evidence leaves the ledger for the archive" ([Large files and old evidence](docs/design/040-server.md#large-files)) | F1. 서버는 저장소마다 최신 `ci_run` 몇 건만 두고 나머지는 보관으로 옮긴다 | 없음 |

| 남들의 방식 | 따르는가 |
|---|---|
| 경로·영향 범위 기반 재검증(Bazel, Turborepo) | 따르지 않는다. 공용 코어가 자주 바뀌면 시험 파일 대부분이 바뀌어 낡음이 남는다 |
| 실행마다 시나리오별 증거 재기록(`ci-run` 규칙) | 따르지 않는다. 장부가 실행마다 늘고 독립 심사까지 연쇄로 낡는다 |
| 기본 브랜치 전체 CI 실행 결과를 한 건으로 저장해 조회 | F1·F2가 따른다. 증거와 심사를 건드리지 않고 통과 여부만 갱신한다 |

## Intent

현재 `evidence-stale`은 증거 커밋과 HEAD 사이의 커밋 거리로 낡음을 가른다. 기본 브랜치에서 매일 전체 시험이 통과해도 커밋이 쌓이면 수천 건이 한꺼번에 낡아 통과 중인 증거를 되풀이해 다시 적어야 한다.

시험 파일이나 패키지 변경으로 범위를 좁혀도 공용 모듈이 바뀌면 대부분이 낡음으로 남는다. 시나리오 본문 변경만 보면 코드 회귀로 시험이 깨진 경우를 놓친다.

## Desired outcome

==**기본 브랜치의 최근 전체 CI 실행에서 묶인 시험이 통과하면 증거는 낡지 않으며, 아무도 증거를 다시 적지 않는다.**==

- CI는 전체 시험 종료 시 JUnit 묶음을 실행 기록 한 건으로 넘기고, 시나리오 증거와 심사는 건드리지 않는다.
- 실패·건너뜀·누락 시험, 시나리오 본문 변경, 오래 멈춘 전체 실행만 낡음으로 드러난다.

## User flow

1. F1 기본 브랜치 전체 CI가 분할 잡의 JUnit을 모은다 → `canon ci-runs add`로 실행 기록 한 건을 저장한다 → 최신 실행이 갱신되고 이전 기록은 보관으로 옮겨진다
2. F2 `canon gate check`, `canon status`, 서버 단건 판정이 낡음을 묻는다 → ==**묶인 시험을 최신 전체 실행에서 찾아 통과·실패·건너뜀·없음을 가린다**== → 통과한 시험은 낡지 않고, 문제가 있는 시험과 오래된 실행만 낡음으로 보고한다
3. F3 저장소 관리자가 새 규칙을 켠다 → 기본 수준 `warn`으로 낡음과 풀린 건수를 확인한다 → 기준이 맞으면 `error`로 높인다

## Step detail

User names: `ci_run`, `ci-runs add`, `evidence-stale`, `max_commits_behind`, `max_run_age_days`, `ci_run_stale`, `test_changed`

### F1 전체 실행 기록

- 새 기록 종류 `ci_run`을 추가한다(에이전트 실행 기록 `run`과 별개).
- `ci_run`에는 CI 실행 신원, 커밋, 코드 트리, 기본 브랜치 여부, 보고서 요약, 각 시험 케이스의 패키지·이름·결과를 담는다.
- `canon ci-runs add --report junit:<경로>... --from-ci`는 분할 잡 JUnit 여럿을 받아 `ci_run` 한 건으로 기록한다. ==**호출 한 번이 완전한 전체 실행 한 건이므로 부분 보고서 때문에 시험 없음으로 오판되지 않는다.**==
- 원격 서버는 CI·워크로드 토큰의 `ci-runs add`를 허용하며 커밋이 저장소에 있을 때만 수락하고 고정한다.
- 서버는 저장소마다 최신 `ci_run`을 기본 5건만 활성 장부에 두고 이전 기록은 보관 폴더로 옮긴다.

### F2 최신 실행 기준 낡음 판정

- `canon gate check`, `canon status`, 서버 단건 판정이 같은 규칙을 따른다.
- 기본 브랜치 전체 실행 `ci_run`만 쓰며 PR 부분 실행은 무시한다.
- 최신 통과 증거에 묶인 시험을 최신 `ci_run`에서 기존 패키지·마지막 마디 규칙으로 찾는다. 이름이 바뀌었어도 시나리오 ID가 든 통과 케이스가 있으면 찾은 것으로 본다.

| 최신 기본 브랜치 전체 실행 상태 | 판정 |
|---|---|
| 묶인 시험 모두 통과 | 낡지 않음(커밋 거리 미적용) |
| 하나라도 실패·건너뜀·누락 | 낡음(해당 시험 이름 보고) |
| 실행 뒤 코드가 바뀌고 `max_run_age_days` 초과 | 낡음(저장소 단위 한 줄 `ci_run_stale`) |
| 저장소에 `ci_run` 아직 없음 | 시나리오 실패 없이 권고 한 줄 |

- 시나리오 본문이 바뀌면 기존 규칙대로 증거를 다시 청한다.
- 시험 함수 본문 변경은 막지 않고 규칙 시작일 이후부터 `test_changed` 경고로만 알린다.
- 캡처·명령 출력처럼 시험 케이스가 없는 증거는 기록된 경로가 바뀐 때만 낡고, 경로가 없으면 경고 목록으로만 남긴다.

### F3 정책 설정과 전환

- 새 규칙의 기본 수준은 `warn`이며 정책 이력의 승인 시각과 시작일을 따른다.
- `ci_run` 기반 낡음 판정이 켜진 저장소에서는 `max_commits_behind` 상한을 적용하지 않는다.

## Acceptance

- F1: 분할 JUnit 4개를 `canon ci-runs add --report ... --from-ci`로 넘기면 `ci_run` 한 건이 기록되고 기존 증거·심사는 바뀌지 않는다. 한도를 넘긴 이전 `ci_run`은 보관 폴더로 옮겨진다.
- F1 실패 경로: PR 실행, 없는 커밋, 깨진 JUnit, 빈 보고서 목록은 거절되고 기록을 쓰지 않는다.
- F2: ==**증거가 1,000커밋 뒤처져도 최신 `ci_run`에서 시험이 통과하면 게이트·상태·서버 모두 낡음 0건을 답한다.**==
- F2 실패 경로: 묶인 시험의 실패·건너뜀·누락은 시험 이름을 적어 낡음으로, 코드 변경 뒤 `max_run_age_days` 초과는 저장소 단위 한 줄로 보고한다. `ci_run` 부재 시 권고 한 줄만 남긴다.
- F3: 기본 `warn`에서는 권고만 출력하고 종료 코드 0이며, `error` 승인 시 게이트 위반이 된다.
- F3 실패 경로: 시험 케이스 없는 증거는 경로 부재 시 경고만 남고, 기록된 경로 파일이 바뀌면 낡음으로 잡힌다.

## Questions and assumptions

- 가정: 기본 브랜치 전체 실행의 허용 나이 기본값은 7일(`max_run_age_days: 7`)로 두고, 릴리스 때만 전체 실행을 돌리는 저장소는 정책 옵션으로 기간을 늘릴 수 있다.
- 가정: `ci_run`은 새 기록 종류이므로 서버와 CLI를 0.74.0 이상으로 올린 저장소부터 `ci-runs add`를 켠다.

## Out of scope

- CI에서 실행되지 않는 실기기·라이브 서비스 수동 시험의 자동 판정.
- 시험 자체의 강도나 커버리지 품질 평가.
- 실행 기록으로 시나리오별 증거 레코드를 자동 생성하는 기능.

Approved: journey 2026-12-29T11:50:15Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MB0E70M5JNHSCVENZFDCHGED)" (delegated to orchestrator secretariat under policy sha256:a98f667f8808fd58ebc9845346c4ecee6cbf7e3ca13a1616281b5b86c8990784 after review 01MB0E70M5JNHSCVENZFDCHGED) (code tree 2ecc629c534ae52c67e9a6257ee63591b208d302) (brief sha256:95e4ad901e143140dcaac0a4f291bad5ed0203783491947a2711cc30f85fec12)
