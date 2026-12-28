Feature: Approval-gated GitWritePort.hash_object
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-HASH-OBJECT-01-1
  Scenario: Denied approval does not write a blob
    Given a local repository with a reachable HEAD and a regular file
    When hash_object is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And no new blob is written from this call

  @PD-GIT-HASH-OBJECT-01-2
  Scenario: Approved hash_object writes a blob from a path
    Given a local repository with a reachable HEAD and a regular file
    When hash_object is called with granted approval
    Then git hash-object -w -- <path> runs
    And a blob object exists for that file content
    And HEAD oid is unchanged
    And no --literally, --stdin-paths, --no-filters, reset --hard, fetch, or push runs

  @PD-GIT-HASH-OBJECT-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When hash_object is called with an empty path or option-like extra names such as --literally or --stdin-paths
    Then the call fails without writing a blob
    And HEAD stays unchanged
