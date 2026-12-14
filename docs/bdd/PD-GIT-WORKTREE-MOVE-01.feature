Feature: Approval-gated GitWritePort.move_worktree
  Background:
    Given GitWritePort adapters

  @PD-GIT-WORKTREE-MOVE-01-1
  Scenario: Denied approval does not move a worktree
    Given a linked worktree exists under old dest
    When move_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest is still at the old path

  @PD-GIT-WORKTREE-MOVE-01-2
  Scenario: Approved move relocates a linked worktree
    Given a linked worktree exists under old dest
    When move_worktree is called with granted approval to a new empty dest
    Then git worktree list shows the new dest
    And the old dest is gone
    And no --force / -f / --detach / checkout / reset --hard

  @PD-GIT-WORKTREE-MOVE-01-3
  Scenario: Main worktree, occupied dest, and option-like paths fail honestly
    Given old is the main worktree, new dest exists, or a path is option-like
    When move_worktree is called
    Then the call fails without --force
    And the old dest stays registered
