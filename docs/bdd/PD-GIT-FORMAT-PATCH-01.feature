Feature: Approval-gated GitWritePort.format_patch
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-FORMAT-PATCH-01-1
  Scenario: Denied approval does not write a patch file
    Given a reachable local commit oid and an empty dest directory
    When format_patch is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest stays empty and HEAD stays unchanged

  @PD-GIT-FORMAT-PATCH-01-2
  Scenario: Approved format-patch writes one numbered patch
    Given a reachable local commit oid and an empty dest directory inside the repo
    When format_patch is called with granted approval
    Then dest contains exactly one *.patch for that oid
    And HEAD, the worktree, and refs stay unchanged
    And no --stdout mixed with -o, no --force, no cover-letter

  @PD-GIT-FORMAT-PATCH-01-3
  Scenario: Missing oid, existing dest files, and option-like dest fail honestly
    Given a local repository
    When format_patch is called for a missing oid, -o, --stdout, dest containing .git, or a non-empty dest
    Then the call fails without creating or overwriting files
    And no git am / apply / push runs
