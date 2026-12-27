---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the design beside the brief row by row, and five flow steps each need their failure path"
  - rule: prose.length
    section: acceptance
    reason: "five flow steps, each with its test, its failure path and its bound"
---

# 일에 닿는 기록만 읽고, 느리거나 무거운 명령을 줄인다

Source: `monotide-haus/canon#374`. 설계: [Storage and lifecycle](ARCHITECTURE.md#storage-and-lifecycle), [Links and the gate](docs/design/server.md#change-links).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "It judges the linked changes and the policy only, so an unfinished change elsewhere cannot turn it red." ([Links and the gate](docs/design/server.md#change-links)) | F4. `gate check --pull-request`는 이은 변경의 기록을 골라 읽는다 | 없음. 지금도 그 변경만 판정하는데 기록은 모두 읽는다 |
| "absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure" ([Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1, F2. 읽히지 않는 기록은 지금처럼 쓰기를 거절한다 | 없음. 색인이 보증하지 못하는 파일은 부름마다 다시 연다 |
| "one file for each command that records it, one record a line" ([File naming](docs/design/ledger-layout.md#record-names)) | F1. 증거의 번호는 색인이 줄마다 적어 둔 값에서 센다 | 더한다. 파일 이름에는 시나리오도 번호도 없다 |
| "A file is never edited. It moves to the archive when each of its lines is superseded." ([File naming](docs/design/ledger-layout.md#record-names)) | F3. 보관 파일은 처음 한 번 읽어 필요한 값만 색인에 적는다 | 더한다. 지금 색인은 보관 파일을 다루지 않는다 |
| "SQLite was rejected for the records. canon's checks read these files, so its judge would have to be rewritten." ([Server storage](docs/design/server.md#server-storage)) | 0.66의 색인을 넓힌다 | 없음. 두 번째 색인도 데이터베이스도 두지 않는다 |
| "**The records win.** The database learns of a recorded event only by reading the committed record" ([One database](docs/design/plan-graph.md#works-database)) | 색인은 기록 파일에서만 채우고 부름마다 파일 상태를 맞대어 본다 | 없음 |
| "Reports consume a pinned read of the same view layer." ([Storage and lifecycle](ARCHITECTURE.md#storage-and-lifecycle)) | F5. `report`는 지금처럼 한 번 고정해 읽되, 읽는 동안 같은 글을 겹쳐 들지 않는다 | 없음 |

앞 브리프 `canon-0-66-one-change`는 `evidence add`와 `reviews scenario`를 범위 밖에 두고 #374를 열어 두었다. 이 브리프가 그 뒤를 잇는다. `status`는 여기서도 뺀다. 까닭은 Out of scope에 적는다.

## Intent

원장 전체를 읽는 쓰기와 판정이 잦다. 생성한 26,000개 저장소의 `evidence add`는 2.4초, 파일 28,000개의 실사용 저장소는 2.0초다. `promote: auto`(`canon init`의 기본)에서는 `findings create`도 보관한 증거를 모두 연다. 0.66은 이 설정을 재지 않았다.

드문 명령은 더 크다. canon 저장소에서 `plugins sync` 92초, `changes list` 23초, `tasks done` 1.5GB, `report` 1.3GB다. 드물다고 그대로 두지 않는다.

## Desired outcome

==**증거·리뷰·판정 명령은 그 일의 기록만 연다. 어느 명령도 92초나 1.5GB를 쓰지 않는다. 답은 지금과 같다.**==

## User flow

1. F1 구현자가 시험을 돌렸다 → `evidence add`나 `add-all`로 적는다 → ==**다른 시나리오의 기록을 열지 않은 채**== 같은 번호와 같은 거절을 받는다.
2. F2 리뷰어가 판정을 마쳤다 → `reviews scenario`나 `reviews change`로 적는다 → 판정하는 것의 기록만 열린 채 같은 리뷰가 남는다.
3. F3 적는 이가 다음 할 일을 받는다 → `promote: auto` 저장소에서 쓰기를 마친다 → 보관한 증거를 다시 읽지 않은 같은 목록을 받는다.
4. F4 합치는 이가 풀 리퀘스트를 판정한다 → `gate check --pull-request`를 부른다 → 이은 변경의 기록만으로 같은 판정을 받는다.
5. F5 원장을 관리하는 이가 원장 전체를 다루거나 많이 쓰는 명령을 부른다 → `changes list`, `tasks done`, `report`, `plugins sync` → 같은 답을 훨씬 짧은 시간과 적은 메모리로 받는다.

## Step detail

User names: `evidence add`, `evidence add-all`, `evidence audit`, `reviews scenario`, `reviews change`, `reviews brief`, `findings create`, `findings close`, `gate check`, `--pull-request`, `status`, `changes get`, `changes list`, `briefs list`, `report build`, `report check`, `report snapshot`, `tasks done`, `plugins sync`, `PLUGIN_SYNC_INCOMPLETE`, `write: {promote: auto}`, `meta.next`, `.canon/index/`

### F1 증거를 적는다

- 여는 것은 부른 시나리오나 task의 기록, 그것을 거느린 subject와 태그한 변경의 기록, 늘 여는 몇 파일이다. 파일 목록과 상태를 묻는 일은 세지 않는다. `add-all`은 리포트에 나온 시나리오를 한 번에 모은다.
- ==**증거의 번호는 모든 기록을 읽었을 때와 같다.**== 역할과 surface마다 가장 큰 값에 1을 더한다. 색인이 증거 파일의 줄마다 그 값을 적는다. 색인이 모르는 파일은 그 부름이 연다.
- 읽히지 않는 증거 줄이 어디에 있든 지금처럼 거절한다. 읽히지 않는 파일은 색인에 적히지 않는다.
- 다음 할 일은 F3의 규칙을 따른다.
- `evidence audit`은 감사하는 시나리오에 대해 같다.

### F2 리뷰를 적는다

- 판정하는 시나리오나 변경의 기록을 F1처럼 고른다. 워크플로가 단계를 요구하면 그 변경의 단계 기록도 연다.
- 리뷰가 고정하는 시나리오의 digest, 증거의 판정, 거절은 지금과 같다.

### F3 다음 할 일

- 그 기록을 거느린 subject에서만 셈한다. 모든 subject를 막는 단계는 지금처럼 함께 나온다.
- 「변경을 처음 담기 전에 이 시나리오에 증거가 있었는가」는 색인이 답한다. 보관 파일마다 시나리오, 시각, 우회 기록 여부를 적어 둔다.
- subject와 변경의 보관한 판은 처음 담긴 시각만 적어 둔다.
- `evidence add`, `reviews`, `findings create`, `findings close`가 모두 이 규칙을 탄다.

### F4 풀 리퀘스트를 판정한다

- 이은 변경, 그 흐름에 태그한 시나리오, 그것을 거느린 subject의 기록을 연다.
- 판정, 이유, `unverifiable`이 되는 조건은 지금과 같다. 읽히지 않는 기록이 판정을 막는 경우에는 그대로 막는다.
- `--pull-request` 없이 부른 `gate check`는 지금처럼 모두 읽는다.


### F5 느리거나 무거운 명령

- `changes list`: `changes get`처럼 commit마다의 코드 tree를 `.canon/index/`에 보관한다. 23초의 대부분은 commit 109개의 tree를 부름마다 다시 만드는 일이다. 처음 부름은 지금만큼 걸린다. `briefs list`도 같은 보관을 쓴다.
- `tasks done`: 그 task에 묶인 기록만 연다. 원장에서는 그 변경이 닿는 기록을 읽고, 보관에서는 task를 적은 줄만 해석한다. 지금은 원장과 보관의 증거를 세 벌로 든다.
- `report build`, `check`, `snapshot`: 모두 읽는 것이 일이므로 읽는 범위는 그대로다. 기록 하나를 값마다 다시 해석하지 않고, DuckDB를 한 thread로 돌려 같은 글의 사본이 겹치지 않게 한다. 재 보니 1.1~1.3GB가 530MB가 되고 `REPORT.md`의 바이트는 같다.
- `plugins sync`: 시나리오마다 기록 하나를 쓰고, 기록마다 파일과 디렉터리를 디스크에 밀어 넣은 뒤 다음으로 넘어간다. 2,769개의 기다림이 92초의 거의 전부다. 파일 여럿을 한꺼번에 밀어 넣고 디렉터리는 마지막에 한 번 민다.
  - 파일의 내용이 이름보다 먼저 디스크에 닿는 순서는 그대로다. 디렉터리까지 닿았다고 답하는 것은 명령이 끝날 때다. 도중에 전원이 나가면 지금처럼 다시 돌려 나머지를 쓴다.
## Acceptance

==**`report`를 뺀 단계마다 줄이는 일을 세는 시험을 두고, 그 시험은 지금 실패한다. `report`의 메모리는 앞뒤를 재어 적는다.**==

- F1: 두 변경이 있는 저장소에서 `evidence add`가 다른 변경의 시나리오 기록을 열지 않는다.
  - 실패 경로: 읽히지 않는 증거 줄이 있으면 같은 말로 거절하고 아무것도 쓰지 않는다. 색인을 만든 뒤에 더한 증거가 번호에 세어진다. 색인이 상했거나 쓸 수 없어도 번호와 답은 같다.
- F2: `reviews scenario`와 `reviews change`가 다른 변경의 기록을 열지 않는다.
  - 실패 경로: 앞 단계가 남은 워크플로와 색인에 없는 시나리오는 지금처럼 거절한다.
- F3: `promote: auto` 저장소에서 두 번째 부름부터 보관 파일을 열지 않는다.
  - 실패 경로: 변경을 담기 전에 적은 보관 증거가 있는 시나리오의 답이 지금과 같다. 보관 파일을 고치면 다음 부름이 다시 읽는다.
- F4: 판정과 출력이 지금과 같고, 잇지 않은 변경의 기록을 열지 않는다.
  - 실패 경로: 이은 변경의 상한 기록과 잇지 않은 변경의 상한 기록 모두 지금과 같은 답을 낸다.
- F5 `changes list`: 두 번째 부름은 tree를 만드는 git 명령을 부르지 않는다. canon 저장소에서 색인이 있을 때 5초 안이다.
  - 실패 경로: 코드 파일을 고치거나 git 설정이 바뀌면 다시 셈해 지금과 같은 답을 낸다.
- F5 `tasks done`: 다른 subject의 기록을 열지 않고, 보관한 증거까지 센 같은 줄을 적는다.
  - 실패 경로: 그 task의 증거가 없으면 지금처럼 거절한다.
- F5 `plugins sync`: canon 저장소에서 5초 안이다.
  - 실패 경로: 한 기록을 못 쓰면 나머지는 남고 `PLUGIN_SYNC_INCOMPLETE`가 못 쓴 것을 말한다. 다시 돌리면 쓴 것은 다시 쓰지 않는다.
- F5 `report`: `REPORT.md`와 snapshot 표의 내용이 같다.
  - 실패 경로: 읽히지 않는 기록이 있으면 지금처럼 실패한다.
- 메모리: canon 저장소에서 `gate check`를 뺀 어느 명령도 600MB를 넘지 않는다. `gate check`는 지금 506MB이고 늘지 않는다.
- 같은 답: canon 저장소와 26,000개를 생성한 저장소에서 0.67과 표준 출력, 표준 오류, 종료 코드, 적은 파일이 같다. 시각과 새 식별자는 가린다.
- 시간: 색인이 있을 때 canon 저장소에서는 1초, 생성한 저장소와 실사용 저장소에서는 1.5초 안이다. 지금 `evidence add`는 차례로 0.8, 2.4, 2.0초다.
- 시간, 메모리, 연 파일 수의 앞뒤를 #374에 적는다.

0.68.0에서 잰 결과는 아래와 같다. 이루지 못한 줄은 고치지 않고 0.69.0으로 넘긴다. 수치는 상자에서 색인이 있을 때의 중앙값이다.

| 줄 | 결과 | 잰 값 |
|---|---|---|
| F1, F2 | 됨 | 작은 subject의 `evidence add`는 시나리오 기록 2,856개 가운데 73개를 연다. `reviews scenario`가 여는 기록은 11,444개에서 3,213개로 줄었다 |
| F3 | 시험으로만 확인 | canon의 원장은 `promote: auto`가 아니다 |
| F4 | 안 됨 | 짓지 않았다. 답에 원장 전체의 수가 들어 있어 따로 브리프가 있어야 한다 |
| F5 `changes list`의 tree | 됨 | 두 번째 부름은 tree를 만들지 않는다 |
| F5 `changes list` 5초 | 안 됨 | 시나리오 기록이 있으면 12~15초, 없으면 1.4초다. 까닭은 일부만 찾았다 |
| F5 `tasks done` | 됨 | 3.5초에서 1.2초, 1,536MB에서 147MB. 앞뒤의 답은 시험으로만 맞댔다 |
| F5 `plugins sync` | 됨 | 100초에서 1.9초 |
| F5 `report` | 지은 커밋에서만 확인 | 가장 높은 메모리가 1,333MB에서 590MB로 줄었다 |
| 메모리 | 됨 | 가장 높은 것이 590MB(`report check`), `gate check`는 490MB |
| 같은 답 | 하나 빼고 됨 | `evidence add-all`이 적는 파일의 줄 순서가 다르고 줄은 같다 |
| 시간, canon 1초 | 안 됨 | `evidence add` 1.04, `reviews scenario` 1.14, `evidence add-all` 1.38초. `findings create` 0.75, `evidence audit` 0.54초 |
| 시간, 생성한 저장소 1.5초 | 안 됨 | 차례로 1.85, 1.81, 2.15, 1.61, 1.91초 |
| 시간, 실사용 저장소 | 재지 않음 | |

## Questions and assumptions

- 가정: 시간의 대부분은 기록을 해석하고 판정하는 데 든다. 파일 캐시가 있는 상태에서 보관 파일을 여는 몫은 0.4초를 넘지 않았다. 느린 디스크에서는 더 클 수 있다.
- 가정: 보관한 파일은 고치지 않는다. 고쳐진 파일은 길이, 시각, 파일 식별자로 알아챈다.
- 가정: 새로 받은 저장소의 첫 부름은 모든 기록을 한 번 연다.
- 가정: 생성한 저장소는 코드 파일이 54,000개여서 git이 차지하는 시간이 크다. 그래서 1초가 아닌 1.5초를 둔다.

## Out of scope

- `status`. 모든 subject에 답하는 명령이라 현재 기록이 모두 답에 들어간다. 바뀐 것만 읽으려면 subject마다의 요약을 따로 보관해야 한다. 요약은 커밋과 날짜에 따라 달라져 기록 말고 정본이 하나 더 생긴다. 보관 폴더를 치우고 재 보니 0.2초도 줄지 않았다. 지금 시간은 세 저장소에서 2.0에서 2.6초다.
- `--pull-request` 없는 `gate check`. 저장소 전체를 판정하는 명령이다.
- `briefs list`, `trace`, `search`의 읽는 범위: 모든 기록이 답에 들어간다. 지금 3초와 440MB 안이다.
- `policy approve`, `briefs approve`, `ledger compact`: 지금 2.1초와 212MB 안이다.
- 상주 프로세스, 서버 코드, works 명령, 기록의 형식과 자리.

Approved: journey 2026-12-27T03:55:05Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MATNMFN5FCS0Y6EYCJ8S4TYF)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MATNMFN5FCS0Y6EYCJ8S4TYF) (code tree 11526e2af7cb0fc2637aed86e90e76610b9916d5) (brief sha256:a0a08fb50b2957e7dced65578f278cdcf258ce7f358231de49c2e4d9ec4e4642)
