Feature: Approval-gated GitWritePort.fetch
  Background:
    Given a local git repository with a remote and GitWritePort adapters

  @PD-GIT-FETCH-01-1
  Scenario: Denied approval does not fetch
    Given a repository with remote origin
    When fetch is called with GitWriteApproval denied
    Then the call fails as permission denied
    And remote-tracking refs and HEAD stay unchanged

  @PD-GIT-FETCH-01-2
  Scenario: Approved fetch updates remote-tracking refs only
    Given a repository with remote origin
    When fetch is called with a valid remote and granted approval
    Then remote-tracking refs update
    And HEAD and the worktree do not move
    And local branches and tags are not created or fast-forwarded by a src:dst refspec
    And the command is git fetch --no-prune -- remote [refspec]
    And no merge, pull, rebase, checkout, prune, or force runs

  @PD-GIT-FETCH-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a repository with remote origin
    When GitWritePort.fetch is called with ghost, --force, a plus refspec, --prune, or a src:dst whose destination is not a case-sensitive prefix of refs/remotes/origin/
    Then the call fails without mutating refs
    And GitWritePort.fetch with an empty remote fails without mutating refs
    And host git_write_fetch may resolve an empty remote to origin without this scenario asserting Port success
