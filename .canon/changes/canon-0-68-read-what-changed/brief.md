---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the design beside the brief row by row, and four flow steps each need their failure path"
---

# 증거와 리뷰를 적는 명령과 풀 리퀘스트 판정이 그 일에 닿는 기록만 읽는다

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

앞 브리프 `canon-0-66-one-change`는 `evidence add`와 `reviews scenario`를 범위 밖에 두고 #374를 열어 두었다. 이 브리프가 그 뒤를 잇는다. `status`는 여기서도 뺀다. 까닭은 Out of scope에 적는다.

## Intent

에이전트가 자주 부르는 쓰기와 판정이 원장 전체를 읽는다. 26,000개를 생성한 저장소에서 `evidence add`는 2.4초가 걸린다. 파일 28,000개의 실사용 저장소에서는 2.0초와 220MB가 든다. 0.66이 고친 `findings create`도 `write: {promote: auto}`인 저장소에서는 다음 할 일을 셈하며 보관한 증거를 모두 연다. `canon init`의 기본이 이 설정인데, 0.66은 이 설정이 아닌 저장소에서만 쟀다.

## Desired outcome

==**증거와 리뷰를 적는 명령과 풀 리퀘스트 판정이 그 일에 닿는 기록만 열고 지금과 같은 답을 낸다.**==

## User flow

1. F1 구현자가 시험을 돌렸다 → `evidence add`나 `add-all`로 적는다 → ==**다른 시나리오의 기록을 열지 않은 채**== 같은 번호와 같은 거절을 받는다.
2. F2 리뷰어가 판정을 마쳤다 → `reviews scenario`나 `reviews change`로 적는다 → 판정하는 것의 기록만 열린 채 같은 리뷰가 남는다.
3. F3 적는 이가 다음 할 일을 받는다 → `promote: auto` 저장소에서 쓰기를 마친다 → 보관한 증거를 다시 읽지 않은 같은 목록을 받는다.
4. F4 합치는 이가 풀 리퀘스트를 판정한다 → `gate check --pull-request`를 부른다 → 이은 변경의 기록만으로 같은 판정을 받는다.

## Step detail

User names: `evidence add`, `evidence add-all`, `evidence audit`, `reviews scenario`, `reviews change`, `reviews brief`, `findings create`, `findings close`, `gate check`, `--pull-request`, `status`, `changes list`, `briefs list`, `report build`, `tasks done`, `plugins sync`, `write: {promote: auto}`, `meta.next`, `.canon/index/`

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

## Acceptance

==**각 단계마다 연 파일의 수를 세는 시험을 두고, 그 시험은 지금 실패한다.**==

- F1: 두 변경이 있는 저장소에서 `evidence add`가 다른 변경의 시나리오 기록을 열지 않는다.
  - 실패 경로: 읽히지 않는 증거 줄이 있으면 같은 말로 거절하고 아무것도 쓰지 않는다. 색인을 만든 뒤에 더한 증거가 번호에 세어진다. 색인이 상했거나 쓸 수 없어도 번호와 답은 같다.
- F2: `reviews scenario`와 `reviews change`가 다른 변경의 기록을 열지 않는다.
  - 실패 경로: 앞 단계가 남은 워크플로와 색인에 없는 시나리오는 지금처럼 거절한다.
- F3: `promote: auto` 저장소에서 두 번째 부름부터 보관 파일을 열지 않는다.
  - 실패 경로: 변경을 담기 전에 적은 보관 증거가 있는 시나리오의 답이 지금과 같다. 보관 파일을 고치면 다음 부름이 다시 읽는다.
- F4: 판정과 출력이 지금과 같고, 잇지 않은 변경의 기록을 열지 않는다.
  - 실패 경로: 이은 변경의 상한 기록과 잇지 않은 변경의 상한 기록 모두 지금과 같은 답을 낸다.
- 같은 답: canon 저장소와 26,000개를 생성한 저장소에서 0.67과 표준 출력, 표준 오류, 종료 코드, 적은 파일이 같다. 시각과 새 식별자는 가린다.
- 시간: 색인이 있을 때 canon 저장소에서는 1초, 생성한 저장소와 실사용 저장소에서는 1.5초 안이다. 지금 `evidence add`는 차례로 0.8, 2.4, 2.0초다.
- 시간, 메모리, 연 파일 수의 앞뒤를 #374에 적는다.

## Questions and assumptions

- 가정: 시간의 대부분은 기록을 해석하고 판정하는 데 든다. 파일 캐시가 있는 상태에서 보관 파일을 여는 몫은 0.4초를 넘지 않았다. 느린 디스크에서는 더 클 수 있다.
- 가정: 보관한 파일은 고치지 않는다. 고쳐진 파일은 길이, 시각, 파일 식별자로 알아챈다.
- 가정: 새로 받은 저장소의 첫 부름은 모든 기록을 한 번 연다.
- 가정: 생성한 저장소는 코드 파일이 54,000개여서 git이 차지하는 시간이 크다. 그래서 1초가 아닌 1.5초를 둔다.

## Out of scope

- `status`. 모든 subject에 답하는 명령이라 현재 기록이 모두 답에 들어간다. 바뀐 것만 읽으려면 subject마다의 요약을 따로 보관해야 한다. 요약은 커밋과 날짜에 따라 달라져 기록 말고 정본이 하나 더 생긴다. 보관 폴더를 치우고 재 보니 0.2초도 줄지 않았다. 지금 시간은 세 저장소에서 2.0에서 2.6초다.
- `--pull-request` 없는 `gate check`. 저장소 전체를 판정하는 명령이다.
- `changes list`, `briefs list`, `report build`, `report check`, `report snapshot`, `trace`, `search`: 모든 기록이 답에 들어간다.
- `tasks done`, `plugins sync`, `policy approve`, `briefs approve`, `ledger compact`: 드물게 부른다.
- 상주 프로세스, 서버 코드, works 명령, 기록의 형식과 자리.
