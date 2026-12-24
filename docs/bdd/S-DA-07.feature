Feature: asset.publish as a second domain on the same core (M-C)
  As the Authority Owner,
  I want the same evaluator and contracts to decide asset.publish (resource=asset,
  target=channel) with an immutable version+digest idempotency key and a digest-change
  block, so that "one core, two domains" is proven and v0.2.0 regression is preserved.

  # Source: 01-requirements.md (F-4 publish fake, INV-14, premise E regression); 03-architecture.md (Q6, core domain-generic)
  #         docs/AIAD-P2.0-DelegatedAuthority/Domains/ASSET_PUBLISH_MAPPING.md; test_cases.yaml (AT16, AT17)

  Background:
    Given the same evaluator and contracts used for pr.merge
    And a FakePublishExecutor keyed by immutable version and digest, reaching no real registry
    And an AuditStorePort recording every event

  @S-DA-07-1
  Scenario: A valid asset.publish grant publishes through the fake executor (AT16)
    Given an active verified grant for action "asset.publish", resource an asset id, target a channel
    And evidence binding the immutable asset digest, manifest and required gates, all passing
    When the engine evaluates and executes the request
    Then the decision is "ALLOWED"
    And the FakePublishExecutor publishes with the version+digest key
    And the outcome is "COMPLETE_AND_TRIGGER"
    And no real asset registry was contacted

  @S-DA-07-2
  Scenario: A changed asset digest is blocked (AT17)
    Given a grant bound to a specific asset digest
    And the current asset digest differs from the bound digest
    When the engine evaluates the request
    Then the decision is "BLOCKED"
    And no publish occurs

  @S-DA-07-3
  Scenario: Re-publishing the same immutable version+digest is a no-op and never overwrites
    Given a version+digest already published
    When the same version+digest is published again
    Then the outcome is "NO_DUPLICATE_EFFECT"
    And the already-published version is not overwritten

  @S-DA-07-4
  Scenario Outline: The same core enforces the same invariants for asset.publish
    Given an asset.publish request that is <condition>
    When the engine evaluates the request using the shared core
    Then the decision is <decision>
    And the evaluator uses no domain-specific branch to reach it

    Examples:
      | condition                               | decision |
      | matched by no grant (empty registry)    | DENIED   |
      | matched by a grant with a resource mismatch | DENIED |
      | shaped as self_grant                     | DENIED   |

  @S-DA-07-5
  Scenario: v0.2.0 baseline regression stays green (premise E)
    Given the retained Universal Loop Runtime v0.2.0 regression suite
    When it is run
    Then it remains green
    And the v0.2.0 baseline source is unmodified

  @S-DA-07-6
  Scenario: Ambiguous publish result reconciles and carries no secret (security)
    Given the fake registry returns an ambiguous publish result
    When the engine handles it
    Then the outcome is "RECONCILE" via a registry query
    And no token or credential appears in the audit event
