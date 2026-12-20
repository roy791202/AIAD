Feature: Approval-gated GitWritePort.sparse_checkout_set
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SPARSE-SET-01-1
  Scenario: Denied approval does not rewrite sparse patterns
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_set is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/info/sparse-checkout stays unchanged

  @PD-GIT-SPARSE-SET-01-2
  Scenario: Approved sparse_checkout_set records one cone directory
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_set is called with granted approval for directory docs
    Then the sparse-checkout file lists docs
    And no fetch, --stdin, --force, or push runs

  @PD-GIT-SPARSE-SET-01-3
  Scenario: Empty, option-like, and parent pathspecs fail honestly
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_set is called with an empty path, --stdin, -f, or ..
    Then the call fails without rewriting sparse patterns
