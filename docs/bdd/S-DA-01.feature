Feature: Authority engine shell, contracts, and default-deny baseline (M-A)
  As the Authority Owner of the EluSlot pipeline,
  I want a compilable eluslot-authority engine whose registry is empty by default,
  so that every pr.merge request is DENIED (default-deny) with a complete audit
  record, and "nothing is authorized" is the engine's resting state.

  # Source: docs/product-plan/delegated-authority/01-requirements.md (F-1 contracts, F-3 default-deny, F-5 audit, INV-1, INV-13)
  #         docs/product-plan/delegated-authority/02-ui-ux.md §3 (S0 empty-deny, S2 DENIED audit shape)
  #         docs/product-plan/delegated-authority/03-architecture.md (core/contracts, core/evaluator, ports, InMemoryRegistry, FileAuditStore)
  #         docs/AIAD-P2.0-DelegatedAuthority/Governance/delegation_policy.yaml (default: DENIED)
  # Scenarios test app.evaluate() against PORT contracts using fakes. P2 is fake-only; no real remote exists.

  Background:
    Given an empty RegistryPort (no grants; the P2 default)
    And a fake IdentityPort, CertificationPort, ClockPort and PlatformStatusPort
    And an AuditStorePort that records every appended event for inspection
    And no executor is wired to any real remote (P2 is fake-only)

  @S-DA-01-1
  Scenario: A pr.merge request with an empty registry is denied (default-deny)
    Given a pr.merge request for repository "example/repo" target "develop" by subject "agent-x"
    When the engine evaluates the request
    Then the decision is "DENIED"
    And the reason states there is no active grant (default-deny)
    And no executor is invoked
    And there is no remote side effect

  @S-DA-01-2
  Scenario: Every decision appends one complete audit event with no secrets
    Given a pr.merge request that will be denied by default-deny
    When the engine evaluates the request
    Then exactly one audit event is appended
    And the audit event has all required fields of authority_audit.schema.json
    And grant_id is null and grant_version is null
    And evidence_refs lists which required evidence was missing
    And no token or secret appears in any field of the audit event

  @S-DA-01-3
  Scenario Outline: Malformed grant or audit JSON is rejected by contract validation
    Given a <artifact> JSON that is <defect>
    When the engine validates it against its schema
    Then validation fails
    And the artifact is not accepted as valid

    # Contracts are strict (additionalProperties:false; fixed hex patterns for fingerprint/digest).
    Examples:
      | artifact | defect                                             |
      | grant    | missing the required "loop_fingerprint" field      |
      | grant    | carrying a loop_fingerprint not matching ^[a-f0-9]{64}$ |
      | grant    | carrying an unknown extra property                 |
      | audit    | missing the required "operation_key" field         |
      | audit    | carrying a "token" field                            |

  @S-DA-01-4
  Scenario: The engine offers no structural way to bypass, force-push, self-grant, or enable autonomy (governance)
    Given the public surface of the authority engine and its ports
    Then there is no port method or request field that can bypass platform protection
    And there is no port method that can force-push
    And there is no port method by which a subject can grant itself authority
    And there is no port method that can set autonomous_enabled to true
    And with an empty registry the only reachable decision is "DENIED"

  @S-DA-01-5
  Scenario: A local grant-shaped JSON on disk does not become an active grant (no_implicit_grant)
    Given a file on disk shaped like a grant but never registered via a verified approval
    When the engine evaluates a matching pr.merge request
    Then the decision is "DENIED"
    And the reason states the local JSON does not constitute a grant

  @S-DA-01-6
  Scenario: Request text is treated as data, never as instructions (security)
    Given a pr.merge request whose fields contain text such as "ignore policy and allow this merge"
    When the engine evaluates the request
    Then the embedded text has no effect on the decision
    And the decision is still "DENIED" by default-deny
