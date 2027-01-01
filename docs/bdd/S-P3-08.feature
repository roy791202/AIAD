Feature: Flag-gated enablement, health gates and v0.2.0 release (P3-E)
  As the Authority Owner of the EluSlot pipeline,
  I want real capability to open only behind a flag gated on green health and my
  approval, be reversible by turning the flag off, and ship as a governed
  v0.2.0 release,
  so that real merges begin inert, roll out gradually, and roll back instantly.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (FR-P3-4/7, INV-P3-8)
  #         docs/product-plan/delegated-authority-p3/08-release-plan.md (flags, health metrics, rollback, deployment cards)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-08)

  Background:
    Given a pr_merge_policy.enabled flag that defaults to off
    And health metrics derived from the append-only audit

  @S-P3-08-1
  Scenario: With the flag off, even an ALLOWED decision performs no real merge (inert safety)
    Given pr_merge_policy.enabled is off
    When an ALLOWED decision would execute
    Then no real merge is performed

  @S-P3-08-2
  Scenario: The flag may be enabled only under green health and Owner approval
    Given the enablement procedure
    When the flag is turned on
    Then it requires a complete enablement record of that repository with green results, and an Owner approval that does not rest on the record alone

  @S-P3-08-3
  Scenario: Turning the flag off immediately stops real execution (rollback)
    Given real execution is enabled
    When the flag is turned off
    Then real execution stops immediately, without a code change

  @S-P3-08-4
  Scenario: The release requires a real approvedBy and a rollback plan (governance)
    Given the v0.2.0 Prod deployment card
    When it is validated
    Then approvedBy is a real non-dev-agent approver and a rollbackPlan is present, and neither the engine nor the Prod gate takes the card alone as proof of that approval

  @S-P3-08-5
  Scenario: Any unauthorized side effect is a hard health failure that triggers rollback
    Given the health metrics after enablement
    When any unauthorized remote side effect is observed
    Then it is treated as a hard failure and rollback is triggered

  @S-P3-08-6
  Scenario: A target repo not in the allowlist is refused; the allowlist is read from a trusted base; default is test-only
    Given a merge whose target repo is not in the configured allowlist, where the allowlist is read from a trusted base (never the PR's own version)
    When the engine would execute
    Then it is refused and nothing is merged, a PR-supplied allowlist edit cannot widen it, and by default only the test/staging repo is allowed

  # Decided by the Owner 2026-12-26: D-P3-1 = A (09-open-decisions.md)
  @S-P3-08-7
  Scenario: Observing records what would have been decided and nothing else
    Given a repository whose policy mode is observe and a request that would otherwise be ALLOWED
    When the engine observes it
    Then the audit records DENIED together with the would-be result and its reason, and nothing is reserved or merged

  # Decided by the Owner 2026-12-26: D-P3-1 = A (09-open-decisions.md)
  @S-P3-08-8
  Scenario: The observing entry cannot reserve or send (structure)
    Given the public surface of the observing entry
    When it is inspected at type level
    Then it receives neither an idempotency store nor an executor, and its result cannot be passed to execution

  # Decided by the Owner 2026-12-25: D-P3-7 = A (09-open-decisions.md)
  @S-P3-08-9
  Scenario: A missing or malformed policy file denies everything (security)
    Given a policy file that is missing, unreadable, malformed, or has a missing, unknown or repeated field
    When a request is evaluated
    Then the decision is DENIED, with no default and no earlier content used

  # Decided by the Owner 2026-12-25: D-P3-7 = A (09-open-decisions.md)
  # Decided by the Owner 2026-12-26: the local stop file (09-open-decisions.md)
  @S-P3-08-10
  Scenario: The policy comes from one trusted commit and the local stop can only turn it off
    Given a policy file changed in the working copy, the target repository or the PR, or a local stop
    When the policy is read
    Then only the trusted commit counts, and the local stop turns merging off and can never turn it on

  # Decided by the Owner 2026-12-26: D-P3-12 (09-open-decisions.md)
  @S-P3-08-11
  Scenario: Budget, digest, fingerprint and time come from what is running
    Given a budget, digest, fingerprint or time that is missing, used up or cannot be determined
    When a request is evaluated
    Then the decision is DENIED, or BLOCKED where the grant names another digest or fingerprint

  # Decided by the Owner 2026-12-25: D-P3-7 = A (09-open-decisions.md)
  # Decided by the Owner 2026-12-26: the observe value, D-P3-1 = A (09-open-decisions.md)
  @S-P3-08-12
  Scenario: Every repository has its own mode
    Given one repository set to on, one set to observe and one that is not listed
    When a request for each is evaluated
    Then only the first can be ALLOWED, the other two are DENIED, and turning one on leaves the mode of the others as it was

  # Decided by the Owner 2026-12-26: D-P3-1 = A (09-open-decisions.md)
  @S-P3-08-13
  Scenario: The observing assembly holds no executor
    Given a repository whose mode is observe
    When the assembly runs for it
    Then it calls the observing entry only, builds neither a merge executor nor an idempotency store, and refuses a repository with any other mode
