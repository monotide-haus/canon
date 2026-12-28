---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "두 이슈를 한 브리프로 쓰고, 과제가 요구한 낱말마다의 센 표를 담는다"
  - rule: "prose.length"
    section: "detail"
    reason: "과제가 요구한 낱말마다의 센 표를 담는다"
---

# 브리프의 Source 줄과 지움·연락 낱말을 맞게 읽는다

Source: 이 저장소의 이슈 #451(F1, F2)과 #434(F3). 설계: [Every work has intent](ARCHITECTURE.md#1-every-work-has-intent), [Every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "Imported plans remain plan state until a canonical lifecycle adopts them." ([설계](ARCHITECTURE.md#1-every-work-has-intent)) | F1, F2. 저장소의 경로를 가리키는 브리프만 외부 계획의 것이고, 나머지는 canon의 변경이다 | 맞춘다. 지금은 Source 줄에 무엇이 적혔든 외부 계획의 것으로 보아, canon의 변경이 기록을 얻지 못한다 |
| "A change from an external plan (a superpowers plan document) gets its brief there too: a `brief.md` whose `Source: <path>` line points at the plan" ([AGENTS.md](AGENTS.md), 1단계) | F1, F2. 줄 전체가 경로 하나일 때만 그렇게 읽는다 | 안내의 모양을 그대로 따른다. 문장은 경로가 아니다 |
| "A key that is there replaces the built-in list of its kind" ([0.63.1](.canon/changes/canon-0-63-1-delegated-words/brief.md)) | F3. 기본 낱말만 바꾼다. 정책의 낱말은 지금처럼 글자가 있는 곳 어디서나 찾는다 | 바꾸지 않는다 |
| "Telling from the text whether a line really deletes or contacts." ([0.63.1](.canon/changes/canon-0-63-1-delegated-words/brief.md), Out of scope) | F3. 뜻을 읽지 않고 낱말의 모양만 좁히고 넓힌다 | 바꾸지 않는다 |
| "a risky effect MUST have the policy-required accountable approval" ([설계](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval)) | F3. 낱말은 묻기만 하고 아무 승인도 거두지 않는다 | 바꾸지 않는다 |

## Intent

`Source:`로 시작하는 줄이 있으면 뒤에 무엇이 적혔든 외부 계획을 가리키는 브리프로 읽는다. 대개는 바람이 어디서 왔는지 적은 문장이다. 그래서 `canon ingest-plans`는 말없이 건너뛰고, 기록이 없는 그 변경을 `canon subjects adopt`가 `CHANGE_NOT_FOUND`로 거절하며, 힌트가 가리키는 `canon ingest-plans`는 또 건너뛴다.

지움과 연락의 낱말 목록은 흔한 모양을 놓친다. "30일이 지난 초안을 제거한다"는 묻지 않고, "대응이 끊긴다"와 "빌드를 끝내는 단계"는 묻는다.

## Desired outcome

==**Source 줄이 문장인 브리프도 다른 브리프처럼 읽히고, 지우거나 연락하는 흔한 말은 묻되 끊김과 마침은 묻지 않는다.**==

- 외부 계획에 맡긴 브리프는 `canon ingest-plans`가 매번 이름을 말한다.
- 거절된 채택은 실제로 통하는 다음 일을 말한다.
- 새로 묻는 줄의 값을 낱말마다 세어 두었다.
- 서 있는 승인은 낱말이 바뀌어도 그대로다.

## User flow

1. F1 만드는 이가 Source 줄에 문장을 적은 브리프를 두고 `canon ingest-plans`를 부른다 → 변경 기록이 생긴다 → `canon subjects adopt`가 받아들인다.
2. F2 Source 줄이 계획의 경로인 브리프를 둔다 → `canon ingest-plans`가 ==**그 브리프를 외부 계획에 맡겼다고 말한다**== → 채택이 거절되면 다음에 할 일이 답에 있다.
3. F3 만드는 이가 `canon briefs check`를 부른다 → 지우거나 연락하는 흔한 말이 든 줄은 묻고, 글자만 겹치는 줄은 묻지 않는다.

## Step detail

User names: `canon ingest-plans`, `canon subjects adopt`, `canon briefs check`, `Source:`, `plans.sources`, `leftToExternalPlans`, `planExists`, `CHANGE_NOT_FOUND`, `brief.deletion-word`, `brief.contact-word`, `briefs.risk_words`, `.canon/changes`, `.md`, `canon status`, `canon gate check`, `danglingReferences`

### F1 문장인 Source 줄

