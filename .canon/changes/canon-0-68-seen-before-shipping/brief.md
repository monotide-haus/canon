---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the earlier rule beside the brief row by row, and four reported problems each need their failure path"
  - rule: prose.length
    section: detail
    reason: "what counts, what is refused and which old records stay as they are each have their sentence, since a wrong case here turns finished work red"
---
# 고친 blocker와 바뀐 시나리오는 누가 다시 본 뒤에 출시되고, 다음 할 일에는 실행할 수 있는 것만 나온다

Source: 이 저장소의 이슈 #438, #439, #440, #441. 설계: [Every completion has evidence](ARCHITECTURE.md#3-every-completion-has-evidence).

## Materials

리뷰의 규칙은 설계 문서에 따로 절이 없다. 변경 기록과 지난 브리프에 있는 문장을 함께 적는다.

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure" ([설계 3](ARCHITECTURE.md#3-every-completion-has-evidence)) | F2. 옛 글로 남긴 증거를 낡은 증거로 센다 | 맞춘다. 지금은 글이 바뀐 것을 리뷰만 안다 |
| "After a blocker closed `fixed` … re-record … and re-review before `--to shipped`" (`CHANGELOG.md`, 0.22.0 Upgrading) | F1. 고친 뒤의 리뷰를 다시 요구한다 | 되살리고 좁힌다. 전체를 다시 리뷰하지 않고 한 세션이 한 번 읽는다 |
| "A review pins its scenario digest plus per-role latest verdict and check identity" (`CHANGELOG.md`, 0.23.0 Changed) | F1. 이 규칙은 그대로 둔다 | 없음. 위 문장이 0.23.0부터 지켜지지 않은 까닭이 여기에 있다. 같은 검사를 다시 기록하면 옛 리뷰가 그대로 유효하다 |
| "Whether a blocker closed as fixed was really fixed" ([0.63.1의 브리프](.canon/changes/canon-0-63-1-open-blockers/brief.md), Out of scope) | F1. 출시할 때 다룬다 | 더한다. 위임 승인의 규칙은 바꾸지 않는다 |
| 브리프 리뷰에서 나온 blocker는 나중의 통과한 브리프 리뷰나 새 증거로 끝난다 ([0.61.4의 브리프](.canon/changes/canon-0-61-4-brief-findings/brief.md)) | F1. 브리프 리뷰로 끝나는 길은 그대로 둔다. 그 리뷰가 곧 다시 본 것이다. 새 증거로 끝나는 길에는 리뷰 하나를 더한다 | 좁힌다. 시험만 다시 돌리면 고친 글을 아무도 읽지 않는다 |
| "역할 없는 호출은 거절하지 않는다", "역할 없는 닫기를 거절하는 일은 별도 변경이다" ([0.38의 브리프](.canon/changes/canon-0-38-finding-closer/brief.md)) | F3. 기각하거나 미룰 때는 거절한다 | 뒤집는다. 역할을 선언하면 막히는 일이 선언하지 않으면 된다. `fixed`로 닫는 것은 그대로 둔다 |
| "사람이 `finding close`를 역할 없이 직접 하는 일은 그대로 된다" ([0.38의 브리프](.canon/changes/canon-0-38-finding-closer/brief.md), F4) | F3. `fixed`에만 남긴다. 사람도 기각하거나 미룰 때는 `--as reviewer`를 적는다 | 뒤집는다. 역할이 없는 호출이 사람인지 에이전트인지 canon은 모른다. 0.38의 브리프도 에이전트가 역할 없이 finding을 닫은 일에서 시작했다 |
| "canon role, actor and session are claims" ([0.62의 브리프](.canon/changes/canon-0-62-role-binding/brief.md)) | F3. 역할과 세션은 지금처럼 부르는 쪽의 말이다 | 없음 |
| "`canon status` names the same steps" as the gate ([0.61.4의 브리프](.canon/changes/canon-0-61-4-brief-findings/brief.md)) | F4. 출시의 모든 검사로 넓힌다 | 더한다. 워크플로를 비롯한 몇 검사는 `status`가 묻지 않는다 |
| "only rounds recorded at or after it can break the cap" ([0.61.4의 상한 브리프](.canon/changes/canon-0-61-4-review-cap-since/brief.md)) | F1, F2. 이 판부터 적힌 기록에만 적용한다 | 방법이 다르다. 날짜를 정책에 적지 않고, 새 기록에 스스로 표시를 남긴다 |

2026년 12월 26일에 이 저장소와 다른 저장소 하나의 기록을 읽어 세었다.

