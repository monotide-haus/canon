---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets today's rule beside the brief row by row, and five flow steps each need their failure path"
  - rule: prose.length
    section: detail
    reason: "what counts, what is refused and what is recorded each have their sentence, since a wrong case here approves a risk nobody read"
---
# 심사가 끝난 뒤 고친 브리프를 다시 심사하지 않고 승인하고, 사람의 승인은 위임으로 덮지 않는다

Source: 이 저장소의 이슈 #431과 #416. 설계: [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval).

## Materials

지금의 규칙은 정책 안내서(`canon skills get canon-policy`)의 `delegation:` 절과 이슈 두 개에 있다. 설계 문서에는 위임 승인의 절이 없다.

| 지금의 규칙(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "the latest plan review of the brief as it is now is an `approve`" (정책 안내서, `delegation:`) | F1, F2. 저장소가 고르면 통과한 심사를 뒤에 고친 글에도 센다 | 넓힌다. 심사자의 사소한 지적만 고쳐도 심사를 한 번 더 해야 했다(#431). 고르지 않으면 지금 그대로다 |
| "An approval holds until its change ends" (`AGENTS.md`) | F2. 심사에도 같은 기간을 준다. 변경이 끝날 때까지다 | 맞춘다. 승인은 고쳐도 남는데 심사만 사라졌다 |
| `--digest`는 위임 승인에서 골라 적는 값이다 (정책 안내서) | F2. 심사 뒤에 고친 글을 승인할 때는 꼭 적는다 | 좁힌다. 승인하는 이가 바뀐 절의 이름을 먼저 보게 하려는 것이다 |
| "`touches`, a list of `deletion`, `contact`, `hands`, `money`" (정책 안내서) | F3. 심사 뒤에 이 값이 늘면 새 심사가 필요하다 | 더한다. 심사자가 읽지 않은 위험이다. `hands`도 같이 다룬다. 넷을 나누어 다룰 까닭이 없다 |
| 지우거나 연락하는 말이 든 줄은 `untouched`가 있을 때만 묻는다 (정책 안내서) | F3. 새 설정을 고른 저장소에서는 심사 뒤에 생긴 그런 줄을 `untouched`가 없어도 찾는다 | 더한다. 낱말의 목록은 지금 있는 것을 쓴다 |
| "a later edit of the contract brings them back" (오케스트레이터 안내서, 고친 blocker) | F4. 새 설정을 고르면 심사가 세어지는 동안 닫힌 blocker도 닫힌 채로 있다 | 맞춘다. 승인은 되는데 게이트가 같은 심사를 다시 달라고 하면 고른 뜻이 없다 |
| "canon's approval line is replaced, so re-approving leaves exactly one" (#416이 든 자리) | F5. 사람의 승인이 살아 있으면 위임 승인을 거절한다 | 바꾼다. 모든 저장소에서 그렇다. 누가 동의했는지가 바뀐 것을 아무도 듣지 못했다(#416) |

## Intent

위임을 받은 이는 다른 세션의 심사가 통과한 브리프를 승인한다. 그런데 심사가 끝난 뒤 글이 조금이라도 바뀌면 그 심사는 없는 것이 된다. 하루 저녁에 브리프 세 개가 그렇게 멈췄다. 세 번 모두 저자는 심사자가 적은 사소한 지적을 고쳤을 뿐이었다.

사람이 승인한 브리프에서는 반대의 일이 있다. 사람의 승인이 살아 있는데도 위임 승인이 그 줄을 지우고 제 줄을 쓴다. 답에는 그 말이 없고, 사람이 무어라 답했는지는 git의 기록에만 남는다.

## Desired outcome

==**통과한 심사 하나로 브리프를 끝까지 고쳐 가며 승인할 수 있고, 무엇이 심사 뒤에 바뀌었는지는 승인하는 이가 먼저 보고 기록에 남는다.**==

- 새 위험이 더해진 글은 지금처럼 심사를 다시 받는다.
- 사람의 승인은 사람만 바꾼다.
- 고르지 않은 저장소에서 바뀌는 것은 마지막 것 하나다.

## User flow

1. F1 저장소의 주인이 위임 항목에 새 설정을 한 줄 적고 정책을 승인한다 → 통과한 심사가 뒤에 고친 글에도 세어진다.
2. F2 위임을 받은 이가 심사 뒤에 고친 브리프를 승인한다 → ==**바뀐 절의 이름을 먼저 보고**==, 읽은 글의 digest를 적어 다시 부른다 → 승인에 심사한 글, 승인한 글, 바뀐 절이 남는다.
3. F3 저자가 심사 뒤에 삭제, 지출, 사람에게 연락하는 일을 더한다 → 승인이 거절되고, 새 심사가 그 글을 읽어야 승인된다.
4. F4 게이트를 돌리는 이가 통과한 심사로 닫힌 지적을 본다 → 글을 고친 뒤에도 그 지적이 닫힌 채로 있다.
5. F5 위임을 받은 이가 사람이 이미 승인한 브리프를 승인하려 한다 → 거절되고, 누가 언제 승인했는지와 새 승인이 필요 없다는 말을 듣는다.

## Step detail

User names: `review_holds`, `later-edits`, `this-text`, `delegation:`, `requires`, `clean-plan-review`, `approver-reading`, `untouched`, `touches`, `risk_words`, `--delegated`, `--digest`, `--body`, `--approver`, `briefs get`, `briefs approve`, `policy approve`, `gate check`, `edits_since_review`, `editsSinceReview`, `EDITS_UNSHOWN`, `EDITS_NEED_REVIEW`, `PERSON_APPROVED`, `NO_REVIEW`, `NO_GRANT`, `REVIEW_REVISE`, `SCOPE_UNTOUCHED`, `RELAY_DIGEST_STALE`, `POLICY_INVALID`, `CONFIG_INVALID`, `DELEGATION_INVALID`, `BRIEF_EDITED_SINCE_REVIEW`, `policyHeld`

### F1 고르는 설정

```yaml
delegation:
  - approver: Alex Rivera
    to: orchestrator
    acts: [brief-approve]
    requires: clean-plan-review
    review_holds: later-edits
```

- `review_holds`의 값은 둘이다. `this-text`는 지금의 규칙이고, 적지 않은 것과 같다. `later-edits`이면 통과한 심사가 그 변경이 끝날 때까지 뒤에 고친 글에도 세어진다.
- 설정은 위임 항목에 둔다. 권한을 얼마나 넘기는지는 항목마다 주인이 정하기 때문이다. 위임이 바뀐 정책은 브리프의 승인에 얹혀 승인되지 않고 `policyHeld`로 알려지므로, 에이전트가 이 줄을 스스로 켤 수도 없다.
- 심사를 읽는 항목에만 적는다. `requires: approver-reading`인 항목에 적으면 항목이 무효이고, `canon policy approve`가 `CONFIG_INVALID`로 거절한다. 모르는 값은 `POLICY_INVALID`다.
- 0.67보다 낮은 canon은 이 줄이 있는 항목을 통째로 무효로 읽는다. 위임 승인은 `NO_GRANT`로 거절되고, `canon status`는 `DELEGATION_INVALID`로 모르는 키의 이름을 대고, `canon policy approve`는 `POLICY_INVALID`로 거절한다. 무시하고 넘어가는 자리는 없다. 0.65로 확인했다. `gate check`는 이 줄을 보지 않는다.

### F2 고친 글의 승인

- 세는 심사는 이렇게 고른다. 지금 글을 읽은 심사가 있으면 그 가운데 마지막 것이다. 없으면 그 변경의 마지막 심사다. 마지막 심사가 고치라고 했으면 앞의 통과는 세지 않고 `REVIEW_REVISE`다.
- 나머지 조건은 그대로다. 심사자가 저자이거나 승인하는 이와 같은 세션이면 안 되고, 열린 blocker가 없어야 하고, 지금 글을 쓴 이가 기록되어 있어야 한다.
- 심사한 글과 지금 글이 다르면 `--digest` 없는 첫 부름은 거절된다. 까닭은 `EDITS_UNSHOWN`이다. 답에 심사의 번호, 심사한 글의 digest, 바뀐 절의 이름, 다시 부를 때 적을 `--digest`가 있다. 아무것도 쓰지 않는다.
- 같은 목록이 `briefs get`과 `briefs get --body`에도 나온다. 그래서 digest를 먼저 얻어 한 번에 승인하는 이도 목록을 본다. `--body`에서는 경고 `BRIEF_EDITED_SINCE_REVIEW`다.
- `--digest`는 지금과 같은 옵션이다. 그 사이에 글이 또 바뀌었으면 `RELAY_DIGEST_STALE`이다. 여러 브리프를 한 번에 승인하면 브리프마다 적는다.
- 승인의 기록에는 승인한 글의 digest 곁에 `edits_since_review`가 남는다. 심사한 글의 digest와 바뀐 절, 종류가 바뀌었는지다. 브리프의 승인 줄에도 바뀐 절의 이름이 적힌다. `briefs get`과 `canon status`는 `editsSinceReview`로 보인다.
- 심사한 글이 지금 글과 같으면 부르는 법도 기록도 지금과 같다.
- 0.62보다 낮은 canon이 적은 심사에는 읽은 절이 없다. 그런 심사는 제 글에만 세고, 고친 글에는 `NO_REVIEW`다.

### F3 새 위험을 더한 글

심사 뒤에 다음 가운데 하나가 있으면 `EDITS_NEED_REVIEW`로 거절하고 무엇 때문인지 적는다.

| 찾는 것 | 찾는 법 |
|---|---|
| 삭제, 연락, 사람의 손, 돈 | `touches`에 심사자가 읽지 않은 값이 늘었다 |
| 적지 않은 위험 | 브리프에 `touches`가 없거나 심사자가 읽을 때 없었다. 값을 적고 심사를 받으라고 답한다 |
| 삭제와 연락의 말 | 바뀐 절에, 심사한 글에 없던 줄이 그런 말을 담고 있다. 그 줄을 보여 준다 |

- 낱말은 canon이 가진 목록이고, 저장소가 `risk_words`로 바꾼 것이 있으면 그것이다. 낱말이 있던 줄을 고쳐도 새 줄로 친다. 지우지 않는다는 줄이 지운다는 줄로 바뀔 수 있기 때문이다.
- ==**돈과 사람의 손은 낱말로 찾지 않는다.**== 목록이 없고, 짐작한 것을 찾은 것처럼 말하지 않으려는 것이다. 그래서 `touches`가 꼭 있어야 하고, 승인하는 이는 바뀐 절을 읽고 판단한다. 도움말과 안내서에 그렇게 적는다.
- 심사는 그런 줄이 무엇이었는지를 제 기록에 해시로 남긴다. 새 설정을 고른 저장소에서만 그렇다. 설정을 고르기 전의 심사에는 그 기록이 없어 어느 줄이 새것인지 알 수 없다. 바뀐 절에 그런 줄이 있으면 새 심사를 받으라고 한다.
- 심사자가 읽은 값을 저자가 뺐는데 그 값이 항목의 `untouched`에 있으면 지금처럼 `SCOPE_UNTOUCHED`다. 값을 빼고 글을 고치는 것으로 사람의 몫이 풀리지 않는다.

### F4 닫힌 지적

- 심사에서 나온 blocker를 저자가 고쳐 닫으면, 그 뒤의 통과한 심사가 그것을 닫힌 것으로 만든다. 새 설정을 고른 저장소에서는 F2에서 세는 심사가 여기서도 세어진다. 새 위험이 더해졌으면 세지 않는다.
- 정책이 승인되지 않았으면 이 설정은 게이트에도 없는 것과 같다.

### F5 사람의 승인

- 사람의 승인이란 사람이 직접 적었거나 에이전트가 사람의 답을 옮겨 적은 것이다. 글이 바뀌었어도 승인이 유효하면 살아 있는 것이다.
- 그런 브리프의 위임 승인은 `PERSON_APPROVED`로 거절한다. 답에 승인한 이의 이름과 시각이 있고, 새 승인이 필요 없다고 적는다. 이 조건은 위임 항목이 있는지 다음으로 먼저 본다.
- 여러 브리프를 한 번에 승인할 때 하나라도 그러면 모두 쓰지 않고 그 이름을 댄다.
- 사람이 정한 범위가 바뀌어 승인이 효력을 잃었으면 지금처럼 `SCOPE_UNTOUCHED`다. 미뤘다가 다시 연 변경에는 살아 있는 승인이 없으므로 위임 승인을 받는다.
- 사람은 언제든 `--approver`로 제 승인도, 위임 승인도 바꿀 수 있다.

## Acceptance

- F1: 설정이 없거나 `this-text`이면 고친 글의 승인이 `NO_REVIEW`로 거절된다. `approver-reading` 항목에 적거나 모르는 값을 적으면 정책이 승인되지 않는다. 설정을 더한 정책은 브리프의 승인과 함께 승인되지 않는다.
- F2: 심사 뒤에 두 절을 고친 브리프는 첫 부름에서 두 절의 이름과 함께 거절되고, digest를 적은 부름에서 승인된다. 기록에 두 digest와 두 절이 있다. ==**목록을 보지 않은 부름은 아무것도 쓰지 않는다.**==
- F2: 그 사이에 글이 또 바뀌면 거절된다. 뒤의 심사가 고치라고 했거나 blocker가 열려 있으면 거절된다.
- F3: 심사 뒤에 `touches`에 돈을 더하거나, 지우는 줄을 더하거나, `touches`를 지우면 승인이 거절되고, 새 심사 뒤에 승인된다. 지우는 줄이 심사 때부터 있었고 그 절의 다른 줄만 바뀌었으면 승인된다.
- F4: 닫힌 blocker는 글을 고친 뒤에도 게이트를 막지 않는다. 설정이 없는 저장소에서는 지금처럼 막는다. 지우는 줄을 더하면 설정이 있어도 막는다.
- F5: 사람이 승인하고 단계 상세만 고친 브리프의 위임 승인은 사람의 이름과 함께 거절되고, 사람의 승인 줄이 그대로 있다. 사람이 다시 승인하면 바뀐다.
- 전체: 새 설정이 없는 저장소의 심사와 승인 기록은 0.66과 같은 꼴이다. 서버에서도 같은 답이 나온다.

## Questions and assumptions

- 가정: 목적이나 범위가 크게 바뀐 글도 새 위험이 없으면 심사를 다시 요구하지 않는다. 승인하는 이가 바뀐 절의 이름을 보고, 그만큼 바뀌었으면 심사를 부르면 된다. 얼마나 바뀌면 큰지를 canon이 정하지 않는다.
- 가정: 승인하는 이가 목록을 정말 읽었는지는 canon이 알 수 없다. digest를 적었다는 것은 그 글을 가리켰다는 뜻이다.
- 가정: 0.66 이하의 canon이 사람의 승인 위에 이미 적은 위임 승인은 그대로 둔다. 그때 사람이 정한 범위는 지금처럼 지켜진다.
- 가정: 이 저장소의 정책에는 새 설정을 적지 않는다. 적으려면 사람이 정책을 다시 승인해야 한다.

## Out of scope

- 승인 화면의 모양
- 심사 없이 승인하는 항목의 조건
- 심사한 글과 지금 글의 줄마다의 비교를 보여 주는 일. 심사한 글의 본문은 기록에 없다
- 코드 이름이 든 오래된 브리프를 심사가 통과시킨 일. 고치면 지금처럼 이름이 다시 막는다

Approved: journey 2026-12-26T14:19:28Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAS8FK62GHMG2CGW7YK37RYF)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAS8FK62GHMG2CGW7YK37RYF) (code tree 8c66c837044528dc37ec726b6a4b91c923d9c958) (brief sha256:a835ddaa47858649056e0812b281b9c582a3cf0036c47cb51a33718dc58477e5)
