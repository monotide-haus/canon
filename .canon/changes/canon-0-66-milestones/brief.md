---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the design beside the brief row by row, and five flow steps each need their failure path"
---
# 마일스톤이 언제 끝나는지 계산하고, 설계의 항목이 말없이 사라지지 않게 한다

Source: 저장소 소유자의 결정(2026-12-25, 설계를 이대로 짓는다), `monotide-haus/canon#425`. 설계: [Replacing a design](docs/design/plan-graph.md#replacement), [Items](docs/design/plan-graph.md#items), [Stages](docs/design/plan-graph.md#works)의 셋째.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A milestone gets a closing condition" (The three things) | F2. 마일스톤이 부르는 항목이 모두 지어졌거나 미뤄졌거나 버려지면 끝난다 | 없음 |
| "No status is written by hand" (The three things) | F2. 마일스톤을 닫는 명령이 없다. 상태는 부를 때마다 계산한다 | 없음 |
| "canon lists every item of the old one. Its author says of each: same, changed, split into others, or dropped" (Replacing a design) | F3에서 그대로 짓는다 | 저절로 적는 것 하나를 더한다. 파일만 옮겨 간 절은 canon이 「같음」으로 적을 줄을 만들어 준다. 장 하나를 옮기면 수십 줄이 되기 때문이다 |
| "A merge that makes an item disappear without a line is refused" (Replacing a design) | F3에서 그대로 짓는다. 막는 것은 이것 하나다 | 없음 |
| "An id that is gone is remembered from stage 3 on" (Items) | F3의 줄이 그 기억이다. 사라진 번호를 다른 항목에 다시 쓰면 거절한다 | 없음 |
| "A decision that changes an item lists the places that name the item, and their holders are told" (Replacing a design) | F4에서 그대로 짓는다 | 없음 |
| "the works and scenarios of that item show 'not looked at since' until somebody looks" (Replacing a design) | F4에서 그대로 짓는다. 막지 않는다 | 없음 |
| 항목의 상태는 지어짐, 짓는 중, 미룸, 버림, 지을 것 없음, 열림이다 (Items) | F2에서 여섯을 모두 계산한다 | 지어짐의 근거를 둘 더한다. 아래 두 줄이다 |
| "`built` when a finished building, documentation or fix about it delivered its code or text" (Items) | F2. 아래 시나리오가 모두 증거와 심사를 갖추고 그 변경이 나갔으면 지어진 것으로 센다 | 더한다. canon으로 지은 것은 일을 열지 않았어도 근거가 기록에 이미 있다 |
| "An item built before canon knew works reads as open" (Items) | F2. 훑는 일의 목록에서 근거와 함께 「끝남」으로 적힌 항목은 지어진 것으로 센다 | 더한다. 그러지 않으면 오래된 로드맵은 모두 「남음」으로 나온다 |
| "`{id: design, headings: "docs/design/**/*.md"}`" (Items) | F1. 파일마다 따로 센 절, 목록 안의 목록, 이미 적힌 은퇴 표시를 읽는다 | 더한다. 아래 Intent의 저장소에서 지금 설정으로 읽지 못하는 것들이다 |
| 로드맵은 `spec/roadmap.json`이다 ([roadmap](.canon/specs/kind=feature/area=roadmap/check.feature)) | 자리를 바꾸지 않는다. `links`에 `items`와 `works`를 더한다 | 더한다. 두 칸은 없어도 된다 |
| 지시의 상태, 제품판이 읽을 것 (Stages 4, 5) | 짓지 않는다 | 다음 단계의 브리프에서 짓는다 |

## Intent

canon은 항목과 일을 안다. 그러나 마일스톤은 둘 다 모른다. 그래서 마일스톤이 끝났는지는 사람이 읽고 판단한다.

마일스톤이 189개인 저장소 하나를 읽어 보았다. 화면이나 설계의 항목을 부르는 마일스톤은 하나도 없다. 32개는 릴리스 태그 하나로만 끝난 것이 된다. 태그는 무엇이 들어갔는지 말하지 않는다.

같은 저장소의 화면 목록과 설계 목록에서 25일 동안 번호 169개가 사라졌다. 82개는 까닭이 어디에도 없다. 전에 설계를 다시 쓰면서 잃은 것을 찾아 되돌리는 데 PR이 셋 들었다.

==**이 브리프가 막지 못하는 것도 적는다.**== 그때 빠진 절은 5개이고, 절은 남았는데 안의 문장이 빠져 약해진 절이 379개다. 항목의 번호만 보면 379개는 찾지 못한다. 그래서 F3은 남은 항목에서 줄어든 글도 보여 준다. 보여 주기만 하고 막지는 않는다.

## Desired outcome

==**마일스톤마다 무엇이 남았는지 한 번의 물음으로 알고, 설계를 바꿀 때 빠진 것이 그 자리에서 드러난다.**==

- 마일스톤의 답은 수가 맞는다. 부른 항목의 수는 상태마다의 수를 더한 것과 같다.
- 무엇으로 센 답인지가 늘 함께 나온다. 셀 것이 없으면 「셀 것이 없다」이고 「끝남」이 아니다.
- 사라진 항목마다 어디로 갔는지, 누가 언제 정했는지가 남는다.
- 뜻이 바뀐 항목을 하던 이는 다음 답에서 그것을 안다.

## User flow

1. F1 저장소를 돌보는 이가 `canon.yaml`에 항목의 자리를 적는다 → 파일마다 따로 센 절과 목록 안의 목록까지 항목으로 나온다.
2. F2 계획하는 이가 마일스톤에 항목과 일을 적는다 → `milestones list`와 `milestones get`이 상태, 남은 항목, 무엇으로 세었는지를 답한다 → 항목이 지어지거나 미뤄지면 답이 저절로 바뀐다.
3. F3 설계를 고친 이가 `gate check --diff`를 부른다 → ==**말없이 사라진 항목이 있으면 거절되고, 항목마다 적을 명령이 나온다**== → 한 줄씩 적으면 지나간다.
4. F4 결정하는 이가 항목의 뜻이 바뀌었다고 적는다 → 그 항목을 부르는 일과 시나리오가 나온다 → 하던 이가 다음 답에서 듣고, 다시 본 뒤에 표시가 사라진다.
5. F5 브리프를 쓰는 이가 대신하는 결정에 근거를 적지 않는다 → 심사하는 이와 승인하는 이가 그 줄을 본다. 일을 건네는 이는 브리프에 빠진 것을 건네기 전에 듣는다.

## Step detail

User names: `items list`, `items replace`, `items defer`, `items mark`, `milestones list`, `milestones get`, `gate check --diff`, `roadmap check`, `briefs check`, `works hand`, `works look`, `canon.yaml`, `spec/roadmap.json`, `chapters/*.md`, `screens.json`, `links.items`, `links.works`, `links.chains`, `dependsOn`, `in_progress`, `ITEM_GONE_UNSAID`, `notLookedAtSince`

### F1 항목의 자리

```yaml
items:
  sources:
    - {id: design, headings: "chapters/*.md", ids: file}
    - {id: states, json: screens.json, list: /screens/*/states, item: id, parent: /screens, retired: retired}
```

- `ids: file`이면 절의 번호는 파일 안에서만 하나면 된다. 항목의 번호는 `design#chapters/shelf.md/login`이다. 적지 않으면 지금처럼 자리 전체에서 하나여야 한다.
- `list`에 `*`를 하나 쓰면 바깥 목록의 줄마다 안쪽 목록을 읽는다. 안쪽 항목의 위는 바깥 줄이다. 번호는 여전히 자리 전체에서 하나여야 한다.
- `retired`는 바깥 줄이나 파일 맨 위에서, 은퇴한 번호를 적어 두는 칸의 이름이다. 번호의 목록이거나, 번호를 이름으로 하는 묶음이다. 여기에 있는 번호는 F3에서 이미 말한 것으로 센다. 같은 말을 두 번 적지 않는다.
- 읽지 못하는 칸이 있으면 지금처럼 파일과 자리를 적어 거절한다.

### F2 마일스톤의 상태

- `links.items`는 항목의 번호 목록이다. 절이나 화면을 적으면 그 아래 항목까지 함께 센다. `links.works`는 일의 번호 목록이다. 옛 도구의 번호도 된다. `links.chains`에 적힌 번호는 옮겨 온 일의 옛 번호이면 그 일로 읽는다.
- 무엇으로 세는지는 위에서부터 처음 있는 것 하나다.

  | 마일스톤에 있는 것 | 세는 것 | 끝남 |
  |---|---|---|
  | `items` | 항목 | 남은 것이 0이고, 지어진 것이 하나 이상이다 |
  | `works`, `chains` | 거두지 않은 일 | 모두 끝났고 하나 이상이다 |
  | `canon`, `changes` | 주제와 변경 | 모두 나갔다 |
  | `release` | 태그 | 태그가 있다. 답에 「릴리스로만 세었다」고 적는다 |
  | 없음 | 없음 | 끝나지 않는다. 「셀 것이 없다」고 답한다 |

- 상태는 `planned`, `in_progress`, `done`이고, 막힌 일이 있으면 `blocked`를 곁에 적는다. 앞선 마일스톤(`dependsOn`)이 끝나지 않았으면 그것도 적는다. 상태를 바꾸지는 않는다.
- `milestones get`은 `부른 항목 = 지어짐 + 짓는 중 + 열림 + 미룸 + 버림 + 지을 것 없음`을 답하고, 남은 항목을 하나씩 댄다. 항목마다 근거가 되는 일, 증거, 줄의 번호가 있다.
- 읽지 못한 것이 있으면 상태는 `unknown`이고 무엇을 못 읽었는지 적는다. 모르는 것을 「계획」이나 「끝남」으로 적지 않는다. 다른 저장소의 항목과 일은 서버가 읽을 수 있을 때만 센다.
- `items defer <항목> --until <날짜> --reason <까닭>`은 미룬다. 날짜가 지나면 다시 열림이 된다. 지을 것이 없는 절은 `items mark <항목> --note --reason <까닭>`으로 적는다.
- `roadmap check`는 두 칸의 번호가 있는 항목과 일인지 본다. 없는 번호는 어긋남으로 적는다.

### F3 사라진 항목

- `gate check --diff <기준>`은 기준과 지금의 항목을 비교한다. 시나리오는 지금의 규칙이 따로 보므로 세지 않는다.
- 사라진 항목마다 줄이 있어야 한다. 넷 가운데 하나다.

  | 명령 | 뜻 | 옛 결과 |
  |---|---|---|
  | `items replace <옛> --same <새>` | 이름이나 자리만 바뀌었다 | 새 항목이 그대로 잇는다 |
  | `items replace <옛> --changed <새>` | 뜻이 바뀌어 새 항목이 되었다 | 다시 본다(F4) |
  | `items replace <옛> --split <새>…` | 여럿으로 나뉘었다 | 새 항목마다 다시 본다(F4) |
  | `items replace <옛> --dropped --decision <근거>` | 짓지 않는다 | 남기만 한다 |

- 줄이 없으면 `ITEM_GONE_UNSAID`로 거절하고, 항목마다 적을 명령을 그대로 준다. 파일이 옮겨졌고 절의 번호가 같은 것이 한 곳에만 있으면 `--same`으로 채운 명령을 준다. `items replace --moved`는 그런 줄을 한 번에 보여 주고, `--commit`을 붙이면 적는다.
- `<새>`가 없는 항목이거나 `--decision`이 비면 거절한다. 줄을 잘못 적었으면 다시 적는다. 나중 줄이 이긴다.
- 사라진 번호를 다른 항목에 다시 쓰면 거절한다. 같은 항목이 돌아온 것이면 `items replace <번호> --same <번호>`로 적는다.
- 마일스톤이 부르던 항목을 더 부르지 않게 되면 알린다. 막지는 않는다.
- ==**남은 항목에서 줄어든 글을 알린다.**== 절마다 기준에 있던 문장과 표의 줄 가운데 저장소의 항목 파일 어디에도 없는 것을 센다. 띄어쓰기와 꾸밈 글자는 보지 않는다. 절의 번호, 줄어든 수, 처음 세 줄을 보여 준다. 막지 않는다.
- 기준을 읽지 못하거나 항목의 자리가 기준에 없었으면, 비교하지 못했다고 적는다. 자리를 처음 적은 변경은 사라진 것이 없다.

### F4 뜻이 바뀐 항목

- `items mark <항목> --changed --decision <근거>`는 번호가 그대로인데 뜻이 바뀐 것을 적는다. 답은 그 항목을 부르는 일, 시나리오, 마일스톤의 목록이다.
- 그 일을 쥔 이는 다음에 부르는 명령의 답에서 한 번 듣는다.
- `items list`, `works get`, `milestones get`은 그 뒤에 아무도 보지 않은 일과 시나리오를 `notLookedAtSince`로 보인다. 일은 다음 저장이나 `works look`이, 시나리오는 그 뒤의 심사가 표시를 지운다.
- 글자만 고친 것은 아무것도 묻지 않는다. canon은 뜻이 바뀌었는지를 추측하지 않는다.

### F5 알리기만 하는 것

- 브리프의 `Decisions this replaces`에서 결정한 기록의 번호와 그때의 답이 없는 줄은, `briefs check`와 `briefs get`이 심사하는 이와 승인하는 이에게 보인다. 보였다는 것이 승인 기록에 남는다. 브리프와 승인을 막지 않는다.
- `works hand`는 건네는 브리프에 다음 할 일, 확인한 사실, 바꾼 것과 그 상태, 열어 볼 자리 가운데 없는 것을 적어 준다. 건네기는 된다.

## Acceptance

- F1: 한 번호가 여러 파일에 있는 설계 문서를 `ids: file`로 읽으면 절마다 다른 항목이 된다. `*`로 안쪽 목록을 읽으면 위가 바깥 줄이다. `*`가 둘이면 거절된다.
- F2: 항목을 부르는 마일스톤에서 남은 항목을 하나씩 짓거나 미루거나 버리면, 상태가 `planned`, `in_progress`, `done`으로 바뀐다. 매번 여섯 수를 더하면 부른 수와 같다.
- F2: 아무것도 부르지 않는 마일스톤과, 버린 항목만 있는 마일스톤은 `done`이 아니다. 일의 저장소를 읽지 못하면 `unknown`이다.
- F2: 미룬 날짜가 지나면 그 항목은 다시 열림이다.
- F2: 마일스톤 189개와 항목 3,000개가 있는 저장소에서 `milestones list`가 걸린 시간과 메모리를 적는다. 2초를 넘으면 고친다.
- F3: ==**절 하나를 지운 변경은 거절되고, 받은 명령을 그대로 부르면 지나간다.**== 네 가지 줄마다 옛 결과가 표대로 된다.
- F3: 장 하나를 다른 파일로 옮긴 변경은 `items replace --moved --commit` 한 번으로 지나간다.
- F3: 은퇴 표시가 있는 번호는 묻지 않는다. 사라진 번호를 다른 항목에 쓰면 거절된다.
- F3: 절은 남기고 문장만 뺀 변경은 지나가고, 뺀 줄이 알림에 나온다. 다른 절로 옮긴 문장은 나오지 않는다.
- F3: 실제로 설계를 다시 쓴 변경 둘에 돌려, 되돌린 PR이 적은 것 가운데 몇을 찾았는지와 헛알림이 몇인지를 적는다.
- F4: 뜻이 바뀐 항목의 일을 쥔 이는 다음 답에서 한 번만 듣는다. 다시 본 뒤에는 표시가 없다.
- F5: 근거가 없는 줄이 있어도 승인은 되고, 승인 기록에 그 줄을 보였다고 남는다.
- 전체: 두 칸과 새 설정을 쓰지 않는 저장소에서는 0.65의 답과 달라지는 것이 없다.

## Questions and assumptions

- 가정: 마일스톤의 상태를 파일에 적어 두지 않는다. 적으면 손으로 고친 것과 계산한 것이 갈린다.
- 가정: 로드맵 파일을 canon이 고치지 않는다. 다른 파일에서 만들어 내는 저장소가 있다. `chains`를 `works`로 바꾸는 것도 저장소가 한다.
- 가정: 새 칸을 모르는 프로그램이 로드맵 파일을 통째로 거절할 수 있다. 그래서 읽는 쪽이 먼저 두 칸을 받고, 그다음에 파일에 적는다. 이 순서를 문서에 적는다.
- 가정: 줄어든 글을 막는 것으로 삼지 않는다. 고쳐 쓴 문장도 사라진 문장으로 보이므로 헛막음이 많다. 0.66.0을 내기 전인 2026-12-29까지 이 저장소의 담당이 F3의 두 변경에서 찾은 수와 헛알림의 수를 재어 기록에 적는다. 막을지는 그 수를 보고 2026-12-31까지 정한다.
- 가정: 남은 항목이 있는 마일스톤의 릴리스를 막지 않는다. 막으라는 말도, 그래서 생긴 사고도 없다.

## Out of scope

- 지시의 상태, 날마다의 남은 지시 목록, 제품판에 한 번에 주는 답
- 어느 마일스톤이 어느 항목을 부를지 정하는 일. 저장소의 담당이 적는다. canon은 비슷한 이름으로 잇지 않는다
- 표와 코드에서 항목을 읽는 일. 제목과 JSON 목록만 읽는다
- 변경 하나만 읽어 빨리 답하는 일. 따로 짓는다
