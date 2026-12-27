Feature: Approval-gated GitWritePort.notes_append
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-NOTES-APPEND-01-1
  Scenario: Denied approval does not append a note
    Given a repository whose HEAD already has a refs/notes/commits note
    When notes_append is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the existing note blob stays unchanged

  @PD-GIT-NOTES-APPEND-01-2
  Scenario: Approved notes_append appends a message on one object
    Given a repository whose HEAD has an existing note
    When notes_append is called with granted approval, that oid, and a non-empty message
    Then git notes append -m <message> -- <oid> runs
    And the previous note text is still present
    And no -f, --force, --ref rewrite, fetch, push, or notes prune runs

  @PD-GIT-NOTES-APPEND-01-3
  Scenario: Empty messages, option-like oids, and missing objects fail honestly
    Given a local repository
    When notes_append is called with an empty message, empty oid, -f, --force, or an unknown object
    Then the call fails without creating or rewriting notes
    And HEAD stays unchanged
