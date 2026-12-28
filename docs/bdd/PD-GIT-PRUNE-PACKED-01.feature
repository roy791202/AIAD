Feature: Approval-gated GitWritePort.prune_packed
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-PRUNE-PACKED-01-1
  Scenario: Denied approval does not prune packed loose objects
    Given a repository with loose objects that are already packed
    When prune_packed is called with GitWriteApproval denied
    Then the call fails as permission denied
    And those loose objects still exist

  @PD-GIT-PRUNE-PACKED-01-2
  Scenario: Approved prune_packed removes only packed loose objects
    Given a local repository with at least one packed object also present as a loose object
    When prune_packed is called with granted approval
    Then git prune-packed -- runs
    And HEAD remains reachable
    And no -n, --dry-run, prune --expire=now, gc --prune=now, unpack-objects, fetch, push, or reset --hard runs

  @PD-GIT-PRUNE-PACKED-01-3
  Scenario: Missing repos and option-like paths fail honestly
    Given no valid git repository at the given path
    When prune_packed is called with an empty path or option-like extra names such as -n or --expire=now
    Then the call fails without deleting objects
    And reachable commits stay reachable
