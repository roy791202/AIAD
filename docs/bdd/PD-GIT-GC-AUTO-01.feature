Feature: Approval-gated GitWritePort.gc_auto
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-GC-AUTO-01-1
  Scenario: Denied approval does not run auto gc
    Given a local repository with reachable HEAD
    When gc_auto is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And no gc lock or prune of reachable objects occurs

  @PD-GIT-GC-AUTO-01-2
  Scenario: Approved gc_auto runs conservative auto housekeeping
    Given a local repository with reachable HEAD
    When gc_auto is called with granted approval
    Then git gc --auto -- runs
    And HEAD remains reachable
    And no --prune=now, --aggressive, --force, --quiet, expire=now, fetch, push, or reset --hard runs

  @PD-GIT-GC-AUTO-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When gc_auto is called with an empty path or option-like extra names such as --prune=now or --aggressive
    Then the call fails without deleting objects
    And reachable commits stay reachable
