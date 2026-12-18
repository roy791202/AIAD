Feature: Approval-gated GitWritePort.bundle_create
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-BUNDLE-CREATE-01-1
  Scenario: Denied approval does not write a bundle
    Given HEAD exists and a missing dest path inside the repo
    When bundle_create is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest is not created and refs stay unchanged

  @PD-GIT-BUNDLE-CREATE-01-2
  Scenario: Approved bundle create writes one bundle of HEAD
    Given HEAD exists and a missing dest path inside the repo
    When bundle_create is called with granted approval
    Then dest is a git bundle that contains HEAD
    And refs and the worktree stay unchanged
    And no --all / --tags / --force / clone / fetch / push runs

  @PD-GIT-BUNDLE-CREATE-01-3
  Scenario: Unborn HEAD, existing dest, and option-like dest fail honestly
    Given a local repository
    When bundle_create is called with unborn HEAD, existing dest, --all, -f, or dest containing .git
    Then the call fails without creating or overwriting files
