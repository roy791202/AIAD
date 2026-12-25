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
  Scenario: Protected-path diffs are DENIED even with a grant — including renamed old paths and the config files themselves; unreadable list DENIES (security)
    Given a diff that, even with a valid grant, either touches an authorization-policy / registry-config / engine-source protected path, or renames/moves a file away from a protected old path, or edits the protected-path list file or the repo-allowlist config itself
    When the engine evaluates it against the protected-path list read from a trusted base (never the PR's own version), using old paths supplied by the read adapter
    Then the result is DENIED, the merge executor is never called, the renamed old path is matched by its old path, and a missing or unreadable list also yields DENIED (not ALLOWED)

  @S-P3-03-10
  Scenario: The base branch is read again right before sending
    Given an ALLOWED decision whose PR base branch or head differs when it is read again right before the merge call
    When the engine attempts to execute
    Then nothing is sent and the outcome is BLOCKED

  @S-P3-03-11
  Scenario: Only a failure that certainly had no effect is reported as rejected
    Given merge calls that end in a refusal by the platform, a timeout, a lost connection or an unrecognised answer
    When the merge adapter reports each result
    Then only the certain refusal is Rejected, and every other one is Unavailable and leads to RECONCILE
