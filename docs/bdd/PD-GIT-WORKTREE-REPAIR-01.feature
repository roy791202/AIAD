Feature: Approval-gated GitWritePort.repair_worktree
  Background:
    Given GitWritePort adapters

  @PD-GIT-WORKTREE-REPAIR-01-1
  Scenario: Denied approval does not repair worktree metadata
    Given a linked worktree with stale administrative files under dest
    When repair_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And administrative files stay unrepaired

  @PD-GIT-WORKTREE-REPAIR-01-2
  Scenario: Approved repair reconnects a linked worktree
    Given a linked worktree whose gitdir pointer is stale
    When repair_worktree is called with granted approval
    Then git worktree list shows dest as registered
    And HEAD, the worktree files, and branch names stay unchanged
    And no add / remove / move / lock / unlock / prune / reset --hard

  @PD-GIT-WORKTREE-REPAIR-01-3
  Scenario: Missing dest, .git component, and option-like paths fail honestly
    Given dest is missing, contains a .git path component, or is option-like
    When repair_worktree is called
    Then the call fails without --force
    And remaining worktrees stay registered
