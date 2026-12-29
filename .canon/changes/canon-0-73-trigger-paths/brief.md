---
kind: feature
touches: []
---

# 트리거는 걸린 파일을 가진 변경에게만 워크플로를 묻는다

Source: 이 저장소의 이슈 #484.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "asks each requirement a trigger raises once of the pull request, not once of each change" ([트리거와 PR](canon/skills/reference/canon-workflows.md#triggers-and-pull-requests)) | F1. 한 번만 묻고, 누구에게 물을지를 정한다 | 없음 |
| "After an answer, another change is still asked for what it started" ([트리거와 PR](canon/skills/reference/canon-workflows.md#triggers-and-pull-requests)) | F1. 그대로. 자기 `touches`가 트리거에 걸리는 변경도 그대로 묻는다 | 없음 |
| "On a canon server the records are not in the pull request's files" ([트리거와 PR](canon/skills/reference/canon-workflows.md#triggers-and-pull-requests)) | F2. 서버에서도 파일을 가진 변경에게만 묻는다 | 지금은 이은 변경이 모두 따로 답한다. 이제 파일을 가진 변경만 따로 답한다 |
| "a pull request that raises a trigger and has no open change linked fails" ([GitHub App](docs/design/040-server.md#github-app)) | F2. 그대로. 검사에 누구에게 물었는지를 더한다 | 지금은 누구에게 물었는지 말하지 않는다 |

## Intent

여러 변경을 모은 PR이 트리거에 걸리면, 이은 변경 모두에게 워크플로를 묻는다. 걸린 파일을 하나도 고치지 않은 변경의 주인도 "내 일이 아니다"를 기록하고 독립 확인까지 받아야 한다.

## Desired outcome

==**브리프의 `touches`에 파일을 적으면, 트리거는 걸린 파일을 가진 변경에게만 묻는다.**==

- 어느 변경도 적지 않은 파일이 하나라도 있으면 지금처럼 모두에게 묻는다.
- `touches`에 경로를 적지 않는 저장소는 답이 지금과 같다.

## User flow

1. F1 에이전트나 CI가 `--pull-request`와 `--diff`로 관문을 부른다 → 걸린 파일이 모두 어느 변경의 `touches`에 있으면 ==**그 변경들에게만 단계를 묻고, 뺀 변경의 이름을 답에 적는다**== → 남은 단계를 기록하고 다시 부른다.
2. F2 PR을 연 사람이 GitHub에서 검사 `canon`을 본다 → 검사가 누구에게 묻고 누구를 뺐는지 말한다 → 파일의 주인이 틀렸으면 브리프의 `touches`를 고친다.

## Step detail

User names: `canon gate check`, `--pull-request`, `--diff`, `--change`, `touches`, `triggerClaims`, `canon.yaml`

### F1 관문

트리거에 걸린 파일마다, 이은 열린 변경의 `touches` 경로가 그 파일에 맞는지 본다. 경로는 저장소 뿌리에서부터 맞춘다. 뿌리의 폴더는 `apps/`로 적는다.

- 걸린 파일을 하나라도 가진 변경에게 묻는다.
- ==**`touches`는 그 변경이 트리거의 워크플로를 아직 해야 하거나, 적은 걸린 파일 하나하나가 범위에서 처음 바뀐 뒤에 답했을 때만 남을 뺀다.**== 하나라도 답보다 늦게 처음 바뀌었으면 빼지 않는다. 파일이 처음 바뀐 때는 범위의 커밋 가운데 그 파일을 고친 가장 이른 작성 시각이다.
- 답의 때는 필수 워크플로마다 단계를 채운 마지막 기록을 잡아 그 가운데 가장 이른 것이다. 면제도 있으면 둘 중 늦은 것을 센다. 커밋과 같은 초의 답은 그 파일 뒤의 답이다.
- 모든 파일이 남을 뺄 수 있는 변경의 `touches`에 있으면, 하나도 가지지 않은 변경은 묻지 않는다. 경로를 적지 않은 변경도 같다.
- 그런 변경이 적지 않은 파일이 하나라도 있으면 지금처럼 모두에게 묻는다.
- 때를 읽지 못하면(얕은 clone, git 실패, 범위의 커밋이 고치지 않은 파일) 세지 않는다. 그때는 답이 오래됐다고 하지 않고 때를 읽지 못했다고 말한다.
- 폐기하거나 미룬 변경과, 주제가 모두 출시된 변경의 `touches`는 남을 빼지 않는다.
- 묻지 않는 변경의 답과 면제는 이 트리거를 채우지 않는다.
- 이미 시작한 워크플로와, 자기 `touches`가 트리거에 걸리는 변경의 워크플로는 계속 묻는다.
- 브리프가 읽히지 않는 변경은 묻는다. 그 변경은 어느 파일도 가지지 않는다.
- 승인 뒤에 `touches`에서 지운 경로는 여전히 그 변경의 것이다.
- 답의 `triggerClaims`와 글 출력이 트리거마다 물은 변경과 뺀 변경, 답이 파일보다 오래된 변경, 때를 읽지 못한 변경을 적는다. 위반이 아니다.
- 채우지 못한 트리거의 말은 `touches`에 파일을 적으면 된다고 알린다.

### F2 GitHub의 검사

- 검사 요약이 트리거마다 물은 변경과 뺀 변경, 답이 파일보다 오래된 변경, 때를 읽지 못한 변경의 이름을 적는다. 이름이 쉰을 넘으면 남은 수를 적는다. 파일 이름과 기록의 글은 적지 않는다.
- 뺀 변경도 오래되거나 때를 읽지 못한 답도 없으면 검사는 전과 글자까지 같다.

## Acceptance

- F1: 변경 둘을 이은 PR에서 걸린 파일이 모두 한쪽의 `touches`에 있으면 ==**그쪽에만 단계를 묻고, 답이 다른 쪽을 뺐다고 말한다.**== 그쪽이 단계를 끝내면 통과한다.
- F1 실패 경로: 어느 쪽도 적지 않은 파일이 섞이면 둘 다 단계를 못 마쳤다고 실패한다. 뺀 변경이 적은 면제로는 통과하지 않는다. 읽히지 않는 브리프의 변경은 빠지지 않는다. 폐기한 변경이 적은 `touches`로는 아무도 빠지지 않는다.
- F1 실패 경로: 예전에 끝냈거나 면제한 변경을 새 변경과 함께 잇고 범위가 그 파일을 고친다. 그러면 새 변경이 단계를 안 했다고 실패한다. `--pull-request`에서도 `--diff`만 줄 때도 같고, 답은 누구의 답이 파일보다 오래됐는지 말한다. 얕은 clone과 주제가 모두 출시된 변경도 남을 빼지 않는다.
- F1 실패 경로: 끝낸 변경의 `touches`에 답보다 늦게 처음 바뀐 파일이 하나라도 있으면 아무도 빠지지 않는다. 필수 워크플로 가운데 하나만 파일 뒤에 마쳐도 같다.
- F1 실패 경로: 얕은 clone에서는 말이 때를 읽지 못했다고 한다.
- F1: 파일이 처음 바뀐 뒤에 한 답은, 그 뒤에 base를 브랜치에 합쳐도 남을 뺀다.
- F2: 서버가 올린 검사의 요약에 물은 변경과 뺀 변경이 있다.
- F2 실패 경로: 파일을 가진 변경이 단계를 안 했으면, 뺀 변경이 있어도 검사는 실패다. 트리거에 걸린 파일이 답한 뒤에야 처음 바뀌어 PR에 더해지면 검사는 다시 모두에게 묻는다.

## Questions and assumptions

- 가정: `**`처럼 넓은 경로는 그 변경이 다 가졌다는 말이다. 그 변경에게 묻고, 경로를 적지 않은 변경은 빠진다. 빠진 이름은 답에 남는다.
- 가정: 승인 뒤에 더한 경로도 센다. 더한 변경에게 묻게 되기 때문이다.
- 가정: 파일이 처음 바뀐 뒤의 답은 그 뒤의 커밋까지 선다. 커밋마다 다시 묻지 않는다.
- 가정: 커밋의 작성 시각과 기록의 시각은 쓴 사람의 기계가 적는 값이고, 관문은 그대로 믿는다. 두 시계가 어긋나면 모두에게 더 물을 수도, 덜 물을 수도 있다.
- 가정: PR의 파일에 든 브리프나 기록이 트리거에 걸리면 그것도 파일이다. `touches`에 적지 않으면 아무도 가지지 않아 모두에게 묻는다.

## Out of scope

- `git` 기록으로 누가 파일을 고쳤는지 짐작하는 일.
- 트리거와 `canon.yaml`의 형식, 면제 규칙.
- 새 기록이나 새 frontmatter 키.

Approved: journey 2026-12-29T07:09:10Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MB09XE2DH1DJCPWFVRS6A3VF)" (delegated to orchestrator secretariat under policy sha256:deb3548354b1e366fd199674793adec3bd9305cd469e0430e4a0f80323a06f23 after review 01MB09XE2DH1DJCPWFVRS6A3VF) (code tree 1b096fd202c17571e05e20d8a0bec8cf0f4cae53) (brief sha256:9eff9b55c142b34bf670818eb90f0c6242e75f82951a4577a7171c2737427514)
