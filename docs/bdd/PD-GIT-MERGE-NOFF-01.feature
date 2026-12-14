Feature: Approval-gated GitWritePort.merge_no_ff
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-MERGE-NOFF-01-1
  Scenario: Denied approval does not start a no-ff merge
    Given a local source branch that is not an ancestor of HEAD
    When merge_no_ff is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, MERGE_HEAD, and the worktree stay unchanged

  @PD-GIT-MERGE-NOFF-01-2
  Scenario: Approved no-ff merge prepares a merge without committing
    Given a local source branch with a commit not in HEAD
    When merge_no_ff is called with granted approval
    Then git merge --no-commit --no-ff -- <source> stages a merge
    And no merge commit is created, and no push / rebase / -X / --squash / --ff-only runs

  @PD-GIT-MERGE-NOFF-01-3
  Scenario: Missing source, same-as-HEAD, and option-like names fail honestly
    Given a local repository
    When merge_no_ff is called with a missing branch, HEAD itself, empty name, or names like -X / --squash / --ff-only
    Then the call fails without writing MERGE_HEAD
    And occupying merge/rebase/cherry-pick/revert fails as OPERATION_IN_PROGRESS
