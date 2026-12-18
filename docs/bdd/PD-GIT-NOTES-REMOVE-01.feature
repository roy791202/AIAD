Feature: Approval-gated GitWritePort.notes_remove
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-NOTES-REMOVE-01-1
  Scenario: Denied approval does not remove notes
    Given a commit with a git note on refs/notes/commits
    When notes_remove is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the note and HEAD stay unchanged

  @PD-GIT-NOTES-REMOVE-01-2
  Scenario: Approved notes_remove deletes the default-ref note for one oid
    Given a commit with a git note on refs/notes/commits
    When notes_remove is called with granted approval
    Then that oid has no note on refs/notes/commits
    And no notes prune, rebase, or force rewrite of other notes runs

  @PD-GIT-NOTES-REMOVE-01-3
  Scenario: Missing oid, missing note, and option-like names fail honestly
    Given a local repository
    When notes_remove is called for a ghost oid, -f, --stdin, or option-like names
    Then the call fails without mutating notes
