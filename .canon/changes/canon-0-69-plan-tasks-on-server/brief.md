---
kind: feature
touches: []
---

# 서버에 둔 저장소에서도 계획 문서의 작업에 증거를 적는다

Source: 이 저장소의 이슈 #444. 설계: [Moving in and out](docs/design/server.md#server-moving), [Code facts](docs/design/server.md#code-facts).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "The team's plan folders are its own documents, which a copy would only freeze, so the import names them and leaves them." ([Moving in and out](docs/design/server.md#server-moving)) | F1. 계획 문서는 옮기지 않는다. 부르는 커밋에서 읽는다 | 없음. 지금은 서버의 디스크에서 찾아 늘 없다고 답한다 |
| "`CANON_CODE_COMMIT`, a full commit id, stands for the working tree and for `HEAD` wherever canon reads product code" (`crates/canon-store/src/code_commit.rs`) | F1. 계획 문서도 제품의 파일이므로 같은 커밋에서 읽는다 | 없음. `status`와 `references`는 이미 그렇게 읽는다. 읽는 길을 하나로 합친다 |

## Intent

계획 문서(`plans.sources`)는 제품의 저장소에 남는다. 그런데 `evidence add --task`는 서버의 디스크에서만 작업을 찾아, 커밋에 문서가 있어도 `TASK_NOT_FOUND`로 거절한다. 계획 문서를 쓰는 저장소는 서버로 옮기면 작업에 증거를 묶지 못한다.

## Desired outcome

==**서버에 둔 저장소의 답이 체크아웃에서 부른 답과 같다.**==

## User flow

1. F1 구현자가 계획 문서의 작업을 끝냈다 → 서버에 둔 저장소에서 `evidence add --task <계획>#<번호>`를 부른다 → ==**부른 커밋의 계획 문서에서 작업을 찾아 증거를 적는다.**==

## Step detail

User names: `evidence add`, `--task`, `--rev`, `runs create`, `tasks done`, `plans.sources`, `leftInProduct`, `TASK_NOT_FOUND`, `TASK_UNSUPPORTED`

### F1 부른 커밋에서 찾는다

- ==**`evidence add`는 `--rev`가 말한 커밋에서 찾는다.**== 서버는 지금도 `--rev` 없는 `evidence add`를 거절한다.
- `runs create`와 `tasks done`에는 `--rev`가 없어 기본 브랜치의 끝에서 찾는다. 브랜치에만 있는 계획은 이 둘이 찾지 못한다. 옵션을 더하는 일은 쓰는 저장소가 생기면 한다.
- 그 커밋에 계획 문서나 그 번호의 작업이 없으면 지금처럼 `TASK_NOT_FOUND`다.
- `tasks done`은 문서를 찾은 뒤, 표시할 줄이 없는 형식이면 체크아웃에서처럼 `TASK_UNSUPPORTED`로 답한다. 외부 계획의 형식은 지금 `superpowers` 하나이고 표시할 줄이 없다. canon은 외부 계획을 고치지 않는다.
- 체크아웃에서 부른 답은 바뀌지 않는다.

## Acceptance

- F1: 계획 문서가 커밋에만 있는 서버 폴더에서 `evidence add --task`가 증거를 적는다. ==**지금은 `TASK_NOT_FOUND`다.**==
- F1 실패 경로: 계획 문서가 없는 커밋을 부르면 `TASK_NOT_FOUND`이고 아무것도 적히지 않는다.
- F1: `tasks done`의 종료 코드와 오류 코드가 체크아웃과 서버에서 같다.

## Questions and assumptions

- 가정: 옮길 저장소 넷 가운데 `plans.sources`를 채운 곳은 없다(12월 28일에 설정 파일을 읽었다). 그래서 급하지 않지만, 고침이 작아 이번에 넣는다.

## Out of scope

- 계획 문서를 서버로 옮기거나 서버에서 고치는 일.
- `ingest-plans`. 체크아웃에서만 부르는 명령이다.

Approved: journey 2026-12-27T21:42:47Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAWQ5Z9ZQYWKQSGDKS4EQ45F)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAWQ5Z9ZQYWKQSGDKS4EQ45F) (code tree 1bb865bb81205d0875de792c7f049907930d3cff) (brief sha256:48fbc8c35a421147e969839fb5c801e328c966e0555a06ad43151cb092838f4d)
