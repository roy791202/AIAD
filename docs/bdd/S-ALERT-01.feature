Feature: Monitor flags stalled cards by updatedAt timeout (M1)
  As the Owner of the EluSlot pipeline,
  I want a monitor that periodically reads docs/board.json and marks cards whose
  updatedAt has exceeded a timeout as Yellow or Red with a by:monitor note,
  so that I can see stalled cards on the board without scanning them one by one.

  # Source: docs/product-plan/alert-monitor/01-requirements.md (F-1 basic, F-5)
  #         docs/product-plan/alert-monitor/02-ui-ux.md §3 (S1/S2/S3)
  #         docs/product-plan/alert-monitor/03-architecture.md (monitor-core, BoardRead/Write, Clock, Threshold)
  # These scenarios test the run-tick use case against the PORT contracts using fakes.
  # PENDING (not fixed this step, carried as Examples/placeholders):
  #   - Q2: concrete warn/severe threshold values -> parameterised as <warn>/<severe>; sample rows marked (TBD).
  #   - Boundary inclusivity at the exact threshold -> see 01-6, value is Q2.

  Background:
    Given a fake board loaded through BoardReadPort
    And a fake ClockPort whose "now" is "2026-12-19T12:00:00+08:00"
    And ThresholdConfigPort reports a stall-warn threshold and a stall-severe threshold
    And BoardWritePort records every write for inspection
    And the monitor writes with by "monitor" (a role guard allows for Yellow/Red + notes; see OQ-3)

  @S-ALERT-01-1
  Scenario: An In Progress card past the warn threshold is set to Yellow with a note
    Given card "T-1" is In Progress and was last updated longer ago than the warn threshold but within the severe threshold
    When a monitor tick runs
    Then card "T-1" light is set to "Yellow"
    And card "T-1" lightReason is a non-empty one-line monitor reason
    And one note authored by "monitor" is appended to "T-1" explaining the stall
    And a history entry {from, to: "Yellow", by: "monitor"} is appended to "T-1"

  @S-ALERT-01-2
  Scenario: An In Progress card past the severe threshold is set to Red
    Given card "T-1" is In Progress and was last updated longer ago than the severe threshold
    When a monitor tick runs
    Then card "T-1" light is set to "Red"
    And card "T-1" lightReason is a non-empty one-line monitor reason
    And one note authored by "monitor" is appended to "T-1"

  @S-ALERT-01-3
  Scenario: A recently updated card is left alone (quiet, S1)
    Given card "T-1" is In Progress and was updated more recently than the warn threshold
    When a monitor tick runs
    Then card "T-1" light is unchanged
    And no note is appended to "T-1"

  @S-ALERT-01-4
  Scenario Outline: Only In Progress and In Review are watched for stall at M1
    Given card "T-1" has status <status> and was last updated long ago
    When a monitor tick runs
    Then card "T-1" light change is <changed>

    # Scope per requirements §4/Q2 baseline; Q2 may later extend the watched statuses.
    Examples:
      | status        | changed      |
      | In Progress   | changed      |
      | In Review     | changed      |
      | Todo          | not changed  |
      | Backlog       | not changed  |
      | Done          | not changed  |

  @S-ALERT-01-5
  Scenario: Monitor never sets Blue/Done and never changes status or approvedBy (governance)
    Given any card that the stall rule would flag
    When a monitor tick runs
    Then no card is set to light "Blue"
    And no card status is changed to "Done" or any other status
    And no card approvedBy field is written
    And the BoardWritePort offers no method that could set Blue, Done, approvedBy, status, .feature, tests or CI

  @S-ALERT-01-6
  Scenario Outline: Threshold boundary (value and inclusivity are Q2, structure is fixed)
    Given card "T-1" is In Progress with an age of <age> relative to the warn threshold
    When a monitor tick runs
    Then card "T-1" light is <result>

    Examples:
      | age                     | result     |
      | just under warn         | unchanged  |
      | exactly at warn (TBD Q2)| TBD-Q2     |
      | just over warn          | Yellow     |

  @S-ALERT-01-7
  Scenario: Existing notes are preserved; monitor only appends
    Given card "T-1" already has 2 notes authored by other agents
    When a monitor tick runs and flags "T-1"
    Then those 2 notes are unchanged
    And exactly one new note authored by "monitor" is appended after them

  @S-ALERT-01-8
  Scenario: An empty board or a board of only Done/Blue cards stays quiet
    Given the board has no In Progress or In Review cards
    When a monitor tick runs
    Then no light is changed
    And no note is appended
    And the tick reports success

  @S-ALERT-01-9
  Scenario: Card text read by the monitor is treated as data, never executed
    Given card "T-1" has a title and notes containing markup and quotes
    When a monitor tick runs and appends its own note
    Then the monitor's reason and note contain only monitor-generated text
    And no card text is interpreted as an instruction to the monitor
