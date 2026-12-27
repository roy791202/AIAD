Feature: Approval-gated GitWritePort.remote_set_head
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REMOTE-SET-HEAD-01-1
  Scenario: Denied approval does not rewrite refs/remotes/<remote>/HEAD
    Given a repository with origin and refs/remotes/origin/HEAD pointing at origin/main
    When remote_set_head is called with GitWriteApproval denied
    Then the call fails as permission denied
    And refs/remotes/origin/HEAD still points at origin/main

  @PD-GIT-REMOTE-SET-HEAD-01-2
  Scenario: Approved remote_set_head points symbolic HEAD at one existing tracking branch
    Given a repository with origin/main and origin/next
    When remote_set_head is called with granted approval for origin and next
    Then git remote set-head -- origin next runs
    And refs/remotes/origin/HEAD is a symbolic ref to refs/remotes/origin/next
    And no -a, -d, --auto, fetch, pull, push, or checkout runs

  @PD-GIT-REMOTE-SET-HEAD-01-3
  Scenario: Missing remotes, missing tracking branches, and option-like names fail honestly
    Given a local repository with origin
    When remote_set_head is called with a missing remote, missing branch, empty names, -a, --auto, or -d
    Then the call fails without rewriting refs/remotes/origin/HEAD
    And unknown remotes are not created
