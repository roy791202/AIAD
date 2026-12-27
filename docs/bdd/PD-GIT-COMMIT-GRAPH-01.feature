Feature: Approval-gated GitWritePort.commit_graph_write
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-COMMIT-GRAPH-01-1
  Scenario: Denied approval does not write a commit-graph
    Given a repository with at least one commit and no commit-graph file
    When commit_graph_write is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/objects/info/commit-graph is still absent

  @PD-GIT-COMMIT-GRAPH-01-2
  Scenario: Approved commit_graph_write writes the graph without rewriting history
    Given a local repository with commits
    When commit_graph_write is called with granted approval
    Then git commit-graph write -- runs
    And a commit-graph file exists under .git/objects/info or .git/objects/info/commit-graphs
    And HEAD oid is unchanged
    And no --changed-paths, --split=replace, --force, filter-branch, rebase, reset --hard, fetch, or push runs

  @PD-GIT-COMMIT-GRAPH-01-3
  Scenario: Missing repos and option-like paths fail honestly
    Given no valid git repository at the given path
    When commit_graph_write is called with an empty path or option-like extra names such as --force or --split
    Then the call fails without writing a commit-graph
    And HEAD stays unchanged
