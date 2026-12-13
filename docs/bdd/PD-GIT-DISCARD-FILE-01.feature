Feature: Approval-gated GitWritePort.discard_file
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-DISCARD-FILE-01-1
  Scenario: Denied approval does not restore the worktree
    Given a tracked file with unstaged worktree edits
    When discard_file is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the worktree file stays dirty

  @PD-GIT-DISCARD-FILE-01-2
  Scenario: Approved discard restores one worktree path
    Given a tracked file with unstaged worktree edits
    When discard_file is called with granted approval
    Then that path matches HEAD in the worktree
    And the index, other paths, and HEAD stay unchanged
    And no reset --hard, git clean, or rm runs

  @PD-GIT-DISCARD-FILE-01-3
  Scenario: Empty, option-like, and missing paths fail honestly
    Given a local repository
    When discard_file is called for "", ".", "..", "-f", or a missing path
    Then the call fails without mutating the worktree
