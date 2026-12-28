---
kind: feature
touches: []
---

# 기록이 서버로 옮겨 간 저장소에서는 체크아웃에 남은 옛 기록 때문에 명령이 멈추지 않는다

Source: 이 저장소의 이슈 #463.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "A repository on a server keeps only a `remote:` pointer in `canon.yaml`." ([설계](ARCHITECTURE.md#storage-and-lifecycle)) | F1. 가리키는 글만 있으면 체크아웃의 `.canon`은 기록이 아니다 | 없음 |
| "If that folder is still in the checkout, it is an old copy: do not read or edit it." ([서버의 기록을 쓰는 안내](canon/skills/reference/canon-storage.md)) | F1. canon도 그 폴더를 먼저 살피지 않는다 | 사람과 에이전트에게 한 말을 canon 자신이 지키지 않았다 |
| "Then run `canon init` and `canon skills-install` in the checkout and commit what they change." ([옮기는 안내](docs/remote/connect.md)) | F1. 옛 폴더가 남은 체크아웃에서도 그 순서가 그대로 된다 | 없음 |
| "In a repository whose canon.yaml is a pointer to a server, no command looks at the local records before it runs." (이슈 #463, Expected) | F1, F2 | 없음 |

## Intent

저장소의 기록을 canon 서버로 옮기면 `canon.yaml`은 서버를 가리키는 글만 남고 `.canon/`은 git에서 지워진다. 그런데 git이 무시하던 파일은 체크아웃에 남는다. 옛 기록과 `progress.db`가 그것이다.

canon은 명령을 돌리기 전에 그 파일을 살피고, 옛 형식이면 `MIGRATION_REQUIRED`로 멈춘다. 그래서 옮긴 바로 뒤의 `canon init`과 `canon skills-check`가 멈춘다. 안내하는 `canon migrate`는 이제 아무도 읽지 않는 사본을 고치는 명령이다. 실제로 옮긴 저장소에서 있었다.

## Desired outcome

==**기록이 서버에 있는 저장소에서는 체크아웃에 무엇이 남아 있든 명령이 그것 때문에 멈추지 않는다.**==

- 기록이 체크아웃에 있는 저장소의 답은 지금과 같다.
- 남은 파일은 지우지도 고치지도 않는다.
- 되돌리는 법: 이전 판을 쓰면 된다. 기록의 모양은 바뀌지 않는다.

## User flow

1. F1 서버로 옮긴 저장소의 옛 체크아웃에서 에이전트가 `canon init`이나 `canon skills-check`를 부른다 → ==**남은 옛 기록이 있어도 명령이 제 일을 한다.**==
2. F2 기록이 체크아웃에 있는 저장소에서 옛 형식의 기록을 두고 명령을 부른다 → 지금처럼 `MIGRATION_REQUIRED`와 `canon migrate`를 듣는다.

## Step detail

User names: `canon init`, `canon skills-check`, `canon migrate`, `canon.yaml`, `remote:`, `.canon/ledger`, `.canon/progress.db`, `.canon/format`, `MIGRATION_REQUIRED`, `--server`, `CANON_SERVER`

### F1 서버를 가리키는 체크아웃

- `canon.yaml`에 서버를 가리키는 `remote:`가 있으면, 명령을 돌리기 전에 기록의 형식을 살피는 일을 하지 않는다. `.canon/format`, `.canon/ledger`, `.canon/progress.db`, 끝나지 않은 이전 기록이 모두 든다.
- 서버에서 도는 명령은 지금도 이것을 보지 않는다. 달라지는 것은 체크아웃에서 도는 명령이다.

### F2 기록이 있는 체크아웃

- `canon.yaml`이 서버를 가리키지 않으면 지금과 같다. ==**`--server`나 `CANON_SERVER`만으로는 가리키는 것이 아니다.**== 그 폴더의 기록이 살아 있을 수 있기 때문이다.

## Acceptance

- F1: 서버를 가리키는 체크아웃에 0.62의 기록 파일, 0.58 이전의 기록 파일, 옛 행이 든 `progress.db`를 각각 둔다. `canon init`과 `canon skills-check`가 종료 값 0이고 ==**남은 파일은 바이트가 같다.**==
- F2 실패 경로: 같은 파일을 둔 체크아웃의 `canon.yaml`에 `remote:`가 없으면 `canon init`은 `MIGRATION_REQUIRED`다. `CANON_SERVER`만 둔 때도 같다.

## Questions and assumptions

- 가정: 남은 폴더가 있다고 따로 알리지 않는다. 읽지 않는 파일이라 할 일이 없고, 안내 문서에 이미 적혀 있다.

## Out of scope

- 남은 파일을 지우거나 옮기는 명령.
- 0.63 이전 원격 모드의 사본. 서버가 받지 못한 기록이 있을 수 있어 지금처럼 거절한다.

Approved: journey 2026-12-28T03:25:41Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAXAQ81E06BHYHK6V4R87SKJ)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAXAQ81E06BHYHK6V4R87SKJ) (code tree bffda52a5dd7213aa48f4507796c0ee9b70ba0e7) (brief sha256:d7b6a7630cc0731fe505e21356dee38f6219345206011b8effd0845ab2440f9d)
