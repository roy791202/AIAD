Feature: Approval-gated GitWritePort.bundle_verify
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-BUNDLE-VERIFY-01-1
  Scenario: Denied approval does not verify a bundle
    Given a readable git bundle file
    When bundle_verify is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the worktree, and the bundle file stay unchanged

  @PD-GIT-BUNDLE-VERIFY-01-2
  Scenario: Approved bundle verify reports a valid HEAD-only bundle
    Given a git bundle created from this repo HEAD
    When bundle_verify is called with granted approval
    Then the call succeeds
    And HEAD and the worktree stay unchanged
    And no unbundle, fetch, or clone runs

  @PD-GIT-BUNDLE-VERIFY-01-3
  Scenario: Missing file, truncated bundle, and option-like paths fail honestly
    Given a local repository
    When bundle_verify is called for a missing path, truncated file, -, or --all
    Then the call fails without mutating HEAD
