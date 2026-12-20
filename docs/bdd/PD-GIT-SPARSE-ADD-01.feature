Feature: Approval-gated GitWritePort.sparse_checkout_add
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SPARSE-ADD-01-1
  Scenario: Denied approval does not add a cone directory
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_add is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/info/sparse-checkout stays unchanged

  @PD-GIT-SPARSE-ADD-01-2
  Scenario: Approved sparse_checkout_add appends one cone directory
    Given a repository with cone sparse-checkout already enabled for docs
    When sparse_checkout_add is called with granted approval for directory crates
    Then the sparse-checkout file still lists docs and also lists crates
    And no fetch, --stdin, --force, set-replace, or push runs

  @PD-GIT-SPARSE-ADD-01-3
  Scenario: Empty, option-like, and parent pathspecs fail honestly
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_add is called with an empty path, --stdin, -f, or ..
    Then the call fails without rewriting sparse patterns
