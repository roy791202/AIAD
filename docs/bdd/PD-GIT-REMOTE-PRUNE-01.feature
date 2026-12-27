Feature: Approval-gated GitWritePort.remote_prune
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REMOTE-PRUNE-01-1
  Scenario: Denied approval does not prune remote-tracking refs
    Given a repository with origin and a stale refs/remotes/origin/gone branch
    When remote_prune is called with GitWriteApproval denied
    Then the call fails as permission denied
    And refs/remotes/origin/gone still exists

  @PD-GIT-REMOTE-PRUNE-01-2
  Scenario: Approved remote_prune deletes stale tracking refs without fetch merge
    Given a repository whose origin no longer has branch gone
    When remote_prune is called with granted approval for origin
    Then git remote prune -- origin runs
    And HEAD and the worktree stay unchanged
    And no fetch --prune-tags, pull, merge, rebase, checkout, or push runs

  @PD-GIT-REMOTE-PRUNE-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a local repository
    When remote_prune is called with a missing remote, empty name, --dry-run, -n, or --force
    Then the call fails without creating remotes
    And no tracking refs are deleted
