---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "여섯 자리를 자리마다 말하고 설계 문장 표를 담는다"
---

# 남은 여섯 자리도 식별자를 여덟 자리로 보여 준다

Source: 이 저장소의 이슈 #427.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "JSON holds full ids. Text and web pages show 8 hex characters. Inputs accept them and refuse an ambiguous one with the candidates." ([서버 설계](docs/design/server.md#server-http)) | F1~F4 | 맞춘다. 입력은 이미 받는다 |
| "Every digest and record id canon shows in text is eight characters, and every command takes those eight back." ([0.62 짧은 번호](.canon/changes/canon-0-62-3-short-numbers/brief.md)) | F1~F4. 그 뒤에 남은 여섯 자리를 맞춘다 | 없음 |
| "**Two different values with the same eight in one line are both shown longer until they differ.**" ([0.62 짧은 번호](.canon/changes/canon-0-62-3-short-numbers/brief.md)) | F1~F4 | 표의 열과 화면의 목록처럼 여러 줄에 걸쳐 견주는 자리는 그 열이나 목록 안에서 가린다. 읽는 이가 견주는 범위가 그만큼이다 |
| "The dashboard and report pages." ([0.62 짧은 번호](.canon/changes/canon-0-62-3-short-numbers/brief.md), Out of scope) | F1~F3 | 그때 미룬 것을 지금 한다 |
| "Text shows the first eight digits, longer only where two shown values are alike. `--json`, records and comparisons keep the full value, and so does a value a reader has to paste back into a command that does not take the short form." (이슈 #427, Expected) | F1~F4 | 보고서 파일은 글이면서 `report check`가 견주는 대상이라, 그 비교는 여덟 자리로 한다. 세 값의 12자리는 스냅샷 기록이 지금처럼 갖는다 |

## Intent

canon은 글과 화면의 다이제스트, 커밋, 기록 id를 여덟 자리로 보여 주고 그 여덟 자리를 명령에서 받는다. 여섯 자리가 남았다.

| 자리 | 지금 |
|---|---|
| 브리프 화면의 위임 승인 설명에 나오는 plan review id | 26자 전부 |
| 대시보드 Review Rounds 표의 Reviewed commit | 40자 전부 |
| 보고서 Inputs 표의 corpus, policy, ledger head 다이제스트 셋 | 12자 |
| `canon trace` 글의 커밋 | 10자 |

길이가 제각각이라 다른 자리의 여덟 자리와 눈으로 맞대기 어렵다.

## Desired outcome

==**여섯 자리가 모두 여덟 자리를 보여 주고, 같은 자리에서 앞 여덟 자리가 겹치는 값만 갈릴 때까지 더 길다.**==

- `--json`, 기록, 스냅샷의 값은 그대로다.
- 올린 뒤 화면, 표, `trace`의 글은 바로 여덟 자리다. 설정과 기록은 바뀌지 않고, 커밋한 보고서가 있으면 F3의 drift가 한 번 난다.
- 기존 시나리오는 바뀌지 않는다. `report.dashboard.01`을 비롯한 대시보드와 보고서 시나리오는 이 값의 길이를 기대하지 않는다.

## User flow

1. F1 사람이 `canon dashboard`의 브리프 화면에서 위임 승인을 읽는다 → plan review가 여덟 자리 번호로 보인다 → 그 번호를 `canon trace`에 붙여 리뷰를 찾는다.
2. F2 사람이 Review Rounds 표를 읽는다 → 커밋이 여덟 자리다 → 긴 sha를 검색칸에 붙여도 그 행이 나온다.
3. F3 에이전트가 `canon report build`를 돌린다 → Inputs 표의 다이제스트가 여덟 자리다 → ==**올리기 전에 만든 파일은 `canon report check`가 drift라고 하고, 다시 만들면 통과한다.**==
4. F4 에이전트가 `canon trace`를 읽는다 → 커밋이 여덟 자리다 → 붙여서 다시 부른다. 긴 값이 필요하면 `--json`을 읽는다.

## Step detail

User names: `canon dashboard`, `canon trace`, `canon report build`, `canon report check`, `canon report snapshot`, `canon findings create`, `canon findings settle`, `--review`, `--json`, `source_digest`, `reviewId`, `sha`, `.canon/REPORT.md`, `Reviewed commit`, `report.dashboard.01`

### F1 브리프 화면

- "after plan review" 뒤의 값은 그 리뷰의 짧은 번호다. 다른 화면과 CLI가 그 리뷰에 쓰는 번호와 같다.
- 이 번호는 `canon trace`, `canon findings create --review`, `canon findings settle --review`가 받는다.
- 화면에 함께 나오는 위임 승인 둘의 번호가 앞 여덟 자리에서 겹치면 둘 다 더 길다.
- 화면에 값을 주는 데이터의 `reviewId`는 그대로다.

### F2 Review Rounds 표

- `Reviewed commit`은 여덟 자리다. 같은 열의 다른 커밋과 겹칠 때만 더 길다. 값이 없는 칸은 지금 그대로다.
- 긴 표의 검색칸은 긴 sha와 짧은 sha를 모두 찾는다.

### F3 보고서

- Inputs 표의 세 값이 여덟 자리이고, 셋 가운데 앞 여덟 자리가 겹치면 그 둘만 더 길다. 입력이 없다는 `—`는 그대로다.
- `canon report check`는 파일을 새로 만든 글과 견준다. 그래서 커밋해 둔 `.canon/REPORT.md`가 있는 저장소는 올린 뒤 첫 검사가 drift이고 종료 값이 1이다. `canon report build`를 한 번 돌려 커밋한다.
- `canon report snapshot`의 `source_digest`는 지금의 12자 그대로다.

### F4 trace

- ==**글의 커밋은 여덟 자리다.**== 한 답에 앞 여덟 자리가 같은 다른 커밋이 있으면 둘 다 더 길다. 커밋이 없는 줄의 `-`는 그대로다.
- `--json`의 `sha`는 40자 그대로다.

## Acceptance

- F1: 위임 승인 설명에 26자 id가 없고 여덟 자리가 있으며, 그 값으로 `canon trace`가 리뷰를 찾는다. 실패 경로: 앞 여덟 자리가 같은 두 번호는 둘 다 더 길다.
- F2: 표의 커밋이 여덟 자리이고, ==**긴 sha로 검색해도 행이 나온다.**== 실패 경로: 커밋이 없는 행은 지금과 같고, 겹치는 두 커밋은 더 길다.
- F3: 새 보고서의 세 값이 여덟 자리다. 실패 경로: 12자를 담은 옛 파일에 `canon report check`를 돌리면 drift이고, 다시 만든 뒤에는 통과한다.
- F3: `source_digest`는 올리기 전과 같은 길이다.
- F4: `canon trace` 글의 커밋이 여덟 자리이고 그 값으로 다시 부르면 그 커밋의 항목이 나온다. 실패 경로: 같은 답의 `--json`은 40자를 담는다.

## Questions and assumptions

- 가정: 보고서 검사는 여덟 자리를 견준다. 다른 입력이 여덟 자리까지 같고 표도 같아야 drift를 놓치므로 무시한다. 12자를 파일에 남기면 이슈가 낸 자리가 그대로 남는다.
- 질문: 보고서의 Review rounds 표도 리뷰한 커밋을 40자로 적고, 대시보드의 스냅샷 안내 띠도 40자 커밋을 보여 준다. 이슈의 여섯 자리에 없어 넣지 않았다. 가정: 따로 이슈로 적어 다룬다.
- 가정: 화면의 열 너비와 정렬은 지금 규칙을 그대로 쓴다.

## Out of scope

- 이슈가 센 여섯 자리 밖의 글과 화면.
- `--json`에 짧은 번호 필드를 더하는 일.
- 다이제스트의 계산과 기록의 모양.
