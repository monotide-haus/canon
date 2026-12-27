---
kind: feature
touches: []
---

# 서버로 옮긴 저장소는 자기 어휘를 그대로 쓴다

Source: 이 저장소의 이슈 #443. 설계: [Moving in and out](docs/design/server.md#server-moving).

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "`canon-server import` takes the settings and records of one commit and the commits those records name" ([설계](docs/design/server.md#server-moving)) | F1. `canon.project.yaml`과 그것이 가리키는 플러그인 폴더도 설정으로 가져온다 | 빠진 것을 더한다. 지금은 말없이 남겨서 서버가 어휘를 검사하지 않는다 |
| "The server fetches the code, takes `canon.yaml`, `.canon/`, the spec and workflow folders and the scale file the settings name, and the evidence schemas" (`docs/remote/connect.md`, 1) | F1. 이 목록에 두 가지를 더하고, 답의 `files`가 센다 | 더한다 |
| "`--out` names a new or empty folder. It gets everything the import takes." (`docs/remote/connect.md`, Move a repository out) | F1. `export`가 돌려준다 | 맞춘다 |
| "In a pull request, delete `.canon/` from the product repository and replace its `canon.yaml`" (`docs/remote/connect.md`, 2) | F1. 같은 pull request에서 `canon.project.yaml`도 지운다 | 더한다. 남겨 두면 아무도 읽지 않는 사본이 된다 |
| "`texts.put` saves a brief, a feature file, a workflow definition or a settings file (`canon.yaml`, the policy, the scale) whole" ([설계](docs/design/server.md#server-texts)) | F2. 설정 파일에 `canon.project.yaml`을 더한다 | 더한다. 이미 옮긴 저장소를 기록 저장소에 손대지 않고 고치는 길이 없다 |

## Intent

어휘를 따로 둔 저장소를 서버로 옮기면 검사가 조용히 꺼진다. 저장소에서는 거절되던 `domain`의 subject가 서버에서는 만들어진다. `import`가 `canon.project.yaml`을 남기고 그 말도 하지 않기 때문이다.

## Desired outcome

==**옮기기 전에 거절되던 것은 옮긴 뒤에도 거절된다.**==

- 옮길 때 사람이 파일을 따로 챙기지 않는다.
- 이미 옮긴 저장소는 `texts put` 한 번으로 고친다.
- 서버가 읽지 않는 채 제품에 남는 폴더는 `import`의 답에 이름이 나온다.

## User flow

1. F1 운영자가 `canon.project.yaml`이 있는 저장소를 `import`한다 → 답의 `files`에 그 파일이 든다 → ==**서버가 어휘 밖의 값을 거절하고, `export`가 파일을 돌려준다.**==
2. F2 이 파일 없이 옮긴 저장소의 담당자가 체크아웃에서 `texts put canon.project.yaml`을 한다 → 저장된다 → 그다음 호출부터 어휘가 적용된다.

## Step detail

User names: `import`, `export`, `files`, `leftInProduct`, `texts put`, `texts get`, `texts list`, `canon.project.yaml`, `vocabDir`, `plans.sources`, `learn.root`, `learn.demotion.strategies_root`, `TEXT_INVALID`

### F1 옮기고 돌려받는다

- ==**`import`는 `canon.project.yaml`을 `canon.yaml`과 같은 설정으로 본다.**== 옛 remote 모드에서 옮길 때도 제품 커밋에서 가져온다.
- `vocabDir`이 `.canon/` 밖이면 그 폴더도 가져온다.
- `vocabDir`이 저장소 밖이나 저장소 전체를 가리키면 `import`가 거절하고 아무것도 남기지 않는다.
- 요청에 실은 파일은 이 두 자리에 놓을 수 없다. `canon.yaml`과 같다.
- 파일이 YAML이 아니면 그대로 가져온다. 저장소에서와 같은 진단이 서버에서 나온다.
- 다른 가지의 `canon.project.yaml`은 `canon.yaml`처럼 견주지 않는다. 기본 가지의 것이 남는다.
- `canon.yaml`이 적은 `plans.sources`, `learn.root`, `learn.demotion.strategies_root`가 `.canon/` 밖이고 그 커밋에 파일이 있으면, 가져오지 않고 답의 `leftInProduct`에 설정 이름, 경로, 파일 수를 적는다. 팀의 문서이거나 다시 만들 수 있는 것이라 사본을 만들지 않는다.

### F2 이미 옮긴 저장소를 고친다

- `canon.project.yaml`은 설정 글이다. `texts list`, `texts get`, `texts put`이 다룬다.
- 고치기 전에 없던 문제가 생기는 저장은 `TEXT_INVALID`로 거절하고 되돌린다. YAML이 아닌 글, 없는 플러그인을 켜는 profile, 저장소 밖을 가리키는 `vocabDir`이 그렇다.
- 내용은 옮긴 커밋에서 꺼낸다. 제품에서 파일을 지운 뒤에도 git에 남아 있다.
- `vocabDir`이 `.canon/` 밖인 저장소는 `texts put`으로 다 고치지 못한다. 플러그인 파일은 글이 아니기 때문이다. 쓰기 전이면 서버 사본을 치우고 다시 `import`한다.

## Acceptance

- F1: 어휘가 있는 저장소를 `import`하면 `files`가 `canon.project.yaml`을 세고, 서버에서 `subjects create`가 어휘 밖의 `domain`을 거절한다. ==**지금은 받아들인다.**==
- F1: `export`한 폴더의 `canon.project.yaml`은 제품 커밋의 것과 바이트가 같다.
- F1: `.canon/` 밖의 `vocabDir`에 있는 플러그인도 서버에서 읽힌다. `plans.sources`가 가리키는 폴더는 `leftInProduct`에 나온다.
- F1 실패 경로: `vocabDir`이 `../`로 시작하면 `import`가 거절하고 서버에 저장소가 생기지 않는다.
- F2: 파일 없이 옮긴 저장소에 `texts put canon.project.yaml --expected none`을 하면 그다음 `subjects create`가 어휘 밖의 값을 거절한다.
- F2 실패 경로: 없는 플러그인을 켜는 글은 `TEXT_INVALID`이고 파일은 전과 같다.

## Questions and assumptions

- Assumption: `canon.project.yaml`은 저장소 루트에만 있다. canon이 거기서만 읽는다.
- Assumption: 서버의 `tasks done`과 `evidence add --task`가 `plans.sources`의 문서를 못 찾는 것은 다른 결함이다. 이 변경은 고치지 않는다.

## Out of scope

`plans.sources`의 문서를 서버에서 읽는 것. 옮긴 저장소를 서버가 스스로 고치는 것.

Approved: journey 2026-12-27T03:55:26Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MATSVMGJHFQ7GW7F43J2PWBA)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MATSVMGJHFQ7GW7F43J2PWBA) (code tree f5a97ae4de8ec695362998d756a5963ec56f1a42) (brief sha256:3714a098ce60f9f8093bbd4be529294b84b65e466c6acf0207105ffc60043699)
