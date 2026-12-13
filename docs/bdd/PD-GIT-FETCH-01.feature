Feature: Approval-gated GitWritePort.fetch
  Background:
    Given a local git repository with a remote and GitWritePort adapters

  @PD-GIT-FETCH-01-1
  Scenario: Denied approval does not fetch
    Given a repository with remote origin
    When fetch is called with GitWriteApproval denied
    Then the call fails as permission denied
    And remote-tracking refs and HEAD stay unchanged

  @PD-GIT-FETCH-01-2
  Scenario: Approved fetch updates remote-tracking refs only
    Given a repository with remote origin
    When fetch is called with a valid remote and granted approval
    Then remote-tracking refs update
    And HEAD and the worktree do not move
    And no merge, pull, rebase, checkout, prune, or force runs

  @PD-GIT-FETCH-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a repository with remote origin
    When fetch is called with ghost, --force, +refspec, or --prune as the remote or refspec
    Then the call fails without mutating refs
    And empty remotes fail the same way
