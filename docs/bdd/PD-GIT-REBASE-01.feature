Feature: Approval-gated GitWritePort.rebase
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REBASE-01-1
  Scenario: Denied approval does not rebase
    Given a local upstream branch
    When rebase is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD and the worktree stay unchanged

  @PD-GIT-REBASE-01-2
  Scenario: Approved rebase replays onto a local upstream
    Given a local upstream branch
    When rebase is called with granted approval
    Then the current branch is replayed onto that upstream
    And no -i, --interactive, --onto, or push runs

  @PD-GIT-REBASE-01-3
  Scenario: Missing upstream, dirty overwrite, and option-like names fail honestly
    Given a local repository
    When rebase is called for a missing name, -i, --onto, or a remote-like name
    Then the call fails without rewriting HEAD
