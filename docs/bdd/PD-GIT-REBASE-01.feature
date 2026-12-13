Feature: Approval-gated GitWritePort.rebase
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REBASE-01-1
  Scenario: Denied approval does not rebase
    Given current HEAD has commits not in a local upstream branch
    When rebase is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD and the worktree stay unchanged

  @PD-GIT-REBASE-01-2
  Scenario: Approved non-interactive rebase replays onto a local upstream
    Given current HEAD has commits not in a local upstream branch
    When rebase is called with granted approval
    Then git rebase -- <upstream> replays those commits onto the upstream
    And no -i, --interactive, --onto, push, or force runs

  @PD-GIT-REBASE-01-3
  Scenario: Missing upstream, dirty overwrite, and option-like names fail honestly
    Given a local repository
    When rebase is called for a missing ref, -i, --onto, or an option-like name
    Then the call fails without rewriting HEAD
