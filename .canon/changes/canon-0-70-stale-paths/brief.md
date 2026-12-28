---
kind: feature
touches: []
waive:
  - rule: "prose.length"
    section: "brief"
    reason: "과제가 요구한 필드, 까닭, 글의 모양, 올린 뒤의 동작을 한 번에 정한다"
---

# 낡은 증거마다 낡게 만든 바뀐 경로를 말한다

Source: 이 저장소의 이슈 #130에 남은 일 가운데, 낡은 시나리오마다 바뀐 경로를 말하는 것. 같은 이슈의 남은 다른 일인 범위 자동 도출은 다루지 않는다.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "`canon status` names, per stale scenario, the changed paths that made it stale — so the reviewer can see why." (이슈 #130, Proposal 4) | F1, F2. `status`와 `gate check`가 낡은 시나리오의 바뀐 경로를 말한다 | `gate check`에도 같은 모양의 목록을 낸다. 두 명령의 답이 갈리지 않게 한다 |
| "Per-scenario scopes that nobody has to write, derived from what the code imports. It needs one reader per language, so it gets a brief of its own." (이슈 #130의 2026-12-26 댓글) | 다루지 않는다 | 없음 |
| "거절은 요구받는 시나리오마다 범위 안에서 바뀐 경로를 말한다." ([0.38 코드 범위](.canon/changes/canon-0-38-code-scopes/brief.md)) | F2. 범위가 있는 시나리오는 그 경로를 그대로 쓴다 | 범위가 없는 시나리오의 경로를 새로 말한다. 거절 문장은 바꾸지 않는다 |
| "`canon subject move`, `canon status`, `canon gate check`가 같은 답을 낸다." ([0.38 코드 범위](.canon/changes/canon-0-38-code-scopes/brief.md)) | F2. 두 명령의 목록을 같은 규칙으로 만든다 | 이동을 거절하는 문장에는 목록을 붙이지 않는다 |
| "이유는 맞은 선언과 맞은 경로를 처음 3개와 총수로 말한다." ([0.39 표면 범위](.canon/changes/canon-0-39-staleness-scope/brief.md)) | F1. 글에서는 처음 3개와 나머지 수를 적는다 | `--json`에는 전부 담는다 |
| "`status`는 같은 수와 이유를 경고 `STALENESS_UNRESOLVABLE` 하나로 말한다. `data` 모양은 그대로다." ([0.39 표면 범위](.canon/changes/canon-0-39-staleness-scope/brief.md)) | F3. 읽지 못한 기준 커밋은 지금처럼 그 경고가 말하고 목록에 넣지 않는다 | `status`의 `data`에 낡은 목록을 더한다. 앞 문장은 읽지 못한 셀에 대한 것이다 |
| "With it, `canon gate check` reports no `stale-evidence` from commits" ([staleness 끄기](.canon/changes/canon-staleness-off/brief.md)) | F1. `off`에서는 커밋에 따른 묶음이 없다 | 없음. chore 묶음은 이 설정과 무관해서 남는다 |
| "absent, malformed, stale, or fabricated evidence MUST remain a visible gate failure" ([설계](ARCHITECTURE.md#3-every-completion-has-evidence)) | F1, F2. 판정은 두고 보여 주기만 더한다 | 없음 |

## Intent

`canon status`는 코드가 움직여 낡은 증거를 목록으로 보여 주지 않는다. `canon gate check`는 낡았다고 하지만 바뀐 경로를 다 말하지 않는다.

| 낡은 까닭 | `gate check` | `status` |
|---|---|---|
| 선언한 표면이 바뀜 | 처음 3개 경로 | 없음 |
| 커밋이 많이 뒤처짐 | 커밋 수 | 없음 |
| 승인된 chore, 범위가 있는 시나리오 | 처음 3개 경로 | 다음 할 일 하나에 처음 3개 경로 |
| 승인된 chore, 범위가 없는 시나리오 | 경로 없음 | 경로 없음 |

범위를 선언하지 않은 저장소에서는 chore 하나 때문에 수십 건의 증거를 새로 요구받아도 어느 파일 때문인지 알 수 없다.

## Desired outcome

==**`canon status`와 `canon gate check`가, 코드가 움직여 낡은 시나리오마다 낡게 만든 바뀐 경로를 말한다.**==

- 판정, 위반 문장, 종료 값은 그대로다.
- 경로를 구하지 못하면 모른다고 적는다.
- 올린 뒤 첫 `status`부터, 낡은 증거가 이미 있는 저장소에는 목록이 보인다. `status`에 낡음이 한 줄도 없던 저장소도 같다. 설정, 승인, 기록은 바뀌지 않는다.
- 기존 시나리오는 둘만 고친다. `gate.code-scopes.02`와 `gate.code-scopes.08`의 「바뀐 경로를 말하지 않는다」를 거절 문장에 한정한다. 새 목록이 범위 없는 시나리오의 경로를 말하기 때문이다.

## User flow

1. F1 에이전트가 코드를 고쳐 커밋하고 `canon status`를 읽는다 → 낡은 시나리오가 subject 아래에 바뀐 경로와 함께 보인다 → 그 시나리오의 증거를 다시 적는다.
2. F2 리뷰어가 승인된 chore 뒤에 `canon gate check`를 읽는다 → ==**새 증거를 요구받는 시나리오가 어느 파일 때문인지 보인다.**== → 관련 없는 파일이면 정책에 코드 범위를 적고 사람의 승인을 받는다.
3. F3 에이전트가 경로를 구할 수 없는 증거를 만난다 → 경로를 모른다고 적혀 있다 → 증거를 다시 적는다.

## Step detail

User names: `canon status`, `canon gate check`, `canon subjects move`, `--json`, `--pull-request`, `--change`, `stale evidence`, `changed paths unknown`, `data.subjects[].staleEvidence`, `data.staleEvidence`, `cause`, `declared_surface`, `commits_behind`, `chore`, `scenarios`, `project`, `scenario`, `commit`, `change`, `scope`, `commitsBehind`, `maxCommitsBehind`, `paths`, `warnOnly`, `staleness.mode`, `max_commits_behind`, `code.exclude`, `STALENESS_UNRESOLVABLE`, `gate.code-scopes.02`, `gate.code-scopes.08`

### F1 목록

- 두 명령에 `stale evidence` 목록이 생긴다. 낡은 시나리오가 없으면 글에도 `--json`에도 나오지 않는다.
- `status`는 subject마다 `data.subjects[].staleEvidence`에, `gate check`는 `data.staleEvidence`에 담는다.
- `gate check --pull-request`와 `--change`는 그 검사가 판정하는 것만 낸다. subject가 없는 시나리오는 `gate check`에만 나온다.
- 까닭, 기준 커밋, chore, 범위, 경로가 같은 시나리오는 한 묶음이다. 까닭이 둘인 시나리오는 두 묶음에 든다.

| 필드 | 뜻 |
|---|---|
| `cause` | `declared_surface`, `commits_behind`, `chore` |
| `scenarios` | `project`와 `scenario`의 목록 |
| `commit` | 증거가 적힌 커밋 40자리. 증거에 없으면 뺀다 |
| `paths` | 바뀐 경로 전부, 정렬. 구하지 못하면 뺀다 |
| `change` | `chore`일 때 그 변경 |
| `scope` | `chore`에서 코드 범위가 선 시나리오의 범위 키 |
| `commitsBehind`, `maxCommitsBehind` | `commits_behind`일 때의 두 수 |
| `warnOnly` | `staleness.mode: warn`이라 막지 않는 묶음이면 참 |

| `cause` | 드는 시나리오 | `paths` |
|---|---|---|
| `declared_surface` | 지금의 표면 규칙이 낡았다고 하는 것 | 선언에 맞은 바뀐 경로 |
| `commits_behind` | `max_commits_behind`를 넘긴 것 | 증거의 커밋 뒤에 커밋된 코드 경로. 낡게 만든 것은 커밋 수이고, 경로는 무엇이 바뀌었는지 보여 준다 |
| `chore` | 승인된 chore가 새 증거를 요구하는 것 | 범위가 있으면 범위 안에서, 없으면 증거의 코드와 지금 작업 트리 사이에서 바뀐 코드 경로 전부 |

- 코드 경로에서는 `code.exclude`와 canon의 기록을 뺀다.
- 글은 시나리오를 모두 적고, 경로는 처음 3개와 나머지 수를 적는다.

```
stale evidence: code moved under 3 scenario(s)
  <시나리오>, <시나리오> — chore <변경>, since 1a2b3c4d: <경로>, <경로>, <경로>, … 4 more
  <시나리오> — 312 commits behind (max 300), since 9f8e7d6c: <경로>
```

- 표면 때문이면 까닭 자리에 `declared surface`를 적는다.
- `staleness.mode: warn`이면 표면과 커밋 수 묶음에 `(staleness.mode: warn)`이 붙는다. `off`이면 두 묶음은 없다.

### F2 chore 묶음

- 각 명령은 지금 chore 요구를 말하는 subject의 묶음을 낸다. `status`는 building, verifying, 게이트가 빨간 shipped이고, `gate check`는 verifying과 shipped다.
- ==**코드 범위가 면제한 시나리오는 넣지 않는다.**==
- 위반, 거절 문장, 다음 할 일, shipped의 빨간 표시는 지금 그대로다.

### F3 모르는 경로

- 경로 자리에 `changed paths unknown`을 적고 `paths`를 뺀다.
- chore에서 생기는 경우는 넷이다. 증거에 커밋이나 코드 트리가 없다. 커밋이 사라졌다. 커밋하지 않은 코드에 증거를 적었다. 증거 뒤에 `code.exclude`가 바뀌었다.
- 표면과 커밋 수 규칙에서 기준 커밋을 읽지 못한 증거는 지금처럼 낡다고 하지 않는다. `STALENESS_UNRESOLVABLE`이 말한다.

## Acceptance

- F1: `src`를 선언한 증거를 적고 그 아래 파일 하나를 고쳐 커밋하면, 두 명령의 목록에 그 시나리오와 그 파일 경로가 있다.
- F1: `max_commits_behind: 1`에서 코드 커밋 둘 뒤에는 두 수와 코드 경로가 나온다. 같은 커밋에 든 canon 기록의 경로는 없다.
- F1 실패 경로: `src` 밖만 고친 시나리오와 지금 코드에 증거를 적은 시나리오는 목록에 없다. 낡은 것이 없는 저장소에서 두 명령의 답은 지금과 같다.
- F2: 범위 없는 저장소에서 chore 승인 뒤 파일 하나를 고쳐 둔 subject는, 요구받는 시나리오가 모두 그 경로와 함께 나온다. 지금은 경로가 없다.
- F2 실패 경로: 범위가 면제한 시나리오와 승인되지 않은 chore는 나오지 않는다.
- F3: 커밋하지 않은 코드에 적은 증거는 ==**`changed paths unknown`이고, 짐작한 경로를 적지 않는다.**==
- 올리기 전과 후의 위반 목록과 종료 값이 같다.

## Questions and assumptions

- 가정: 위반 문장은 늘리지 않고 목록을 따로 둔다. 위반 문장을 읽는 파이프라인이 그대로 돈다.
- 가정: 커밋 수 때문에 낡은 것에도 경로를 붙인다. 리뷰어가 왜 다시 적는지 보는 것이 이슈의 목적이다.
- 가정: 글에 시나리오를 모두 적는다. 수십 건이면 줄이 길어진다. 줄이려면 처음 3개와 수만 적는다.
- 가정: 커밋하지 않은 코드에 적은 증거는 그 커밋과 비교해 짐작하지 않는다.

## Out of scope

- 코드의 import에서 시나리오별 범위를 자동으로 끌어내는 일. #130에 남는 나머지이고, #17에서 옮겨 온 질문이다. 따로 브리프를 쓴다.
- 낡음과 chore 요구의 판정 규칙.
- 단계 글이 바뀌었거나, 묶인 파일의 내용이 없어졌거나, 시험 대상이 사라져 낡은 경우. 지금 문장이 원인을 말한다.
- 대시보드와 서버의 웹 화면.

Approved: journey 2026-12-28T02:11:03Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAX6H98CD34HZBQ07PTQ7KMD)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAX6H98CD34HZBQ07PTQ7KMD) (code tree 46bd22e5d59fbf21ca15a3b89159740c656316ba) (brief sha256:88dffd74758599c52b547f5fe618e24a9aaa4e2af975d499f4d6f286033356fc)
