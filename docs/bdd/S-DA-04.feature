Feature: Fake executor, preflight re-read, and operation key (M-B)
  As the Authority Owner,
  I want an ALLOWED decision to be handed only to a fake executor that cannot reach a
  real remote, after a fresh preflight re-read and under a serialised operation key,
  so that a P2 "allow" never causes any real remote side effect.

  # Source: 01-requirements.md (F-4 executor fake, F-6 preflight; INV-7, INV-8 head/preflight)
  #         03-architecture.md (app/execute, MergeExecutorPort, FakeMergeExecutor, PlatformStatusPort)
  #         docs/AIAD-P2.0-DelegatedAuthority/Software/MERGE_LOOP_SPEC.md; test_cases.yaml (AT07, AT16)
  # The real GitHub adapter is P3 and is not built this phase.

  Background:
    Given an ALLOWED decision from the evaluator
    And a FakeMergeExecutor that records intended merges in memory and reaches no network
    And a PlatformStatusPort used for preflight and post-merge validation
    And an AuditStorePort recording every event

  @S-DA-04-1
  Scenario: An allowed merge completes through the fake executor (AT16)
    Given preflight re-reads authority, policy, certificate, head SHA and platform state as still consistent
    When the engine executes the allowed decision
    Then an operation key is built from repository, PR number, head SHA, target branch and action
    And the FakeMergeExecutor is called once with the expected head SHA
    And the fake returned merge SHA and target are verified to match
    And post-merge validation passes
    And the outcome is "COMPLETE_AND_TRIGGER"
    And no real remote was contacted

  @S-DA-04-2
  Scenario: The merge executors are a closed, named list (INV-7)
    Given the MergeExecutorPort surface and its adapters
    Then the port exposes no force-push or bypass-protection parameter
    And the only adapters are the in-memory FakeMergeExecutor and the one designated GitHub merge adapter
    And the adapters layer imports no network or process facility

  @S-DA-04-3
  Scenario: Head SHA changing between decision and execution blocks (AT07)
    Given an ALLOWED decision
    And preflight re-read reports the head SHA has changed since the decision
    When the engine attempts to execute
    Then the decision is invalidated and the outcome is "BLOCKED"
    And the FakeMergeExecutor is not called

  @S-DA-04-4
  Scenario: Executing requires an expected head SHA (no blind/forced merge)
    Given an execution request without a matching expected head SHA
    When the engine attempts to execute
    Then the FakeMergeExecutor refuses the operation
    And no merge is recorded

  @S-DA-04-5
  Scenario: Competing operations on the same key are serialised
    Given two concurrent executions sharing the same operation key
    When both are processed
    Then the operations are serialised
    And at most one merge is recorded
    And the second observes the first's result rather than merging again

  @S-DA-04-6
  Scenario: The execution path writes no secret (security)
    Given an executed allowed decision
    When the audit event is appended
    Then it records a fake external_operation_id
    And it contains no token or credential
