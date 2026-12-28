---
kind: feature
touches: []
---

# 새 판은 실행 파일 꾸러미가 npm에 보인 뒤에 나가고, 빠진 채 설치된 canon은 고치는 법을 말한다

Source: 이 저장소의 이슈 #464.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "prebuilt native packages (`packages/core-*`)" ([설계](ARCHITECTURE.md#subsystem-boundaries)) | F1. 실행기는 네 꾸러미가 있어야 돈다 | 없음 |
| "its optionalDependencies point at the platform packages, which must already resolve on npm" ([발행 작업](.github/workflows/publish.yml)) | F1. 순서만 지키던 것을 npm에 보이는지 확인하는 것으로 바꾼다 | 올린 순서와 npm에 보이는 순서가 다를 수 있었다 |
| "The launcher is published only after the registry answers for the four platform packages of its version." (이슈 #464, Expected) | F1 | 없음 |
| "The message of the launcher says what to do when the package was left out" (이슈 #464, Expected) | F2 | 없음 |

## Intent

0.69.0을 낼 때 발행 작업은 실행기 `@monotide/canon`을 맨 뒤에 올렸다. 그런데 npm은 실행기를 리눅스 x64 꾸러미보다 20초 먼저 보였다. 그 사이에 `bunx @monotide/canon`을 부른 호스트는 실행 파일 없이 설치했다. `bunx`는 그 설치를 다시 쓰므로, 꾸러미가 보인 뒤에도 계속 실패했다.

나온 글은 무엇이 빠졌는지만 말하고 어떻게 고치는지는 말하지 않았다.

## Desired outcome

==**실행기가 npm에 보이는 때에는 그 판의 네 꾸러미도 받을 수 있다.**== 그래도 꾸러미가 빠진 채 설치되었으면, 글을 읽은 사람이나 에이전트가 바로 고친다.

- 발행이 몇 초에서 몇 분 길어질 수 있다.
- canon의 명령과 기록은 바뀌지 않는다.
- 되돌리는 법: 발행 작업의 그 단계를 뺀다. 이미 나간 판에는 닿지 않는다.

## User flow

1. F1 관리자가 태그를 올린다 → 발행 작업이 네 꾸러미를 올리고 npm이 넷을 모두 보일 때까지 기다린다 → ==**그 뒤에 실행기를 올린다.**==
2. F2 꾸러미가 빠진 채 설치된 `canon`을 부른다 → 다시 설치하라는 말과, `bunx`나 `npx`의 설치이면 지울 폴더를 듣는다.

## Step detail

User names: `@monotide/canon`, `@monotide/canon-core-linux-x64`, `@monotide/canon-core-linux-arm64`, `@monotide/canon-core-darwin-arm64`, `@monotide/canon-core-win32-x64`, `bunx`, `npx`, `linux/x64`

### F1 기다린 뒤 올리기

- 꾸러미마다 npm의 설치용 목록에 그 판이 있고 파일을 받을 수 있는지 5초마다 묻는다.
- ==**10분 안에 넷이 모두 보이지 않으면 작업이 실패하고 실행기는 올라가지 않는다.**== 어느 꾸러미가 안 보였는지와, 이어서 올리는 실행(`recovery`)을 글로 말한다. 앞 판은 그대로 `latest`다.
- 아무것도 올리지 않는 예행에서는 기다리지 않는다.
- `next`로 나가는 시험판도 같다.

### F2 빠진 꾸러미의 글

```
canon: no binary found for linux/x64
  expected optional package: @monotide/canon-core-linux-x64
  it was left out when canon was installed: remove <그 설치의 폴더> and run the command again
  build from source: cargo build --release -p canon-cli
```

- 셋째 줄이 새것이다. `bunx`나 `npx`가 만든 설치이면 그 설치의 폴더를 적는다. 다른 설치이면 `install @monotide/canon again, with optional dependencies on`이라고 적는다.
- 나머지 줄과 종료 값 1은 지금과 같다. 꾸러미가 없는 플랫폼의 글도 지금과 같다.

## Acceptance

- F1: 넷이 차례로 보이기 시작하는 가짜 npm에서, 마지막 것이 보인 뒤에야 기다리기가 끝난다.
- F1 실패 경로: 하나가 끝내 보이지 않으면 종료 값이 0이 아니고 그 이름이 글에 있다. ==**목록에는 있으나 파일을 받을 수 없는 것도 보이지 않는 것으로 센다.**==
- F1: 발행 작업에서 기다리는 단계가 네 꾸러미 뒤, 실행기 앞에 없으면 발행 안전 검사가 실패한다.
- F2: `bunx`의 폴더에 꾸러미 없이 놓인 실행기가 그 폴더를 말한다. 실패 경로: 보통 설치에서는 지울 폴더를 말하지 않는다.

## Questions and assumptions

- 가정: 10분이면 넉넉하다. 0.68.0과 0.69.0에서 넷이 다 보이기까지 1분이 걸리지 않았다.
- 가정: 발행 작업이 본 것과 다른 지역의 npm이 보이는 것은 몇 초 다를 수 있다. 그 틈에 걸린 설치는 F2의 글로 고친다.

## Out of scope

- 실행기가 빠진 꾸러미를 스스로 내려받는 것.
- 잘못된 설치를 스스로 지우는 것.

Approved: journey 2026-12-28T03:30:30Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAXB4NJNQQB6QXE74D2DZCTX)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAXB4NJNQQB6QXE74D2DZCTX) (code tree bffda52a5dd7213aa48f4507796c0ee9b70ba0e7) (brief sha256:c814280da213dd45f828757ff5083dfb3b57ab87cd4a5fed8bccde6ed1b31473)
