Feature: Approval-gated GitWritePort.apply_worktree
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-APPLY-01-1
  Scenario: Denied approval does not apply a worktree patch
    Given a valid unified diff for a tracked file
    When apply_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the worktree, index, and HEAD stay unchanged

  @PD-GIT-APPLY-01-2
  Scenario: Approved apply updates the worktree only
    Given a valid unified diff for a tracked file
    When apply_worktree is called with granted approval
    Then the worktree file matches the patch
    And the index and HEAD stay unchanged
    And no --cached / --index / --3way / --reject / --unsafe-paths / reset --hard runs

  @PD-GIT-APPLY-01-3
  Scenario: Empty, truncated, option-like, and drifting patches fail honestly
    Given a local repository
    When apply_worktree is called with empty stdin, a truncated patch, -p0 as a path, or a drifted hunk
    Then the call fails without mutating the worktree
    And remaining conflict markers are never invented as success
