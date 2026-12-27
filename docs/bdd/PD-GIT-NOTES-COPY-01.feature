Feature: Approval-gated GitWritePort.notes_copy
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-NOTES-COPY-01-1
  Scenario: Denied approval does not copy a note
    Given a repository whose source commit has a refs/notes/commits note and destination has none
    When notes_copy is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the destination still has no note

  @PD-GIT-NOTES-COPY-01-2
  Scenario: Approved notes_copy copies one note onto another object
    Given a repository with a note on source oid and no note on destination oid
    When notes_copy is called with granted approval, source oid, and destination oid
    Then git notes copy -- <from> <to> runs
    And the source note is unchanged
    And no -f, --force, --stdin, fetch, push, or notes prune runs

  @PD-GIT-NOTES-COPY-01-3
  Scenario: Missing objects, existing destination notes, and option-like oids fail honestly
    Given a local repository
    When notes_copy is called with an empty oid, -f, --force, unknown objects, or a destination that already has a note
    Then the call fails without rewriting notes
    And HEAD stays unchanged
