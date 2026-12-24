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
    Then it requires green health metrics and an Owner approval

  @S-P3-08-3
  Scenario: Turning the flag off immediately stops real execution (rollback)
    Given real execution is enabled
    When the flag is turned off
    Then real execution stops immediately, without a code change

  @S-P3-08-4
  Scenario: The release requires a real approvedBy and a rollback plan (governance)
    Given the v0.2.0 Prod deployment card
    When it is validated
    Then approvedBy is a real non-dev-agent approver and a rollbackPlan is present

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
