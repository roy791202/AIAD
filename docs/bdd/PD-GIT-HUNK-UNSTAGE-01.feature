Feature: Approval-gated GitWritePort.unstage_hunk
  Background:
    Given a local git repository with a staged text hunk and GitWritePort adapters

  @PD-GIT-HUNK-UNSTAGE-01-1
  Scenario: Denied approval does not unstage a hunk
    Given one staged text hunk
    When GitWritePort.unstage_hunk is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the index and worktree stay unchanged

  @PD-GIT-HUNK-UNSTAGE-01-2
  Scenario: Approved unstage reverses one cached hunk
    Given one staged matching text hunk and content hash
    When GitWritePort.unstage_hunk is called with granted approval
    Then that hunk is unstaged
    And the worktree file is unchanged
    And the command is git apply --cached --reverse --check - then git apply --cached --reverse -
    And no commit, push, add -A, reset --hard, or force runs

  @PD-GIT-HUNK-UNSTAGE-01-3
  Scenario: Drift, binary, in-progress, and option-like paths fail honestly
    Given a truncated, binary, renamed, empty, or drifted patch, or unmerged paths, or path ., .., or -flag
    When GitWritePort.unstage_hunk is called
    Then the call fails without mutating the index or worktree
    And GitWritePort.unstage_hunk with empty path or patch fails without mutation
    And host git_write_hunk_unstage may not guess hunk positions without this scenario asserting Port success
