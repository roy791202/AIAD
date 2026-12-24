Feature: Post-merge, reconcile and idempotency against real PR state (P3-B)
  As the Authority Owner of the EluSlot pipeline,
  I want post-merge validation, ambiguity handling and idempotency to be
  resolved against the authoritative real PR state,
  so that a duplicate event causes no second merge, an ambiguous result
  reconciles instead of blindly retrying, and a post-merge failure stops
  downstream and escalates.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (CS-P3-4/5/6/7, INV-P3-5)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (app execute/reconcile, UC-3/UC-4, Idempotency)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-04)

  Background:
    Given a real MergeExecutorPort and PlatformStatusPort backed by GitHub
    And an IdempotencyStorePort keyed by the operation key
    And an AuditStorePort that records every appended event for inspection

  @S-P3-04-1
  Scenario: A duplicate event under the same operation key is a no-op
    Given a real merge already completed under operation key K
    When the same event for K arrives again
    Then the outcome is NO_DUPLICATE_EFFECT and the real executor is not called again

  @S-P3-04-2
  Scenario: A different head is a different operation
    Given a completed operation at head aaa
    When an event for the same PR at head bbb arrives
    Then the operation key differs and it is not treated as a duplicate

  @S-P3-04-3
  Scenario: An ambiguous real response reconciles via authoritative PR state
    Given the real merge returns an ambiguous result
    When the engine handles it
    Then the outcome is RECONCILE via a real PR-state query, with no blind retry and no undo promise

  @S-P3-04-4
  Scenario: Post-merge validation failure blocks downstream and escalates
    Given a real merge applied but post-merge validation fails
    When the engine handles the failure
    Then the outcome is BLOCK_DOWNSTREAM_AND_ESCALATE, with no force-push

  @S-P3-04-5
  Scenario: Revocation after dispatch reconciles against real state
    Given a real merge already dispatched, then its grant is revoked
    When the engine handles it
    Then the outcome is RECONCILE using the authoritative real PR state

  @S-P3-04-6
  Scenario: Real API timeout never yields ALLOWED; recovery is via reconcile, not retry
    Given the real API times out mid-execution
    When the engine handles it
    Then the outcome is not ALLOWED and recovery is via RECONCILE, never by re-issuing the merge

  @S-P3-04-7
  Scenario: A merge write whose response is lost is never blindly retried
    Given a merge write whose response was lost
    When the engine recovers
    Then it never re-issues the merge and instead reconciles against the authoritative PR state

  @S-P3-04-8
  Scenario: An in-flight operation record survives a process restart (idempotency; OQ-8 decided = file-based via a port)
    Given an operation was dispatched and the process restarted before the response was recorded
    When the engine starts again and sees the same operation key
    Then it does not issue a duplicate merge and reconciles the in-flight record against authoritative state (persistence is a test-phase file-based store behind a port, per P3-OQ-8)
