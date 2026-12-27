---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the table sets today's rule beside the brief row by row, four bodies of prior art are asked for, and each flow needs its failure path"
  - rule: prose.length
    section: detail
    reason: "who is let in, what is refused and what a machine may do each have their sentence, since a wrong case here lets in somebody nobody listed"
---

# 기계가 저장한 비밀 없이 플랫폼의 신원으로 canon 서버에 들어온다

Source: 0.68.0의 요청. 잠깐 떴다 사라지는 샌드박스가 저장한 토큰 없이 canon 서버의 일을 읽고 쓰게 한다.

## Materials

| 설계의 문장(자리) | 이 브리프 | 다른 점과 까닭 |
|---|---|---|
| "a token per host, stored hashed, made for named repositories, read-only or not; a write needs actor and role, a read neither" ([Identity](docs/design/server.md#identity)) | F1, F2. 설정에 적은 플랫폼의 신원 토큰도 받는다 | 넓힌다. 잠깐 사는 기계에는 토큰을 만들어 넣고 지킬 자리가 없다. 에이전트 토큰은 그대로다 |
| "everything but a direct approval, within the token's repositories; it relays a person's answer" ([Identity](docs/design/server.md#identity)) | F2. 기계의 권한은 이 문장에서 `purge --kind run`을 뺀 것이다 | 좁힌다. `progress.db`에서 지운 run 기록은 되돌릴 수 없다. 새로 열리는 일은 없다 |
| "the identity itself is checked on each request" ([What this replaces](docs/design/server.md#what-this-replaces)) | F2. 플랫폼의 토큰을 요청마다 그대로 보내고 서버가 검사한다 | 같다. 다른 토큰으로 바꿔 주지 않으므로 서버에 상태가 없고, 토큰은 제 `exp`에 끝난다 |
| "read, add evidence and ask for the gate, for its own repository" (CI, [Identity](docs/design/server.md#identity)) | 그대로 둔다 | 같다. `repository` 클레임을 내는 CI는 지금의 `githubActions`와 `githubActionsIssuer`로 들어온다. 검증 코드는 하나를 같이 쓴다 |
| "`url` … it is the audience of a CI job's identity token" ([설정](docs/remote/settings.md)) | F2. 기계 토큰의 audience도 `url`이다 | 같다 |
| "canon reads a token from nowhere else" (클라이언트의 `credentials.json`, `crates/canon-cli/src/remote/credentials.rs`) | F3. `CANON_TOKEN_FILE`이 가리키는 파일도 읽는다. 적혀 있으면 그 파일만 쓴다 | 바꾼다. 플랫폼은 토큰 파일을 만료 전에 새로 쓰므로 `login`으로 옮겨 적은 값은 한 시간 뒤 쓸 수 없다 |
| `automountServiceAccountToken: false` (차트의 Deployment) | F1, F4. 그대로 두고, 설정이 이름을 댈 때만 서버의 토큰과 `ca.crt`를 지정한 경로에 붙인다 | 더한다. 열쇠 주소가 토큰 없이는 401로 답하는 플랫폼이 있다 |

앞선 방식에서 가져온 것:

- Kubernetes TokenRequest와 projected volume: audience를 정해 받은 짧은 토큰을 kubelet이 파일로 주고 만료 전에 새로 쓴다. 가져온 것은 파일을 요청마다 다시 읽는 것과 서버의 `url`을 audience로 적게 하는 것이다.
- Vault의 Kubernetes·JWT 인증: 발급자와 열쇠 주소를 설정에 두고 `bound_audiences`, `bound_claims`로 누구를 받는지 좁힌다. 가져온 것은 발급자마다 둔 허용 목록과, 목록에 없으면 거절하는 것이다.
- 클라우드의 workload identity federation: 외부 발급자의 토큰에서 issuer, audience, 클레임을 맞춰 보고 저장한 키 없이 권한을 준다. 가져온 것은 그 세 가지를 모두 맞춰 보는 구조이며, 받은 토큰을 다른 토큰으로 바꿔 주는 단계는 가져오지 않는다.
- PyPI trusted publishers: 저장한 API 토큰 대신 CI의 신원을 등록해 두고 그 발행자가 낸 짧은 토큰만 받는다. 가져온 것은 운영자가 미리 적은 신원만 받는 것과, 기록에 어느 신원이었는지 남기는 것이다.

지우는 것: 없다. 저장한 토큰, `credentials.json`, 기록, 지금의 설정을 지우거나 끝내지 않는다.

## Intent

canon 서버에 들어오려면 지금은 사람이 `canon-server tokens create`로 만든 토큰이 있어야 한다. 그 토큰은 만료가 없어서, 잠깐 떴다 사라지는 샌드박스에 넣으려면 비밀을 저장하고 나눠 줘야 한다. 플랫폼은 이미 파드마다 짧은 신원 토큰을 만들어 준다. 서버가 그 토큰을 검사해 받으면 저장할 비밀이 없어진다.

## Desired outcome

==**운영자가 설정에 발급자와 네임스페이스를 적어 두면, 그 네임스페이스의 파드는 저장한 비밀 없이 적힌 저장소의 일을 맡고 저장하고 넘긴다. 기록에는 어느 파드가 썼는지 남는다.**==

- 새로 생기는 권한: 적힌 네임스페이스에 파드를 만들거나, 그 파드에 들어가 명령을 치거나, 파드에 묶인 토큰을 청할 수 있는 이는 적힌 저장소에서 에이전트 토큰이 하는 일에서 `purge --kind run`을 뺀 것을 한다.
- 생기지 않는 권한: 사람의 직접 승인, 다른 저장소, 적지 않은 네임스페이스, `canon-server` 명령(토큰 만들기와 철회, import, backup).
- 설정에 적지 않은 서버는 지금과 똑같이 동작한다.

## User flow

1. F1 운영자가 믿는 발급자 목록 `workloadIssuers`를 설정에 적고 서버를 띄운다 → 잘못 적은 키가 있으면 서버가 뜨지 않고 그 키의 이름을 댄다.
2. F2 파드의 에이전트가 ==**토큰 파일만 가지고 일을 읽고, 맡고, 저장하고, 넘긴다**== → 기록에 `pod:<namespace>/<pod>`가 남는다. 검사에 걸리면 아무것도 읽거나 쓰지 않고 까닭을 듣는다.
3. F3 파드의 canon이 `CANON_TOKEN_FILE`의 파일을 요청마다 읽어 보낸다 → 파일이 없거나 비면 실패하며, 저장해 둔 토큰을 대신 쓰지 않는다.
4. F4 서버가 토큰을 검사하려고 발급자의 열쇠를 읽는다 → 읽지 못하면 `UPSTREAM_UNAVAILABLE`로 답하고 통과시키지 않는다.

## Step detail

User names: `workloadIssuers`, `issuer`, `jwksUrl`, `tokenFile`, `caFile`, `allow`, `namespace`, `repositories`, `CANON_TOKEN_FILE`, `credentials.json`, `url`, `signOn.issuer`, `githubActionsIssuer`, `AUTHENTICATION_REQUIRED`, `OWNER_DENIED`, `ACTOR_DENIED`, `UPSTREAM_UNAVAILABLE`, `REMOTE_CREDENTIALS_INVALID`, `EXPIRED`, `INVALID`, `pod:<namespace>/<pod>`, `/etc/canon/platform/`, `/etc/canon/platform/token`, `/etc/canon/platform/ca.crt`, `settings.workloadIssuers`, `ca.crt`, `token`, `kubernetes.io.namespace`, `kubernetes.io.pod.name`, `<owner>/<name>`, `acme/widget`, `sandboxes`, `https://kubernetes.default.svc.cluster.local`, `https://kubernetes.default.svc/openid/v1/jwks`, `pod:`, `--relayed-via`, `--approver`, `--signature-file`, `approval`, `purge`, `artifacts prune`, `ledger compact`, `canon login`, `progress.db`, `purge --kind run`, `purge --kind trajectory`

### F1 설정

```yaml
workloadIssuers:
  - issuer: https://kubernetes.default.svc.cluster.local
    jwksUrl: https://kubernetes.default.svc/openid/v1/jwks
    tokenFile: /etc/canon/platform/token
    caFile: /etc/canon/platform/ca.crt
    allow:
      - {namespace: sandboxes, repositories: [acme/widget]}
```

- `issuer`, `jwksUrl`, `allow`는 꼭 적는다. 열쇠 주소는 적은 것만 읽는다. 발급자의 discovery 문서가 가리키는 주소는 노드의 IP일 수 있어 따르지 않는다.
- `tokenFile`은 열쇠를 읽을 때 보내는 서버의 토큰, `caFile`은 그 주소의 인증서를 확인하는 CA다. 둘 다 골라 적는다. `jwksUrl`은 https여야 한다. loopback만 http를 받는다. 길에서 열쇠를 바꿔치기하면 아무 파드로나 서명할 수 있기 때문이다.
- ==**와일드카드는 없다.**== `repositories`는 `<owner>/<name>`만 적고, owner는 서버가 맡는 것이어야 한다.
- 같은 `issuer`를 두 번 적거나, `signOn.issuer`나 `githubActionsIssuer`와 같으면 거절한다. 한 토큰이 두 가지 신원이 될 수 없게 한다. 한 발급자 안에서 같은 `namespace`를 두 번 적어도 거절한다.
- 설정은 지금처럼 시작할 때 한 번 읽는다. 네임스페이스를 빼면 다시 띄운 뒤에 막힌다.
- 차트는 `settings.workloadIssuers`를 그대로 받고, 어느 항목이 `/etc/canon/platform/` 아래의 경로를 댈 때만 그 자리에 서버의 projected 토큰(`token`)과 클러스터의 CA(`ca.crt`)를 붙인다.

### F2 파드의 일

- 서버는 토큰의 `iss`가 목록의 발급자일 때 그 발급자로 검사한다. 서명(RS256, ES256), `iss`, `aud`(서버의 `url`), `exp`, `nbf`를 본다. 그 뒤 `kubernetes.io.namespace`와 `kubernetes.io.pod.name`을 읽는다. 파드에 묶이지 않은 토큰은 이름을 지을 수 없어 거절한다.
- audience나 issuer가 다르면 `AUTHENTICATION_REQUIRED`(`INVALID`)다. 서명, `alg`, `nbf`에 걸려도 같다.
- 만료면 `AUTHENTICATION_REQUIRED`(`EXPIRED`), 적지 않은 네임스페이스나 저장소면 `OWNER_DENIED`다.
- 권한은 에이전트 토큰(읽기 전용이 아닌 것)에서 하나를 뺀 것이다. 읽기, gate, 기록 쓰기와 업로드, 일의 claim·save·hand·close, 사람의 답을 `--relayed-via`로 옮겨 적기, 정책이 위임한 승인이다. 덜어 내는 일 가운데 `artifacts prune`, `ledger compact`, 원장을 지우는 `purge --kind trajectory`는 서버의 기록 이력에서 되살릴 수 있어 열린다. `progress.db`의 run 기록을 지우는 `purge --kind run`은 되돌릴 수 없어 기계에는 `ACTOR_DENIED`로 거절하고, 에이전트 토큰으로는 할 수 있다고 알려 준다. 아무것도 쓰지 않는다. 에이전트 토큰의 권한은 그대로다. 사람의 직접 답(`--approver`만 적기, `--signature-file`, `approval`)은 `ACTOR_DENIED`이고, 웹의 승인은 사인온한 사람만 한다. ==**지금 사람만 하는 일은 하나도 더 열리지 않는다.**==
- 이름 `pod:<namespace>/<pod>`는 에이전트 토큰의 이름이 될 수 없다. 토큰 이름에는 `:`과 `/`를 쓸 수 없다.
- 토큰은 세션이 아니라 파드의 것이다. 지금의 기계 토큰과 같다. 자기 일을 자기가 심사하지 못하는 규칙은 지금처럼 actor와 session으로 본다. 한 파드의 세션들은 같은 이름을 쓰므로, 거짓 session은 파드까지만 되짚을 수 있다. 문서에도 이렇게 적는다.
- 서버의 로그와 답에는 토큰의 값이 나오지 않는다.

### F3 클라이언트

- `CANON_TOKEN_FILE`은 토큰 하나가 든 파일의 절대 경로다. 요청마다 다시 읽고 앞뒤 공백을 뺀다. 빈 문자열로 둔 변수는 없는 것으로 본다.
- 적혀 있으면 그 파일만 쓴다. 상대 경로이거나, 파일이 없거나, 비었거나, 한 낱말이 아니면 `REMOTE_CREDENTIALS_INVALID`로 실패한다. `credentials.json`으로 넘어가지 않는다.
- 저장소가 가리키는 서버에 보낸다. https나 loopback이 아니면 보내지 않는다. 값이 JWT이고 그 `aud`가 그 서버의 주소일 때만 보낸다. 그 밖에는 `REMOTE_CREDENTIALS_INVALID`다. 체크아웃한 `canon.yaml`이 다른 서버를 가리켜도 파일의 비밀이 거기로 가지 않게 한다. 에이전트 토큰은 지금처럼 `canon login`으로 넣는다.
- 서버가 `AUTHENTICATION_REQUIRED`로 답하면 파일을 다시 읽고, 값이 바뀌었으면 한 번 다시 보낸다. 거절된 요청은 아무것도 쓰지 않았으므로 두 번 남지 않는다.
- 어떤 출력에도 값이나 그 일부를 싣지 않는다. 경로는 싣는다.
- canon의 시험은 `CANON_TOKEN_FILE`을 지우고 돈다. 빌드를 돌리는 샌드박스에 이 변수가 적혀 있기 때문이다.

### F4 열쇠

- 서버는 `jwksUrl`을 읽을 때마다 `tokenFile`을 새로 읽어 bearer로 보낸다. `caFile`은 그 주소에만 믿는다. redirect는 따르지 않는다.
- 읽은 열쇠는 5분 쓴다. 모르는 `kid`가 오면 다시 읽되 10초에 한 번까지다. 발급자가 열쇠를 바꾸면 그렇게 새 열쇠를 받는다.
- 읽지 못하면: 마지막으로 읽은 지 5분이 안 된 열쇠로 서명한 토큰은 계속 받고, 그 밖에는 `UPSTREAM_UNAVAILABLE`이다. 로그에 발급자와 까닭을 남긴다.

## Acceptance

- F1: 위의 설정으로 서버가 뜨고 차트가 그 파일들을 붙인 Deployment를 만든다. 실패: 와일드카드, 겹친 issuer나 namespace, 맡지 않는 owner, loopback이 아닌 http `jwksUrl`은 키 이름과 함께 시작이 거절된다.
- F2: 시험 발급자의 토큰으로 일 하나를 claim, save, hand 하고 ==**기록에 파드 이름이 남는다.**== 실패: audience, issuer, namespace, repository가 다르면 거절한다. 만료, 다른 `alg`, 사람의 직접 승인도 거절하며 남는 것이 없다.
- F3: 파일의 토큰으로 명령이 되고, 두 호출 사이에 파일이 바뀌면 새 값을 쓴다. 실패: 없는 파일, 빈 파일, JWT가 아니거나 `aud`가 다른 값, loopback이 아닌 http는 토큰을 보내지 않고 거절하며, 어느 출력에도 값이 없다.
- F4: 서버의 토큰과 CA로 열쇠를 읽어 검사하고, 바뀐 열쇠를 받는다. 실패: 열쇠를 읽지 못하면 `UPSTREAM_UNAVAILABLE`이고, 5분 안의 열쇠만 계속 쓴다.

## Questions and assumptions

- 가정: 파드는 audience가 서버의 `url`인 projected 토큰을 붙인다. 클러스터의 기본 토큰은 audience가 달라 거절된다.
- 훔친 토큰 하나로는 그 `exp`까지(기본 한 시간), 적힌 저장소에서, 그 파드의 이름으로 행동할 수 있다. 토큰 하나만 따로 끊을 길은 없다. 네임스페이스를 빼고 서버를 다시 띄우면 그 네임스페이스 전체가 막힌다.
- 가정: 클러스터 안에서 도는 다른 CI 러너도 이 목록으로 받을 수 있다. 그때 권한은 에이전트 토큰의 것에서 `purge --kind run`을 뺀 것이다. CI 권한보다 넓으므로 운영자가 알고 적는다.

## Out of scope

- 토큰을 canon의 다른 토큰으로 바꿔 주는 일, 파드별 권한이나 읽기 전용 신원, 와일드카드.
- GitHub Actions의 로그인과 권한을 바꾸는 일.
- 발급자 설정을 다시 띄우지 않고 읽는 일.
- `CANON_TOKEN_FILE`에 에이전트 토큰을 담는 일. audience가 없는 값이라 어느 서버의 것인지 가릴 수 없다.

Approved: journey 2026-12-27T01:19:39Z (approval) — "clean plan review: round 4 approve, no open blocker (review 01MATGQPA00MRB7AKMHM96716R)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MATGQPA00MRB7AKMHM96716R) (code tree 11526e2af7cb0fc2637aed86e90e76610b9916d5) (brief sha256:5a0fa463d69e315f42c3cc0c2506754cada4c790dfaf2b9ed75ce6a681b30a88)
