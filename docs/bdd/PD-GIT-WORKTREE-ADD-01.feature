Feature: Approval-gated GitWritePort.add_worktree
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-WORKTREE-ADD-01-1
  Scenario: Denied approval does not add a worktree
    Given a repository with a local branch and a missing destination directory
    When add_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And git worktree list is unchanged

  @PD-GIT-WORKTREE-ADD-01-2
  Scenario: Approved add creates a linked worktree for an existing branch
    Given a local branch that is not checked out in another worktree
    When add_worktree is called with a relative dest path and granted approval
    Then git worktree add -- <dest> <branch> creates that worktree
    And no -f / --force / --detach / -b / -B / --lock / push / checkout of the primary worktree runs

  @PD-GIT-WORKTREE-ADD-01-3
  Scenario: Occupied dest, missing branch, and option-like paths fail honestly
    Given a local repository
    When add_worktree is called with an existing dest, missing branch, empty path, .., ., or option-like names
    Then the call fails without adding a worktree
    And the primary HEAD stays unchanged
