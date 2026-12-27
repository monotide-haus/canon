---
touches: []
---

# 증거를 옮기다 실패하면 하루를 기다리지 않고 곧 다시 옮긴다

Source: 이 저장소의 이슈 #460. 설계: [Large files and old evidence](docs/design/server.md#large-files)

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "DuckDB runs as a child process with a memory limit, once a day." ([같은 절](docs/design/server.md#large-files)) | F1. 하루에 한 번은 성공한 실행을 센다 | 실패한 실행도 그날의 실행으로 세고 있었다. 설계는 실패한 뒤를 적지 않았다 |
| "The first run starts with the server." (`docs/remote/archive.md`) | F1. 그대로다. 실패하면 곧 다시 옮긴다 | 없음 |

## Intent

서버는 뜰 때 옛 증거를 저장소(lake)로 옮긴다. 새 파드의 네트워크가 아직 준비되지 않아 카탈로그에 닿지 못하면 실패를 로그에 적고 24시간을 기다린다. 실패도 실행한 것으로 적어 두므로 서버를 다시 띄워도 옮기지 않는다. 실제로 겪었고, 4분 뒤에 손으로 돌리자 2초 만에 끝났다.

## Desired outcome

==**잠깐의 연결 실패는 사람이 손대지 않아도 곧 풀린다.**==

## User flow

1. F1 운영자가 서버를 띄웠는데 카탈로그가 아직 답하지 않는다 → 서버가 실패를 로그에 적고 잠시 뒤 다시 옮긴다 → ==**카탈로그가 답하면 증거가 옮겨지고, 다음 실행은 그때부터 하루 뒤다.**==

## Step detail

User names: `archive`, `canon-server archive`

### F1 실패한 실행은 곧 다시 한다

- 실패한 뒤 10초를 쉬고 다시 한다. 갓 뜬 파드의 네트워크가 준비되기까지 6~7초가 걸리는 것을 쟀다. 또 실패하면 쉬는 시간을 두 배로 늘리고, 한 시간을 넘기지 않는다.
- 저장소 하나라도 실패하면 실패한 실행이다. 다시 할 때 이미 옮긴 저장소에서는 할 일이 없다.
- 실패할 때마다 로그에 지금과 같은 줄이 남는다.
- ==**성공한 실행만 그날의 실행으로 적는다.**== 실패한 채로 서버를 다시 띄우면 바로 다시 옮긴다.
- 손으로 부르는 `canon-server archive`는 바뀌지 않는다. 실패하면 한 번에 끝난다.

## Acceptance

- F1: 첫 실행에서 카탈로그가 답하지 않고 다음에는 답하면, 옛 증거가 모두 옮겨진다. ==**지금은 하루 동안 옮겨지지 않는다.**==
- F1 실패 경로: 실패한 실행은 그날의 실행으로 적히지 않고, 원본은 그대로 있다.

## Questions and assumptions

- 가정: 비밀번호가 틀린 것처럼 저절로 풀리지 않는 실패도 똑같이 다시 한다. 한 시간에 로그 한 줄이고, 설정을 고치면 서버를 다시 띄우지 않아도 풀린다.

## Out of scope

- 재시도 간격을 설정으로 여는 일.
- 증거를 읽을 때(`--history`)의 재시도.

Approved: journey 2026-12-27T21:42:28Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAWQ5TERFC3ZNCGB7P09BB2V)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAWQ5TERFC3ZNCGB7P09BB2V) (code tree 1bb865bb81205d0875de792c7f049907930d3cff) (brief sha256:eb8962bd2c0104845ea00fee0bdf6213312ede2bb93acd2706d974ad023fe82d)
