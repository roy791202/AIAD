Feature: Approval-gated GitWritePort.remove_file
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-RM-01-1
  Scenario: Denied approval does not remove
    Given a tracked file at a relative path
    When remove_file is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the index and worktree stay unchanged

  @PD-GIT-RM-01-2
  Scenario: Approved remove deletes one tracked path
    Given a tracked file at a relative path
    When remove_file is called with granted approval
    Then git rm -- <path> removes it from the index and worktree
    And no -f / --force / --cached / -r / reset --hard / push runs

  @PD-GIT-RM-01-3
  Scenario: Missing path, untracked, and option-like names fail honestly
    Given a local repository
    When remove_file is called for a missing path, an untracked path, empty path, .., ., or option-like names
    Then the call fails without mutating the index
    And no --cached untrack and no force remove run
