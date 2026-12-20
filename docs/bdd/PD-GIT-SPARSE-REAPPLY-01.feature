Feature: Approval-gated GitWritePort.sparse_checkout_reapply
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SPARSE-REAPPLY-01-1
  Scenario: Denied approval does not reapply sparse patterns
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_reapply is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD and the worktree stay unchanged

  @PD-GIT-SPARSE-REAPPLY-01-2
  Scenario: Approved sparse_checkout_reapply reapplies cone patterns
    Given a repository with cone sparse-checkout already enabled
    When sparse_checkout_reapply is called with granted approval
    Then git sparse-checkout reapply runs
    And no fetch, --force, disable, or reset --hard runs

  @PD-GIT-SPARSE-REAPPLY-01-3
  Scenario: --force and option-like extras fail honestly
    Given a local repository
    When sparse_checkout_reapply is called with --force or -f
    Then the call fails without extra checkout flags
