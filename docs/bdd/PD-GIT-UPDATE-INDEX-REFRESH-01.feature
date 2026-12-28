Feature: Approval-gated GitWritePort.update_index_refresh
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-UPDATE-INDEX-REFRESH-01-1
  Scenario: Denied approval does not refresh the index
    Given a local repository with a reachable HEAD
    When update_index_refresh is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And the index is not rewritten

  @PD-GIT-UPDATE-INDEX-REFRESH-01-2
  Scenario: Approved update_index_refresh refreshes stat cache only
    Given a local repository with a reachable HEAD
    When update_index_refresh is called with granted approval
    Then git update-index --refresh -- runs
    And HEAD oid is unchanged
    And no --add, --remove, --force-remove, --replace, --chmod, --cacheinfo, reset --hard, fetch, or push runs

  @PD-GIT-UPDATE-INDEX-REFRESH-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When update_index_refresh is called with an empty path or option-like extra names such as --add or --remove
    Then the call fails without rewriting the index
    And HEAD stays unchanged
