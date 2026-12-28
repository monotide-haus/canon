---
kind: feature
touches: []
---

# 풀 리퀘스트 검사는 그 풀 리퀘스트의 기록만 읽는다

Source: 이 저장소의 이슈 #374에 남은 일 가운데 `gate check --pull-request`가 원장 전체를 읽는 것. 남은 다른 일인 `status`는 다루지 않는다.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "It judges the linked changes and the policy only, so an unfinished change elsewhere cannot turn it red." ([Links and the gate](docs/design/040-server.md#change-links)) | F1. 판정하는 것만 읽는다 | 없음. 지금은 판정은 그렇게 하고 읽기는 모두 한다 |
| "답에 원장 전체의 수가 들어 있어 따로 브리프가 있어야 한다" ([0.68 바뀐 것만 읽기](.canon/changes/canon-0-68-read-what-changed/brief.md), 결과 표의 F4) | F2. 이 검사의 수는 판정한 것만 센다 | 바꾼다. 풀 리퀘스트에 대한 답에 저장소 전체의 수가 있을 까닭이 없다. 전체의 수는 `gate check`가 그대로 답한다 |
| "absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure" ([설계](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1, F3. 읽히지 않는 원장 파일은 어느 변경의 것이든 지금처럼 나온다 | 보관 파일은 이은 변경의 것과 `--diff` 범위가 바꾼 것만 본다. 나머지는 `gate check`가 본다 |
| "**The records win.** The database learns of a recorded event only by reading the committed record" ([One database](docs/design/020-plan-graph.md#works-database)) | F1. 색인은 파일의 상태가 그대로일 때만 믿는다 | 없음. 색인의 자리는 그대로다. 고르는 데 쓰는 칸이 늘어 옛 색인은 한 번 다시 만들어진다 |

## Intent

`gate check --pull-request`는 풀 리퀘스트에 이은 변경만 판정한다. 그러나 판정하기 전에 원장의 기록과 보관한 기록을 모두 연다. canon의 저장소에서는 파일 20,000개를 열고 메모리 395MB를 쓴다. 풀 리퀘스트마다 도는 검사이므로 저장소가 클수록 CI의 비용이 커진다.

## Desired outcome

==**검사가 여는 기록이 이은 변경의 크기를 따르고, canon의 저장소에서 최대 메모리가 200MB 아래다.**==

- 판정, 까닭, 위반, 종료 값은 그대로다. 하나만 엄해진다. `--diff` 범위가 바꾼 다른 변경의 깨진 보관 기록은 이제 막는다.
- 이 검사의 증거 등급, 덮은 범위, 알림은 판정한 것만 센다. 필드의 이름과 모양은 그대로다.
- 올린 뒤 첫 검사부터 그렇다. 설정, 승인, 기록은 바뀌지 않는다. 이 수를 저장소 전체의 수로 읽던 곳은 `gate check`의 답을 읽는다.
- 기존 시나리오의 문장은 바뀌지 않는다.

## User flow

1. F1 CI가 `canon gate check --pull-request <번호>`를 부른다 → ==**이은 변경의 기록만 읽고 같은 판정을 낸다**== → 풀 리퀘스트가 합쳐지거나 막힌다.
2. F2 리뷰어가 그 답의 수를 읽는다 → 증거 등급과 덮은 범위가 이은 변경의 것이다 → 저장소 전체가 궁금하면 `canon gate check`를 부른다.
3. F3 에이전트가 읽히지 않는 기록이 있는 저장소에서 검사를 부른다 → 어느 파일인지 답에 있다 → 그 파일을 고친다.

## Step detail

User names: `canon gate check`, `--pull-request`, `--rev`, `--diff`, `--json`, `alcoa`, `meta.coverage`, `advisories`, `concurrent_events`, `pullRequest`, `verdict`, `.canon/index/`, `REPO_ERROR`

### F1 판정

- 여는 기록은 이은 변경, 그 흐름에 태그한 시나리오, 그것을 거느린 subject, 그 시나리오의 증거와 리뷰와 지적이다. 보관한 기록도 같은 기준으로 고른다.
- ==**색인이 없거나 낡았으면 첫 부름이 색인을 만든다. 그 부름은 모든 기록을 읽고 판정에 쓰는 기록만 한 번 더 열지만, 읽은 글을 들고 있지 않아 최대 메모리는 200MB 아래다.**== CI는 늘 색인 없이 시작한다.
- 이은 변경이 없는 번호, 여러 변경을 이은 번호, `--rev`와 함께 부른 검사, 서버가 부른 검사의 답은 지금과 같다.
- `--pull-request` 없이 부른 `gate check`는 지금처럼 모두 읽는다.

### F2 수

- `alcoa`의 수와 `meta.coverage`는 판정한 시나리오, subject, 변경, 증거만 센다.
- `advisories`의 `concurrent_events`는 이은 변경에서 겹쳐 적힌 것만 말한다.
- 정책에 대한 알림은 지금 그대로 나온다.

### F3 읽히지 않는 파일

| 파일 | 지금 | 뒤 |
|---|---|---|
| 원장의 기록, 이은 변경이나 이름으로 알 수 없는 것 | 막는다 | 막는다 |
| 원장의 기록, 이름이 다른 변경이라고 말하는 것 | 막지 않는다 | 막지 않는다 |
| 보관한 기록, 이은 변경의 것 | 막는다 | 막는다 |
| 보관한 기록, 다른 변경의 것, `--diff` 범위가 바꾼 것 | 까닭에만 나온다 | 막는다 |
| 보관한 기록, 다른 변경의 것, 그 밖 | 까닭에 나온다 | 이 검사에는 나오지 않고 `gate check`에 나온다 |

- 읽히지 않는 파일은 색인에 들지 않으므로 부름마다 다시 연다.
- 기록은 풀 리퀘스트를 거쳐 들어온다. 그래서 `--diff` 범위가 바꾼 기록 파일은 어느 변경의 것이든 열어 본다. 깨진 보관 기록은 그것을 들이는 풀 리퀘스트에서 드러난다.

## Acceptance

- F1: canon의 저장소에서 두 풀 리퀘스트를 검사한 `verdict`, `violations`, 까닭, 종료 값이 0.70과 같다. ==**최대 메모리가 200MB 아래이고, 이은 변경과 무관한 변경의 기록 파일을 열지 않는다.**==
- F1: 기록 수가 열 배인 저장소에서도 여는 기록의 수가 같다.
- F1 실패 경로: 색인을 만든 뒤 이은 변경의 증거를 고쳐 어긋나게 하면 검사가 막는다. 색인 없이 부른 답과 같다.
- F2: 두 변경이 있는 저장소에서 하나를 이은 번호의 수는 그 변경의 것이고, `gate check`의 수는 둘의 것이다.
- F2 실패 경로: 잇지 않은 변경에 겹쳐 적힌 기록이 있으면 이 검사는 말하지 않고 `gate check`는 말한다.
- F3: 표의 다섯 줄을 하나씩 만들어 막는지 아닌지가 표와 같다.

## Questions and assumptions

- 가정: 이 검사의 수를 읽는 프로그램은 서버의 풀 리퀘스트 검사뿐이고, 그것은 판정과 위반과 이은 변경만 읽는다. API로 답 전체를 받는 이가 있을 수 있어 변경 기록의 「올리기 전에」에 적는다.
- 가정: 수를 색인에서 세어 저장소 전체의 값으로 지키는 길은 고르지 않는다. 읽는 이가 없는 값을 위해 색인이 커진다.
- 가정: 200MB는 계산한 값이다. 지은 뒤 재어 넘으면 남은 것이 무엇인지 이슈에 적는다.

## Out of scope

- `canon status`와 `--pull-request` 없는 `gate check`가 읽는 양.
- 색인을 데이터베이스로 바꾸는 일.
- 판정 규칙.

Approved: journey 2026-12-28T05:54:54Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAXKD9A1MW7WFCEQGSSCR6JD)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAXKD9A1MW7WFCEQGSSCR6JD) (code tree 390b2e4b09eecfd1fe3623a5051db1ac8f59d37c) (brief sha256:0956f50c6fcb88909b2db1599dfe0dcbb7b4e9056bf98d6dc83e9ecdc5ad6bd0)
