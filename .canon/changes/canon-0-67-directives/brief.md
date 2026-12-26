---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the design beside the brief row by row, and five flow steps each need their failure path"
  - rule: prose.length
    section: detail
    reason: "the state of a request follows from lines, works and items together, and each case that gave a wrong state in review has its sentence"
---
# 바깥에서 온 지시가 지금 어디까지 왔는지 계산하고, 권고 목록이 지어졌는지를 증거로만 센다

Source: 저장소 소유자의 결정(2026-12-25, 설계를 이대로 짓는다). 설계: [Directives](docs/design/plan-graph.md#directives), [Items](docs/design/plan-graph.md#items), [Stages](docs/design/plan-graph.md#works)의 넷째.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "a reference with a state: in work, done, settled into an item, answered, nothing to do with a reason, or **open**" (Directives) | F1, F2. 여섯을 그대로 짓는다. 하는 중, 됨, 열림은 계산하고 나머지 셋은 한 줄로 적는다 | 더한다. 항목에 담긴 지시는 그 항목의 상태를 함께 답한다. 담기만 하고 아무도 짓지 않으면 열린 것으로 센다 |
| "canon stores the reference and the state, never the text" (Directives) | F1. 기록에는 번호, 상태, 근거, 적는 이의 까닭만 있다. 말씀을 적는 칸이 없다 | 없음 |
| "A directive can ask for several things; each is followed on its own" (Directives) | F1. 요구 하나는 `directive:<번호>/<몇째>`다 | 더한다. 나누어 부르는 법이 설계에 없다 |
| "the daily list of those that are open" (Stages, 넷째) | F3. 지시의 목록을 가진 쪽이 번호를 주면 canon이 상태를 답한다 | 정한다. 목록을 canon에도 두면 원장이 둘이 된다 |
| "read from the files that already hold it; nobody keeps a second list" (The three things) | F4. JSON의 줄에 시나리오의 번호가 적혀 있으면 그것도 근거로 읽는다 | 더한다. 지금은 브리프가 부른 절에만 시나리오가 이어진다 |
| "`built` stands on a finished building …, on the scenarios right below it …, or on the last survey" (Items) | F4. 자리마다 「시나리오로만 지어짐」을 고를 수 있다 | 좁힌다. 고른 자리에서는 일이 끝난 것과 훑은 줄이 근거가 되지 않는다 |
| "No status is written by hand" (The three things) | F4. 파일에 「아직 모자란 것」을 적는 칸이 있으면, 비어 있지 않은 줄은 지어진 것이 아니다 | 더한다. 그 칸은 끝났다고 말하지 못하고 모자라다고만 말한다. 권고의 일부만 보이는 시나리오를 지어진 것으로 세지 않으려는 것이다 |
| 열린 것은 아무도 하지 않는 것이다 (Directives) | F3. 읽지 못한 것이 있으면 `unknown`이라고 답하고, 남은 것의 목록에 넣는다 | 더한다. 목록이 비어서 다 된 것처럼 보이는 일을 막는다. 셋째 단계의 마일스톤과 같은 규칙이다 |
| "canon … knows no tool of its users by name" (Where it is stored) | 지시의 번호는 어느 도구의 것이든 글자 그대로 받는다 | 없음 |
| "A plan is works under a milestone and their order" (In one paragraph) | F5. 일마다 어느 마일스톤의 것인지 답한다 | 더한다. 0.66은 마일스톤에서 일을 찾는 길만 있다 |
| "a work names its items … The other direction is computed. No status is written by hand" (The three things) | F5. 일은 항목만 적고, 마일스톤은 항목을 따라 계산한다 | 없음. 일에 마일스톤을 적는 칸을 두지 않는다. 두면 같은 사실이 로드맵과 일의 두 곳에 적힌다 |
| "A work opens only when it says which items it is about, what it will deliver and where its author looked" (In one paragraph) | F5. 저장소가 고르면, 걸리는 마일스톤이 없는 일은 까닭 한 줄이 있어야 열린다 | 더한다. 저장소 소유자가 계획부터 넘겨주기까지를 빠짐없이 잇게 하라고 정했다(2026-12-24) |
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
5. F5 하는 이가 항목을 골라 일을 연다 → 그 일이 어느 마일스톤의 것인지 저절로 나오고, 걸리는 마일스톤이 없으면 까닭을 적어야 열린다.

## Step detail

User names: `directives list`, `directives get`, `directives mark`, `works open`, `--directive`, `items list`, `milestones get`, `gate check`, `canon.yaml`, `research.json`, `built_by`, `scenarios`, `open_while`, `test_targets`, `require`, `not_applicable`, `unknown`, `DIRECTIVE_CONFLICT`, `NOT_SETTLED_HERE`, `directive_event`, `.gitignore`, `in_work`, `settled`, `answered`, `nothing`, `done`, `open`, `--left`, `--all`, `works list`, `works get`, `works describe`, `--milestone`, `movedAt`, `waits`, `--off-roadmap`, `WORK_MILESTONE_REQUIRED`, `roadmap`, `works`, `chains`

### F1 지시와 요구의 상태

- 일은 지금처럼 두 길로 지시를 부른다. 대상으로 적은 `directive:<번호>`와, 근거로 적은 `--directive <번호>`다. 둘 다 센다.
- `--directive`와 새 명령에는 번호만 적는다. 앞에 `directive:`를 붙이면 거절하고 맞는 꼴을 보인다. 그렇게 적힌 옛 기록은 떼고 읽는다.
- 번호의 끝이 `/<수>`이면 앞 번호의 요구 하나다. 수는 1부터다. 그 밖의 꼴은 지금처럼 글자 그대로 한 지시의 번호다.
- 상태는 다음 순서로 정한다.

  1. 열린 일이 이 번호를 부르면 `in_work`다.
  2. 아니면 가장 나중에 일어난 것이 정한다. 일어난 것은 이 번호에 적은 F2의 줄과, 이 번호를 부르던 일이 결과를 내고 끝난 때다. 요구 하나이면 지시 전체에 적은 줄도 함께 견준다. 일이 끝났으면 `done`이고, 줄이면 그 줄의 상태다. 줄이 `settled`이면 그 뒤에 끝난 일이 있어도 항목의 상태로만 정하고, 그 일은 곁에 보인다.
  3. 아무것도 없으면 `open`이다.
  4. 여기까지 `open`인 요구라도, 지시 전체를 부르는 열린 일이 있으면 `in_work`다.

- 결과를 냈다는 것은 항목이 지어지는 것과 같은 규칙이다. 짓기, 문서, 고침이 코드나 글을 냈고, 다른 일에 넘긴 것이 아니어야 한다. 거둔 일, 끝난 조사와 훑는 일은 `done`으로 만들지 않는다. 답에는 나온다.
- 다른 도구에서 옮겨 온 끝난 일은 무엇을 냈는지 canon이 모른다. 곁에 보이기만 한다.
- ==**지시 전체를 부르던 일이 끝나도 요구 하나하나가 `done`이 되지는 않는다.**== 모두 했는지 canon이 알 수 없으므로 그 일을 요구의 곁에 보인다.
- canon이 아는 요구가 있는 번호를 통째로 물으면, 요구 가운데 `open`, `unknown`, `settled`, `in_work`인 것이 이 순서로 먼저 있는 것이 그 번호의 상태다. 그런 요구가 없을 때만 위의 순서로 정한다. 그 요구들의 번호를 곁에 적는다. canon이 모르는 요구가 더 있는지는 묻는 쪽이 안다.

### F2 일이 필요 없는 요구

| 명령 | 뜻 |
|---|---|
| `directives mark <번호> settled --into <항목>` | 이 항목이 그 요구다. 항목이 여럿이면 `--into`를 여러 번 적는다 |
| `directives mark <번호> answered --decision <근거>` | 답으로 끝났다. 이미 있는 것으로 충분할 때도 이것이다 |
| `directives mark <번호> nothing --reason <까닭>` | 할 것이 없다 |
| `directives mark <번호> open --reason <까닭>` | 다시 연다. 앞의 줄과 앞서 끝난 일은 더 세지 않는다 |

- 줄은 `directive_event`라는 한 종류의 기록으로, 명령을 부른 저장소에 남는다. 저장소가 여럿이면 적은 시각으로, 같으면 기록의 번호로 앞뒤를 가린다. 줄은 고치지 않고 더하기만 한다. 기록을 git에서 빼 둔 저장소는 `.gitignore`에 한 줄을 더해야 하고, 그러지 않으면 0.66의 항목의 줄처럼 거절하고 그 줄을 보인다.
- `--into`의 항목은 명령을 부른 저장소의 것이어야 한다. 아니면 `DIRECTIVE_CONFLICT`(reason `NOT_SETTLED_HERE`)로 거절하고 어느 저장소에서 부를지 적는다. 같은 저장소에서 다시 담으면 앞의 담은 줄을 바꾼다. 여러 저장소에서 담은 항목은 함께 센다. 그 뒤에 `answered`, `nothing`, `open`을 적으면 앞의 담은 줄은 어느 저장소의 것이든 더 세지 않는다.
- 담은 항목은 마일스톤과 똑같이 그 아래의 절과 줄까지 센다. 이름이 바뀐 것, 뜻이 바뀌어 새 항목이 된 것, 나뉜 것은 끝까지 따라간다.

  | 담은 항목(위의 줄부터 처음 맞는 것) | 요구의 상태 |
  |---|---|
  | 하나라도 짓는 중 | `in_work` |
  | 하나라도 갈 곳을 모르거나 읽지 못함 | `unknown` |
  | 모두 버려짐 | `open`. 대신하는 항목이 있으면 곁에 적는다 |
  | 버린 것을 빼면 지을 것 없는 것만 남음 | `nothing` |
  | 열리거나 미룬 것이 없고, `--into`로 적은 항목마다 담은 뒤에 지어진 것이 있음 | `done` |
  | 나머지 | `settled` |

- 담은 뒤에 지어졌다는 것은 항목이나 그 아래의 하나가, 줄을 적은 뒤에 끝난 일이나 그 뒤에 나간 시나리오의 변경으로 지어졌다는 뜻이다. 증거를 다시 적거나 훑은 줄은 아니다. 버렸거나 지을 것 없는 항목은 묻지 않는다.
- 그래서 이미 지어져 있던 항목에 담기만 해서는 `done`이 되지 않는다. 명령은 그런 항목의 이름을 대고, 그것으로 충분하면 쓸 `answered` 명령을 보인다.
- 근거나 까닭이 비었거나 보여 준 꼴의 빈자리 글자 그대로이면 거절한다. 도움말은 `--reason`이 적는 이의 까닭이고 말씀을 옮겨 적는 자리가 아니며, 기록에 계속 남는다고 적는다.

### F3 목록

- `directives list <번호>…`는 준 번호를 준 순서대로 한 줄씩 답한다. 같은 번호는 한 번만이다. 줄마다 상태, 근거가 되는 일과 줄, 마지막으로 움직인 시각이 있다. 긴 목록은 `{"directives": ["41/1", "42"]}` 꼴의 요청 문서로 준다. 다른 목록처럼 100줄씩 나누고 `--all`이면 모두 준다.
- 번호를 주지 않으면 거절한다. canon은 지시의 목록을 모르므로, 아는 것만 보여 주면 아무도 손대지 않은 지시가 빠진다.
- 상태의 말은 `in_work`, `settled`, `answered`, `nothing`, `done`, `open`, `unknown` 일곱이다. `--directive-state`는 그 말 그대로 고른다. 날마다 볼 남은 것은 `--left`다. `open`, `settled`, `unknown`을 함께 보인다.
- 읽지 못한 것이 있으면 `in_work` 말고는 모두 `unknown`이고, 읽은 근거를 곁에 적는다. 줄에는 읽지 못한 것이 몇인지만 적고, 그 이름과 까닭은 답에 한 번씩만 적는다. id로 쓸 수 없는 번호(`#41`)는 `directives list`가 그 줄에 근거를 모두 보인다. 부르는 이가 읽을 수 없는 저장소는 거기에 이 번호를 부르는 거두지 않은 일이나 줄이 있을 때만 그렇고, 그런 저장소의 수만 말한다. 전체를 물으면 요구를 부르는 것도, 요구를 물으면 전체를 부르는 것도 여기에 든다.
- 비공개인 일은 그 저장소에 쓸 수 있는 이에게만 센다. 다른 이에게는 세지 않은 수를 적는다.
- 서버가 없으면 이 저장소 하나만 읽었다고 답에 적는다.
- `directives get <번호>`는 하나의 근거를 모두 보인다. 요구 하나는 목록이 적어 주는 id로 부른다. 지시 41의 둘째 요구는 `directives get 41~2`이다.

### F4 증거로만 지어지는 줄

```yaml
items:
  sources:
    - {id: research, json: research.json, list: /items, item: id, title: title,
       built_by: scenarios, scenarios: scenarios, open_while: lacks}
```

- 새 설정 셋은 JSON의 자리에만 적는다. 적지 않은 자리는 지금 그대로다.
- `scenarios`는 줄에서 시나리오의 번호 목록이 있는 칸의 이름이다. 번호는 `items list`가 보이는 대로 적고, 시나리오의 뿌리가 하나인 저장소에서는 짧은 번호도 된다. 그 시나리오는 그 줄의 아래가 된다.
- `built_by`나 `scenarios`를 적은 자리에서는, 브리프가 근거의 줄이나 Materials에서 `research#<번호>`를 부르면 그 브리프의 시나리오도 아래가 된다.
- `built_by: scenarios`이면 아래 시나리오가 하나 이상이고 모두 지금의 증거와 심사를 갖추고 나갔을 때만 지어진 것이다. 끝난 일과 훑은 줄은 곁에 보이기만 한다.
- 은퇴한 시나리오는 빼고, 대신하는 시나리오가 있으면 그것을 센다. 없는 번호가 적혀 있으면 그 줄은 열림이고 답에 그 번호를 적는다. `gate check`도 알리기만 한다.
- 근거는 역할마다 가장 나중의 증거다. `not_applicable`은 근거가 아니다. 게이트가 낡았다고 거절하는 증거도 근거가 아니다. 시험을 찾지 못했다고 게이트가 알리기만 한 것은 세고, 답에 그렇다고 적는다.
- `open_while`은 아직 모자란 것을 적는 칸의 이름이다. 그 칸이 비어 있지 않으면 지어진 것이 아니고, 답에 그 칸 때문이라고 적는다. 칸이 없거나 `null`, 빈 글, 빈 목록, 빈 묶음이면 비어 있는 것이다. 수와 참거짓은 자리를 적어 거절한다.

### F5 일이 드는 마일스톤

```yaml
roadmap:
  works: require
```

- 일이 어느 마일스톤에 드는지는 두 길로 정한다. 마일스톤이 그 일을 이름으로 부르거나(`works`, `chains`), 마일스톤이 세는 항목 가운데 하나에 대한 일이다. 세는 항목은 적힌 항목과 그 아래의 모두이고, 이름이 바뀌거나 나뉜 것은 따라간다. 상태를 셀 때는 빼는 시나리오도 여기서는 든다. 여럿에 들면 모두 적는다.
- `works list`와 `works get`이 일마다 마일스톤의 저장소, 번호, 제목을 답한다. `works list --milestone <번호>`는 그 마일스톤의 일만, `--milestone none`은 드는 곳이 없는 일만, `--milestone unknown`은 알 수 없는 일만 고른다. 번호만 적으면 이 저장소의 로드맵이고, 다른 저장소의 것은 `<저장소>:<번호>`로 적는다. 어느 로드맵에도 없는 번호는 빈 목록을 주지 않고 거절한다.
- 로드맵은 항목이 있는 저장소의 것과 일의 기록이 있는 저장소의 것을 읽는다. 이름으로 부른 마일스톤도 그 로드맵들에서 찾는다.
- 로드맵을 읽지 못했으면 드는 곳이 없다고 하지 않고 `unknown`이라고 답한다. 서버가 그 저장소를 모르거나, 설정이 가리키는 파일이 없거나 읽히지 않거나, 항목의 자리나 항목의 줄을 읽지 못했거나, 부르는 이가 볼 수 없는 저장소일 때다. 읽은 데서 찾은 마일스톤은 그대로 답한다. 볼 수 없는 저장소는 이름을 적지 않고 수만 말한다.
- `works: require`를 적은 저장소의 항목에 대한 일은, 드는 마일스톤이 하나도 없으면 `works open`이 `WORK_MILESTONE_REQUIRED`로 거절한다. 거절은 두 길을 보인다. 마일스톤이 부르는 항목을 고르거나, `--off-roadmap <까닭>`을 적는다. 까닭을 적으면 열린다.
- 읽지 못했으면 묻지 않고 연다. 저장소가 없는 일도 묻지 않는다. 로드맵이 없기 때문이다.
- 다른 도구에서 옮겨 온 일은 `works describe`로 항목을 적을 때 같은 것을 묻는다. 이미 열린 일은 설정을 켜도 멈추지 않고, 거두거나 끝내는 데에도 묻지 않는다.
- 까닭은 일의 기록에 남고 `works get`이 보인다. 드는 마일스톤이 있는데 까닭을 적으면 남기지 않고 그렇다고 알린다. 나중에 마일스톤이 그 항목을 부르면 그 마일스톤의 일이 되고, 까닭은 그대로 곁에 남는다.
- `works get`과 `works list`는 다른 저장소를 새로 읽느라 기다리지 않는다. 아직 읽지 못한 저장소가 있으면 `unknown`이라고 바로 답한다.
- `works list`의 줄은 일이 마지막으로 움직인 때와 서 있는 물음, 기다림, 막힘도 답한다. 초안을 저장한 것은 움직인 것으로 치지 않는다. 목록을 자주 읽는 화면이 바뀐 일만 다시 읽게 한다.
- 설정을 적지 않은 저장소에서는 묻지 않는다. 마일스톤을 항목에 다 이은 뒤에 켠다고 문서에 적는다. 그 전에 켜면 거의 모든 일이 까닭을 적게 된다.

## Acceptance

- F1: 요구가 둘인 지시에서 하나를 부르는 일을 열고 끝내면, 그 요구만 열림, 하는 중, 됨으로 바뀌고 다른 하나는 열림이다.
- F1: 지시를 통째로 부르는 일이 끝나도 요구는 열림이고, 그 일이 곁에 나온다. 열린 요구가 있는 지시는 통째로 물어도 됨이 아니다. 거둔 일과 끝난 조사는 됨으로 만들지 않는다.
- F1: 할 것이 없다고 적은 뒤에 그 요구의 일이 결과를 내면 됨이다. 됨이 된 요구를 다시 열면 열림이고, 지시 전체를 다시 열면 그 요구들도 열림이다.
- F2: 담은 항목이 지어지면 그 요구는 파일이나 줄을 고치지 않아도 됨이 된다. 항목이 나뉘면 나뉜 것이 모두 지어져야 됨이다. 두 저장소의 항목에 담았으면 둘 다 지어져야 됨이다. 담은 항목 둘 가운데 하나가 담기 전에 지어진 것이면 담김이다.
- F2: 근거 없이 답했다고 적으면 거절된다. 다른 저장소의 항목에 담으면 거절되고 부를 자리가 나온다.
- F3: 아무도 부르지 않은 번호를 주면 열림으로 나온다. 번호 없이 부르면 거절된다. ==**읽지 못한 저장소가 있으면 `unknown`이고, `--left`에 나온다.**==
- F3: 번호 1,000개, 일 4,000개, 담은 항목 1,000개에서 `directives list`가 걸린 시간과 메모리를 적는다. 2초를 넘으면 고친다.
- F4: 시나리오 둘 가운데 하나의 마지막 증거가 실패이거나 `not_applicable`이면 그 줄은 열림이다. 일을 끝내도 지어짐이 되지 않는다.
- F4: 모자란 것을 적은 칸을 비우면 지어짐이 된다. 줄에 적힌 번호의 시나리오가 없으면 그 번호가 답에 나온다.
- F5: 마일스톤이 절 하나를 부르면, 그 절이나 그 아래의 화면에 대한 일에 그 마일스톤이 나온다. 절의 이름이 바뀌어도 나온다. 로드맵에서 그 절을 빼면 일을 고치지 않아도 나오지 않는다.
- F5: `works: require`인 저장소에서 어느 마일스톤도 부르지 않는 항목으로 일을 열면 거절되고, 까닭을 적으면 열려 `--milestone none`에 나온다.
- F5: 기록이 다른 저장소에 있는 일도 같다. 그 로드맵을 읽지 못하면 일은 열리고 `unknown`으로 나온다. 볼 수 없는 저장소의 이름은 답 어디에도 없다.
- F5: 일 4,000개와 마일스톤 200개에서 `works list`가 걸린 시간과 메모리를 0.66과 나란히 적는다.
- 전체: 새 명령과 새 설정을 쓰지 않는 저장소에서 0.66과 달라지는 것은 둘이다. `--directive`에 `directive:`를 붙인 번호를 거절하고, 로드맵이 있으면 `works list`와 `works get`의 답에 마일스톤이, `works list`에 움직인 때와 서 있는 물음이 더해진다. 0.66은 새 설정이 있는 `canon.yaml`을 거절하므로, 모두 올린 뒤에 적는다고 문서에 있다.

## Questions and assumptions

- 가정: 원장이 「됨」이라고 적은 것과 canon의 상태가 달라도 canon은 원장을 고치지 않는다. 다르다는 것은 둘을 함께 읽는 쪽이 보인다.
- 가정: 요구의 번호는 원장이 준다. canon은 그 번호가 있는지 확인하지 않는다. 확인하려면 원장의 도구를 알아야 한다.
- 가정: 열린 지시가 있다고 무엇을 막지 않는다. 막으라는 말도, 그래서 생긴 사고도 없다.
- 가정: 담긴 항목의 상태는 그 항목이 있는 저장소에서 계산한 것을 쓴다. 서버가 그 저장소를 아직 새로 읽지 못했으면 읽지 못한 것으로 친다.
- 가정: 까닭이 그럴듯한지 canon은 보지 않는다. 드는 곳이 없는 일의 목록을 읽는 이가 본다.
- 가정: 일이 든 마일스톤이 이미 끝난 것이어도 묻지 않는다. 고칠 것이 뒤에 나오는 일이 있다.
- 가정: 글이 비슷하다고 지시와 일을 잇지 않는다. 부른 번호로만 잇는다.

## Out of scope

- 지시의 글, 누가 언제 말했는지, 지시의 목록
- 제품판에 한 번에 주는 답
- 이미 끝난 일에 지시의 번호를 뒤늦게 적어 넣는 일
- 권고 목록의 줄을 시나리오와 잇는 일. 그 목록을 가진 이가 한다
- 마일스톤을 항목에 잇는 일. 로드맵을 가진 이가 한다

Approved: journey 2026-12-26T09:02:56Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MARJPV297WW8SEG7Y884P1CT)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MARJPV297WW8SEG7Y884P1CT) (code tree 6cfd4bc54f665dba2ce85215a17d537465fcce4c) (brief sha256:d175617832ee2dfe346395f30a1489d218f13b88943e919c0afe6d1223ac542c)
