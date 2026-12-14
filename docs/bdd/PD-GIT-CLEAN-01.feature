Feature: Approval-gated GitWritePort.clean_worktree
  Background:
    Given GitWritePort adapters

  @PD-GIT-CLEAN-01-1
  Scenario: Denied approval does not delete untracked files
    Given an untracked file at a relative path inside the repo
    When clean_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the untracked file remains

  @PD-GIT-CLEAN-01-2
  Scenario: Approved clean removes one untracked pathspec
    Given an untracked file at a relative path inside the repo
    When clean_worktree is called with granted approval
    Then that untracked path is gone
    And tracked files, the index, HEAD, and ignored files stay unchanged
    And no -x / -X / -ff / --force-with-lease / reset --hard / checkout

  @PD-GIT-CLEAN-01-3
  Scenario: Empty, option-like, ignored-only, and out-of-repo paths fail honestly
    Given a local repository
    When clean_worktree is called for empty, -x, --exclude, .., .git, or ignored-only paths
    Then the call fails without mutating the worktree
    And ignored files remain
