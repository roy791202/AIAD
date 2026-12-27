Feature: Approval-gated GitWritePort.notes_prune
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-NOTES-PRUNE-01-1
  Scenario: Denied approval does not prune notes
    Given a repository with a refs/notes/commits note whose object still exists
    When notes_prune is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the note ref still exists

  @PD-GIT-NOTES-PRUNE-01-2
  Scenario: Approved notes_prune removes notes for missing objects only
    Given a repository with one dangling notes entry and one note on HEAD
    When notes_prune is called with granted approval
    Then git notes prune -- runs
    And the HEAD note remains
    And no -n, --dry-run, -v, --verbose, --force, fetch, push, notes add, or notes remove runs

  @PD-GIT-NOTES-PRUNE-01-3
  Scenario: Option-like extra arguments fail honestly
    Given a local repository
    When notes_prune is called with option-like extra names such as -n, --dry-run, --force, or --verbose
    Then the call fails without deleting notes
    And HEAD stays unchanged
