Feature: Approval-gated GitWritePort.fsck
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-FSCK-01-1
  Scenario: Denied approval does not run fsck
    Given a local repository with reachable HEAD
    When fsck is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And .git/lost-found is still absent

  @PD-GIT-FSCK-01-2
  Scenario: Approved fsck verifies objects without writing lost-found
    Given a local repository with reachable HEAD
    When fsck is called with granted approval
    Then git fsck -- runs
    And HEAD remains reachable
    And no --lost-found, --unreachable, --full rewrite, prune --expire=now, fetch, push, or reset --hard runs

  @PD-GIT-FSCK-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When fsck is called with an empty path or option-like extra names such as --lost-found or --unreachable
    Then the call fails without creating lost-found
    And reachable commits stay reachable
