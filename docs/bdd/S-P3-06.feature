Feature: Real adapters add no bypass surface (governance, cross-cutting)
  As the governance of the EluSlot pipeline,
  I want the real adapters to add no force, bypass or self-grant surface, pinned
  by type, layering and source scan,
  so that swapping fake for real can never introduce a way around the gates.

  # Source: docs/product-plan/delegated-authority-p3/01-requirements.md (INV-P3-3/6)
  #         docs/product-plan/delegated-authority-p3/03-architecture.md (section 9 structural governance; tests/layering.rs, tests/structural.rs)
  #         docs/product-plan/delegated-authority-p3/04-stories.md (S-P3-06)
  # All scenarios are type-level and source-scan assertions, not runtime assertions (continuing P2).

  @S-P3-06-1
  Scenario: Source scan finds no forbidden identifiers in adapters
    Given the adapters source
    When it is scanned
    Then no force_push, bypass, self_grant or self_modify identifier appears

  @S-P3-06-2
  Scenario: Layering forbids inner layers importing adapters, and adapters importing each other
    Given the crate's layering test
    When it is run
    Then core, ports and app do not import adapters, and adapters do not import one another

  @S-P3-06-3
  Scenario: The real merge port stays narrow (type level)
    Given the merge port and its real adapter
    When inspected at type level
    Then no parameter can force, bypass protection or override the target beyond the specified merge

  @S-P3-06-4
  Scenario: Credential types never appear in core, ports or app surfaces
    Given the core, ports and app surfaces
    When inspected
    Then no secrets-adapter credential type is exposed

  @S-P3-06-5
  Scenario: The GitHub adapter runs only an allowlisted command set (structure)
    Given the GitHub adapter's command construction
    When inspected at type level and by source scan
    Then it can run only allowlisted merge/read commands, with no "--admin", no "gh api" write verb (POST/PUT/PATCH/DELETE) and no force
