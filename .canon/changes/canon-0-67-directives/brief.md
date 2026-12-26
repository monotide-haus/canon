---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the design beside the brief row by row, and four flow steps each need their failure path"
---
# 바깥에서 온 지시가 지금 어디까지 왔는지 계산하고, 권고 목록이 지어졌는지를 증거로만 센다

Source: 저장소 소유자의 결정(2026-12-25, 설계를 이대로 짓는다). 설계: [Directives](docs/design/plan-graph.md#directives), [Items](docs/design/plan-graph.md#items), [Stages](docs/design/plan-graph.md#works)의 넷째.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "a reference with a state: in work, done, settled into an item, answered, nothing to do with a reason, or **open**" (Directives) | F1, F2. 여섯을 그대로 짓는다. 하는 중, 됨, 열림은 계산하고 나머지 셋은 한 줄로 적는다 | 더한다. 항목에 담긴 지시는 그 항목의 상태를 함께 답한다. 담기만 하고 아무도 짓지 않으면 열린 것으로 센다 |
| "canon stores the reference and the state, never the text" (Directives) | F1. 기록에는 번호, 상태, 근거만 있다. 말씀을 적는 칸이 없다 | 없음 |
| "A directive can ask for several things; each is followed on its own" (Directives) | F1. 요구 하나는 `directive:<번호>/<몇째>`다 | 더한다. 나누어 부르는 법이 설계에 없다 |
| "the daily list of those that are open" (Stages, 넷째) | F3. 지시의 목록을 가진 쪽이 번호를 주면 canon이 상태를 답한다 | 정한다. 목록을 canon에도 두면 원장이 둘이 된다 |
| "Items come from files" (The three things) | F4. JSON의 줄에 시나리오의 번호가 적혀 있으면 그것도 근거로 읽는다 | 더한다. 지금은 브리프가 부른 절에만 시나리오가 이어진다 |
| "`built` stands on a finished building …, on the scenarios right below it …, or on the last survey" (Items) | F4. 자리마다 「시나리오로만 지어짐」을 고를 수 있다 | 좁힌다. 고른 자리에서는 일이 끝난 것과 훑은 줄이 근거가 되지 않는다 |
| "canon … knows no tool of its users by name" (Where it is stored) | 지시의 번호는 어느 도구의 것이든 글자 그대로 받는다 | 없음 |
| 제품판이 읽을 것 (Stages, 다섯째) | 짓지 않는다 | 다음 단계의 브리프에서 짓는다 |

## Intent

지시를 받아 적는 원장은 따로 있다. 그러나 그 지시가 지어졌는지는 원장이 모른다. 지금은 사람이 하나씩 읽고 「됨」이라고 적는다. 한 지시에 요구가 여럿이면 하나만 되어도 됨으로 적히기 쉽다.

연구에서 나온 권고도 같다. 권고 430줄이 있는 저장소 하나에서 쓰이는 것을 세었더니 처음에는 26이었고, 증거를 다시 읽으니 16이었다. 나머지는 예전 증거를 세었거나 권고의 일부만 보이는 것이었다.

## Desired outcome

==**지시마다, 요구마다 지금의 상태와 그 근거를 한 번의 물음으로 안다. 아무도 하지 않는 요구가 목록에 남는다.**==

- 하는 이가 일을 열고 끝내면 상태가 저절로 바뀐다. 상태를 따로 적지 않는다.
- 일이 필요 없었던 요구에는 누가 어떤 근거로 그렇게 정했는지가 남는다.
- 권고는 증거가 있을 때만 지어진 것이 된다.

## User flow

1. F1 하는 이가 일을 열면서 지시의 번호를 적는다 → 그 지시가 「하는 중」이 되고, 일이 결과를 내고 끝나면 「됨」이 된다.
2. F2 지시를 돌보는 이가, 항목에 담았거나 답했거나 할 것이 없는 요구를 한 줄로 적는다 → 담은 요구는 그 항목이 지어질 때 「됨」이 된다.
3. F3 원장을 돌보는 이가 번호 목록을 준다 → ==**번호마다 상태와 근거가 나오고, 열린 것만 골라 볼 수 있다**==.
4. F4 권고 목록을 가진 이가 그 파일을 항목의 자리로 적는다 → 줄마다 시나리오의 증거로 상태가 나온다.

## Step detail

User names: `directives list`, `directives get`, `directives mark`, `works open`, `items list`, `milestones get`, `gate check`, `canon.yaml`, `research.json`, `built_by`, `scenarios`, `open_while`, `test_targets`, `require`, `not_applicable`, `unknown`, `DIRECTIVE_NOT_SETTLED_HERE`

### F1 일이 부르는 지시

- 일은 지금처럼 `directive:<번호>`를 대상이나 근거로 부른다. 뒤에 `/<몇째>`를 붙이면 그 요구 하나만이다. 몇째는 1부터 세는 수다. 다른 꼴은 거절한다.
- 상태는 하나다. 여럿에 맞으면 위의 것이 이긴다.

  | 상태 | 언제 |
  |---|---|
  | 하는 중 | 열린 일이 이 요구를 부른다. 지시를 통째로 부르는 열린 일이 있어도 하는 중이다 |
  | 답함, 할 것 없음, 담김 | F2의 줄이 있다. 여럿이면 나중 것이다 |
  | 됨 | 이 요구를 부르던 일이 하나 이상 결과를 내고 끝났다 |
  | 열림 | 나머지 |

- F2의 줄보다 나중에 연 일이 끝나면 「됨」이다. 먼저 끝난 일은 뒤에 적은 줄을 바꾸지 않는다.
- 거둔 일은 근거가 아니다. 조사나 훑는 일이 끝난 것도 「됨」이 아니다.
- ==**지시를 통째로 부르던 일이 끝나도 요구 하나하나가 「됨」이 되지는 않는다.**== 모두 했는지 canon이 알 수 없으므로 그 일을 곁에 보인다.
- 옮겨 온 일이 적어 둔 지시 번호도 똑같이 센다.

### F2 일이 필요 없는 요구

| 명령 | 뜻 |
|---|---|
| `directives mark <번호> settled --into <항목>…` | 이 항목들이 그 요구다 |
| `directives mark <번호> answered --decision <근거>` | 답으로 끝났다 |
| `directives mark <번호> nothing --reason <까닭>` | 할 것이 없다 |
| `directives mark <번호> open --reason <까닭>` | 앞의 줄을 거둔다 |

- 담긴 요구의 답에는 항목의 상태가 함께 나온다. 버린 것과 지을 것 없는 것을 빼고 모두 지어졌고 지어진 것이 하나 이상이면 「됨」이다. 하나라도 짓는 중이면 「하는 중」이다. 나머지는 「담김」이고, 열린 것의 목록에도 나온다.
- 항목은 명령을 부른 저장소의 것이어야 한다. 다른 저장소의 항목이면 `DIRECTIVE_NOT_SETTLED_HERE`로 거절하고 어느 저장소에서 불러야 하는지 적는다.
- 이름이 바뀌거나 나뉜 항목은 끝까지 따라간다. 담았던 항목이 모두 버려지면 그 요구는 다시 열린 것이다.
- 근거나 까닭이 비었거나 보여 준 꼴의 빈자리 글자 그대로이면 거절한다. 줄은 고치지 않고 더하기만 한다.

### F3 목록

- `directives list <번호>…`는 준 번호마다 한 줄로 답한다. 상태, 근거가 되는 일과 줄, 마지막으로 움직인 시각이다. 긴 목록은 다른 명령처럼 요청 문서로 준다.
- 번호를 주지 않으면 거절한다. canon은 지시의 목록을 모르므로, 아는 것만 보여 주면 아무도 손대지 않은 지시가 빠진다.
- `--directive-state open`은 열린 것과, 담겼지만 되지 않은 것을 고른다.
- 지시를 통째로 물었는데 요구 하나하나를 부른 일이나 줄이 있으면 그 번호들을 곁에 적는다. 요구가 모두 몇인지는 묻는 쪽이 안다.
- 서버에서는 읽을 수 있는 저장소를 모두 센다. 읽을 수 없는 저장소의 열린 일이 이 번호를 부르면 `unknown`이고, 그런 저장소의 수만 말한다. 저장소 하나를 그때 읽지 못했으면 그 이름을 적고, 열림이라고 답할 번호는 `unknown`이라고 답한다.
- `directives get <번호>`는 하나의 근거를 모두 보인다.

### F4 증거로만 지어지는 줄

```yaml
items:
  sources:
    - {id: research, json: research.json, list: /items, item: id, title: title,
       built_by: scenarios, scenarios: scenarios, open_while: lacks}
```

- `scenarios`는 줄에서 시나리오의 번호 목록이 있는 칸의 이름이다. 그 시나리오는 그 줄의 아래가 된다. 브리프가 `research#<번호>`를 부르면 그 브리프의 시나리오도 아래가 된다.
- `built_by: scenarios`이면 아래 시나리오가 하나 이상이고 모두 지금의 증거와 심사를 갖추고 나갔을 때만 지어진 것이다. 끝난 일과 훑은 줄은 곁에 보이기만 한다. 적지 않은 자리는 지금 그대로다.
- `open_while`은 아직 모자란 것을 적는 칸의 이름이다. 그 칸이 비어 있지 않으면 시나리오가 모두 통과해도 지어진 것이 아니다. 답에 그 칸 때문이라고 적는다.
- 시나리오의 근거는 가장 나중의 증거다. `not_applicable`은 근거가 아니다.
- 시험이 지워진 시나리오는 게이트의 판단을 따른다. `test_targets`가 `require`이면 근거가 아니다. 알리기만 하는 설정이면 근거로 세고, 답에 시험을 찾지 못했다고 적는다.
- 적힌 번호의 시나리오가 없으면 그 줄은 열림이고, 답에 없는 번호를 적는다. `gate check`도 알리기만 한다.

## Acceptance

- F1: 요구가 둘인 지시에서 하나를 부르는 일을 열고 끝내면, 그 요구만 열림, 하는 중, 됨으로 바뀌고 다른 하나는 열림이다.
- F1: 지시를 통째로 부르는 일이 끝나도 요구는 열림이고, 그 일이 곁에 나온다. 거둔 일과 끝난 조사는 됨으로 만들지 않는다.
- F2: 담은 항목이 지어지면 그 요구는 파일이나 줄을 고치지 않아도 됨이 된다. 항목이 나뉘면 나뉜 것이 모두 지어져야 됨이다.
- F2: 근거 없이 답했다고 적으면 거절된다. 다른 저장소의 항목에 담으면 거절되고 부를 자리가 나온다.
- F3: 아무도 부르지 않은 번호를 주면 열림으로 나온다. 번호 없이 부르면 거절된다. ==**읽지 못한 저장소가 있으면 열림이라고 답하지 않는다.**==
- F3: 번호 1,000개와 일 4,000개에서 `directives list`가 걸린 시간과 메모리를 적는다. 2초를 넘으면 고친다.
- F4: 시나리오 둘 가운데 하나의 마지막 증거가 실패이거나 `not_applicable`이면 그 줄은 열림이다. 일을 끝내도 지어짐이 되지 않는다.
- F4: 모자란 것을 적은 칸을 비우면 지어짐이 된다. 줄에 적힌 번호의 시나리오가 없으면 그 번호가 답에 나온다.
- 전체: 새 명령과 새 설정을 쓰지 않는 저장소에서 0.66과 달라지는 것이 없다. 0.66은 새 설정이 있는 `canon.yaml`을 거절하므로, 모두 올린 뒤에 적는다고 문서에 있다.

## Questions and assumptions

- 가정: 원장이 「됨」이라고 적은 것과 canon의 상태가 달라도 canon은 원장을 고치지 않는다. 다르다는 것은 둘을 함께 읽는 쪽이 보인다.
- 가정: 요구의 번호는 원장이 준다. canon은 그 번호가 있는지 확인하지 않는다. 확인하려면 원장의 도구를 알아야 한다.
- 가정: 열린 지시가 있다고 무엇을 막지 않는다. 막으라는 말도, 그래서 생긴 사고도 없다.
- 가정: 글이 비슷하다고 지시와 일을 잇지 않는다. 부른 번호로만 잇는다.

## Out of scope

- 지시의 글, 누가 언제 말했는지, 지시의 목록
- 제품판에 한 번에 주는 답
- 이미 끝난 일에 지시의 번호를 뒤늦게 적어 넣는 일
- 권고 목록의 줄을 시나리오와 잇는 일. 그 목록을 가진 이가 한다
