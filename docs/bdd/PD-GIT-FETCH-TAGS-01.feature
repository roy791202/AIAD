Feature: Approval-gated GitWritePort.fetch_tags
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-FETCH-TAGS-01-1
  Scenario: Denied approval does not fetch tags
    Given a repository with a named remote that has a tag
    When fetch_tags is called with GitWriteApproval denied
    Then the call fails as permission denied
    And FETCH_HEAD is not created
    And no tags are created

  @PD-GIT-FETCH-TAGS-01-2
  Scenario: Approved fetch_tags updates tags without force
    Given a file:// bare remote that has a tag
    And a local tag that already exists
    When fetch_tags is called with granted approval
    Then new tags appear
    And HEAD, the worktree, and existing local tags stay unrewritten
    And the command is git fetch --tags -- <remote> only
    And empty remote defaults to origin

  @PD-GIT-FETCH-TAGS-01-3
  Scenario: Unknown remotes and option-like names fail honestly
    Given a local repository
    When fetch_tags is called for a missing remote, --force, or -f
    Then the call fails without creating remotes
    And no fetch, prune, or tag rewrite runs
