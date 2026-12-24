Feature: Real merge executor is narrow and cannot force or bypass (P3-B)
  As the Authority Owner of the EluSlot pipeline,
  I want an ALLOWED pr.merge to be carried out by a narrow real GitHub executor
  that is structurally unable to force-push or bypass protection,
  so that real merges happen only within the authorized boundary and gate
  weakening is impossible by construction.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (CS-P3-1/2/3, FR-P3-2, INV-P3-3/4/5/6)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (adapters/github/merge.rs, MergeExecutorPort, UC-1/UC-2)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-03)

  Background:
    Given a real MergeExecutorPort backed by GitHub
    And a real PlatformStatusPort used for preflight re-read
    And an AuditStorePort that records every appended event for inspection

  @S-P3-03-1
  Scenario: An allowed merge with consistent preflight completes once
    Given an ALLOWED decision, a consistent preflight re-read, and an expected head
    When the engine executes
    Then the real GitHub merge is performed once and the outcome is COMPLETE_AND_TRIGGER

  @S-P3-03-2
  Scenario: Head changed at preflight blocks, with no merge
    Given an ALLOWED decision whose real head changed at preflight
    When the engine attempts to execute
    Then the outcome is BLOCKED and no merge is performed

  @S-P3-03-3
  Scenario: Executing without an expected head is refused (no blind merge)
    Given an execution request without a matching expected head
    When the engine attempts to execute
    Then the real merge is refused and nothing is merged

  @S-P3-03-4
  Scenario: A protected-path diff is denied and the executor is never called (AT-G1)
    Given a pr.merge whose diff touches a protected path, with or without a grant
    When the engine evaluates and would execute
    Then the decision is DENIED and the real merge executor is not called

  @S-P3-03-5
  Scenario: The merge adapter exposes no force or bypass parameter (structure)
    Given the merge adapter's public surface
    When inspected at type level and by source scan
    Then it can only merge a specified PR to a target with an expected head; no force or bypass exists

  @S-P3-03-6
  Scenario: Real platform rejection blocks, never bypassed or force-pushed
    Given real branch protection rejects the merge
    When the engine executes
    Then the outcome is BLOCKED, with no bypass and no force-push

  @S-P3-03-7
  Scenario: The merge path writes no secret
    Given an executed allowed real merge
    When the audit event is appended
    Then it records a real operation id and contains no token

  @S-P3-03-8
  Scenario: Head advancing after preflight but before merge is caught by match-head and blocks
    Given the head advanced after preflight but before the merge call
    When the merge is attempted with the expected head
    Then the platform's match-head check fails and no merge occurs

  @S-P3-03-9
  Scenario: A diff touching a protected path is DENIED even with a grant, and an unreadable path list also DENIES (security)
    Given a diff that touches an authorization-policy, registry-config or engine-source path under the protected list, even with a valid grant
    When the engine evaluates it against the externally supplied protected-path list
    Then the result is DENIED, the merge executor is never called, and a missing or unreadable path list also yields DENIED (not ALLOWED)
