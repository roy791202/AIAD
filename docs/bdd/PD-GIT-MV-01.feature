Feature: Approval-gated GitWritePort.move_file
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-MV-01-1
  Scenario: Denied approval does not rename
    Given a tracked file at a relative path
    When move_file is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the index and worktree stay unchanged

  @PD-GIT-MV-01-2
  Scenario: Approved move renames one tracked path
    Given a tracked file at a relative path and a missing destination
    When move_file is called with granted approval
    Then git mv -- <old> <new> updates the index and worktree
    And no -f / --force / --cached / rm / reset --hard / push runs

  @PD-GIT-MV-01-3
  Scenario: Missing source, existing dest, and option-like names fail honestly
    Given a local repository
    When move_file is called for a missing source, occupied dest, empty path, .., ., or option-like names
    Then the call fails without mutating the index
    And no force overwrite runs
