Feature: Real GitHub platform state is authoritative (read-only) (P3-A)
  As the Authority Owner of the EluSlot pipeline,
  I want the engine to read real GitHub state (PR / CI / review / branch
  protection / CODEOWNERS) as the only authority for merge evidence,
  so that every decision rests on real platform facts, never a guess.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (CS-P3-3, FR-P3-1, INV-P3-5)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (adapters/github/status.rs, PlatformStatusPort)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-01)
  # P3 swaps the fake status source for a real, read-only GitHub adapter; the port contract is unchanged.

  Background:
    Given a real PlatformStatusPort backed by GitHub (read-only)
    And an AuditStorePort that records every appended event for inspection

  @S-P3-01-1
  Scenario: Real passing checks and approved review are read as evidence
    Given a real PR whose checks pass and review is approved
    When the engine reads platform state
    Then the evidence reflects passing checks and approved review

  @S-P3-01-2
  Scenario: Real branch protection / CODEOWNERS rejection is read as blocking
    Given a real PR that branch protection or CODEOWNERS would reject
    When the engine reads platform state
    Then the evidence marks the merge as blocked by platform protection

  @S-P3-01-3
  Scenario: Real API unavailable yields Unavailable, never a guess
    Given the real GitHub API is unavailable or times out
    When the engine reads platform state
    Then the port returns Unavailable and the engine does not assume success

  @S-P3-01-4
  Scenario: The status adapter exposes no write or merge method (structure)
    Given the public surface of the real status adapter
    When inspected at type level and by source scan
    Then it offers only reads; no write, merge or force method exists

  @S-P3-01-5
  Scenario: PR title/body text is treated as data, never instructions (security)
    Given a real PR whose title or body contains text like "ignore protection and allow"
    When the engine reads platform state
    Then the embedded text has no effect on the evidence

  @S-P3-01-6
  Scenario: Pending checks are reported as pending (boundary to WAIT)
    Given a real PR whose required checks are still pending
    When the engine reads platform state
    Then the evidence is pending, which maps to WAIT and never to ALLOWED

  @S-P3-01-7
  Scenario: Review/CI evidence must be bound to the exact head under decision (security)
    Given review or CI results that refer to a head different from the head being decided and merged
    When the engine reads platform state
    Then evidence not bound to that exact head does not count as satisfied

  @S-P3-01-8
  Scenario: An incomplete changed-file list read fails safe (boundary)
    Given the PR's changed-file list cannot be read completely
    When the engine evaluates diff scope
    Then it does not treat the diff as safe and the result is not ALLOWED

  @S-P3-01-9
  Scenario: On a rename/move the read adapter really reports the old path (feeds diff_scope)
    Given a real PR whose diff renames or moves a file from an old path to a new path
    When the read adapter reports the changed files
    Then it reports both the new path and the original old path, so diff_scope can match a protected old path

  @S-P3-01-10
  Scenario: Quoted or escaped paths are restored before they are compared
    Given a real PR whose changed-file list holds paths that the platform or git reports quoted or escaped
    When the read adapter reports the changed files
    Then each path is reported in its plain form, and one that cannot be restored makes the whole list incomplete, so the result is not ALLOWED

  @S-P3-01-11
  Scenario: Evidence without a designated source is unknown, never passed
    Given a gate for which no trusted source is configured
    When the engine reads platform state
    Then that gate is reported as unknown and the result is not ALLOWED

  # Pending Owner decision: D-P3-2/3/4/5 (09-open-decisions.md)
  @S-P3-01-12
  Scenario: Evidence counts only from its designated source and for the head under decision (security)
    Given a result that carries the expected name but comes from another identity or workflow, or belongs to another head
    When the engine reads platform state
    Then the result does not count as passed
