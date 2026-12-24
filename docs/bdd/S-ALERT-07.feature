Feature: A separate monitor board that follows main (PROPOSED, waiting for the Owner)
  As the Owner,
  I want the monitor to work on its own board, refreshed from main before every tick,
  so that it judges current data and never leaves changes in a folder I work in.

  # Source: 03-architecture.md §3.4, 07-tasks.md T21-T22. STATUS: proposed design for OQ-R2, not confirmed.
  #   Do not dispatch T21/T22 before the Owner confirms.
  # The monitor board is a file in a folder of its own. It is not a git checkout.

  Background:
    Given a monitor folder created by the monitor and set to follow "main"
    And the monitor is on, in write mode, with a usable baseline

  @S-ALERT-07-1
  Scenario: Every run starts from the board that is on main now
    Given main has a newer board than the last run saw
    When the program is launched
    Then cards are judged from the newer board
    And the last-run record names the commit of main that was used
    And nothing is committed or pushed and no file outside the monitor folder changes

  @S-ALERT-07-2
  Scenario Outline: If main cannot be read, the run stops and says so
    Given reading main <problem>
    When the program is launched
    Then the run exits with code 2 and names the problem
    And no card is judged and no message is sent
    And the monitor board stays exactly as the last run left it

    Examples:
      | problem                          |
      | fails because GitHub is down     |
      | fails because the token is unset |
      | takes longer than the limit      |
      | returns something that is not a board |

  @S-ALERT-07-3
  Scenario Outline: Only a folder of its own can be used
    Given the chosen folder is <folder>
    When the Owner creates the monitor folder there
    Then it is <result>
    And no file that was already there is changed

    Examples:
      | folder                               | result  |
      | a new path                           | created |
      | an empty folder                      | created |
      | a folder with files in it            | refused |
      | inside a git repository or worktree  | refused |

  @S-ALERT-07-4
  Scenario Outline: A mark stays while the same stall goes on
    Given the monitor set card "T-1" to Red at 03:00 for a stall
    And <change>
    When the program is launched at 03:30
    Then "T-1" is still Red with the same reason, one monitor note and a Red start of 03:00
    And its last real progress time is unchanged

    Examples:
      | change                                                       |
      | main did not change                                          |
      | main has a newer board, with "T-1" unchanged                 |
      | someone added a note to "T-1" on main without other progress |
      | GitHub answers for the board but not for the PR of "T-1"     |

  @S-ALERT-07-5
  Scenario Outline: A mark goes away when main shows the stall is over
    Given the monitor set card "T-1" to Red for a stall
    And on main <change>
    When the program is launched
    Then "T-1" on the monitor board is <result>
    And a later stall of "T-1" counts as a new event

    Examples:
      | change                          | result              |
      | "T-1" has a newer updatedAt     | shown as it is on main |
      | "T-1" moved to another status   | shown as it is on main |
      | "T-1" was removed               | gone                |

  @S-ALERT-07-6
  Scenario Outline: Without a usable record of marks the run stops
    Given the record of marks is <problem>
    When the program is launched
    Then the run exits with code 1 and names the record
    And nothing is judged, sent or written, and the record is left as it is

    Examples:
      | problem                             |
      | missing although the monitor is on  |
      | not readable                        |
      | written in an unknown format        |
