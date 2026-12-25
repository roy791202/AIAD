Feature: Idempotency - duplicate events cause no duplicate effect (M-B)
  As the Authority Owner,
  I want a duplicate event under the same operation key to cause no second side effect,
  so that replays, retries and re-dispatches never merge twice.

  # Source: 01-requirements.md (F-6 idempotency, INV-12); 03-architecture.md (app/execute, IdempotencyStorePort)
  #         docs/AIAD-P2.0-DelegatedAuthority/Assurance/test_cases.yaml (AT12)

  Background:
    Given an IdempotencyStorePort keyed by operation key and grant version
    And a FakeMergeExecutor recording how many times it is called
    And an AuditStorePort recording side-effect events

  @S-DA-05-1
  Scenario: A duplicate event under the same operation key is a no-op (AT12)
    Given an allowed merge that has already completed under operation key "K" and grant version 1
    When the same event for key "K" and version 1 arrives again
    Then the outcome is "NO_DUPLICATE_EFFECT"
    And the FakeMergeExecutor is not called a second time
    And no second side-effect audit event is appended

  @S-DA-05-2
  Scenario: A different head SHA is a different operation (boundary)
    Given a completed operation for a PR at head SHA "aaa"
    When an event for the same PR at head SHA "bbb" arrives
    Then the operation key differs
    And it is not treated as a duplicate

  @S-DA-05-3
  Scenario: A replay after an in-flight record resolves to the recorded outcome (recovery)
    Given an operation key "K" recorded as in-flight
    When a replay for key "K" arrives
    Then the engine resolves to the recorded outcome
    And it does not start a fresh execution

  @S-DA-05-4
  Scenario: The idempotency store holds no secrets (security)
    Given idempotency records for several operations
    Then each record holds at most an operation key, a grant version, a state, a reservation time and an audit decision id
    And no token or credential is stored
