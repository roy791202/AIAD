Feature: Three-signal stall/zombie judging, thresholds, idempotency and degrade (M2)
  As the Owner,
  I want the monitor to tell "a card is merely slow" apart from "its session is dead and nobody picked it up"
  using session liveness + updatedAt + PR/CI, with configurable thresholds, that does not spam
  repeated notes and does not misjudge when GitHub is unreachable,
  so that the alerts are both accurate and quiet.

  # Source: 01-requirements.md (F-1 full, F-2, F-6), 02-ui-ux.md §3 (S2/S3/S6 + convergence), 03-architecture.md (UC-1, UC-4)
  # Scenarios test run-tick against PORT contracts with fakes.
  # PENDING (isolated, not fixed this step):
  #   - OQ-1: the CONCRETE signal source behind SessionLivenessPort. These scenarios bind to the port's
  #           observable answer ("alive"/"not alive"/"unknown"); the adapter source is decided before implementation.
  #   - Q2: concrete threshold values -> Examples placeholders.

  Background:
    Given a fake board, a fake ClockPort, and ThresholdConfigPort with warn/severe thresholds
    And SessionLivenessPort that can report a card's session as "alive", "not alive" or "unknown"
    And GitHubStatusPort that can report PR/CI state or "unavailable"
    And MonitorStatePort holding prior-tick de-bounce state
    And the monitor writes with by "monitor"

  @S-ALERT-02-1
  Scenario: Stale + session not alive + no PR progress is a zombie (Red)
    Given card "T-1" is In Progress, last updated past the severe threshold
    And SessionLivenessPort reports "T-1" session as "not alive"
    And GitHubStatusPort reports no PR progress for "T-1"
    When a monitor tick runs
    Then card "T-1" light is set to "Red"
    And the monitor note classifies it as a dead/zombie session with no progress

  @S-ALERT-02-2
  Scenario: Stale updatedAt but session alive and CI progressing is "slow", not dead
    Given card "T-1" is In Progress, last updated past the warn threshold
    And SessionLivenessPort reports "T-1" session as "alive"
    And GitHubStatusPort reports its PR CI is still running
    When a monitor tick runs
    Then card "T-1" is treated as progressing, not as a dead session
    And it is at most "Yellow" (not escalated to a zombie Red by this rule)

  @S-ALERT-02-3
  Scenario Outline: The three signals combine into a verdict (values are Q2, source behind the port is OQ-1)
    Given card "T-1" In Progress with updatedAt age <age>, session <session>, and PR/CI <prci>
    When a monitor tick runs
    Then card "T-1" verdict is <verdict>

    Examples:
      | age            | session    | prci          | verdict          |
      | within warn    | alive      | running       | quiet            |
      | past warn      | alive      | running       | yellow-slow      |
      | past severe    | not alive  | none          | red-zombie       |
      | past severe    | alive      | running       | yellow-slow      |
      | past severe    | unknown    | unavailable   | hold (see 02-5)  |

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
    Then no card light that depends on GitHub signal is changed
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
  Scenario: Session liveness is consulted only through its port (OQ-1 boundary)
    Given SessionLivenessPort is the only source the use case asks about session state
    When a monitor tick runs
    Then the use case does not require any dev-agent heartbeat or any change to the implementation skill
    And swapping the port's concrete source (OQ-1) does not change any scenario above
