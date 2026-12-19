Feature: No-retry-position red cards escalate to Telegram, without spamming (M3b)
  As the Owner,
  I want to get one Telegram when a Red card is judged to be at a "no-retry position"
  (it has walked to a failure end and needs a human), without being flooded by repeats,
  so that what truly needs me reaches me even when I am away from the computer.

  # Source: 01-requirements.md (F-4, premise C), 02-ui-ux.md §3 (S5) + §4 (message), 03-architecture.md (UC-3)
  # Tests run-tick against NotifierPort + MonitorStatePort fakes.
  # PENDING (isolated): Q3 = the concrete "no-retry-position" criterion. These scenarios bind to the
  #   classification outcome; the exact conditions are listed as candidate Examples and finalised at Q3.

  Background:
    Given a fake board with Red cards, a NotifierPort recording pushes, and MonitorStatePort
    And the monitor writes with by "monitor"

  @S-ALERT-04-1
  Scenario: A Red card classified no-retry-position pushes exactly one Telegram
    Given card "T-1" is "Red" and classified as a no-retry position
    And "T-1" has not been escalated before
    When a monitor tick runs
    Then exactly one Telegram message is pushed for "T-1"
    And a note authored by "monitor" records that "T-1" was escalated, with the time
    And MonitorStatePort records "T-1" as escalated

  @S-ALERT-04-2
  Scenario: An already-escalated card is not pushed again (de-bounce)
    Given card "T-1" is still "Red" and was already escalated on a previous tick
    When a monitor tick runs
    Then no Telegram is pushed for "T-1"

  @S-ALERT-04-3
  Scenario Outline: Retryable reds stay on the board only; no-retry reds escalate (criterion is Q3)
    Given card "T-1" is "Red" because <condition>
    When a monitor tick runs
    Then Telegram is <pushed>

    # Candidate criterion rows; the final set of conditions is decided at Q3.
    Examples:
      | condition                                   | pushed      |
      | its CI is currently rerunning               | not pushed  |
      | its PR can still be rebased and retried     | not pushed  |
      | it was returned to dev >= 2 times           | pushed      |
      | its session is a zombie with no owner left  | pushed      |
      | it is marked RESLICE_REQUIRED               | pushed      |

  @S-ALERT-04-4
  Scenario: The Telegram message carries context but no secrets (security)
    Given card "T-1" is escalated
    When the Telegram message is built
    Then it contains the card id, title, current Red lightReason, the no-retry reason, the owner, and a timestamp
    And it contains no token, no secret, and no interactive command buttons

  @S-ALERT-04-5
  Scenario: Telegram unavailable does not crash the tick or lose board state (degrade)
    Given card "T-1" is classified no-retry position
    And NotifierPort fails to deliver this tick
    When a monitor tick runs
    Then the tick still completes and records the delivery failure
    And "T-1" is not marked escalated, so a later tick can retry the push
    And no board light or note is lost

  @S-ALERT-04-6
  Scenario: A cleared-then-re-entered no-retry state may escalate again as a new event
    Given card "T-1" was escalated, then recovered out of Red, then re-entered a no-retry Red state
    When a monitor tick runs
    Then it may escalate again as a distinct event
    # Keying of "distinct event" vs "same ongoing event" is finalised with Q3/de-bounce rules.
