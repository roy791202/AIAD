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
