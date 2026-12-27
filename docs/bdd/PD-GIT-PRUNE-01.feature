Feature: Approval-gated GitWritePort.prune
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-PRUNE-01-1
  Scenario: Denied approval does not prune unreachable objects
    Given a repository with an unreachable blob still in objects
    When prune is called with GitWriteApproval denied
    Then the call fails as permission denied
    And that blob still exists

  @PD-GIT-PRUNE-01-2
  Scenario: Approved prune removes unreachable objects only
    Given a repository with one unreachable blob and HEAD still reachable
    When prune is called with granted approval
    Then git prune -- runs
    And HEAD remains reachable
    And no -n, --dry-run, --expire=now, --force, fetch, push, reset, or gc --prune=now runs

  @PD-GIT-PRUNE-01-3
  Scenario: Option-like extra arguments fail honestly
    Given a local repository
    When prune is called with option-like extra names such as -n, --dry-run, --expire, or --force
    Then the call fails without deleting objects
    And HEAD stays unchanged
