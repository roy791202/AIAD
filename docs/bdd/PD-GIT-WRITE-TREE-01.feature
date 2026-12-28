Feature: Approval-gated GitWritePort.write_tree
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-WRITE-TREE-01-1
  Scenario: Denied approval does not write a tree object
    Given a local repository whose index has at least one blob
    When write_tree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD oid is unchanged
    And no new tree object is written from this call

  @PD-GIT-WRITE-TREE-01-2
  Scenario: Approved write_tree writes a tree from the index
    Given a local repository whose index has at least one blob
    When write_tree is called with granted approval
    Then git write-tree -- runs
    And a tree object exists for the current index
    And HEAD oid is unchanged
    And no --missing-ok, --prefix, commit, reset --hard, fetch, or push runs

  @PD-GIT-WRITE-TREE-01-3
  Scenario: Missing repos and option-like extra names fail honestly
    Given no valid git repository at the given path
    When write_tree is called with an empty path or option-like extra names such as --missing-ok or --prefix
    Then the call fails without writing a tree
    And HEAD stays unchanged
