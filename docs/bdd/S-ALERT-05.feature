Feature: The Owner can tell the monitor itself is alive or degraded (M1-M2)
  As the Owner,
  because the monitor now runs on an independent schedule (ScheduledTick), not tied to the board UI,
  I want to tell that the monitor is still running, when its last successful tick was, and whether it
  is currently degraded (for example it cannot reach GitHub),
  so that a dead schedule or a stuck degrade is not mistaken for "no alerts means all is well".

  # Source: 01-requirements.md (F-6 visible side, non-functional observability), 02-ui-ux.md §6 (D-1), 03-architecture.md (MonitorStatePort)
  # 2026-12-19: promoted from a conditional item to a committed Story because Q1 decoupled the tick host.
  # Tests run-tick / MonitorStatePort against fakes.
  # PENDING (isolated): D-1-form = how liveness is surfaced -> (a) log only, (b) visible on the board
  #   (may add a board.json top-level field), or (c) both. Scenarios assert observability, not the surface.

  Background:
    Given a fake ClockPort and MonitorStatePort
    And the monitor writes with by "monitor"

  @S-ALERT-05-1
  Scenario: A successful tick records its time as the last successful tick
    Given MonitorStatePort has no prior successful tick
    And ClockPort "now" is "2026-12-19T03:00:00+08:00"
    When a monitor tick completes successfully
    Then the last-successful-tick time recorded is "2026-12-19T03:00:00+08:00"
    And that time is observable to the Owner through the chosen surface (D-1-form)

  @S-ALERT-05-2
  Scenario: A degraded tick is recorded as degraded, not as a normal success
    Given GitHubStatusPort reports "unavailable" this tick
    When a monitor tick runs
    Then the monitor records a degraded state with the reason
    And the last-successful-tick time is not advanced by a degraded tick
    And the degraded state is observable to the Owner (D-1-form)

  @S-ALERT-05-3
  Scenario: Recording liveness never sets Blue/Done and adds no false alert (governance)
    When the monitor records its own last-tick or degrade state
    Then it writes only its own liveness state, through MonitorStatePort
    And it sets no card to Blue or Done and opens no FIX card for this
    And it pushes no Telegram for its own liveness

  @S-ALERT-05-4
  Scenario: Liveness/degrade text carries no secrets (security)
    Given GitHubStatusPort is backed by a token from the environment
    When the monitor records a degraded state with a reason
    Then the recorded reason contains no token and no secret
