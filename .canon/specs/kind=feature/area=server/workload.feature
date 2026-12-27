Feature: server workload
  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-machine-sign-in.F2
  @server.workload.01
  Scenario: A pod claims, saves and hands a work with its token file alone
    Given a server that lists the pod's issuer and namespace for a repository
    When a pod with CANON_TOKEN_FILE and no kept token opens, claims, saves and hands a work
    Then each call succeeds
    And the records name pod:<namespace>/<pod>

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F2
  @server.workload.02
  Scenario: A pod's token that does not fit is refused and writes nothing
    Given a server that lists a namespace for one repository
    When a token of another audience or issuer, expired, not yet valid, unsigned, of another alg or key, bound to no pod, of an unlisted namespace, or for an unlisted repository is used
    Then AUTHENTICATION_REQUIRED (INVALID or EXPIRED) or OWNER_DENIED answers
    And nothing is written and no log holds the token
    And another service account of a listed namespace is taken

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F2
  @server.workload.03
  Scenario: A pod approves nothing in its own right
    Given a brief that waits for approval
    When a pod records a person's direct approval
    Then it is refused (ACTOR_DENIED) and the brief is unchanged
    And a relayed answer is recorded

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F4
  @server.workload.04
  Scenario: Unreadable keys refuse the pod, and only keys just read still hold
    Given a server that reads the platform's keys with a token file
    When the file holds a stale token, then the issuer rotates its key while the file is gone
    Then UPSTREAM_UNAVAILABLE answers and agent tokens are unaffected
    And tokens of keys read in the last five minutes are still taken
    And with the file back the new key is taken and the removed one refused

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-68-machine-sign-in.F4
  @server.workload.05
  Scenario: The platform's CA is trusted by its file alone
    Given keys published over TLS under a CA of the platform's own
    When the server reads them without and then with caFile
    Then without it the answer is UPSTREAM_UNAVAILABLE
    And with it the pod gets in

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F1
  @server.workload.06
  Scenario: A wrong issuer entry stops the server and names the key
    Given settings with workloadIssuers
    When an issuer is empty, repeated or another sign-in's, the keys' address is plain http to another machine, or an entry has a wildcard, no repository or an owner not served
    Then the server does not start and names the key

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-machine-sign-in.F3
  @server.workload.07
  Scenario: The token file is read at each call and a renewed token is sent once more
    Given CANON_TOKEN_FILE and a kept token
    When the file changes between two calls or while a call is refused
    Then the new token is sent
    And a refused and unchanged token is sent once, and the answer names the file and not its content

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F3
  @server.workload.08
  Scenario: A file that holds no token of the server sends nothing
    Given a kept token the server would take
    When the file is missing, empty, two words, no JWT, of another audience or relative, or the server is another machine over http
    Then REMOTE_CREDENTIALS_INVALID answers and no request is made
    And no output repeats the content

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F2
  @server.workload.09
  Scenario: A pod purges no run records, which an agent token may
    Given a pod and an agent token of the same repository
    When each asks for purge of the kind run
    Then the pod is refused (ACTOR_DENIED) with the agent token named as the way, and nothing is written
    And the agent token is not refused, and the pod may purge the kind trajectory

  # canon: {"schema":1,"at":"2026-12-27T01:30:27Z","actor":{"agent_id":"canon-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-machine-sign-in.F1
  @server.workload.10
  Scenario: The chart mounts the platform's files only when the settings name them
    Given the chart's values
    When no setting names a file under /etc/canon/platform/
    Then no platform volume is rendered
    And when one is named the server's token and the cluster's CA are mounted
