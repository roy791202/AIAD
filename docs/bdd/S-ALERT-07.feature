Feature: The monitor works safely in the folder the Owner works in
  As the Owner,
  I want the monitor to use the board in my main working folder without getting in the way of git,
  so that it never judges old data, never blocks my updates and never loses what it must remember.

  # Source: 03-architecture.md §3.4, 07-tasks.md T21-T24. Owner decision 2026-12-24: use the main working folder.
  # "main on GitHub" is origin/main. "The last commit" is HEAD of the working folder.
  # The monitor's marks are changes to docs/board.json that are not committed.

  Background:
    Given the project folder is a git working folder on branch "main"
    And the monitor is on, in write mode, with a usable baseline

  # --- T21: only judge a current board, never change git ---

  @S-ALERT-07-1
  Scenario Outline: A board that is behind main is not judged
    Given <state>
    When the program is launched
    Then the run <result>
    And when it did not judge the local board, that board is not written, no message about its cards is sent, and the last-run record says why

    Examples:
      | state                                                  | result                                                 |
      | the last commit has the same board as main on GitHub   | judges the cards                                       |
      | main on GitHub is newer but its board is the same      | judges the cards                                       |
      | main on GitHub has a different board                   | exits with code 6 and says the board is out of date    |
      | main on GitHub cannot be read or takes too long        | exits with code 2 and says it cannot tell              |

  @S-ALERT-07-2
  Scenario Outline: A folder that is not a plain copy of main is not judged
    Given <state>
    When the program is launched
    Then the run exits with code 5 and names the reason
    And no card is judged or written and no message is sent

    Examples:
      | state                                              |
      | another branch is checked out                      |
      | no branch is checked out                           |
      | main has a local commit that is not on GitHub      |
      | a merge or rebase is not finished                  |
      | the project folder is not the top of a git folder  |

  @S-ALERT-07-3
  Scenario: The monitor never changes the Owner's git work
    Given files with uncommitted changes, staged changes and other branches
    When the program is launched and marks a card
    Then branch, commits, staged changes and every file other than the board and the monitor's own files are unchanged
    And only the local record of where main on GitHub is may have moved
    And when the branch or the last commit changes while a run is judging, that run writes nothing more

  # --- T22: facts that must not be lost ---

  @S-ALERT-07-4
  Scenario Outline: A Red start time survives losing the light
    Given the monitor set card "T-1" to Red at 03:00 and remembers it
    And the board was put back to the last commit, so "T-1" has no light from the monitor
    And <signals>
    When the program is launched at 03:30
    Then the light of "T-1" is <light>
    And the remembered Red start is <start>

    Examples:
      | signals                               | light                 | start |
      | the same stall still goes on          | Red, with one monitor note | 03:00 |
      | GitHub cannot be read for "T-1"       | not set by this run   | 03:00 |
      | "T-1" was updated on main since then  | as it is on main      | gone  |

  @S-ALERT-07-5
  Scenario: A new stall is a new event
    Given a remembered Red start of 03:00 for "T-1"
    And "T-1" made progress and then stalled again
    When the monitor sets "T-1" to Red at 09:00
    Then the remembered Red start is 09:00

  @S-ALERT-07-6
  Scenario Outline: Without a usable memory the run stops
    Given the monitor's memory file is <problem>
    When the program is launched
    Then the run exits with code 1 and names the file
    And nothing is judged, sent or written, and the file is left as it is

    Examples:
      | problem                            |
      | missing although the monitor is on |
      | not readable                       |
      | written in an unknown format       |

  # --- T23: the Owner puts the board back so git can update ---

  @S-ALERT-07-7
  Scenario: Putting the board back removes only the monitor's marks
    Given the only uncommitted changes in the board were made by the monitor
    When the Owner runs the restore command
    Then a backup of the board is kept
    And the board is the same as in the last commit
    And the monitor still remembers everything it must not lose
    And branch, commits, staged changes and all other files are unchanged
    And the Owner is told to update main next

  @S-ALERT-07-8
  Scenario Outline: Changes by a person stop the restore
    Given the board has marks of the monitor and <change>
    When the Owner runs the restore command
    Then it stops with a failure and names the cards or fields
    And the board is unchanged

    Examples:
      | change                                          |
      | a person changed the status of another card     |
      | a person added a note to a card with a mark     |
      | a person changed a light after the monitor did  |
      | a person added or removed a card                |
      | the board has staged changes                    |
      | the board is not valid JSON                     |

  @S-ALERT-07-9
  Scenario: A dry run shows what would be put back
    Given the board has marks of the monitor
    When the Owner runs the restore command as a dry run
    Then every mark that would be removed is listed, and every change by a person if there is one
    And no file is changed and no backup is made

  # --- T24: keep watching while the local board is out of date ---

  @S-ALERT-07-10
  Scenario: An out-of-date board does not stop the watching
    Given main on GitHub has a different board than the last commit
    And on main an In Progress card is past the severe threshold
    When the program is launched
    Then the card is judged from the board on main and recorded with the light and the reason
    And the local board is not changed, no FIX card is opened and no message about its cards is sent
    And the run exits with code 6 and the last-run record says it judged main, read only, and names the commit

  @S-ALERT-07-11
  Scenario Outline: The result tells what was judged
    Given <state>
    When the program is launched
    Then the exit code is <code> and the last-run record says <judged>

    Examples:
      | state                                                             | code | judged                         |
      | the local board is current                                        | 0    | local board                    |
      | the local board is out of date                                    | 6    | main, read only                |
      | the local board is out of date and GitHub cannot be read for a card | 6    | main, read only, degraded      |
      | the local board is out of date and the board on main is not usable | 2    | nothing                        |
      | another branch is checked out                                     | 5    | nothing                        |

  @S-ALERT-07-12
  Scenario: A Red start seen on main is kept after the update
    Given write mode, and a read-only run at 03:00 that judged card "T-1" on main as Red
    And the Owner updated the local board at 08:00 and "T-1" is unchanged on main
    When the program is launched at 08:15
    Then "T-1" is set to Red on the local board
    And its remembered Red start is 03:00
