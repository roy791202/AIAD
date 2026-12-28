Feature: Approval-gated GitWritePort.count_objects
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-COUNT-OBJECTS-01-1
  Scenario: Denied approval does not run count-objects
    Given a local repository with reachable objects
    When count_objects is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And no pack or loose object is deleted

  @PD-GIT-COUNT-OBJECTS-01-2
  Scenario: Approved count_objects reports counts without pruning
    Given a local repository with reachable objects
    When count_objects is called with granted approval
    Then git count-objects -- runs
    And HEAD oid is unchanged
    And no prune --expire=now, gc --prune=now, -H rewrite, reset --hard, fetch, or push runs

  @PD-GIT-COUNT-OBJECTS-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When count_objects is called with an empty path or option-like extra names such as --verbose-prune
    Then the call fails without deleting objects
    And HEAD stays unchanged
