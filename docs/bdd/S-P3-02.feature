Feature: Credentials load from a secure source and never leak (cross-cutting)
  As the Authority Owner of the EluSlot pipeline,
  I want real credentials to load only at runtime from a secure source and to
  never be written anywhere,
  so that enabling real capability never leaks a secret into the repo, board,
  audit, logs or error messages.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (CS-P3-8, FR-P3-5, NFR security, INV-P3-7)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (adapters/secrets, injected into other adapters)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-02)

  Background:
    Given a SecretSource that can be configured present or empty
    And an AuditStorePort that records every appended event for inspection

  @S-P3-02-1
  Scenario: Credentials load from the secure source at runtime
    Given a token is present in the configured secure source
    When an adapter that needs it is constructed
    Then it obtains the credential without the value being written anywhere

  @S-P3-02-2
  Scenario: Missing credential yields Unavailable, not a crash or a value leak
    Given the secure source has no token
    When an adapter that needs it runs
    Then the port returns Unavailable and no error message contains the missing value

  @S-P3-02-3
  Scenario: No secret appears in audit, log or error text (security)
    Given adapters run with a real token
    When audit events, logs and error messages are inspected
    Then none contains the token or approval_ref in free text

  @S-P3-02-4
  Scenario: Credential types never leak to core, ports or app (structure)
    Given the surfaces of core, ports and app
    When inspected by source scan
    Then no credential type from the secrets adapter appears there

  @S-P3-02-5
  Scenario: An over-privileged or admin-scoped token is refused; test and prod tokens are distinct (security)
    Given a token whose scope exceeds least privilege (for example admin)
    When an adapter checks the token at startup
    Then it is refused, and the test and production tokens come from distinct configured sources

  @S-P3-02-6
  Scenario: Request text that looks like a credential is not recorded (security)
    Given a request whose subject, resource or target contains text shaped like a credential
    When the request is evaluated
    Then the decision is DENIED and no field of the audit event, the operation key included, contains that text
