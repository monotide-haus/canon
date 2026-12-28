---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "규칙의 목록, 설정의 모양, 이전 기록의 뜻, 옮기는 길을 한 번에 정한다"
---

# 린트 규칙마다 수준을 정하고, 켠 뒤의 기록만 본다

Source: 이 저장소의 이슈 #469.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure" ([설계](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1. 거짓이거나 읽히지 않는 것은 린트가 아니다. 수준을 낮출 수 없다 | 낡은 증거와 없는 증거는 저장소가 수준을 정한다. 낮춘 수준에서도 보인다. 지금의 `staleness.mode`와 같다 |
| "a risky effect MUST have the policy-required accountable" ([설계](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval)) | F1. 권한은 린트가 아니다 | 없음 |
| "Rejected: a level per check." ([0.62 알림 모드](.canon/changes/canon-0-62-advisory-mode/brief.md)) | F1. 규칙마다 수준을 둔다 | 바꾼다. 소유자가 규칙마다 정하는 린트를 청했다. 알림 모드는 기한까지 전체를 낮추는 상한으로 남는다 |
| "Human-only (D10): refuses the agent roles" ([정책의 승인](docs/design/cli-commands-0-28.gen.md#leaf-policy-approve)) | F2, F3. 수준을 바꾸거나 옮긴 정책은 사람이 승인한다 | 없음 |

본은 `lute lint`다. 수준 다섯과 규칙을 적는 두 꼴을 그대로 쓴다. 달리하는 것은 자리다. canon은 정책의 승인이 파일 하나에 걸리므로 정책 안에 절을 둔다.

## Intent

canon의 과정 검사는 켜고 끄는 길이 저마다 다르다. 어떤 것은 세 수준이고, 어떤 것은 막기만 하고, 어떤 것은 코드에 박혀 있다. 새 규칙을 켜면 켜기 전의 기록까지 위반이 되고, 막으려면 사람이 시작 날짜를 적어야 한다.

## Desired outcome

==**저장소는 정책의 `lint` 절 하나에서 규칙마다 `off`, `hint`, `info`, `warn`, `error`를 정한다. 켜거나 조인 규칙은 그 뒤에 적은 기록에만 걸린다.**==

- 아무것도 정하지 않은 저장소의 판정은 지금과 같다.
- 올린 뒤 `reviews`, `staleness`, `test_targets`, `spec_coverage`, `experimental.evidence_binding`을 쓰는 저장소는 `canon migrate`를 한 번 돌리고 사람의 승인을 받아야 한다. 그 전에는 `gate check`가 막고 그 명령을 말한다.
- 기록은 바뀌지 않는다. 기존 시나리오 가운데 위 키를 적는 것은 새 자리로 고친다.

## User flow

1. F1 소유자가 정책의 `lint.rules`에 규칙과 수준을 적는다 → `canon policy get`에서 규칙마다 수준을 본다 → `canon gate check`가 그 수준대로 막거나 알린다.
2. F2 소유자가 규칙을 켜거나 조이고 승인한다 → ==**승인하기 전의 기록은 위반이 되지 않는다**== → 그 뒤에 적은 기록부터 걸린다.
3. F3 옛 키를 쓰던 저장소가 canon을 올린다 → `canon migrate`가 앞뒤의 규칙표를 보인다 → 사람이 승인하면 새 절로 바뀐다.

## Step detail

User names: `.canon/policy.yaml`, `lint`, `lint.rules`, `rules`, `level`, `options`, `off`, `hint`, `info`, `warn`, `error`, `lint.exclude_lanes`, `scope`, `risk_routing`, `review-rounds`, `review-missing`, `open-blocker`, `blocker-unverified`, `evidence-missing`, `evidence-divergent`, `evidence-steps`, `evidence-reverify`, `evidence-role`, `evidence-stale`, `test-missing`, `proof-level`, `evidence-binding`, `ci-run`, `audit-missing`, `case-missing`, `scenario-unowned`, `reference-dangling`, `workflow-scale`, `workflow-step`, `workflow-trigger`, `task-evidence`, `brief-unapproved`, `brief.*`, `prose.*`, `canon briefs check`, `waive`, `canon policy get`, `canon policy approve`, `canon gate check`, `canon status`, `canon migrate`, `canon init`, `canon reviews brief`, `canon findings create`, `reviews`, `reviews.since`, `staleness`, `test_targets`, `spec_coverage`, `experimental.evidence_binding`, `advisory`, `CONFIG_INVALID`, `data.warnings`, `data.violations`, `rule`

### F1 규칙과 수준

무엇이 린트인지는 순서대로 묻는다. 기록이나 설정이 거짓이거나 읽히지 않으면 무결성이다. 쓸 권한이 없으면 권한이다. 둘은 언제나 막는다. ==**사실인 기록의 과정이나 모양이 모자란 것만 린트다.**==

| 묶음 | 규칙 | 적지 않았을 때 |
|---|---|---|
| 심사 | `review-rounds`, `review-missing`, `open-blocker`, `blocker-unverified` | `off` |
| 증거 | `evidence-missing`, `evidence-divergent`, `evidence-steps`, `evidence-reverify`, `evidence-role`, `evidence-stale` | `error` |
| 증거 | `test-missing` | `warn` |
| 증거 | `proof-level`, `evidence-binding`, `ci-run`, `audit-missing` | `off` |
| 명세 | `case-missing` | `error` |
| 명세 | `scenario-unowned`, `reference-dangling` | `off` |
| 흐름 | `workflow-scale`, `workflow-step`, `workflow-trigger`, `task-evidence`, `brief-unapproved` | `error` |
| 브리프 | `brief.*` 16개와 `prose.*` 16개 | 지금 막는 것은 `error`, 알리는 것은 `warn` |

- `evidence-missing`과 `evidence-divergent`는 적지 않으면 출하에서만 묻는다. `gate check`에서도 물으려면 옵션 `scope`를 적는다. 지금과 같다.
- `brief-unapproved`를 낮추는 것은 브리프의 승인을 기다리지 않겠다고 사람이 정책에서 정하는 일이다. 승인됐다고 적히지는 않는다.
- 옛 설정의 옵션은 그 규칙의 옵션이 된다. 여러 규칙이 함께 쓰는 레인 제외는 `lint.exclude_lanes` 한 곳에 둔다.
- 브리프의 규칙 45개 가운데 13개는 무결성이나 권한이라 수준을 적을 수 없다. `briefs check`가 그렇다고 보인다.
- 규칙 하나는 수준만 적거나 `{ level, options }`로 적는다. 적지 않은 것은 기본값이다.
- 모르는 규칙, 모르는 옵션, 틀린 값, 무결성이나 권한에 수준을 적은 것은 정책이 틀린 것이다. `gate check`가 막고 승인은 `CONFIG_INVALID`다.
- 수준의 뜻은 규칙마다 다르지 않다. `warn`은 출하와 브리프의 승인을 포함해 어디에서도 막지 않는다. 위임 승인이 요구하는 심사와 열린 blocker의 조건은 린트가 아니라서 그대로다. 기본값보다 낮춘 규칙은 `gate check`가 한 줄로 늘 말한다.
- 규칙이 켜져 있는데 읽히지 않아 판정할 수 없으면 수준과 관계없이 막는다.
- 없는 subject를 가리키는 시나리오는 읽히는 기록이다. 그 범위를 물은 규칙의 위반으로 세고 그 규칙의 수준을 따른다. `evidence-steps`는 지금처럼 이것을 세지 않는다. `advisory`에서는 지금처럼 경고다.
- 브리프마다 적는 `waive`를 먼저 적용하고, 남은 것에 수준을 매긴다.

| 수준 | `gate check` | `status` | 쓰기 |
|---|---|---|---|
| `error` | 위반, 종료 1 | 목록 | 거절 |
| `warn` | 경고, 종료 0 | 개수 | 쓰고 경고 |
| `info` | 글에는 개수, `--json`에 전부 | 없음 | 없음 |
| `hint` | `--json`에만 | 없음 | 없음 |

- `--json`의 린트 항목에는 `rule`과 `level`이 있다.
- `advisory`가 켜져 있으면 기한까지 `error`가 `warn`이 된다. 규칙별 수준은 `advisory`가 정하지 않는다.

### F2 이전 기록

- `canon policy approve`가 앞 승인과 견주어, 바뀐 규칙의 새 값과 그 승인 시각을 승인 기록에 덧붙인다. `lint.exclude_lanes`와 `risk_routing`이 바뀐 것도 같이 덧붙인다. 사람은 날짜를 적지 않는다.
- 기록은 적을 때 승인돼 있던 값으로 판정하고, 지금 값보다 엄하게 보지 않는다. 처음 켠 규칙은 앞선 기록을 잡지 않는다. 조인 규칙은 앞선 기록을 전의 값으로 계속 본다. 푼 규칙은 바로 풀린다.
- 다시 승인해도 바뀌지 않은 규칙에는 아무것도 더하지 않는다.
- `gate check`는 앞선 기록이라 덜 엄하게 본 수를 규칙마다 한 줄로 말한다.
- 한 번도 승인하지 않은 정책에서는 켠 규칙이 새로 쓰는 것만 막는다. 있던 기록은 판정하지 않는다.
- 상태를 보는 규칙은 그 상태를 만든 기록의 시각을 본다. 낡은 증거와 사라진 시험은 그 증거의 시각이다.
- 켜기 전에 상한을 채운 단계는 지금처럼 한 라운드를 더 쓸 수 있다.
- 적지 않은 규칙은 기본값으로 지금처럼 모든 기록을 본다. 뒤의 판이 새로 더하는 규칙은 그 판이 나온 날부터 적은 기록만 본다.
- `canon policy get`이 규칙, 수준, 옵션과 그 값이 언제부터인지를 보인다.

### F3 옮기기

- `canon migrate`는 옛 키를 `lint`로 옮긴 글과 앞뒤의 규칙표를 보인다. 뜻은 같아야 한다. `reviews.since`의 날짜는 `review-rounds`가 켜진 때로 옮겨지고 키는 없어진다.
- 옮긴 정책은 사람이 한 번 승인한다. 승인 전에는 옛 정책이 그대로다. 옮긴 규칙은 새로 켠 것으로 치지 않으므로, 전에 걸리던 기록은 그대로 걸린다.
- 옛 키가 남아 있으면 `gate check`가 막고 `canon migrate`를 말한다. 옛 키와 새 절을 함께 읽지 않는다.
- 새 절을 읽지 못하는 canon은 `gate check`에서 막힌다. 그러나 쓰기에서는 라운드 상한을 모른다. 그래서 모든 기기와 CI를 먼저 올린다. 변경 기록이 그 순서를 말한다.

## Acceptance

- F1: 규칙마다 다섯 수준으로 바꾸어 가며 부르면, 종료 값과 나오는 자리가 수준표와 같다. 규칙을 `warn`으로 낮추면 그 규칙 때문에 막히던 출하와 승인이 된다.
- F1 실패 경로: 무결성 위반에 수준을 적은 정책은 막히고, ==**깨진 기록은 그것을 읽는 규칙이 정책에 적혀 있으면 `off`여도 막는다.**== 그 규칙을 적지 않은 저장소의 판정은 지금과 같다.
- F2: 심사가 5라운드인 변경이 있는 저장소에서 `review-rounds`를 켜고 승인하면 위반이 0건이고 넘어간 수가 보인다. 그 뒤 새 변경의 4라운드는 거절된다.
- F2 실패 경로: 낡은 증거가 300커밋으로 걸려 있는 저장소에서 200커밋으로 조여 승인해도 그 위반은 그대로다. 250커밋 뒤처진 앞선 증거는 걸리지 않는다. 다른 규칙만 바꾸어 다시 승인해도 같다.
- F3: 옛 키를 모두 쓰는 정책을 옮기고 승인한 앞뒤의 `gate check`가 같은 위반과 같은 종료 값을 낸다. 없는 subject를 가리키는 시나리오도 전에 잡던 정책에서만 잡힌다.
- F3 실패 경로: 옮기지 않은 정책에서는 `gate check`가 막히고 `canon migrate`를 말한다. 승인하지 않은 옮김은 파일을 바꾸지 않는다.

## Questions and assumptions

- 가정: 승인된 값의 내력은 승인 기록 하나에 모은다. 규칙마다 시작 하나만 남기는 안은 버렸다. 조일 때마다 이미 걸린 위반이 조용해진다.
- 가정: 정책을 승인한 뒤 그 가지가 합쳐지기 전에 다른 가지에서 적은 기록은 걸릴 수 있다. 기록마다 새 필드를 더해 막는 안은 버렸다. 드물고, 그 규칙을 `warn`으로 두거나 라운드라면 결정 번호를 적어 푼다.
- 가정: 새로 더하는 규칙의 기본값은 `warn` 이하로 낸다. canon을 올렸다고 저장소가 붉어지지 않는다.
- 가정: `canon lint`라는 명령은 두지 않는다. 같은 기록을 두 번 읽고 CI의 판정이 둘이 된다.
- 가정: 정책을 쓰는 저장소가 여럿이면 옮긴 정책들의 승인을 한 번에 묶어 청한다.

## Out of scope

- 브리프 규칙의 길이 한도 같은 수를 저장소가 정하는 일.
- `canon.yaml`에 적는 흐름의 트리거가 이전 변경을 부르는 일. 사람이 승인하는 파일이 아니라 언제 바뀌었는지 남지 않는다. 지금과 같다.
- 저장소가 규칙을 새로 짓는 일.

Approved: journey 2026-12-28T06:56:27Z (approval) — "clean plan review: round 4 approve, no open blocker (review 01MAXPSA4EN93DPCCDW2NRJBFK)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAXPSA4EN93DPCCDW2NRJBFK) (code tree 3214c40626f0ca8049868e16ba597ca3b2ce4852) (brief sha256:f4a09acdb0ce1781b604320cedb87c829117e2f6e3d7c804187e494eb09b2eb2)
