Feature: Two-signal stall judging, thresholds, idempotency and degrade (M2)
  As the Owner,
  I want the monitor to tell "a card is merely slow (CI still running / PR progressing)" apart from
  "it is really stuck" using updatedAt staleness + PR/CI state, with configurable thresholds, that does
  not spam repeated notes and does not misjudge when GitHub is unreachable,
  so that the alerts are both accurate and quiet.

  # Source: 01-requirements.md (F-1 full, F-2, F-6), 02-ui-ux.md §3 (S2/S3/S6 + convergence), 03-architecture.md (UC-1, UC-4)
  # 2026-12-19 decision (OQ-1): stall is inferred from TWO signals only — card updatedAt + PR/CI.
  #   SessionLivenessPort was REMOVED; no session-heartbeat and no dev-agent change are required.
  # Scenarios test run-tick against PORT contracts with fakes.
  # PENDING (isolated): Q2 = concrete threshold values -> Examples placeholders.

  Background:
    Given a fake board, a fake ClockPort, and ThresholdConfigPort with warn/severe thresholds
    And GitHubStatusPort that can report PR/CI state or "unavailable"
    And MonitorStatePort holding prior-tick de-bounce state
    And the monitor writes with by "monitor"

  @S-ALERT-02-1
  Scenario: Stale past severe with no PR/CI progress is stuck (Red)
    Given card "T-1" is In Progress, last updated past the severe threshold
    And GitHubStatusPort reports no PR or no CI progress for "T-1"
    When a monitor tick runs
    Then card "T-1" light is set to "Red"
    And the monitor note classifies it as stuck with no progress

  @S-ALERT-02-2
  Scenario: Stale updatedAt but CI still progressing is "slow", not stuck
    Given card "T-1" is In Progress, last updated past the warn threshold
    And GitHubStatusPort reports its PR CI is still running
    When a monitor tick runs
    Then card "T-1" is treated as progressing, not as stuck
    And it is at most "Yellow" (PR/CI progress holds it back from a stuck Red)

  @S-ALERT-02-3
  Scenario Outline: The two signals combine into a verdict (threshold values are Q2)
    Given card "T-1" In Progress with updatedAt age <age> and PR/CI <prci>
    When a monitor tick runs
    Then card "T-1" verdict is <verdict>

    Examples:
      | age            | prci          | verdict          |
      | within warn    | running       | quiet            |
      | within warn    | none          | quiet            |
      | past warn      | running       | yellow-slow      |
      | past warn      | none          | yellow-stalling  |
      | past severe    | none          | red-stuck        |
      | past severe    | running       | yellow-slow      |
      | past severe    | unavailable   | hold (see 02-5)  |

  @S-ALERT-02-4
  Scenario Outline: Thresholds are configurable (concrete numbers are Q2)
    Given ThresholdConfigPort reports warn <warn> and severe <severe>
    And card "T-1" is In Progress with updatedAt age <age>
    When a monitor tick runs
    Then card "T-1" light is <result>

    # Representative shape only; the actual <warn>/<severe> numbers are decided at Q2.
    Examples:
      | warn    | severe  | age          | result  |
      | (TBD)   | (TBD)   | below warn   | unchanged |
      | (TBD)   | (TBD)   | warn..severe | Yellow  |
      | (TBD)   | (TBD)   | above severe | Red     |

  @S-ALERT-02-5
  Scenario: GitHub unavailable degrades without misjudging (S6)
    Given card "T-1" is In Progress and stale
    And GitHubStatusPort reports "unavailable"
    When a monitor tick runs
    Then no card light that depends on the GitHub signal is changed
    And a record is kept that this tick skipped GitHub with the reason
    And the next tick with GitHub available resumes normal judging

  @S-ALERT-02-6
  Scenario: A persisting stall is noted once, not every tick (convergence/idempotency)
    Given card "T-1" was already set to "Red" by the monitor on a previous tick for the same stall
    When a monitor tick runs again with the same signals
    Then card "T-1" light stays "Red" and is not rewritten
    And no duplicate monitor note is appended for the same ongoing stall

  @S-ALERT-02-7
  Scenario: A state change across levels adds a single new note
    Given card "T-1" was "Yellow" by the monitor on the previous tick
    When its signals cross the severe threshold on this tick
    Then card "T-1" light moves to "Red"
    And exactly one new monitor note (the escalation to Red) is appended
    And a history entry {from: "Yellow", to: "Red", by: "monitor"} is appended

  @S-ALERT-02-8
  Scenario: Secrets never leak into the board (security)
    Given GitHubStatusPort is backed by a token from the environment
    When a monitor tick runs and writes notes
    Then no note, lightReason or history text contains the token or any secret

  @S-ALERT-02-9
  Scenario: Stall is inferred only from updatedAt + PR/CI, with no heartbeat (OQ-1 boundary)
    Given the only signals the use case reads are card updatedAt (via BoardRead) and PR/CI (via GitHubStatus)
    When a monitor tick runs
    Then the use case requires no dev-agent heartbeat and no change to the implementation skill
    And no session-liveness source is consulted