- 고쳤다고 닫은 코드 리뷰의 blocker 가운데 증거를 다시 묻는 것은 120개다. 108개는 나중에 다른 세션의 리뷰가 있었고 8개는 리뷰어가 직접 닫았다. ==**4개는 고친 뒤에 본 기록이 없다.**==
- 브리프 리뷰의 blocker 가운데 증거를 다시 묻는 것은 모두 나중에 리뷰가 있었거나 리뷰어가 직접 닫았다.
- 최신 증거 뒤에 글이 바뀐 시나리오는 이 저장소에 없고 다른 저장소에 62개다. 48개는 단계가 바뀌었고 14개는 제목이나 설명만 바뀌었다. 단계가 바뀐 48개 가운데 33개에는 새 증거 없이 리뷰만 다시 있었다.
- 기각하거나 미룬 finding 가운데 닫은 이의 역할이 없는 것은 두 저장소 모두 0개다. 세션이 적힌 것 가운데 증거를 남긴 세션이 닫은 것도 0개다.

## Intent

출시하려면 다른 이가 보았다는 기록이 있어야 한다. 그런데 네 자리에서 아무도 보지 않은 것이 통과하거나, 다음 할 일이 틀리게 나온다.

- 저자가 blocker를 고쳤다고 닫고 같은 시험을 다시 기록하면 출시된다. 고친 코드를 읽은 이는 없다(#438).
- 시나리오의 Then을 바꾸고 리뷰만 다시 받으면 출시된다. 새 글로 돌린 시험은 없다(#439).
- 저자가 역할을 적지 않으면 리뷰어의 blocker를 기각할 수 있다(#440).
- 워크플로의 단계가 남아 있는데 `status`는 출시하라고 한다. 그대로 하면 거절되고, `status`는 같은 말을 되풀이한다(#441).

## Desired outcome

==**고친 것은 쓰지 않은 세션이 한 번 읽은 뒤에, 바뀐 시나리오는 그 글로 시험한 뒤에 출시된다.**==

- 리뷰어의 지적은 리뷰어만 기각한다.
- `status`에 나온 명령은 실행하면 된다.
- 이미 끝난 일은 새 판으로 올려도 게이트에서 실패로 바뀌지 않는다.
- 사람은 네 자리 모두에서 지금처럼 스스로 결정할 수 있다.

## User flow

1. F1 저자가 blocker를 고치고 닫는다 → 다른 세션 하나가 고친 부분을 읽고 리뷰를 한 번 남긴다 → ==**출시된다.**==
2. F2 저자가 증거가 있는 시나리오의 단계를 바꾼다 → 옛 글로 남긴 증거라는 말을 듣는다 → 새 글로 증거를 남기면 출시된다.
3. F3 저자가 역할을 적지 않고 blocker를 기각하려 한다 → 거절되고 blocker는 열린 채로 있다 → 리뷰어가 닫거나, 저자가 고친다.
4. F4 오케스트레이터가 `status`에서 다음 할 일을 읽는다 → 남은 워크플로 단계의 명령이 나온다 → 그것을 끝내면 출시하라는 명령이 나온다.

## Step detail

User names: `status`, `gate check`, `subjects move`, `subjects get`, `findings close`, `findings create`, `reviews scenario`, `reviews change`, `reviews brief`, `evidence add`, `evidence add-all`, `workflows done`, `workflows verify`, `fixed`, `rejected`, `deferred`, `--as`, `--role`, `--session`, `--override-reason`, `--resolution-rev`, `require_review`, `distinct_actor`, `block_on_findings`, `open-blocker`, `stale-evidence`, `FINDING_ROLE_DENIED`, `SELF_REVIEW`, `CANON_ROLE`, `CANON_SESSION`

### F1 고친 것을 한 번 읽는다

- `fixed`로 닫은 blocker에는 지금처럼 닫은 뒤의 증거가 필요하다. 여기에 닫은 뒤의 리뷰 하나를 더한다. 둘의 순서는 상관없다.
- blocker마다 따로 센다. 그 blocker가 증거를 다시 묻는 시나리오 가운데 하나를 리뷰하면 그 blocker가 끝난다. 서명된 리뷰여야 한다. chore의 blocker는 `reviews change`로도 된다.
- 시나리오를 적은 blocker는 적힌 것 가운데 하나여야 한다. 적지 않은 blocker는 subject의 증거가 있는 시나리오면 어느 것이든 된다. 여러 subject가 함께 쓰는 변경이면 그 가운데 하나면 된다.
- 한 번 읽은 것은 계속 센다. 뒤에 시나리오의 글이나 결과가 바뀌어 그 리뷰가 낡거나, 그 시나리오가 폐기되어도 blocker가 다시 열리지 않는다. 낡은 리뷰를 다시 받으라는 지금의 규칙은 그대로다.
- 리뷰하는 이는 고친 이가 아니어야 한다. 그 시나리오의 증거를 남긴 행위자와 세션, blocker를 닫은 행위자와 세션이 모두 아니어야 한다. 리뷰어 역할로 닫은 이는 예외다. `distinct_actor`를 끈 저장소에서는 이것을 묻지 않는다.
- 증거를 남기지 않은 세션이 리뷰어 역할로 직접 `fixed`로 닫았으면 그것이 읽은 것이다. 리뷰를 더 묻지 않는다. 닫은 기록에 세션이 없으면 이렇게 세지 않는다.
- 리뷰 하나로 여러 blocker가 끝날 수 있다. 리뷰 전에 닫혔고 그 시나리오를 다시 묻는 blocker다. 처음 지적한 리뷰어일 필요가 없고 새 라운드도 아니다.
- 시각으로만 판단한다. 커밋이 이어지는지는 보지 않으므로, 뒤에 커밋이 늘거나 하나로 합쳐 머지해도 다시 묻지 않는다. 같은 blocker를 다른 커밋으로 다시 닫아도 리뷰는 다시 묻지 않는다.
- `reviews scenario`에 적히는 커밋에 고친 커밋이 들어 있지 않으면 경고한다. 리뷰는 적히고 센다. 고치기 전의 코드를 읽었을 수 있다고 리뷰어에게 알리는 것이다.
- 브리프 리뷰에서 나온 blocker는 지금처럼 나중의 통과한 브리프 리뷰로 끝난다. 그때는 이 리뷰를 따로 묻지 않는다. 지금은 새 증거만으로도 끝나는데, 이 판부터 닫은 것은 브리프 리뷰나 시나리오 리뷰가 하나 있어야 한다.
- 거절과 `status`에는 고친 커밋과 `reviews scenario` 명령이 나온다. 커밋은 `--resolution-rev`로 닫은 기록에 이미 있다.
- 같은 이가 같은 커밋에서 다시 리뷰하면 지금은 `unchanged`라고 하고 적지 않는다. 그 사이에 blocker가 닫혔으면 적는다.
- `require_review`와 `block_on_findings`가 켜진 곳에서만 묻는다. 새 설정은 없다.
- ==**이 판부터 닫은 blocker에만 묻는다.**== 새 판은 닫는 기록에 표시를 남기고, 표시가 없는 기록에는 지금의 규칙만 쓴다. `findings create`로 처음부터 `fixed`로 적은 blocker에도 표시를 남긴다.
- 새 판으로 다시 닫으면 표시가 남는다. 옛 canon으로 다시 닫으면 표시가 사라지고, 옛 canon으로 도는 CI에서는 F1과 F2를 묻지 않는다. 그래서 모든 체크아웃과 CI를 먼저 올린다. 변경 기록에도 그렇게 적는다.
- 사람은 `--override-reason`으로 지금처럼 출시할 수 있다.

### F2 바뀐 글로 다시 시험한다

- 증거를 남길 때 그 시나리오의 단계를 요약한 값을 함께 적는다. Background, Given, When, Then, 표, 여러 줄 글, Examples가 단계다. 제목, 설명, 태그는 넣지 않는다.
- 커밋을 지정해 증거를 남기면 그 커밋의 글로 적는다.
- 최신 증거에 적힌 값이 지금 글의 값과 다르면 그 증거는 `stale-evidence`다. 증거를 요구하는 자리마다 그렇다. `gate check`에서 실패하고 출시가 거절된다.
- 실패에는 시나리오의 이름, 증거를 남긴 때, `evidence add` 명령이 나온다. `status`에도 같은 할 일이 나온다.
- 글을 옛것으로 되돌리면 그 증거는 다시 유효하다.
- 이런 시나리오를 리뷰하면 리뷰는 적히고, 증거가 지금 글보다 오래되었다는 경고가 나온다. 뒤에 같은 결과의 증거를 남기면 그 리뷰는 그대로 유효하다.
- 값이 없는 증거에는 묻지 않는다. 이 판 전에 남긴 증거가 모두 그렇다.
- 사람은 스스로 확인하고 증거를 남길 수 있다. `--override-reason`은 지금도 없는 증거를 대신하지 못하며, 낡은 증거에도 같다.

### F3 기각과 미룸은 리뷰어만 한다

- `rejected`나 `deferred`로 닫을 때 `--as`, `CANON_ROLE`, `--role` 어디에도 역할이 없으면 거절한다. 코드는 다른 역할일 때와 같은 `FINDING_ROLE_DENIED`다.
- `evidence add`와 `reviews scenario`도 역할이 없으면 거절한다. `workflows done`은 단계에 역할이 정해져 있을 때만 거절한다.
- 리뷰어 역할이라도, 다른 세션이 낸 blocker를 그 시나리오의 증거를 남긴 세션이 기각하거나 미루면 거절한다. 시나리오를 적지 않은 blocker는 subject의 증거가 있는 시나리오를 모두 본다. 자기 세션이 낸 finding과 blocker보다 가벼운 finding은 닫을 수 있다. `distinct_actor`를 끈 저장소에서는 세션을 견주지 않는다.
- 누가 냈는지는 finding을 낸 기록으로 판단한다. `fixed`로 닫은 기록의 세션은 닫은 이의 것이므로 보지 않는다. 낸 기록에 세션이 없거나 그 기록을 찾을 수 없으면, 낸 이의 이름이 닫는 이와 같을 때만 자기 것으로 본다.
- 세션은 `--session`, `CANON_SESSION`, 하니스의 변수 순서로 찾는다. 지금은 하니스의 변수를 읽지 않는다. 어디에도 없으면 거절하지 않고, 세션이 없는 기록으로 남긴다.
- 저자의 하니스에서 띄운 리뷰어는 저자의 변수를 물려받는다. 그 리뷰어는 `--session`에 자기 세션을 적으면 된다. 하니스의 변수와 다른 값도 지금처럼 받는다. 거절에 이 방법이 나온다.
- 거절하면 아무것도 적지 않는다. 답에는 리뷰어의 명령과, 고쳤을 때 `fixed`로 닫는 명령이 나온다.
- `fixed`로 닫는 것과 `findings create`로 처음부터 기각된 finding을 적는 것은 지금과 같다. `fixed`로 닫은 기록에도 하니스의 세션이 남는 것만 다르다.
- 사람은 자기 셸에서 `--as reviewer`로 기각한다. 출시할 때의 `--override-reason`도 그대로다.
- 이미 적힌 기록은 다시 판단하지 않는다.
- 0.38의 시나리오 하나는 역할 없이 세 처분으로 모두 닫힌다고 적는다. `fixed`만 남기고 고친다.
- 플래너와 오케스트레이터 안내서는 지금 플래너에게 `rejected`로 닫으라고 한다. 리뷰어에게 맡기라고 고친다.

### F4 실행할 수 있는 명령만 안내한다

- `status`, `subjects get`, 쓰기 뒤의 다음 할 일에 출시하라는 명령을 내기 전에 출시하는 명령과 같은 검사를 한다.
- 막는 것이 있으면 출시 대신 그것을 안내한다. 첫째 것의 까닭과 명령이 나오고, 나머지는 수로 나온다.
- 워크플로의 단계가 남았으면 `workflows done`이, 확인을 기다리면 `workflows verify`가 나온다. 바꿀 자리를 채운 명령이고, 거절에 나오는 것과 같은 말이다.
- 출시만 남은 subject에만 검사한다. 다른 할 일이 있으면 지금처럼 그것이 먼저다.
- 위임 승인을 설명하는 정책 안내서와 플래너 안내서에는 열린 blocker가 어느 라운드의 것이든 센다고 적는다. 지금은 그 리뷰의 것만 세는 것처럼 읽힌다. 리뷰 안내서에는 0.65.0부터 이미 그렇게 적혀 있다.

## Acceptance

- F1: 구현자가 blocker를 `fixed`로 닫고 같은 시험을 다시 기록하면 출시가 거절되고 `gate check`에 `open-blocker`가 나온다. ==**지금은 출시된다.**== 다른 세션이 시나리오 하나를 리뷰하면 출시된다.
- F1: 증거를 남기지 않은 리뷰어 세션이 직접 닫았으면 증거만 다시 남겨도 출시된다.
- F1: 브리프 리뷰의 blocker는 새 증거만으로 끝나지 않고, 통과한 브리프 리뷰가 뒤에 있으면 끝난다.
- F1: 고친 커밋이 없는 곳에서 리뷰하면 경고가 나오고, 그 리뷰는 센다.
- F1 실패 경로: 닫은 세션과 증거를 남긴 세션의 리뷰, 닫기 전의 리뷰로는 풀리지 않는다.
- F1 실패 경로: 이 판 전에 닫힌 blocker에는 `gate check`의 답이 전과 같다.
- F2: Then을 바꾸고 리뷰만 다시 받으면 출시가 거절되고 `stale-evidence`가 나온다. 새 증거를 남기면 리뷰를 더 받지 않고 출시된다.
- F2: 제목, 설명, 태그만 바꾸면 증거는 그대로 유효하다.
- F2 실패 경로: 값이 없는 옛 증거의 시나리오를 바꾸면 지금과 같은 답이 나온다.
- F3: 역할 없이 `rejected`나 `deferred`로 닫으면 `FINDING_ROLE_DENIED`로 거절되고, blocker가 열린 채로 출시를 막는다.
- F3: 증거를 남긴 세션이 다른 세션의 blocker를 `--as reviewer`로 기각해도 거절된다. 하니스의 변수로만 알 수 있는 세션도 그렇다.
- F3 실패 경로: 역할 없이 `fixed`로 닫으면 지금처럼 닫힌다. 세션 없는 `--as reviewer`, 스스로 낸 blocker, 가벼운 finding은 기각할 수 있다.
- F4: 단계 하나가 남은 변경에서 `status`에 그 단계의 `workflows done`이 나오고 출시 명령은 나오지 않는다. 단계를 끝내면 출시 명령이 나오고, 실행하면 출시된다.
- F4 실패 경로: 워크플로 설정을 읽을 수 없으면 출시 명령 대신 그 까닭이 나온다.

## Questions and assumptions

- 결정: F1에서 리뷰어가 직접 `fixed`로 닫은 것을 읽은 것으로 센다. 읽고 닫은 이에게 같은 것을 한 번 더 남기게 하지 않으려는 것이다. 리뷰를 언제나 따로 남겨야 한다면 뒤집는다.
- 결정: 새 증거가 있을 때마다 모든 리뷰를 무효로 만드는 안은 버렸다. 시험을 다시 돌릴 때마다 전체를 리뷰하게 된다. 고친 커밋과 지금 커밋을 견주는 안도 버렸다. 커밋이 늘 때마다 다시 묻게 된다.
- 결정: F2에서 리뷰가 쓰는 요약 값을 그대로 쓰지 않는다. 그 값은 제목과 태그가 바뀌어도 달라진다. 위의 62개 가운데 14개를 까닭 없이 다시 시험하게 되고, 실제 기기에서 하는 시험이면 비용이 크다.
- 결정: F2에서 리뷰어에게 알리기만 하는 안은 버렸다. 33개에 이미 리뷰만 다시 있었다.
- 결정: 네 가지 모두 끄는 설정을 두지 않는다. 고친 것을 아무도 읽지 않아도 된다고 할 저장소는 이미 `require_review`를 끌 수 있다.
- 결정: 이 판부터라는 것은 날짜가 아닌 기록의 표시로 안다. 저장소마다 올리는 날이 다르다. 옛 canon으로 닫거나 증거를 남기면 표시가 없으므로 지금의 규칙을 쓴다.
- Assumption: 옛 canon은 모르는 칸을 무시하고 새 기록을 읽는다. 지금까지 기록에 칸을 더할 때와 같다.
- 이 변경으로 지우는 기록, 명령, 설정은 없다. 옛 기록을 고쳐 쓰지도 않는다.

## Out of scope

- #344: 세 요청 모두 다루지 않는다. 실패의 종류마다 일부러 실패시켜 보는 검사, 면제를 특정 실패에 묶는 것, 에이전트 안내 파일이 어긋났는지 보는 검사다.
- #422: 다루지 않는다. 잘못 적은 워크플로 면제를 거두는 명령과, 면제의 까닭을 확인하는 검사다. F4에는 지금 있는 면제가 그대로 쓰인다.
- #376: 다루지 않는다. 워크플로 단계로 남긴 리뷰는 코드가 바뀌어도 끝난 채로 있다. F1은 blocker를 닫은 뒤의 리뷰만 본다.
- #379: 일부만 닿는다. F3에서 하니스의 세션을 읽으므로 `--session`을 빠뜨리기만 해서는 피할 수 없다. 역할을 지어내거나 `--session`에 다른 값을 적는 것은 하니스 안에서도 밖에서도 그대로 된다.
- blocker가 아닌 finding을 고친 뒤의 리뷰.
- 위임 승인과 브리프 리뷰의 규칙.

Approved: journey 2026-12-26T22:41:44Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAT7MPRH0ZTJTDQ50YH49KDP)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAT7MPRH0ZTJTDQ50YH49KDP) (code tree 11526e2af7cb0fc2637aed86e90e76610b9916d5) (brief sha256:3da1be8370375dbd5a536c45e351ae8170f3ff5ac048dc1eeab41f0f5926f15c)
