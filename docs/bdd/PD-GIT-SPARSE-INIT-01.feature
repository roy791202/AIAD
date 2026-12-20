Feature: Approval-gated GitWritePort.sparse_checkout_init
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SPARSE-INIT-01-1
  Scenario: Denied approval does not enable sparse-checkout
    Given a repository with a full worktree
    When sparse_checkout_init is called with GitWriteApproval denied
    Then the call fails as permission denied
    And core.sparseCheckout stays unset or false

  @PD-GIT-SPARSE-INIT-01-2
  Scenario: Approved sparse_checkout_init enables cone mode
    Given a repository with a full worktree
    When sparse_checkout_init is called with granted approval
    Then git sparse-checkout is enabled in cone mode
    And no fetch, clone, --force, --no-cone, or push runs

  @PD-GIT-SPARSE-INIT-01-3
  Scenario: Option-like flags and --no-cone fail honestly
    Given a local repository
    When sparse_checkout_init is called with --force, -f, or --no-cone
    Then the call fails without enabling sparse-checkout
