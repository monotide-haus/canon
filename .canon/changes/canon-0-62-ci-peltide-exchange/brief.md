---
kind: feature
touches: []
---
# A caller with its own JWT exchanges it for a records repository token

Source: the architecture specification of the first consumer, an installation that runs its own jobs, and the owner's decision of 2026-12-22 to let its runner exchange its own token.

## Intent

The canon server exchanges two credentials: a GitHub Actions identity token and an organization administrator's Forgejo token. An installation with its own jobs and relays issues tokens the server refuses. Those callers need a long-lived Forgejo token that a person makes and stores.

## Desired outcome

==**A caller exchanges a JWT of an issuer the operator named for a short-lived token of one records repository, in the organization the JWT names.**==

- A server configured for GitHub Actions only behaves as 0.61 does.
- The settings and error codes are canon's own and name no consumer.
- The CLI gets no new command or option.

## User flow

==**The operator names the issuer once, and its callers then need no stored secret.**==

- F1: An operator adds a `jwt` issuer, and the server's check proves it or names what is wrong.
- F2: A caller exchanges its token for a Forgejo token of one records repository.
- F3: A refused caller is told why and gets nothing.

## Step detail

### F1 The operator adds an issuer

Step 1: The operator adds an entry to the `ci` list, beside `github-actions`. Every key except `land` is required.

```yaml
ci:
  - {kind: github-actions}
  - kind: jwt
    issuer: runner.example                  # the token's `iss`
    audience: canon-server                  # the token's `aud`, or one of them
    jwksUrl: http://id.internal/jwks.json   # where the public keys are
    algorithms: [ES256]                     # from RS256, ES256
    organizationClaim: org                  # the claim naming the organization
    land: {claim: purpose, value: merge}    # who may land
```

Step 2 (failure): The server does not start on a bad entry, and names the entry and key. Bad means a missing, empty, unknown or invalid value. Two entries of one issuer are refused, as is GitHub Actions' issuer.

Step 3: `canon-server check` adds one result per `jwt` entry after its six checks. It passes when the address serves a key with a key id that fits an allowed algorithm.

Step 4 (failure): An unreachable address, a non-200 answer or no usable key fails that result and the command. The detail names the issuer, address and cause. A wrong issuer or audience shows only at the first exchange.

### F2 The caller exchanges its token

==**The organization comes from the token's claim alone.**==

Step 1: The caller asks the existing token operation for `<organization>:<name>`, with its JWT as `Authorization: Bearer`.

Step 2: The server picks the entry by `iss`. It verifies the signature with the key of the token's `kid`, then `iss`, `aud`, `exp` and any `nbf`.

Step 3: The claimed organization must be one of `owners` and equal the requested one, ignoring case. The repository must be one `canon remote enable` made there.

Step 4: A token whose land claim equals the land value gets the land account, which appends to the records default branch. Every other token gets the CI account, which writes records branches only.

Step 5: The answer is the one a GitHub Actions job gets, and lasts the server's token lifetime setting, even past the JWT's expiry. The same JWT also reads that organization's records repositories.

Step 6: The caller stores the token with `canon remote login` and uses canon. It must reach Forgejo, the organization must be the product repository's owner, and `canon remote land --branch` names the merged branch.

Step 7: The log records issuer, subject, organization, repository, account and result, never a token.

Step 8: A key added to the JWKS is accepted at the next exchange and a removed key refused, with no restart.

### F3 The refusals

Step 1 (failure): A refusal makes nothing and names what is wrong.

```text
AUTHENTICATION_REQUIRED (EXPIRED)   exp has passed
AUTHENTICATION_REQUIRED (INVALID)   wrong audience; unknown issuer; algorithm not allowed;
                                    no kid or unknown kid; bad signature; not yet valid;
                                    no exp; organization claim missing or not a name
OWNER_DENIED (NOT_ALLOWED)          organization not in owners, or not the requested one
REPOSITORY_NOT_FOUND                no records repository of that name in the organization
UPSTREAM_UNAVAILABLE                the JWKS address cannot be read
```

Step 2 (failure): A JWT never makes, archives or changes a repository.

Step 3 (failure): The table is for `jwt` entries. Beside `github-actions`, a token of any other issuer is judged as a GitHub Actions token and gets the answers of today.

## Acceptance

==**Each case below runs against a real server and Forgejo with a test issuer.**==

- F1: A good entry passes the check. Each bad entry of F1 step 2 stops the server, naming the key.
- F1: A closed address, a 404 and an empty key set each fail the check with that cause.
- F1: A 0.61 settings file gives the same six checks, exchanges and refusals as before.
- F2: ES256 and RS256 tokens each push a records branch of the named repository, and no other repository.
- F2: Only the land value appends to the default branch. A missing or different claim is refused that push.
- F2: A stored token runs a records write and, with the land value, a land.
- F2: After a key swap, the running server accepts the new key and refuses the old.
- F2: The log line of an exchange holds no token value.
- F2: The install guide shows the entry and the exchange, with no consumer's names.
- F3: Each listed case answers its code, and Forgejo holds no new token.
- F3: Another organization's repository is refused, and so is a same-named repository `enable` did not make.
- F3: While one issuer's address hangs or is unreachable, a GitHub Actions job and a caller of another issuer get their tokens without waiting for it.

## Questions and assumptions

- Assumption: `owners` also limits JWT callers. A new organization is added there and the server restarted, because `canon remote enable` already requires it.
- Assumption: the request keeps its `<organization>:<name>` form. The organization part is only compared with the claim, so a relay names the organization in the request.
- Assumption: a JWT reaches every records repository of its organization, and a land value lands in any of them. The issuer decides who gets one.
- Assumption: each listed issuer is trusted for every organization in `owners`. An operator who serves organizations that do not trust one issuer runs a second server.
- Assumption: a JWT can be exchanged again until it expires, and each exchange gives a new token. Removing a key from the JWKS stops new exchanges and does not revoke tokens already issued.
- Assumption: the JWKS address may be plain http inside an installation. The operator secures that path.
- Assumption: keys are read from that address without issuer discovery, so the issuer may be any string.

## Out of scope

- Records kept in an organization other than the product repository's owner: the CLI asks for `<product owner>:<name>`, so a token for another organization is of no use to it.
- A warning before the stored token expires: `canon remote login` keeps no expiry for it, so the caller exchanges again after the server's token lifetime.

The consumer spec also expects these:

- `canon remote enable` through a relay: it makes a repository with an administrator's authority and pushes with the returned token. A CLI that runs without that token is its own change.
- A relay holding the Forgejo token: the server already answers a relay's exchange. Keeping the token from the unit is the relay's work.
- Immediate revocation on a key lock: the server keeps no state and takes no installation events. The relay closes its path, and a token already out ends with its lifetime.
- A CLI option that reads a JWT. `--from-ci` stays GitHub Actions only.
- Installation-issued tokens on GitHub Actions runners.

Approved: journey 2026-12-23T01:11:25Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAG6WF2WZBX6D45BJX804Z9V)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAG6WF2WZBX6D45BJX804Z9V) (code tree 3b81b2600c6bc8ff9553eedb205af69936d935bc) (brief sha256:d0e3eabe3d7f88c6458287f26317fd15a98a6f955bbe664eebab92c556326b31)
