Feature: Work that stalls before it reaches main is noticed
  As the Owner,
  I want the monitor to watch task branches and open pull requests,
  so that work that stops halfway is noticed even though the board on main still shows it as not started.

  # Source: 01-requirements.md scenario 1, 03-architecture.md §3.5, 07-tasks.md T25-T28.
  # Owner decision 2026-12-24 (OQ-R10): watch task branches and open PRs.
  # "Activity" is the latest of: last commit, last pull request update, a CI run in progress.
  # Thresholds are the configured ones: without a pull request as In Progress (120/240 minutes),
  #   with an open pull request as In Review (240/720 minutes). Boundaries are inclusive.

  Background:
    Given the monitor is on with a usable baseline
    And "PD-DEMO-01" is a Backlog Task on the board of main

  # --- T25: which branches there are, and whose they are ---

  @S-ALERT-08-1
  Scenario Outline: Work is seen wherever it was committed
    Given the last commit for "PD-DEMO-01" is <where>
    When the branches are read
    Then the branch is listed for "PD-DEMO-01" with the time of that commit

    Examples:
      | where                                                  |
      | on a local branch that was never pushed                |
      | on a local branch checked out in another worktree      |
      | only on GitHub                                         |
      | on GitHub, newer than the local branch of that name    |

  @S-ALERT-08-2
  Scenario Outline: A branch belongs to a Task only when that is certain
    Given a branch named <branch> and <pr>
    When the branches are read
    Then it belongs to <task>

    Examples:
      | branch                              | pr                                              | task                       |
      | feature/pd-demo-01-add-button       | no pull request                                 | PD-DEMO-01                 |
      | claude/pd-demo-01-dbea61            | no pull request                                 | PD-DEMO-01                 |
      | claude/funny-name-9a2e48            | an open pull request titled "feat: x [PD-DEMO-01]" | PD-DEMO-01              |
      | feature/pd-demo-012-other           | no pull request                                 | no Task, recorded only     |
      | worktree-agent-a795c429c152e40af    | no pull request                                 | no Task, recorded only     |
      | docs/pd-demo-01-and-pd-demo-02      | no pull request                                 | no Task, recorded only     |
      | feature/pd-demo-01-x                | an open pull request titled "PD-DEMO-02"        | no Task, recorded only     |

  @S-ALERT-08-3
  Scenario: Reading branches changes nobody's work
    Given several worktrees with uncommitted changes and staged changes
    When the branches are read
    Then every branch, commit, staged change and file is unchanged
    And only the monitor's own copy of the branch positions on GitHub is updated
    And a branch that no longer exists on GitHub is not counted as being there

  # --- T26: pull requests, and what is left out ---

  @S-ALERT-08-4
  Scenario Outline: Finished work is not reported
    Given a branch for "PD-DEMO-01" whose last activity is far past every threshold
    And <state>
    When the program is launched
    Then nothing is reported for "PD-DEMO-01"

    Examples:
      | state                                                             |
      | its pull request was squash-merged and the branch still exists    |
      | its pull request was closed without merging                       |
      | another branch of the same Task was merged                        |
      | the Task is Done on main                                          |
      | the last activity is before the baseline                          |
      | the board already judges this card                                |

  @S-ALERT-08-5
  Scenario Outline: Without GitHub nothing is decided about branches
    Given a branch for "PD-DEMO-01" that has an open pull request
    And <problem>
    When the program is launched
    Then no branch is reported as stalled or as having no pull request
    And the earlier result is kept and marked as not refreshed
    And no message is sent and the run is reported as degraded

    Examples:
      | problem                                                 |
      | the pull requests cannot be read                        |
      | the branches on GitHub cannot be fetched, but main can  |

  @S-ALERT-08-6
  Scenario Outline: The latest sign of activity counts
    Given a branch for "PD-DEMO-01" with an open pull request
    And the last commit was 800 minutes ago
    And <other>
    When the program is launched
    Then the time without activity is <idle>

    Examples:
      | other                                                       | idle        |
      | the pull request was last updated 800 minutes ago           | 800 minutes |
      | the pull request was last updated 30 minutes ago            | 30 minutes  |
      | a CI run is in progress                                     | 0 minutes   |
      | a second branch of the Task has a commit 10 minutes ago     | 10 minutes  |

  # --- T27: judge and show ---

  @S-ALERT-08-7
  Scenario Outline: Thresholds follow the stage of the work
    Given a branch for "PD-DEMO-01" with <pr> and no activity for <minutes> minutes
    When the program is launched
    Then the result for "PD-DEMO-01" is <result>

    Examples:
      | pr                     | minutes | result |
      | no pull request        | 119     | normal |
      | no pull request        | 120     | Yellow |
      | no pull request        | 239     | Yellow |
      | no pull request        | 240     | Red    |
      | an open pull request   | 239     | normal |
      | an open pull request   | 240     | Yellow |
      | an open pull request   | 719     | Yellow |
      | an open pull request   | 720     | Red    |

  @S-ALERT-08-8
  Scenario: Stalled branches are shown beside the board, not on it
    Given a stalled branch for "PD-DEMO-01"
    When the program is launched
    Then the result file lists the Task, the branch, the pull request if any, the time without activity and the light
    And the last-run record and the schedule status show how many are stalled
    And no card on the board is changed

  @S-ALERT-08-9
  Scenario: Branches are watched while the local board is out of date
    Given the local board is behind main
    And a stalled branch for "PD-DEMO-01"
    When the program is launched
    Then the branch is still judged against the board on main
    And the exit code is still the one for an out-of-date board

  # --- T28: tell the Owner ---

  @S-ALERT-08-10
  Scenario: One stall gives one Telegram
    Given Telegram is on, in observe or write mode
    And the branch for "PD-DEMO-01" has been Red for 60 minutes
    When the program is launched three times
    Then one message is sent, naming the Task, the branch, the time without activity and the pull request if any
    And it says "CI is green, waiting for you to merge" when that is so, and "no activity" otherwise
    And it is sent as well while the local board is out of date
    And after new activity and another stall, one more message is sent

  @S-ALERT-08-11
  Scenario Outline: No Telegram when it is not due
    Given the branch for "PD-DEMO-01" is <state>
    When the program is launched
    Then no message is sent for it

    Examples:
      | state                                       |
      | Yellow                                      |
      | Red for 59 minutes                          |
      | Red for 60 minutes, with Telegram off       |
      | Red in an earlier result, GitHub unreadable |

  @S-ALERT-08-12
  Scenario: A failed message is tried again
    Given a message for "PD-DEMO-01" is due and Telegram cannot be reached
    When the program is launched
    Then the event is not recorded as sent and the run is reported as degraded
    And the next run tries again
