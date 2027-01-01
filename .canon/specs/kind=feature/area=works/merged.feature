Feature: works merged
  # canon: {"schema":1,"at":"2027-01-01T20:00:16Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}

  # canon: {"schema":1,"at":"2027-01-01T20:00:16Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:happy
  @flow:work-merged-hint.F1
  @works.merged.01
  Scenario: A delivered merge is noted once and a single work shows it, also with an answer kept from before
    Given an open work that declares a branch, a server with no directive setting, and the work read once
    When GitHub delivers that the pull request of that branch was merged
    Then the server log names the pull request, the commit and the work, and `works get` shows the merge, not the answer it kept

  # canon: {"schema":1,"at":"2027-01-01T20:00:24Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F1
  @works.merged.02
  Scenario: A delivery sent again, also after a restart, keeps the first time and does not bring a hint back
    Given a merge that was noted and shown on a work
    When the same delivery comes again, and again after a restart, and the holder has saved a changed draft
    Then the time heard stays the first and the removed hint stays away

  # canon: {"schema":1,"at":"2027-01-01T20:00:24Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F1
  @works.merged.03
  Scenario: A merge that cannot be noted is logged with its pull request and gives no hint
    Given a server whose run to note a merge fails
    When a merge is delivered
    Then the log names the pull request with the error, and no work shows a hint

  # canon: {"schema":1,"at":"2027-01-01T20:00:24Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F1
  @works.merged.04
  Scenario: A database that was deleted knows no earlier merge, and a copy brings back the merges it holds
    Given a noted merge and a copy of the database
    When the database is deleted, and later the copy is put back
    Then no earlier merge is shown after the deletion, a merge noted after it is, and the copy brings back what it holds

  # canon: {"schema":1,"at":"2027-01-01T20:00:24Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:happy
  @flow:work-merged-hint.F2
  @works.merged.05
  Scenario: A work says by which of the four ways a merge belongs to it, held or not
    Given open works that declare the branch, are about the pull request, are about a change that had it linked, or name it in the last save
    When the merge is noted
    Then `works get` and `works list` show the merge with the way it belongs, and one line of text, whoever holds the work

  # canon: {"schema":1,"at":"2027-01-01T20:00:25Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F2
  @works.merged.06
  Scenario: What a brief only refers to, a bare number, an earlier brief and another number give no hint
    Given works that name pull requests under references, by a bare number, in an earlier brief, or by another number
    When merges are noted
    Then none of those gives a hint, and of two pull requests the merged one alone is listed

  # canon: {"schema":1,"at":"2027-01-01T20:00:25Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:happy
  @flow:work-merged-hint.F2
  @works.merged.07
  Scenario: A changed draft, a hand-over, a closing and a withdrawal remove the hint, and an unchanged save does not
    Given a work that shows a merge
    When its draft is saved changed, it is handed over, closed or withdrawn
    Then the hint goes, and a save that changes nothing keeps it

  # canon: {"schema":1,"at":"2027-01-01T20:00:25Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F2
  @works.merged.08
  Scenario: A repository the caller may not read and a private work leave no trace in the hint or the version
    Given a merge of a repository the caller may not read, and one of a private work
    When the works are read and listed
    Then the hint and the version of the row say nothing of it, and what is said of leftovers stays

  # canon: {"schema":1,"at":"2027-01-01T20:00:25Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F2
  @works.merged.09
  Scenario: A list reads no file: a link put on a change after the merge was heard gives no hint
    Given a merge noted while a change the work is about had it linked, and one whose link came later
    When the link is removed and the works are listed
    Then the first still shows and the second never does

  # canon: {"schema":1,"at":"2027-01-01T20:00:25Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:happy
  @flow:work-merged-hint.F3
  @works.merged.10
  Scenario: A branch declared with its repository marks the directive merged and shows on the work
    Given a work of a directive that declares `<owner>/<name>:<branch>`
    When the pull request of that branch of that repository is merged
    Then the directive reads as merged and the work shows the hint by branch

  # canon: {"schema":1,"at":"2027-01-01T20:00:26Z","actor":{"agent_id":"merge-hint-implementer","role":"implementer"}}
  @subject:work-merged-hint
  @case:failure
  @flow:work-merged-hint.F3
  @works.merged.11
  Scenario: A branch of a fork, of no known repository or of another repository marks nothing
    Given works of directives that declare a branch
    When a pull request is merged from a fork, from a repository the delivery does not name, or into another repository
    Then no directive reads as merged and no work shows a hint by branch
