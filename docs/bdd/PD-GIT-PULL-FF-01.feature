Feature: Approval-gated GitWritePort.pull_ff_only
  Background:
    Given a local git repository with a remote and GitWritePort adapters

  @PD-GIT-PULL-FF-01-1
  Scenario: Denied approval does not pull
    Given a fast-forwardable origin
    When pull_ff_only is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD stays unchanged

  @PD-GIT-PULL-FF-01-2
  Scenario: Approved ff-only pull fast-forwards HEAD
    Given origin is a fast-forward of HEAD
    When pull_ff_only is called with a valid remote and granted approval
    Then HEAD fast-forwards to the remote branch
    And no merge commit is created
    And the command is git pull --ff-only --no-autostash -- remote [branch]
    And no --rebase, --no-ff, or force runs

  @PD-GIT-PULL-FF-01-3
  Scenario: Diverged histories, dirty overwrites, and option-like names fail honestly
    Given a diverged or dirty worktree, or names like --rebase / --no-ff / ghost
    And merge.autostash may be true
    When pull_ff_only is called
    Then the call fails without rewriting history
    And local files stay intact with no autostash
    And a plus-prefixed refspec in the branch slot fails without mutation
    And empty remotes fail the same way
