Feature: Approval-gated GitWritePort.archive
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-ARCHIVE-01-1
  Scenario: Denied approval does not write an archive
    Given a reachable local tree-ish and a missing dest path inside the repo
    When archive is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest is not created and HEAD stays unchanged

  @PD-GIT-ARCHIVE-01-2
  Scenario: Approved archive writes one tar file
    Given a reachable local tree-ish and a missing dest path inside the repo
    When archive is called with granted approval
    Then dest is a non-empty tar
    And HEAD, the worktree, and the index stay unchanged
    And no --format=zip / --remote / --exec / overwrite of an existing dest runs

  @PD-GIT-ARCHIVE-01-3
  Scenario: Missing oid, existing dest, and option-like paths fail honestly
    Given a local repository
    When archive is called for a missing oid, existing dest, -o, --remote, or dest containing .git
    Then the call fails without creating or overwriting files
    And no clone / fetch / push runs
