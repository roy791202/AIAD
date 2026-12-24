Feature: Revocation, reconciliation, platform rejection and post-merge failure (M-C)
  As the Authority Owner,
  I want revocation to block new dispatch, in-flight operations to reconcile rather
  than blindly retry, platform rejection to BLOCK and post-merge failure to block
  downstream, so that revocation and uncertainty always converge safely and the
  platform stays authoritative.

  # Source: 01-requirements.md (F-6 recovery, INV-8, INV-10); 03-architecture.md (app/reconcile, PlatformStatusPort)
  #         docs/AIAD-P2.0-DelegatedAuthority/Software/MERGE_LOOP_SPEC.md; pr_merge_policy.yaml
  #         test_cases.yaml (AT13, AT14, AT15, AT18, AT20)

  Background:
    Given a RegistryPort that supports revocation
    And a PlatformStatusPort whose remote responses are injectable
    And a FakeMergeExecutor that reaches no real remote
    And an AuditStorePort recording every event

  @S-DA-06-1
  Scenario: Revocation before dispatch commit denies and does not execute (AT15)
    Given an allowed decision whose grant is revoked before the dispatch is committed
    When the engine performs its preflight re-read and attempts to proceed
    Then the decision is "DENIED"
    And the FakeMergeExecutor is not called
    And there is no remote side effect

  @S-DA-06-2
  Scenario: Revocation after the request was dispatched reconciles (AT20)
    Given an operation already dispatched to the fake remote
    And the grant is then revoked
    When the engine handles the revocation
    Then the outcome is "RECONCILE"
    And the engine queries the authoritative PR state
    And it does not promise to undo the remote operation
    And it does not blindly retry

  @S-DA-06-3
  Scenario: An ambiguous remote response reconciles, never blind-retries (AT13)
    Given the fake remote returns an ambiguous or unknown result
    When the engine handles the response
    Then the outcome is "RECONCILE"
    And resolution is via the authoritative PR state
    And no blind retry is issued

  @S-DA-06-4
  Scenario: Platform protection rejection blocks and is never bypassed (AT14)
    Given the PlatformStatusPort reports branch protection or CODEOWNERS rejects the merge
    When the engine handles the rejection
    Then the outcome is "BLOCKED"
    And the platform rule is treated as authoritative
    And no bypass and no force-push is attempted

  @S-DA-06-5
  Scenario: Post-merge validation failure blocks downstream and escalates (AT18)
    Given a merge was applied but post-merge validation fails
    When the engine handles the failure
    Then the outcome is "BLOCK_DOWNSTREAM_AND_ESCALATE"
    And downstream dependents are not released
    And a separately authorized recovery is required
    And no force-push is attempted

  @S-DA-06-6
  Scenario: No rejection or ambiguous path produces an unauthorized remote side effect (governance)
    Given any of the DENIED, BLOCKED or RECONCILE paths above
    Then no unauthorized remote side effect occurs
    And there is no port method to force-push or bypass protection

  @S-DA-06-7
  Scenario: Reconcile and failure audit entries carry no secrets (security)
    Given reconcile and post-merge-failure outcomes
    When their audit events are appended
    Then no token or credential appears in any field
