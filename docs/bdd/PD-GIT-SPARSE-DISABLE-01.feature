Feature: Approval-gated GitWritePort.sparse_checkout_disable
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SPARSE-DISABLE-01-1
  Scenario: Denied approval does not disable sparse-checkout
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_disable is called with GitWriteApproval denied
    Then the call fails as permission denied
    And core.sparseCheckout stays true

  @PD-GIT-SPARSE-DISABLE-01-2
  Scenario: Approved sparse_checkout_disable restores a full worktree
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_disable is called with granted approval
    Then core.sparseCheckout is false
    And no fetch, clone, --force, or reset --hard runs

  @PD-GIT-SPARSE-DISABLE-01-3
  Scenario: --force and option-like extras fail honestly
    Given a local repository
    When sparse_checkout_disable is called with --force or -f
    Then the call fails without extra checkout flags
