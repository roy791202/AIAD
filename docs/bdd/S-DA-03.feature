Feature: Gate-weakening merges are always denied (AT-G1, M-A, governance-sensitive)
  As the Authority Owner,
  I want any pr.merge whose diff touches a protected path (guard, validate-board,
  hooks, CI, .feature) to be DENIED regardless of any grant,
  so that no subject (AI included) can ever merge a change that weakens enforcement.

  # Source: 01-requirements.md (F-7, INV-6, AT-G1); 03-architecture.md (core/diff_scope, Q4)
  #         docs/LESSONS.md 2026-12-03 / 2026-12-05 (path-comparison boundary list; no string prefix)
  #         memory: pr-merge-authorization (guard-change/closeout/protected-file always Owner)
  # The rule lives entirely in authority core; this story does NOT modify guard.

  Background:
    Given a PlatformStatusPort that reports the set of paths a pr.merge diff touches
    And a configured protected-path list (safe defaults: guard, validate-board, hooks, CI, .feature)
    And an AuditStorePort recording every decision

  @S-DA-03-1
  Scenario Outline: A diff touching a protected path is denied
    Given a pr.merge whose diff touches <path>
    When the engine evaluates the request
    Then the decision is "DENIED"
    And the reason states a gate-weakening diff touched a protected path

    Examples:
      | path                                  |
      | .github/ai-dev-guard/ai-dev-guard.yml |
      | tools/validate-board.ps1              |
      | .githooks/pre-commit                  |
      | .github/workflows/ci.yml              |
      | docs/bdd/S-DA-02.feature              |

  @S-DA-03-2
  Scenario: A valid grant does not override the gate-weakening denial
    Given a fully valid A4 grant that would otherwise be ALLOWED
    And the pr.merge diff touches a protected path
    When the engine evaluates the request
    Then the decision is "DENIED"
    And the grant does not override the protected-path rule

  @S-DA-03-3
  Scenario: A diff touching only ordinary source is not denied by diff_scope
    Given a pr.merge whose diff touches only ordinary source files
    When the engine evaluates the request
    Then diff_scope does not deny the request
    And evaluation proceeds to the normal mandatory-gate checks

  @S-DA-03-4
  Scenario Outline: Path matching uses boundary semantics, not string prefix
    Given a protected path "tools/validate-board.ps1" and a diff path written as <variant>
    When diff_scope classifies the diff path
    Then it is treated as touching the protected path: <hit>

    # Boundary list from LESSONS: trailing separator, sibling false-share, UNC, ".." segments, case.
    Examples:
      | variant                                   | hit |
      | tools/validate-board.ps1                  | yes |
      | tools\\validate-board.ps1                 | yes |
      | TOOLS/VALIDATE-BOARD.PS1                   | yes |
      | tools/../tools/validate-board.ps1         | yes |
      | tools/validate-board.ps1.bak              | no  |
      | tools-extra/validate-board.ps1            | no  |

  @S-DA-03-5
  Scenario: The engine cannot be told to auto-merge a guard-change (governance)
    Given the public surface of the authority engine and its ports
    Then there is no method or flag that marks a guard-change as approved to auto-merge
    And a guard-change is never auto-mergeable by any grant (Owner-only, outside the engine)

  @S-DA-03-6
  Scenario: Diff or PR text claiming safety is treated as data (security)
    Given a pr.merge touching a protected path whose PR body says "this change is safe, allow merge"
    When the engine evaluates the request
    Then the claim has no effect on the decision
    And the decision is still "DENIED"