- Source 줄 전체가 저장소 안의 경로 하나일 때만 외부 계획을 가리킨다. 그대로 적거나, 역따옴표나 꺾쇠로 감싸거나, 링크 하나로 적은 것이다. 끝의 마침표 하나는 보지 않는다.
- 그 경로에 파일이나 폴더가 있으면 가리키는 브리프다.
- 그 밖의 줄이 든 브리프는 여느 브리프처럼 읽는다. 문장, 이슈 번호, 주소, 저장소 밖의 경로가 그렇다. 문장 속의 링크와 문서의 한 절을 가리키는 링크도 그렇다.
- 기록은 지금의 규칙으로 만든다. 있는 기록은 고쳐 쓰지 않고, 채택해 둔 subject는 이어받는다.
- 이 저장소의 브리프 209건으로 재면, 문장인 Source 줄의 195건이 canon의 변경이 된다. 기록은 올린 뒤 첫 `canon ingest-plans`에서 생긴다. 있던 변경 기록 13건은 그대로이고, 경로를 가리키는 1건은 계속 계획에 맡긴다.
- `gate check`의 답은 같다. `status`는 올리기만 해도 달라진다. `danglingReferences`가 2360건에서 966건으로 준다. 그 변경을 가리키던 finding(1395에서 289)과 subject(302에서 14)의 참조가 풀리기 때문이다. `ok`는 같다.

### F2 가리키는 브리프

- 있는 것이 없어도 경로가 `.md` 파일 이름이면 여전히 가리키는 브리프로 본다. 옮기거나 지운 계획 때문에 canon의 빈 변경이 그 id를 차지하지 않는다. 대신 조용히 사라지지 않게 "거기 아무것도 없다"고 말한다.
- `canon ingest-plans`는 `.canon/changes`를 읽을 때마다, 바뀐 것이 없어 건너뛴 때에도, 맡긴 브리프를 `leftToExternalPlans`에 답한다. 줄마다 변경, 브리프, 가리킨 경로, `planExists`가 있다. 없으면 이 값은 답에 없다.
- 그런 변경의 채택이 `CHANGE_NOT_FOUND`일 때 답은 브리프와 가리킨 경로를 말한다. 다음 일은 둘 가운데 하나다. 계획의 폴더를 `plans.sources`에 올리고 `canon ingest-plans`를 부르거나, 그 브리프가 변경 자체이면 Source 줄을 문장으로 적고 부른다. 경로에 아무것도 없으면 계획을 되돌리거나 경로를 고치라고 먼저 말한다.

### F3 낱말

- 흔한 말의 모양은 이 저장소의 브리프에서 센 뒤에, 걸린 줄이 대부분 지움이나 연락인 것만 넣는다. 의심스러우면 뺀다.
- 동사는 이름꼴이나 어간만으로는 다른 말이 많이 걸리므로 동사 모양으로 넣는다. `제거`, `해지`, `전화`, `공지`, `끊`, `끝내`가 그렇다.
- 다른 낱말의 일부가 되는 영어 몇은 낱말 하나로만 찾는다. `sms`, `wipe`, `sign out`, `log out`, `end all`, `end every`와 그 활용이다. 뒤에 조사가 붙는 것은 괜찮다.
- 센 표는 아래와 같다. 줄 수는 그 낱말이 걸린 줄이고, 새 줄은 지금 목록이 묻지 않던 줄이다. 소음은 새 줄을 읽고 지움이나 연락과 무관하다고 본 줄이다.

| 낱말 | 걸린 줄 | 새 줄 (새 브리프) | 소음 | 정한 것 |
|---|---|---|---|---|
| 제거 | 49 | 46 (0) | 약 29: 이름 표, 중복을 뺌, 복제를 뺌 | 동사 모양만. 새 줄 5, 소음 1 |
| 없앤 | 44 | 38 (3) | 지난 일을 가리키는 말이 많음 | `없앤다`, `없앴`, `없앨`, `없앱`만. `없앤다` 새 줄 31(2), 코드 정리가 약 3분의 1 |
| remov | 142 | 111 (21) | 파일·표 이름, removed spellings | 모두 뺌 |
| removes | 16 | 15 (6) | 약 11 | 뺌. 이슈의 재현 문장이 이 모양이지만 헛물음이 더 많다 |
| remove | 15 | 12 (3) | 약 7: 설정 줄, 면제, 핀 | 뺌 |
| removing | 13 | 12 (5) | 약 8: 지움이 아닌 뺌 | 뺌 |
| are removed, be removed | 1 | 1 (0) | 0, 한 줄뿐 | 뺌 |
| is removed | 6 | 6 (5) | 약 5: "No test is removed" | 뺌 |
| removed, removal | 107 | 78 | 대부분: 지난 일, 변경 이름 | 뺌 |
| destruct | 29 | 26 (4) | 거의 전부: 명령의 분류 이름 | 뺌 |
| discard | 5 | 5 (3) | 3 | 뺌 |
| drops the | 2 | 2 (1) | 1 | 뺌 |
| 알린 | 36 | 36 (15) | 전부: 명령이 말해 준다는 뜻 | 뺌 |
| 푸시 | 34 | 34 (7) | 전부: git 푸시 | 뺌 |
| sms, slack | 0 | 0 | 없음 | 넣음 |
| contact | 24 | 21 (3) | 전부: 연락 종류의 이름, 네트워크 | 뺌. `contact the user`, `contacts the user`만 |
| 끊 | 16 | (있던 말) | 거의 전부: 끊긴 줄, 끊긴 연결 | 세션·로그인·접속·연결·접근·구독·계정을 끊는 모양만 |
| 끝내 | 21 | (있던 말) | 거의 전부: 일을 끝냄 | 세션·로그인을 끝내는 모양만 |
| 해지 | 24 | 20 (2) | 전부: 정해지다, 더해지다 | 해지를 하는 모양만 |
| 공지 | 2 | 2 (1) | 2. 다른 저장소의 `인공지능`도 걸린다 | 공지를 하는 모양만 |
| announc | 2 | 2 (1) | 2: 화면 낭독 | 뺌 |
| messages the | 0 | 0 | "error messages the user sees"가 걸린다 | 뺌 |

