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

  @S-P3-04-9
  Scenario: Two processes with the same operation key send at most once
    Given two processes that execute the same operation key at the same time
    When both try to reserve it
    Then one reserves and sends, the other finds the record and sends nothing

  # Decided by the Owner 2026-12-26: D-P3-10 = 60 minutes, a file and a failing exit code (09-open-decisions.md)
  @S-P3-04-10
  Scenario: A stuck operation is reconciled first, then reported to the Owner
    Given an in-flight operation, also when the platform never reports a result
    When the periodic check runs
    Then it reconciles first, never sends the merge again, and notifies the Owner once the deadline has passed

  @S-P3-04-11
  Scenario: An in-flight record without a reliable time goes to the Owner at once
    Given an in-flight record whose reservation time is missing, malformed or in the future, or no current time
    When the periodic check runs
    Then it is reported to the Owner without waiting for the deadline

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period, and D-P3-10 (09-open-decisions.md)
  @S-P3-04-12
  Scenario: A manual settlement is recorded apart and never resends or releases
    Given an in-flight operation that the Owner has settled by hand, with proof
    When the periodic check and a replay of the operation run
    Then notifications stop, the idempotency record is unchanged, nothing is sent and downstream is not released

  @S-P3-04-13
  Scenario: Two processes cannot write the audit file at the same time
    Given two processes that append to the same audit file
    When both write
    Then every event is stored whole, and a writer that cannot get the lock returns an error and nothing is merged

  @S-P3-04-14
  Scenario: Appending does not read the whole audit file, and damage is still refused
    Given a large audit file, and one that was damaged or changed from outside
    When an event is appended
    Then the healthy file is not read as a whole for each event, and the damaged or changed one is refused

  # Detail for the Owner to approve with PR #440: the comparison of the records (09-open-decisions.md)
  @S-P3-04-15
  Scenario: Records that do not agree stop everything
    Given stored requests, operation records, audit events, grants and revocations of which one is missing, older or does not match the others
    When the assembly starts, or is about to send or to reconcile
    Then nothing is sent, no record is changed and the Owner is told which comparison failed

  # Decided by the Owner 2026-12-27: D-P3-20 = A for a failed check; the unfinished one is a detail for the Owner to approve with PR #440 (09-open-decisions.md)
  @S-P3-04-16
  Scenario: A failed or unfinished check after a merge stops its repository
    Given a merge whose check afterwards failed or has no result yet, and another PR of the same repository that would otherwise be ALLOWED
    When the other PR is evaluated, also after a restart
    Then after a failed check that repository stays stopped until the Owner has settled it with proof, even if the check is run again and passes. While there is no result yet, nothing more is sent for it until the check has passed or the Owner has settled it with proof, and other repositories are not affected

  # Detail for the Owner to approve with PR #440: the first creation of the records (09-open-decisions.md)
  @S-P3-04-17
  Scenario: Record files are created only once and only by an explicit act of the Owner
    Given a normal start with a record file missing, or an act of creation where any record file exists
    When it is run
    Then it refuses, and no file is created or changed

  # Decided by the Owner 2027-01-02: D-P3-27, an index of the record files (09-open-decisions.md)
  @S-P3-04-18
  Scenario: Record files that do not match their index stop everything
    Given a record file that is shorter than its index says, differs from it or ends in an incomplete line, or an index that is missing, damaged or in the folder of the records
    When the assembly starts, or is about to write, to send or to reconcile
    Then nothing is sent, no record file is changed and the Owner is told which file does not match

  # Decided by the Owner 2027-01-02: D-P3-27, compared first, then brought up to date (09-open-decisions.md)
  @S-P3-04-19
  Scenario: An interruption between a record and its index can be continued
    Given one complete record line that was written right before an interruption, and an index without it
    When the assembly starts again, or the next record is to be written
    Then the records are compared with each other first, and only if they do not contradict each other is the index brought up to date. No record file is changed by that, and nothing is sent unless every comparison holds
