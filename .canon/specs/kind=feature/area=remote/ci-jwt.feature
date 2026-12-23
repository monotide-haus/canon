Feature: remote ci-jwt
  # canon: {"schema":1,"at":"2026-12-23T04:25:40Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:25:40Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F1
  @remote.ci-jwt.01
  Scenario: A jwt entry is read beside github-actions, and land is optional
    Given a server settings file whose ci list holds github-actions and a jwt entry
    When the server reads it, with or without the land key
    Then the entry is read as written, its issuer may be any non-empty string
    And a file with github-actions alone names no jwt issuer

  # canon: {"schema":1,"at":"2026-12-23T04:25:40Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-ci-peltide-exchange.F1
  @remote.ci-jwt.02
  Scenario: A bad jwt entry is refused, naming the entry and key
    Given entries with a missing, empty, unknown or invalid value, a repeated issuer, the issuer of GitHub Actions, or an empty owners list
    When the server reads the settings
    Then it refuses them naming the entry and the key

  # canon: {"schema":1,"at":"2026-12-23T04:25:40Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F1
  @remote.ci-jwt.03
  Scenario: canon-server check adds one passing result per jwt entry, and a bad entry stops the server
    Given a real server with a good jwt entry beside github-actions
    When canon-server check runs
    Then it passes with one more result for the entry after its usual ones
    And with the audience removed canon-server serve exits 2 naming that entry and key

  # canon: {"schema":1,"at":"2026-12-23T04:25:41Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-ci-peltide-exchange.F1
  @remote.ci-jwt.04
  Scenario: The check names a closed address, a 404 and an empty key set
    Given jwt entries whose key address is closed, answers 404, or serves no key
    When canon-server check runs
    Then it exits 1 and each failed result names the issuer, the address and the cause

  # canon: {"schema":1,"at":"2026-12-23T04:25:41Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F2
  @remote.ci-jwt.05
  Scenario: An ES256 or RS256 token pushes a records branch of the named repository only
    Given two records repositories and a caller with its own signed token
    When it exchanges the token for one of them, naming the organization in another letter case
    Then it gets the CI account with an expiry, pushes a branch there and cannot push to the other
    And the same signed token reads both of the organization's repositories

  # canon: {"schema":1,"at":"2026-12-23T04:25:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-ci-peltide-exchange.F2
  @remote.ci-jwt.06
  Scenario: Any claim but the exact land value is refused the push to the records default branch
    Given a jwt entry with a land claim
    When tokens carry the land value, another value, another letter case, a list or no claim
    Then only the exact land value gets the land account, and only it can push to the default branch

  # canon: {"schema":1,"at":"2026-12-23T04:25:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F2
  @remote.ci-jwt.07
  Scenario: A stored exchanged token runs a records write, and with the land value a land
    Given tokens exchanged from a caller's own signed token and stored with canon remote login
    When the work token records evidence and, after the merge, the land token runs canon remote land for the merged branch
    Then both succeed

  # canon: {"schema":1,"at":"2026-12-23T04:25:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F2
  @remote.ci-jwt.08
  Scenario: A key swap takes effect at the next exchange with no restart
    Given a running server and an issuer whose published key is then replaced
    When tokens signed with the old and the new key are exchanged
    Then the new key is refused before it is published and accepted after, and the removed key is refused with AUTHENTICATION_REQUIRED

  # canon: {"schema":1,"at":"2026-12-23T04:25:43Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F2
  @remote.ci-jwt.09
  Scenario: The log line of an exchange names the caller and holds no token
    Given a successful exchange
    When the server log is read
    Then its line names the issuer, subject, organization, repository, account and result
    And the log holds neither the issued token nor the signature of the signed token

  # canon: {"schema":1,"at":"2026-12-23T04:25:44Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-ci-peltide-exchange.F3
  @remote.ci-jwt.10
  Scenario: Every unacceptable token answers its code and makes no token
    Given expired, wrong-audience, unknown-issuer, disallowed-algorithm, unknown-key, wrongly signed, not-yet-valid and incomplete tokens, and tokens with no usable organization claim
    When each is exchanged
    Then each answers 401 AUTHENTICATION_REQUIRED, EXPIRED for the expired one and INVALID for the rest, without echoing its claims
    And Forgejo holds no new token

  # canon: {"schema":1,"at":"2026-12-23T04:25:44Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-ci-peltide-exchange.F3
  @remote.ci-jwt.11
  Scenario: Another organization or a repository enable did not make is refused and nothing is made
    Given a repository made outside canon remote enable and one of an organization the server does not serve
    When a token asks for another organization than its claim or an unserved one, for a missing or unenabled repository, or to archive one
    Then it is answered OWNER_DENIED, REPOSITORY_NOT_FOUND or AUTHENTICATION_REQUIRED respectively
    And no repository is made or changed and Forgejo holds no new token

  # canon: {"schema":1,"at":"2026-12-23T04:25:44Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-62-ci-peltide-exchange.F3
  @remote.ci-jwt.12
  Scenario: A hanging or closed key address delays no other caller
    Given one issuer whose key address accepts and never answers, and one whose address is closed
    When their callers, another issuer's caller and a GitHub Actions job exchange tokens
    Then the closed and hanging ones answer 503 UPSTREAM_UNAVAILABLE without naming the address
    And the others get their tokens while the stalled request is still waiting

  # canon: {"schema":1,"at":"2026-12-23T04:25:45Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-62-ci-peltide-exchange.F1
  @remote.ci-jwt.14
  Scenario: The install guide's jwt entry is one the server takes
    Given the server install guide
    When the server reads the jwt entry the guide shows, beside its other settings
    Then it accepts it
