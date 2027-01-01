Feature: Real integration against a test/staging repo, run only when explicitly enabled (P3-A/B/C)
  As the independent verifier of the EluSlot pipeline,
  I want to run real evaluate-merge-audit against a test/staging repo, only when
  that is explicitly enabled,
  so that the real adapters are exercised end to end — including denial,
  degradation and ambiguity — without ever touching production.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (FR-P3-6, INV-P3-9/10)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (tests/github_integration.rs, ignored by default)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-07)
  # Integration scenarios run only against a test/staging repo and are #[ignore] unless explicitly enabled.

  Background:
    Given a TestRepoConfig pointing at a test/staging repo (never production)

  @S-P3-07-1
  Scenario: Real evaluate-merge-audit on the test repo succeeds
    Given a test-repo PR that should be allowed
    When the engine runs end to end against the test repo
    Then the PR is really merged and the audit is complete, with no secret

  @S-P3-07-2
  Scenario: A denied case performs no merge on the test repo
    Given a test-repo pr.merge touching a protected path or with no grant
    When the engine runs
    Then the decision is DENIED and no merge occurs on the test repo

  @S-P3-07-3
  Scenario: A simulated unavailable platform never yields ALLOWED
    Given the test run forces the platform to be unavailable
    When the engine runs
    Then the outcome is not ALLOWED

  @S-P3-07-4
  Scenario: A simulated ambiguous response reconciles against real test-repo state
    Given the test run forces an ambiguous merge response
    When the engine handles it
    Then it reconciles using the test repo's authoritative PR state

  @S-P3-07-5
  Scenario: The integration target is a test/staging repo, never production (guard)
    Given the integration configuration
    When it is validated
    Then the target repo is a test/staging repo, not the production repo

  @S-P3-07-6
  Scenario: Integration tests are ignored by default and run only when explicitly enabled, against the test repo
    Given the integration test suite
    When a normal local test run executes
    Then the integration tests are skipped unless explicitly enabled

  @S-P3-07-7
  Scenario: The real test repo's protection really rejects the merge and the engine blocks without force
    Given a test-repo PR that the repo's real ruleset/branch protection will reject
    When the engine runs end to end against the test repo
    Then the outcome is BLOCKED, no merge occurs and no force-push is attempted

  @S-P3-07-8
  Scenario: The head really advancing at merge time makes the real match-head check fail with no merge
    Given a test-repo PR whose head advances between preflight and the real merge call
    When the engine merges with the expected head
    Then the real match-head check fails and no merge occurs on the test repo

  @S-P3-07-9
  Scenario: A real merge whose post-merge validation fails blocks downstream and escalates
    Given a test-repo PR that is really merged but whose post-merge validation then fails
    When the engine handles the post-merge result
    Then it is BLOCK_DOWNSTREAM_AND_ESCALATE, downstream is not released and no force-push occurs
