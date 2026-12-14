Feature: Approval-gated GitWritePort.ls_remote
  Background:
    Given GitWritePort adapters

  @PD-GIT-LS-REMOTE-01-1
  Scenario: Denied approval does not contact the remote
    Given a local remote named origin
    When ls_remote is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the worktree, and remote-tracking refs stay unchanged

  @PD-GIT-LS-REMOTE-01-2
  Scenario: Approved ls-remote lists remote refs without fetching
    Given a reachable local remote named origin
    When ls_remote is called with granted approval
    Then the call returns the remote ref names
    And no fetch / prune / pull / push / merge / checkout runs
    And HEAD, the worktree, and remote-tracking refs stay unchanged

  @PD-GIT-LS-REMOTE-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a local repository
    When ls_remote is called for a missing remote, empty name, -f, or --mirror
    Then the call fails without mutating refs
    And no remote is created
