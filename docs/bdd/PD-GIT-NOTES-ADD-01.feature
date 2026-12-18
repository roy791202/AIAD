Feature: Approval-gated GitWritePort.notes_add
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-NOTES-ADD-01-1
  Scenario: Denied approval does not add a note
    Given a reachable local commit oid
    When notes_add is called with GitWriteApproval denied
    Then the call fails as permission denied
    And refs/notes/commits stays unchanged

  @PD-GIT-NOTES-ADD-01-2
  Scenario: Approved notes add records one message
    Given a reachable local commit oid with no existing note
    When notes_add is called with granted approval
    Then git notes show that oid returns the message
    And HEAD and the worktree stay unchanged
    And no -f / --force / --ref other than notes/commits / push runs

  @PD-GIT-NOTES-ADD-01-3
  Scenario: Missing oid, empty message, duplicate note, and option-like names fail honestly
    Given a local repository
    When notes_add is called for a missing oid, empty message, existing note, -f, or option-like oid
    Then the call fails without mutating notes
    And no overwrite of an existing note
