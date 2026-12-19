Feature: Gate-red leakage opens a Red FIX card for the branch owner (M3a)
  As the Owner,
  I want the monitor to open a Red FIX card pointing back to whoever owns the branch
  when something leaks past GATE (for example main's CI turns red after a merge),
  so that leakage does not sink unnoticed and there is a card to chase.

  # Source: 01-requirements.md (F-3), 02-ui-ux.md §3 (S4), 03-architecture.md (UC-2)
  # Tests run-tick against BoardWritePort + GitHubStatusPort fakes.

  Background:
    Given a fake board, GitHubStatusPort, BoardWritePort recording writes, and MonitorStatePort
    And the monitor writes with by "monitor"

  @S-ALERT-03-1
  Scenario: main CI red after a merged PR opens one Red FIX card for the branch owner
    Given a PR that passed GATE and was merged to main
    And GitHubStatusPort reports main's CI as red for that merge
    And the merged branch's owner can be determined
    When a monitor tick runs
    Then a new FIX card is created with level "Task" and light "Red"
    And its owner is the branch owner
    And its lightReason states the gate-red leakage
    And a note links the offending PR and CI run

  @S-ALERT-03-2
  Scenario: The same gate-red does not open a second FIX card (idempotency)
    Given a FIX card already exists for this gate-red leakage
    When a monitor tick runs again with the same red main CI
    Then no second FIX card is created
    And the existing FIX card is not duplicated

  @S-ALERT-03-3
  Scenario: An open PR whose CI is failing in flight is NOT gate-red (boundary)
    Given a PR that is still open and in the normal dev loop
    And its CI is failing
    When a monitor tick runs
    Then no FIX card is created for it
    # gate-red is post-GATE leakage into main, not the developer's ordinary failing CI.

  @S-ALERT-03-4
  Scenario: main CI recovers before action; monitor does not auto-resolve (governance)
    Given a FIX card the monitor opened for a gate-red
    And main's CI later returns to green
    When a monitor tick runs
    Then the monitor does not set the FIX card to Blue or Done
    And the monitor does not change its status
    And at most the monitor appends a note that CI has recovered

  @S-ALERT-03-5
  Scenario: Branch-owner inference is boundary-safe (negative/security)
    Given a branch whose path differs only by trailing separator, case, UNC form, or a ".." segment
    When the monitor infers the owner
    Then it uses the LESSONS path-matching boundary rules, not a bare string prefix
    And if the owner cannot be determined unambiguously, the FIX card owner is left unset and flagged rather than guessed wrong

  @S-ALERT-03-6
  Scenario: The FIX card is created Red and never Blue; approvedBy untouched (governance)
    When the monitor creates a FIX card
    Then its light is "Red"
    And it is never created as "Blue" or "Done"
    And the monitor writes no approvedBy on it
