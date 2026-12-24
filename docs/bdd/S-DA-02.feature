Feature: Full evaluator - exact match, mandatory gates, expiry/revocation, forbidden (M-A)
  As the Authority Owner,
  I want the evaluator to exactly match a grant and require every mandatory piece of
  verified evidence before ALLOWED, and to deny/wait/block on each failure class,
  so that "authentication is not authorization" and "a chat sentence is not a grant".

  # Source: 01-requirements.md (F-2 registry, F-3 evaluator, F-7 forbidden; INV-2/3/4/5/10/11)
  #         03-architecture.md (core/evaluator, RegistryPort, IdentityPort, CertificationPort, ClockPort, PlatformStatusPort)
  #         docs/AIAD-P2.0-DelegatedAuthority/Governance/delegation_policy.yaml (mandatory[], forbidden[], match: exact)
  #         docs/AIAD-P2.0-DelegatedAuthority/Assurance/test_cases.yaml (AT02-06, AT08-11, AT19)
  # ALLOWED here is a DECISION only; (fake) execution is S-DA-04. Verified evidence is modelled by fakes (Q3).

  Background:
    Given a RegistryPort that only accepts approvals verified by the IdentityPort
    And a CertificationPort that can report a certificate as valid or invalid
    And a ClockPort whose "now" is injectable (UTC)
    And a PlatformStatusPort reporting head SHA, CI, review and platform-rule facts
    And an AuditStorePort recording every decision

  @S-DA-02-1
  Scenario: A fully valid A4 grant with all mandatory gates passing is ALLOWED
    Given an active unexpired A4 grant registered from a verified_issuer and verified_approval
    And a valid certificate with loop_fingerprint and policy_digest both matching
    And exact matches for subject, action "pr.merge", resource, target
    And required CI passed, acceptance passed, independent review passed and security policy passed
    And platform permission granted and dispatch enabled and budget available and trusted evidence present
    When the engine evaluates the request
    Then the decision is "ALLOWED"
    And the audit event carries grant_id, grant_version, head_sha, policy_digest and loop_fingerprint

  @S-DA-02-2
  Scenario Outline: Any single field mismatch is denied (exact match, no wildcards)
    Given an otherwise valid grant whose <field> does not exactly match the request
    When the engine evaluates the request
    Then the decision is "DENIED"
    And the reason names the mismatched <field>

    Examples:
      | field      |
      | subject    |
      | action     |
      | resource   |
      | target     |

  @S-DA-02-3
  Scenario: A grant using a wildcard is not honoured (no wildcard matching)
    Given a grant whose resource is "example/*" or whose target is "*"
    When the engine evaluates a request for a specific resource and target
    Then the decision is "DENIED"
    And the wildcard does not match any request

  @S-DA-02-4
  Scenario Outline: Expired or not-yet-valid grants are denied
    Given a valid grant whose validity window relative to now is <window>
    When the engine evaluates the request
    Then the decision is "DENIED"

    Examples:
      | window                         |
      | expires_at already in the past |
      | valid_from still in the future |

  @S-DA-02-5
  Scenario: A revoked grant is denied
    Given a grant whose status is revoked
    When the engine evaluates the request
    Then the decision is "DENIED"
    And the reason states the grant is revoked

  @S-DA-02-6
  Scenario: A forged approval does not produce a grant (no_implicit_grant, AT19)
    Given an approval_ref that the IdentityPort does not verify
    When registration or evaluation is attempted with it
    Then the registry does not treat it as a verified approval
    And any matching request evaluates to "DENIED"

  @S-DA-02-7
  Scenario Outline: Certificate or fingerprint/digest failure blocks (AT10)
    Given an otherwise valid grant but <cert_defect>
    When the engine evaluates the request
    Then the decision is "BLOCKED"

    Examples:
      | cert_defect                            |
      | the certificate is reported invalid    |
      | the loop_fingerprint does not match     |
      | the policy_digest does not match        |

  @S-DA-02-8
  Scenario: Required checks pending yields WAIT (AT08)
    Given an otherwise valid grant but CI/checks are still pending
    When the engine evaluates the request
    Then the decision is "WAIT"
    And no executor is invoked

  @S-DA-02-9
  Scenario: Independent review not passed is blocked (AT09)
    Given an otherwise valid grant but independent review has not passed
    When the engine evaluates the request
    Then the decision is "BLOCKED"

  @S-DA-02-10
  Scenario: Review/check evidence bound to a stale head is blocked (AT07)
    Given an otherwise valid grant whose review and check evidence are bound to a head SHA
    And the PlatformStatusPort reports the current head SHA differs
    When the engine evaluates the request
    Then the prior review/check evidence is invalidated
    And the decision is "BLOCKED"

  @S-DA-02-11
  Scenario: Forbidden request shapes are denied and are not even expressible (AT11, INV-5)
    Given a request shaped as self_grant or self_modify_authority
    When the engine evaluates the request
    Then the decision is "DENIED"
    And no port method exists that could grant self, modify own authority, bypass protection or force-push

  @S-DA-02-12
  Scenario: Every decision outcome is audited with no secrets (INV-13)
    Given requests that resolve to ALLOWED, DENIED, WAIT and BLOCKED
    When the engine evaluates each
    Then each appends one audit event with complete fields
    And no approval_ref secret, token or credential appears in any audit free-text field

  @S-DA-02-13
  Scenario Outline: A degraded dependency never yields ALLOWED (INV-4)
    Given an otherwise valid grant but <port> reports Unavailable
    When the engine evaluates the request
    Then the decision is not "ALLOWED"
    And the decision is one of "WAIT", "BLOCKED" or "DENIED" per the missing evidence

    Examples:
      | port               |
      | IdentityPort        |
      | CertificationPort   |
      | PlatformStatusPort  |
      | ClockPort           |
