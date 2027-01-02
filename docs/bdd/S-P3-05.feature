Feature: Real authority source — issuance, verification, revocation (P3-C)
  As the Authority Owner of the EluSlot pipeline,
  I want grants to be registered only after a real issuer and approval are
  verified, and to be revocable,
  so that a really-verified grant allows an exactly-matching request while a
  forged, uncertified, revoked, absent or unverified one is refused.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (FR-P3-3, INV-P3-1/2)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (adapters/registry, identity, certification)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-05)

  Background:
    Given a real RegistryPort, IdentityPort and CertificationPort
    And an AuditStorePort that records every appended event for inspection

  @S-P3-05-1
  Scenario: A really-verified grant is registered and an exact request is allowed end-to-end
    Given a grant whose issuer and approval the real IdentityPort verifies, with a valid certificate
    When an exactly-matching pr.merge is evaluated
    Then the decision is ALLOWED, subject to the execution gates

  @S-P3-05-2
  Scenario: A forged approval is not registered; a matching request is denied (no_implicit_grant)
    Given an approval the real IdentityPort does not verify
    When registration is attempted and a matching request is evaluated
    Then the registry does not accept it and the request is DENIED

  @S-P3-05-3
  Scenario: Certificate, fingerprint or digest failure blocks
    Given an otherwise valid grant but real certification fails
    When the request is evaluated
    Then the decision is BLOCKED

  @S-P3-05-4
  Scenario: A revoked grant is denied
    Given a grant revoked in the real registry
    When a matching request is evaluated
    Then the decision is DENIED

  @S-P3-05-5
  Scenario: An empty or non-matching real registry is default-deny
    Given the real registry has no matching grant
    When a request is evaluated
    Then the decision is DENIED

  @S-P3-05-6
  Scenario: The registry rejects registration from an unverified source (security)
    Given a registration attempt not backed by a verified issuer
    When it is submitted
    Then the registry rejects it

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period (09-open-decisions.md)
  @S-P3-05-7
  Scenario: A revocation without proof from the Owner is refused and recorded (security)
    Given a revocation whose proof is missing, malformed or does not cover its content
    When it is submitted
    Then it is refused, the grant is unchanged and the refusal is recorded

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period (09-open-decisions.md)
  @S-P3-05-8
  Scenario: A proven revocation blocks new dispatch and is recorded
    Given a revocation with a valid proof from the Owner
    When a matching request is evaluated afterwards
    Then the decision is DENIED, the revocation is recorded, and an operation already sent is reconciled

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period (09-open-decisions.md)
  @S-P3-05-9
  Scenario: An approval covers exactly the content of its grant (security)
    Given an approved grant of which any field was changed afterwards
    When it is registered or evaluated
    Then the approval is not verified and the request is DENIED

  @S-P3-05-10
  Scenario: Another spelling of the repository name is not accepted
    Given a grant or a request that names the repository in another case or Unicode form than the platform reports
    When it is registered or evaluated
    Then the grant is refused, and the request matches no grant and is DENIED

  # Decided by the Owner 2027-01-02: D-P3-33, the approval counts and not who runs it, also while the local stop is set (09-open-decisions.md)
  @S-P3-05-11
  Scenario: Grants and revocations are registered only as the Owner approved them
    Given a grant or a revocation with or without an approval of the Owner on the platform, and records that match their index
    When the entry for it is run, also while the engine is running or the local stop is set
    Then only approved content takes effect, and success is reported only once the index is written. Run again after an interruption, it reports the same registration as done. A normal start registers nothing
