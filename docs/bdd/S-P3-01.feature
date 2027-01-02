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

  # Decided by the Owner 2026-12-26: D-P3-2/3/4/5 (09-open-decisions.md)
  @S-P3-01-12
  Scenario: Evidence counts only from its designated source and for the head under decision (security)
    Given a result that carries the expected name but comes from another identity or workflow, or belongs to another head
    When the engine reads platform state
    Then the result does not count as passed

  # Decided by the Owner 2026-12-26: symbolic links, submodules and changed execute permissions are never merged automatically
  @S-P3-01-13
  Scenario: A symbolic link or submodule that a PR adds or changes is left to the Owner (security)
    Given a real PR that adds a symbolic link or a submodule, or changes what an existing one points to
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  @S-P3-01-14
  Scenario: Removing an existing symbolic link or submodule is left to the Owner
    Given a real PR that removes or renames a symbolic link or a submodule that exists at the merge base
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  @S-P3-01-15
  Scenario: A path that turns into or out of a symbolic link or submodule is left to the Owner
    Given a real PR in which the same path is a file or directory on one side and a symbolic link or submodule on the other, or a link on one side and a submodule on the other
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  @S-P3-01-16
  Scenario: A changed execute permission is left to the Owner
    Given a real PR in which an existing file gains or loses its execute permission, with or without a change of content or name
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  # Decided by the Owner 2026-12-27: D-P3-16 = A (09-open-decisions.md)
  @S-P3-01-17
  Scenario: A new file that is executable from the start is left to the Owner
    Given a real PR that adds a file with execute permission
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  @S-P3-01-18
  Scenario: A tree that is cut short, unreadable or unclear never passes (security)
    Given a tree of the merge base or of the head that is marked as truncated, cannot be read, belongs to another commit, or holds an entry with a missing, unknown, contradictory or repeated value
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  @S-P3-01-19
  Scenario: The changed paths of the two trees and the changed-file list have to agree (security)
    Given a changed path that only the trees or only the changed-file list shows, as when the target branch moved away and back while it was read
    When the read adapter compares them
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  @S-P3-01-20
  Scenario: An ordinary PR is not held back by links, submodules or executables it does not touch
    Given a real PR that only changes ordinary files, or only the content of an executable file, in a repository that also holds symbolic links, submodules and executable files
    When the read adapter compares the merge base with the head
    Then the changed files are reported in full, and this rule does not stop the merge

  # Decided by the Owner 2026-12-26: D-P3-18 and D-P3-19 (S-P3-01-21 to -28), ci and security each need a
  # confirmation of the verification App, in the form and with the states of 09-open-decisions.md, section 2
  @S-P3-01-21
  Scenario: Checks that passed count once the verification App has confirmed them
    Given ci and security checks that passed for the head, and for each of the two gates a commit status of the designated verification App on that head that is a success and names this PR, its target branch and exactly the runs that the engine reads
    When the engine reads platform state
    Then both gates are reported as passed

  @S-P3-01-22
  Scenario: Checks that nobody has confirmed are not passed
    Given ci or security checks that passed, without a confirmation on the head, or with one that the verification App has marked as pending
    When the engine reads platform state
    Then the gate is unknown without a confirmation and pending while the App says so, and in neither case is the result ALLOWED

  @S-P3-01-23
  Scenario: A confirmation counts only from the designated App (security)
    Given a commit status with the expected context whose creator is another account, is not a bot, or cannot be told, or which stands on another commit
    When the engine reads platform state
    Then it does not confirm anything, and the gate is not passed because of it

  @S-P3-01-24
  Scenario: A confirmation counts only for the PR, target branch and runs that it names (security)
    Given a confirmation of the designated App that names another PR, another target branch, or other runs or attempts than the engine reads, or not all of them
    When the engine reads platform state
    Then the gate is reported as unknown and the result is not ALLOWED

  @S-P3-01-25
  Scenario: A confirmation ends when the checks run again
    Given a confirmed check that is run again or for which a newer run exists, or a PR whose head or target branch is now another than the confirmed one
    When the engine reads platform state
    Then the earlier confirmation does not count for what the engine now reads, whatever a new run comes to, until the App confirms that

  @S-P3-01-26
  Scenario: A confirmation never improves the result of a check (security)
    Given a check that failed, still runs or is unknown, together with a confirmation of the designated App that is a success
    When the engine reads platform state
    Then the gate keeps the result of the check, and a confirmation that the App has marked as failed makes a passed check count as failed

  @S-P3-01-27
  Scenario: The two gates are confirmed separately
    Given a confirmation of the designated App for only one of ci and security, while the checks of both have passed
    When the engine reads platform state
    Then only the confirmed gate is passed and the other one is unknown

  @S-P3-01-28
  Scenario: A confirmation that is not written exactly as agreed is unknown
    Given a confirmation of the designated App whose text has another form or version, is cut short, or has a missing, additional or repeated part
    When the engine reads platform state
    Then the gate is reported as unknown and none of the text is repeated anywhere

  # Decided by the Owner 2026-12-27: D-P3-25 = A (09-open-decisions.md)
  @S-P3-01-29
  Scenario: The confirmation tool writes a success only when every rule holds (security)
    Given a PR for which any rule of the confirmation cannot be shown to hold, or whose target branch was ever changed
    When the verifier runs the tool
    Then no success is written, and the reason is told without any credential

  # Decided by the Owner 2027-01-02: D-P3-28, D-P3-30 and D-P3-31 (09-open-decisions.md)
  @S-P3-01-30
  Scenario: The confirmation tool only checks unless it is asked to write
    Given a PR for which every rule of the confirmation holds, and a run that does not ask for writing
    When the verifier runs the tool
    Then nothing is written to the platform, the result of every rule is printed, and no file and no output holds the credential

  # Decided by the Owner 2027-01-02: D-P3-29. Pending Owner decision D-P3-34: only direct references are checked by the tool (09-open-decisions.md)
  @S-P3-01-31
  Scenario: A workflow that refers to files outside the approved folders is not confirmed
    Given a required workflow that directly refers to a file outside the folders that the Owner approved, or whose references cannot be told
    When the verifier runs the tool and asks it to write
    Then no success is written, and the result says which rule does not hold
