Feature: Approval-gated GitWritePort.amend
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-AMEND-01-1
  Scenario: Denied approval does not amend
    Given a repository with at least one commit and a staged change
    When amend is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD stays the original commit

  @PD-GIT-AMEND-01-2
  Scenario: Approved amend rewrites only the latest local commit
    Given a repository with at least one commit and a staged change
    When amend is called with granted approval and a non-empty message
    Then git commit --amend --file=- replaces HEAD with a new commit
    And no push, --force, --no-verify skip of hooks as a hidden default, or rebase runs

  @PD-GIT-AMEND-01-3
  Scenario: Empty HEAD, empty message, and --amend-as-option fail honestly
    Given a repository with no commits, or an empty message, or message starting with -
    When amend is called
    Then the call fails without creating a commit
    And no force push runs
