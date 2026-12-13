Feature: Approval-gated GitWritePort.fetch_prune
  Background:
    Given a local git repository with a remote and GitWritePort adapters

  @PD-GIT-FETCH-PRUNE-01-1
  Scenario: Denied approval does not prune
    Given a repository with remote origin
    When fetch_prune is called with GitWriteApproval denied
    Then the call fails as permission denied
    And stale remote-tracking refs remain

  @PD-GIT-FETCH-PRUNE-01-2
  Scenario: Approved prune deletes stale remote-tracking refs
    Given origin no longer has a previously fetched branch
    When fetch_prune is called with a valid remote and granted approval
    Then the stale remote-tracking ref is gone
    And HEAD and the worktree stay unchanged
    And no --prune-tags, force, pull, merge, or rebase runs

  @PD-GIT-FETCH-PRUNE-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a repository with remote origin
    When fetch_prune is called with ghost, --force, +refspec, or --prune-tags
    Then the call fails without mutating refs
    And empty remotes fail the same way
