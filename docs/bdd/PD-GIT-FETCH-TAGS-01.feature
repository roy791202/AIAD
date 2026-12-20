Feature: Approval-gated GitWritePort.fetch_tags
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-FETCH-TAGS-01-1
  Scenario: Denied approval does not fetch tags
    Given a repository with remote origin
    When fetch_tags is called with GitWriteApproval denied
    Then the call fails as permission denied
    And no FETCH_HEAD is written and no tags are created

  @PD-GIT-FETCH-TAGS-01-2
  Scenario: Approved fetch_tags updates tags without force
    Given a repository with remote origin that has a new tag
    When fetch_tags is called with granted approval
    Then git fetch --tags -- origin runs
    And HEAD, the worktree, and existing tags stay unrewritten
    And no --force, +refspec, --prune-tags, merge, or pull runs

  @PD-GIT-FETCH-TAGS-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a local repository
    When fetch_tags is called with a missing remote or --force or -f
    Then the call fails without creating remotes or rewriting tags
