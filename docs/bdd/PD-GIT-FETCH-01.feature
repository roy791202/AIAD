Feature: Approval-gated GitWritePort.fetch
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-FETCH-01-1
  Scenario: Denied approval does not fetch
    Given a repository with a named remote
    When fetch is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the worktree, and remote-tracking refs stay unchanged

  @PD-GIT-FETCH-01-2
  Scenario: Approved fetch updates remote-tracking only
    Given a remote that has moved ahead of local remote-tracking refs
    When fetch is called with granted approval
    Then remote-tracking refs update
    And HEAD and the worktree stay unchanged
    And no merge, pull, rebase, checkout, prune, or force runs

  @PD-GIT-FETCH-01-3
  Scenario: Ghost remote, force, plus-refspec, prune, and empty fail honestly
    Given a local repository
    When fetch is called for a missing remote, --force, +refspec, --prune, or empty names
    Then the call fails without mutating HEAD or remote-tracking refs
