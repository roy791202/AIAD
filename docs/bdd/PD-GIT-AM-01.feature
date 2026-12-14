Feature: Approval-gated GitWritePort.apply_mailbox
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-AM-01-1
  Scenario: Denied approval does not apply a mailbox
    Given a valid mbox from format-patch of one commit
    When apply_mailbox is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD and the worktree stay unchanged

  @PD-GIT-AM-01-2
  Scenario: Approved am applies one mailbox commit
    Given a valid mbox from format-patch of one commit
    When apply_mailbox is called with granted approval
    Then a new commit with that changeset is on HEAD
    And no --3way / --skip / --abort / --keep-cr / rebase / push runs as this method

  @PD-GIT-AM-01-3
  Scenario: Missing mbox, dirty overwrite, and option-like paths fail honestly
    Given a local repository
    When apply_mailbox is called for a missing path, empty mbox, -i, --3way, or option-like names
    Then the call fails without mutating HEAD
    And an in-progress am is not left behind on invalid input
