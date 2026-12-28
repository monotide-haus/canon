Feature: atip input order: the --input document is processed in the order of spec 11.7
  # canon: {"schema":1,"at":"2026-11-02T07:07:14Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}

  # canon: {"schema":1,"at":"2026-11-02T07:07:25Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:happy
  @flow:canon-0-35-input-order.F1
  @atip.inputorder.01
  Scenario: An NDJSON file's non-empty lines are all documents, blank lines are skipped, and the file is a batch
    Given a file with three JSON lines separated by blank lines, naming a leaf that takes a batch
    When the leaf runs with --input and that file
    Then every non-empty line is one document of the batch, the blank lines are skipped, and the report has one item per document

  # canon: {"schema":1,"at":"2026-11-02T07:07:30Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F1
  @atip.inputorder.02
  Scenario: A # line of an NDJSON file is NOT_JSON; a value that is neither object nor array, a missing file and an oversize source are refused as before, and nothing is written
    Given NDJSON files whose first, middle or only line is a # comment, a file holding a bare number, a path that does not exist, and a file over the byte limit
    When each is passed as --input
    Then the # file is exit 2 INPUT_INVALID reason NOT_JSON with field "", the bare number is NOT_OBJECT, the missing path is UNREADABLE, the large file is INPUT_TOO_LARGE, and the repository is byte-identical afterwards

  # canon: {"schema":1,"at":"2026-11-02T07:07:34Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F2
  @atip.inputorder.03
  Scenario: A document with wrong keys reports every one in details, the unknown keys first, and the first is the error's field
    Given findings close documents {"id":"add-login_1_1","disposition":"x","reasonn":1} and {"zeta":1,"alpha":2,"id":"add-login_1_1","disposition":"fixed"}, the batch [{"id":"add-login_1_1","bogus":1,"disposition":"x"}], and the first in the text form
    When canon findings close runs with each as --input
    Then the first is INPUT_INVALID with reason UNKNOWN_ARGUMENT and field /reasonn, and details holds /reasonn then /disposition, /alpha then /zeta, and /0/bogus then /0/disposition in the batch, whose field is /0/bogus
    And the text form lists a problem line for /reasonn and for /disposition

  # canon: {"schema":1,"at":"2026-11-02T07:07:38Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:edge
  @flow:canon-0-35-input-order.F2
  @atip.inputorder.04
  Scenario: One problem has no details, a document with every key right is not refused, a null and an unknown key are each a problem, and a control key is answered alone
    Given a document with one wrong key, a document with every key right, a document with a null and an unknown key, and the same document with a control key added
    When each runs as --input
    Then the one-problem error has no details, the right document is not refused as a document, the null and the unknown key are two details items with reasons UNKNOWN_ARGUMENT and INVALID_VALUE (unknown keys before values), and the document with a control key is INPUT_INVALID with reason CONTROL_IN_DOCUMENT at its pointer and no details

  # canon: {"schema":1,"at":"2026-11-02T07:07:41Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F3
  @atip.inputorder.05
  Scenario: A value outside an enumeration is INPUT_INVALID INVALID_VALUE at its pointer, in a document and on argv alike
    Given a findings close document {"disposition":3}, a batch whose second element is {"disposition":"nope"}, and the argv --disposition nope
    When each is run
    Then the document is INPUT_INVALID reason INVALID_VALUE with field /disposition, the batch is exit 2 INPUT_INVALID INVALID_VALUE with field /1/disposition, and the argv is exit 2 INPUT_INVALID INVALID_VALUE with field /disposition

  # canon: {"schema":1,"at":"2026-11-02T07:07:45Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F4
  @atip.inputorder.06
  Scenario: A command line that does not parse answers before the conflict check, at its pointer
    Given findings create --round abc together with the batch document [{"round":1}], and findings close --disposition bogus with the document {"disposition":"fixed"}
    When each runs
    Then each is exit 2 INPUT_INVALID with reason INVALID_VALUE at /round or /disposition and never INPUT_CONFLICT

  # canon: {"schema":1,"at":"2026-11-02T07:07:49Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F4
  @atip.inputorder.07
  Scenario: The same argument given differently on argv and in the document is INPUT_CONFLICT at the document pointer, and argv alone or a document alone is not checked
    Given findings close --disposition rejected on argv and the document {"disposition":"fixed"}, findings create --round 1 on argv and the batch [{"round":2}], the same value on both sides, an argv alone and a document alone
    When each runs
    Then the differing pairs are INPUT_CONFLICT with fields /disposition and /0/round, and the equal pair, the argv alone and the document alone are not a conflict

  # canon: {"schema":1,"at":"2026-11-02T07:07:53Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:happy
  @flow:canon-0-35-input-order.F5
  @atip.inputorder.08
  Scenario: One integer written 1 on argv and 1 or 1.0 in a document is the same value and never a conflict, and +1 or 01 on argv is no integer
    Given argv --round 1 with the documents {"round":1} and {"round":1.0}, argv --interval-secs=0 and =-0 with the documents {"intervalSecs":0} and {"intervalSecs":-0}, and argv --round +1 and --round 01
    When each runs
    Then no pair is INPUT_CONFLICT, and +1 and 01 are INPUT_INVALID with reason INVALID_VALUE at /round: an argv integer is `-?(0|[1-9][0-9]*)` (ATIP-0033 2.3)

  # canon: {"schema":1,"at":"2026-11-02T07:07:57Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F5
  @atip.inputorder.09
  Scenario: A document integer written as a string, or beyond 2^53-1, is INPUT_INVALID INVALID_VALUE, and so is a number for a string option, while 1.0 and 1e3 are integers
    Given documents with round written "1", "+1", "0x1", " 1", 9007199254740992, 1.0 and 1e3, and a number for a string option
    When each runs as --input
    Then the strings, 9007199254740992 and the number for a string option are exit 2 INPUT_INVALID reason INVALID_VALUE at the key's pointer, 1.0 and 1e3 are read as the integers 1 and 1000, and 9007199254740992 on argv is refused too

  # canon: {"schema":1,"at":"2026-11-02T07:08:00Z","actor":{"agent_id":"impl-canon-input","role":"implementer","session_id":"s-0-35-canon-input"}}
  @subject:atip-input
  @case:edge
  @flow:canon-0-35-input-order.F6
  @atip.inputorder.10
  Scenario: An environment variable never conflicts with or validates a key the document gives, and fills an option the merged arguments lack
    Given CANON_ACTOR set in the environment and a document that gives actor, another document that does not
    When scenario new runs with each
    Then the given actor is the document's and the environment neither conflicts nor is read for that key, and the other document's actor is the environment's

  # canon: {"schema":1,"at":"2026-11-03T18:11:34Z","actor":{"agent_id":"impl-shipfix","role":"implementer","session_id":"s-0-35-shipfix"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-35-input-order.F6
  @atip.inputorder.11
  Scenario: An environment value the document cannot give, an unknown CANON_ROLE, still refuses the call although the document gives every key it can
    Given CANON_ROLE set to a value that is no role and a document that gives every key scenario new accepts
    When scenario new runs with the document
    Then it is exit 2 ROLE_INVALID with no field (the variable is no key of a document) and CANON_ROLE in its message, nothing is written, and the same document with a valid CANON_ROLE is exit 0