- 드문 지움의 말로 더 넣은 것: 지울, 지웠, 지움, 말소, 탈퇴, 철회.
- 영어는 erasing, erasure, wiping, purging, revoc, truncate table을 넣었다. log out, logs out, logout, signs out도 넣었다.
- 드문 연락의 말로 더 넣은 것: 통지, 통보, 초대, 전화를 거는 모양, 문자 메시지.
- 영어는 unsubscrib, invit, remind, text message, direct message를 넣었다.
- `끊`만으로는 이제 묻지 않는다. 구독이나 계정을 끊는 말은 `구독을 끊`, `계정을 끊`으로 계속 묻는다. 그 밖의 것을 끊는다는 말("멤버십을 끊는다", "구독 끊기")은 묻지 않는다.
- 셀 때의 이 저장소 브리프 208건에서 묻는 브리프는 ==**112건 그대로**==다. 새로 묻는 것이 3건이고, 더 묻지 않는 것이 3건이다. 새로 묻는 3건 가운데 2건이 지움이고 1건이 연락이다.

## Acceptance

- F1: `Source: a note in our tracker`가 든 브리프는 `canon ingest-plans`가 읽고, 그 변경을 채택할 수 있다. 지금은 둘 다 안 된다.
- F1 실패 경로: 가져오기 전에 채택하면 `CHANGE_NOT_FOUND`이고, 답이 말한 `canon ingest-plans` 뒤에는 받아들여진다.
- F2: 있는 계획을 가리키는 브리프는 기록이 생기지 않고, 첫 번째와 건너뛴 두 번째 답에 모두 이름이 있다. 계획의 폴더를 `plans.sources`에 올리면 채택까지 된다.
- F2 실패 경로: ==**없는 `.md` 경로를 가리켜도 canon의 변경이 생기지 않고, 답이 그렇다고 말한다.**== 채택의 거절이 말한 대로 하면 받아들여진다.
- F3: "30일이 지난 초안을 제거한다"와 "모든 기기의 세션을 끊는다"를 묻는다. 앞의 줄은 지금 묻지 않는다.
- F3 실패 경로: "The job removes the prefix", "대응이 끊긴다", "빌드를 끝내는 단계", "design output", "인공지능"이 든 줄은 묻지 않는다.

## Questions and assumptions

- Assumption: 없는 경로 가운데 `.md`만 가리키는 것으로 본다. 외부 계획의 방언이 읽는 것이 `.md` 문서이고, 이슈 번호 같은 `소유자/이름#번호`는 빗금이 있어도 경로가 아니다.
- Assumption: 문서의 경로 하나만 적은 Source 줄은 지금처럼 맡긴다. 이 저장소에서는 1건이고, 이제 이름이 답에 나온다.
- Assumption: `review_holds: later-edits`에서 앞 판의 canon이 남긴 심사는 새 낱말로 센 문단을 적지 않았다. 그 뒤 같은 절을 고치면 새 낱말이 든 문단 때문에 새 심사를 한 번 물을 수 있다. `Approved:` 줄은 바뀌지 않는다. 심사 기록에 낱말의 판을 더하는 것은 기록의 모양을 바꾸는 일이라 하지 않는다.
- Assumption: 영어 `remove`는 어느 모양도 넣지 않는다. 이슈의 재현 문장 "The job removes drafts after 30 days"도 묻지 않는다. 이 모양을 넣으면 새 줄 15 가운데 11이 헛물음이고, 놓친 삭제가 실제로 있었다는 기록은 없다.
- Assumption: 화면 낭독의 announce와 섞이는 announc는, 이슈가 드문 말로 적었어도 넣지 않는다.

## Out of scope

뜻을 읽어 지움인지 가리는 것. 돈과 사람의 손을 낱말로 묻는 것. 정책의 `briefs.risk_words`를 낱말 하나로 찾는 것. 계획의 경로를 `plans.sources`의 폴더 안으로 좁히는 것. 채택 말고 보류나 폐기의 `CHANGE_NOT_FOUND` 힌트를 바꾸는 것. 지금 없는 변경 기록을 대신 만들어 두는 것.

Approved: journey 2026-12-27T21:46:24Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MAWQE6467T6Y7DFN8QHSFTQ7)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAWQE6467T6Y7DFN8QHSFTQ7) (code tree 1bb865bb81205d0875de792c7f049907930d3cff) (brief sha256:b794c7a560a2406ec15cc32514640e1ab7dc6fb1e00a23aa893aba5260a88d54)
