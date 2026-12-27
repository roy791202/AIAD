Feature: Approval-gated GitWritePort.repack
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REPACK-01-1
  Scenario: Denied approval does not repack objects
    Given a repository with loose objects
    When repack is called with GitWriteApproval denied
    Then the call fails as permission denied
    And those loose objects still exist

  @PD-GIT-REPACK-01-2
  Scenario: Approved repack packs loose objects and deletes redundant packs
    Given a local repository with at least one loose object and reachable HEAD
    When repack is called with granted approval
    Then git repack -d -- runs
    And HEAD remains reachable
    And no -a, -A, -f, -F, --unpack-unreachable=now, prune --expire=now, gc --prune=now, fetch, push, or reset --hard runs

  @PD-GIT-REPACK-01-3
  Scenario: Option-like extra arguments fail honestly
    Given a local repository
    When repack is called with option-like extra names such as -A, -f, --unpack-unreachable, or --force
    Then the call fails without deleting packs or objects
    And HEAD stays unchanged
