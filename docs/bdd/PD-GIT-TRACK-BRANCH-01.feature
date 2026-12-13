Feature: Approval-gated GitWritePort.create_tracking_branch
  Background:
    Given a local git repository with a remote-tracking ref and GitWritePort adapters

  @PD-GIT-TRACK-BRANCH-01-1
  Scenario: Denied approval does not create a tracking branch
    Given origin/main exists and local feature does not
    When GitWritePort.create_tracking_branch is called with GitWriteApproval denied
    Then the call fails as permission denied
    And no local branch is created and HEAD stays unchanged

  @PD-GIT-TRACK-BRANCH-01-2
  Scenario: Approved track creates a local branch with upstream
    Given origin/main exists and local feature does not
    When GitWritePort.create_tracking_branch is called with granted approval
    Then local feature exists at the same OID as origin/main
    And its upstream is origin/main
    And HEAD and the worktree do not switch
    And the command is git branch --track -- <local> <remote-ref>
    And no fetch, pull, checkout, switch, or -f runs

  @PD-GIT-TRACK-BRANCH-01-3
  Scenario: Missing remote-ref, duplicates, and option-like names fail honestly
    Given origin/main exists
    When GitWritePort.create_tracking_branch is called with ghost, existing local, empty, --track, -f, or +refspec names
    Then the call fails without creating a branch
    And GitWritePort.create_tracking_branch with empty local or remote_ref fails without mutation
    And host git_write_branch_track may resolve empty local without this scenario asserting Port success
