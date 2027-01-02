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

  # Decided by the Owner 2026-12-25: D-P3-6 = D (09-open-decisions.md)
  @S-P3-06-6
  Scenario: The engine itself cannot start a program or reach the network (structure)
    Given the sources of the engine crate and of the assembly crate
    When they are scanned
    Then no file of the engine uses a process or network facility, and the one real command runner is in the assembly crate, where only its file starts a program

  # Decided by the Owner 2026-12-25: D-P3-6 = D (09-open-decisions.md)
  @S-P3-06-7
  Scenario: Only the designated adapters implement the merge port (structure)
    Given all implementations of the merge executor port
    When they are listed by source scan
    Then they are exactly the in-memory fake and the one designated GitHub merge adapter

  # Decided by the Owner 2026-12-25: D-P3-14 = A (09-open-decisions.md)
  @S-P3-06-8
  Scenario: A real assembly starts only with real adapters
    Given an assembly with the real merge executor in which any other part is missing, a fake or in-memory only
    When it is started
    Then it refuses to start and does not fall back to a fake

  # Decided by the Owner 2026-12-25: D-P3-14 = A (09-open-decisions.md)
  @S-P3-06-9
  Scenario: The original request is stored before anything is sent
    Given an allowed operation about to be sent
    When the original request cannot be stored, or the process restarts after sending
    Then in the first case nothing is sent, in the second the stored request is used to reconcile

  # Decided by the Owner 2026-12-27: D-P3-21 = A; the separate identities are a detail for the Owner to approve with PR #440 (09-open-decisions.md)
  @S-P3-06-10
  Scenario: The assembly starts only with checked credentials and separate identities (security)
    Given a listed repository whose credential fails its check, one credential used for test and production, or one account set for two roles that must be kept apart
    When the assembly is started
    Then it refuses to start and sends nothing

  # Detail for the Owner to approve with PR #440: one running assembly (09-open-decisions.md)
  @S-P3-06-11
  Scenario: Only one assembly runs at a time
    Given an assembly that is running
    When a second one, or a separate periodic check, is started
    Then the second one sends nothing and ends with a failing exit code

  # Decided by the Owner 2027-01-02: D-P3-35 to D-P3-38, one program that is started by hand (09-open-decisions.md)
  @S-P3-06-12
  Scenario: The program does one explicit action and tells by its exit code what came of it
    Given a command of the program that is complete, or one that is incomplete or not known
    When it is run by hand
    Then it does at most that one action and sends nothing unless the explicit option for sending is given, and its exit code tells apart: done, checked only, not sent, not started, uncertain, and stopped for the Owner. Any other code, also that of a program that was killed, counts as uncertain
