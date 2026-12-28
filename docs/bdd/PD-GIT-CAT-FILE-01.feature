Feature: Approval-gated GitWritePort.cat_file
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-CAT-FILE-01-1
  Scenario: Denied approval does not run cat-file
    Given a local repository with a reachable HEAD oid
    When cat_file is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And no object is unpacked to the worktree

  @PD-GIT-CAT-FILE-01-2
  Scenario: Approved cat_file reports object type without dumping all objects
    Given a local repository with a reachable HEAD oid
    When cat_file is called with granted approval
    Then git cat-file -t -- <oid> runs
    And the returned type is blob, tree, commit, or tag
    And HEAD oid is unchanged
    And no --batch-all-objects, --batch-check, -p worktree write, reset --hard, fetch, or push runs

  @PD-GIT-CAT-FILE-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When cat_file is called with an empty oid or option-like extra names such as --batch-all-objects or --textconv
    Then the call fails without writing worktree files
    And HEAD stays unchanged
