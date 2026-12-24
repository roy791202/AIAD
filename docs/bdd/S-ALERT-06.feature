Feature: Run the monitor from a Windows schedule, safely and only once switched on
  As the Owner,
  I want a program that Windows can start on a schedule, that runs one monitor tick and ends,
  that is off until I turn it on, never runs twice at the same time, and leaves cards that were
  last updated before I turned it on alone,
  so that the board is watched without me, without a burst of marks on old cards.

  # Source: 03-architecture.md §3.3 (locations, exit codes), 07-tasks.md T15-T18, 09-release-plan.md §3-§4
  # Decided 2026-12-24 (Owner): one tick per launch; alert_monitor.enabled is off by default; one instance;
  #   baseline time taken when turned on; token from the environment only; nothing is installed automatically.
  # Out of scope: UI, a resident service, more than one repository.
  # PENDING (07-tasks.md §8, not decided here): OQ-R1..OQ-R6.

  Background:
    Given a project folder that contains "docs/board.json"
    And the monitor is started with that folder given explicitly

  # --- T15: switch and baseline ---

  @S-ALERT-06-1
  Scenario: Turning the monitor on records the baseline time
    Given the monitor is off and has no baseline
    When the Owner turns the monitor on at "2027-01-05T09:00:00Z"
    Then the monitor is on and its baseline is "2027-01-05T09:00:00Z"
    And turning it on again at "2027-01-06T09:00:00Z" while it is on leaves the baseline unchanged
    And no card on the board is changed by turning it on

  @S-ALERT-06-2
  Scenario Outline: Only cards updated since the baseline are judged (boundary)
    Given the baseline is "2027-01-05T09:00:00Z"
    And an In Progress card last updated at <updated> that is past the severe threshold
    When a monitor tick runs
    Then the card is <result>

    Examples:
      | updated                     | result                 |
      | 2026-11-01T00:00:00Z        | left exactly as it was |
      | 2027-01-05T08:59:59Z        | left exactly as it was |
      | 2027-01-05T09:00:00Z        | set to Red             |
      | 2027-01-05T17:00:00+08:00   | set to Red             |
      | 2027-01-05T09:00:01Z        | set to Red             |

  @S-ALERT-06-3
  Scenario Outline: Without a usable baseline nothing is judged
    Given the monitor is on and its baseline is <problem>
    And the board has In Progress cards past the severe threshold
    When a monitor tick is attempted
    Then it stops and reports that the baseline is <problem>
    And no card is changed
    And the baseline is not created, repaired or replaced

    Examples:
      | problem                |
      | missing                |
      | not readable           |
      | not a time with offset |
      | later than now         |

  # --- T16: the program ---

  @S-ALERT-06-4
  Scenario Outline: One launch runs one tick, ends, and tells how it went
    Given the monitor is on with a usable baseline
    And <situation>
    When the program is launched once
    Then exactly one tick is attempted and the program ends by itself
    And the exit code is <code>
    And the last-run record holds the time, the exit code and a short reason

    Examples:
      | situation                                                      | code |
      | the board can be read and GitHub is not needed or is available | 0    |
      | a stale card needs GitHub and GitHub is unavailable            | 3    |
      | the board cannot be read                                       | 2    |

  @S-ALERT-06-5
  Scenario Outline: While switched off the program does nothing
    Given the switch "alert_monitor.enabled" is <switch>
    And the board has In Progress cards past the severe threshold
    When the program is launched
    Then the board is neither read nor written
    And nothing is asked of GitHub or any other service
    And the program says the monitor is off and exits with code 0

    Examples:
      | switch                      |
      | absent                      |
      | false                       |
      | turned off after being on   |

  @S-ALERT-06-6
  Scenario Outline: Unusable settings stop the run before the board is touched
    Given <problem>
    When the program is launched
    Then the program names the setting that is wrong and exits with code 1
    And the board is neither read nor written
    And nothing is asked of GitHub

    Examples:
      | problem                                                 |
      | no project folder is given                              |
      | the project folder is given as a relative path          |
      | an unknown command is given                             |
      | the configuration file does not exist                   |
      | the configuration file is not valid JSON                |
      | the switch is the text "true" instead of true           |
      | the switch is on and a threshold is missing             |
      | the switch is on and the baseline is missing or damaged |
      | the switch is on and the file has a field for a token   |

  # --- T17: unattended safety ---

  @S-ALERT-06-7
  Scenario: A second run leaves while another one is working
    Given one run of the monitor is still working on this project folder
    When the program is launched again for the same folder
    Then the second run exits with code 4 without waiting
    And the second run neither reads nor writes the board and asks nothing of GitHub
    And the first run finishes normally and its last-run record is kept

  @S-ALERT-06-8
  Scenario: A run that was killed does not block the next one
    Given a run of the monitor was ended by force while it was working
    When the program is launched again
    Then it runs a tick normally without any manual clean-up

  @S-ALERT-06-9
  Scenario: The GitHub token never leaves the environment (security)
    Given the GitHub token is set only in the environment of the account that runs the monitor
    When the program runs, whether GitHub answers, refuses the token or is unreachable
    Then the token appears in no output, last-run record, monitor file or board text
    And when the token is not set, the run is reported as degraded and names the missing variable

  # --- T18: the schedule ---

  @S-ALERT-06-10
  Scenario: Installing the schedule registers exactly one task
    Given the configuration is usable and no schedule is installed
    When the Owner installs the schedule with an interval
    Then one Windows task runs the program for this project folder at that interval
    And it runs as the current user, without raised rights and without a stored password
    And the task definition contains no token
    And installing again with another interval leaves one task, with the new interval
    And installing for a different project folder is refused while this one is installed

  @S-ALERT-06-11
  Scenario Outline: A dry run shows the change without making it
    Given the schedule is <before>
    When the Owner runs <action> as a dry run
    Then what would be done is shown, without any token
    And the schedule is still <before>

    Examples:
      | before        | action  |
      | not installed | install |
      | installed     | install |
      | installed     | remove  |

  @S-ALERT-06-12
  Scenario: Removing the schedule takes away only the monitor's own task
    Given the monitor schedule and another Windows task are installed
    When the Owner removes the monitor schedule
    Then the status says the schedule is not installed
    And the other task, the configuration, the baseline and the board are unchanged
    And removing it once more succeeds and says there was nothing to remove
