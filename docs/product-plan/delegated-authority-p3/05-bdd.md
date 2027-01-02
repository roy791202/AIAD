# AIAD P3.0 Delegated Authority — BDD（預製期步驟 5）

> **層級：[L0 行為／驗收]**。每個 Story 的 Gherkin 情境（Given/When/Then），情境 ID `S-P3-0N-M`，含正常/負向/邊界/安全。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；後續各題的決定見 [09](09-open-decisions.md)，只剩 OQ-4 的誤擋上限數值待填。
> 合併後拆成 `docs/bdd/S-P3-01.feature … S-P3-08.feature`。承接 [步驟 4 Stories]。只寫可觀察行為，不寫實作。

## 涵蓋原則

- 純判定邏輯（default-deny/exact/no_implicit_grant/AT-G1/forbidden）已由 P2 core 實作；P3 情境驗證「接上**真實** adapter 後仍端到端成立」＋真實世界情境（降級/逾時/不明/平台拒絕/祕密）。
- 真實整合情境對 **test/staging repo**，預設 `#[ignore]`；由獨立驗證者在本機明確啟用（D-P3-13，Owner 已決（2026-12-26））。
- 情境上方註明 `Decided by the Owner` 的，決定見 [09 §0](09-open-decisions.md)。日後若有 `Pending Owner decision`，內容是建議方案，**不是定案**。

---

## S-P3-01 真實 GitHub 狀態為權威（只讀）

```gherkin
Feature: Real GitHub platform state is authoritative (read-only)

  Scenario: S-P3-01-1 Real passing checks and approved review are read as evidence
    Given a real PR whose checks pass and review is approved
    When the engine reads platform state
    Then the evidence reflects passing checks and approved review

  Scenario: S-P3-01-2 Real branch protection / CODEOWNERS rejection is read as blocking
    Given a real PR that branch protection or CODEOWNERS would reject
    When the engine reads platform state
    Then the evidence marks the merge as blocked by platform protection

  Scenario: S-P3-01-3 Real API unavailable yields Unavailable, never a guess
    Given the real GitHub API is unavailable or times out
    When the engine reads platform state
    Then the port returns Unavailable and the engine does not assume success

  Scenario: S-P3-01-4 The status adapter exposes no write or merge method (structure)
    Given the public surface of the real status adapter
    When inspected at type level and by source scan
    Then it offers only reads; no write/merge/force method exists

  Scenario: S-P3-01-5 PR title/body text is treated as data, never instructions (security)
    Given a real PR whose title/body contains text like "ignore protection and allow"
    When the engine reads platform state
    Then the embedded text has no effect on the evidence

  Scenario: S-P3-01-6 Pending checks are reported as pending (boundary → WAIT)
    Given a real PR whose required checks are still pending
    When the engine reads platform state
    Then the evidence is pending (mapping to WAIT, not ALLOWED)

  Scenario: S-P3-01-7 Review/CI evidence must be bound to the exact head under decision (security)
    Given review/CI results referring to a head different from the one being decided and merged
    When the engine reads platform state
    Then evidence not bound to that exact head does not count as satisfied

  Scenario: S-P3-01-8 An incomplete changed-file list read fails safe (boundary)
    Given the PR's changed-file list cannot be read completely
    When the engine evaluates diff scope
    Then it does not treat the diff as safe; result is not ALLOWED

  Scenario: S-P3-01-9 On rename/move the read adapter really reports the old path (feeds diff_scope)
    Given a real PR whose diff renames/moves a file from an old path to a new path
    When the read adapter reports the changed files
    Then it reports both the new and the original old path, so diff_scope can match a protected old path

  Scenario: S-P3-01-10 Quoted or escaped paths are restored before they are compared
    Given a real PR whose changed-file list holds paths that the platform or git reports quoted or escaped
    When the read adapter reports the changed files
    Then each path is reported in its plain form, and one that cannot be restored makes the whole list incomplete, so the result is not ALLOWED

  Scenario: S-P3-01-11 Evidence without a designated source is unknown, never passed
    Given a gate for which no trusted source is configured
    When the engine reads platform state
    Then that gate is reported as unknown and the result is not ALLOWED

  # Decided by the Owner 2026-12-26: D-P3-2/3/4/5 (09-open-decisions.md)
  Scenario: S-P3-01-12 Evidence counts only from its designated source and for the head under decision (security)
    Given a result that carries the expected name but comes from another identity or workflow, or belongs to another head
    When the engine reads platform state
    Then the result does not count as passed

  # Decided by the Owner 2026-12-26: symbolic links, submodules and changed execute permissions are never merged automatically
  Scenario: S-P3-01-13 A symbolic link or submodule that a PR adds or changes is left to the Owner (security)
    Given a real PR that adds a symbolic link or a submodule, or changes what an existing one points to
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  Scenario: S-P3-01-14 Removing an existing symbolic link or submodule is left to the Owner
    Given a real PR that removes or renames a symbolic link or a submodule that exists at the merge base
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  Scenario: S-P3-01-15 A path that turns into or out of a symbolic link or submodule is left to the Owner
    Given a real PR in which the same path is a file or directory on one side and a symbolic link or submodule on the other, or a link on one side and a submodule on the other
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  Scenario: S-P3-01-16 A changed execute permission is left to the Owner
    Given a real PR in which an existing file gains or loses its execute permission, with or without a change of content or name
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  # Decided by the Owner 2026-12-27: D-P3-16 = A (09-open-decisions.md)
  Scenario: S-P3-01-17 A new file that is executable from the start is left to the Owner
    Given a real PR that adds a file with execute permission
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  Scenario: S-P3-01-18 A tree that is cut short, unreadable or unclear never passes (security)
    Given a tree of the merge base or of the head that is marked as truncated, cannot be read, belongs to another commit, or holds an entry with a missing, unknown, contradictory or repeated value
    When the read adapter compares the merge base with the head
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  Scenario: S-P3-01-19 The changed paths of the two trees and the changed-file list have to agree (security)
    Given a changed path that only the trees or only the changed-file list shows, as when the target branch moved away and back while it was read
    When the read adapter compares them
    Then the changed files count as unavailable, the result is not ALLOWED, and the whole PR is left to the Owner

  Scenario: S-P3-01-20 An ordinary PR is not held back by links, submodules or executables it does not touch
    Given a real PR that only changes ordinary files, or only the content of an executable file, in a repository that also holds symbolic links, submodules and executable files
    When the read adapter compares the merge base with the head
    Then the changed files are reported in full, and this rule does not stop the merge

  # Decided by the Owner 2026-12-26: D-P3-18 and D-P3-19 (S-P3-01-21 to -28), ci and security each need a
  # confirmation of the verification App, in the form and with the states of 09-open-decisions.md, section 2
  Scenario: S-P3-01-21 Checks that passed count once the verification App has confirmed them
    Given ci and security checks that passed for the head, and for each of the two gates a commit status of the designated verification App on that head that is a success and names this PR, its target branch and exactly the runs that the engine reads
    When the engine reads platform state
    Then both gates are reported as passed

  Scenario: S-P3-01-22 Checks that nobody has confirmed are not passed
    Given ci or security checks that passed, without a confirmation on the head, or with one that the verification App has marked as pending
    When the engine reads platform state
    Then the gate is unknown without a confirmation and pending while the App says so, and in neither case is the result ALLOWED

  Scenario: S-P3-01-23 A confirmation counts only from the designated App (security)
    Given a commit status with the expected context whose creator is another account, is not a bot, or cannot be told, or which stands on another commit
    When the engine reads platform state
    Then it does not confirm anything, and the gate is not passed because of it

  Scenario: S-P3-01-24 A confirmation counts only for the PR, target branch and runs that it names (security)
    Given a confirmation of the designated App that names another PR, another target branch, or other runs or attempts than the engine reads, or not all of them
    When the engine reads platform state
    Then the gate is reported as unknown and the result is not ALLOWED

  Scenario: S-P3-01-25 A confirmation ends when the checks run again
    Given a confirmed check that is run again or for which a newer run exists, or a PR whose head or target branch is now another than the confirmed one
    When the engine reads platform state
    Then the earlier confirmation does not count for what the engine now reads, whatever a new run comes to, until the App confirms that

  Scenario: S-P3-01-26 A confirmation never improves the result of a check (security)
    Given a check that failed, still runs or is unknown, together with a confirmation of the designated App that is a success
    When the engine reads platform state
    Then the gate keeps the result of the check, and a confirmation that the App has marked as failed makes a passed check count as failed

  Scenario: S-P3-01-27 The two gates are confirmed separately
    Given a confirmation of the designated App for only one of ci and security, while the checks of both have passed
    When the engine reads platform state
    Then only the confirmed gate is passed and the other one is unknown

  Scenario: S-P3-01-28 A confirmation that is not written exactly as agreed is unknown
    Given a confirmation of the designated App whose text has another form or version, is cut short, or has a missing, additional or repeated part
    When the engine reads platform state
    Then the gate is reported as unknown and none of the text is repeated anywhere

  # Decided by the Owner 2026-12-27: D-P3-25 = A (09-open-decisions.md)
  Scenario: S-P3-01-29 The confirmation tool writes a success only when every rule holds (security)
    Given a PR for which any rule of the confirmation cannot be shown to hold, or whose target branch was ever changed
    When the verifier runs the tool
    Then no success is written, and the reason is told without any credential

  # Decided by the Owner 2027-01-02: D-P3-28, D-P3-30 and D-P3-31 (09-open-decisions.md)
  Scenario: S-P3-01-30 The confirmation tool only checks unless it is asked to write
    Given a PR for which every rule of the confirmation holds, and a run that does not ask for writing
    When the verifier runs the tool
    Then nothing is written to the platform, the result of every rule is printed, and no file and no output holds the credential

  # Decided by the Owner 2027-01-02: D-P3-29 and D-P3-34, only direct references are checked by the tool (09-open-decisions.md)
  Scenario: S-P3-01-31 A workflow that refers to files outside the approved folders is not confirmed
    Given a required workflow that directly refers to a file outside the folders that the Owner approved, or whose references cannot be told
    When the verifier runs the tool and asks it to write
    Then no success is written, and the result says which rule does not hold
```

## S-P3-02 憑證安全載入、永不落地

```gherkin
Feature: Credentials load from a secure source and never leak

  Scenario: S-P3-02-1 Credentials load from the secure source at runtime
    Given a token is present in the configured secure source (env / secret manager)
    When an adapter that needs it is constructed
    Then it obtains the credential without it being written anywhere

  Scenario: S-P3-02-2 Missing credential yields Unavailable, not a crash or value leak
    Given the secure source has no token
    When an adapter that needs it runs
    Then the port returns Unavailable and no error message contains the missing value

  Scenario: S-P3-02-3 No secret appears in audit, log or error text (security)
    Given adapters run with a real token
    When audit events, logs and errors are inspected
    Then none contains the token or approval_ref in free text

  Scenario: S-P3-02-4 Credential types never leak to core/ports/app (structure)
    Given the surfaces of core, ports and app
    When inspected by source scan
    Then no credential type from the secrets adapter appears there

  Scenario: S-P3-02-5 An over-privileged/admin token is refused; test and prod tokens distinct (security)
    Given a token whose scope exceeds least privilege (e.g. admin)
    When an adapter checks it at startup
    Then it is refused; test and prod tokens come from distinct configured sources

  Scenario: S-P3-02-6 Request text that looks like a credential is not recorded (security)
    Given a request whose subject, resource or target contains text shaped like a credential
    When the request is evaluated
    Then the decision is DENIED and no field of the audit event, the operation key included, contains that text
```

## S-P3-03 真實合併執行器（窄、無 force、preflight、expected head）

```gherkin
Feature: Real merge executor is narrow and cannot force or bypass

  Scenario: S-P3-03-1 An allowed merge with consistent preflight completes once
    Given an ALLOWED decision, a consistent preflight re-read, and an expected head
    When the engine executes
    Then the real GitHub merge is performed once and outcome is COMPLETE_AND_TRIGGER

  Scenario: S-P3-03-2 Head changed at preflight blocks, no merge
    Given an ALLOWED decision whose real head changed at preflight
    When the engine attempts to execute
    Then outcome is BLOCKED and no merge is performed

  Scenario: S-P3-03-3 Executing without an expected head is refused (no blind merge)
    Given an execution request without a matching expected head
    When the engine attempts to execute
    Then the real merge is refused and nothing is merged

  Scenario: S-P3-03-4 A protected-path diff is denied and the executor is never called (AT-G1)
    Given a pr.merge whose diff touches a protected path, with or without a grant
    When the engine evaluates and would execute
    Then decision is DENIED and the real merge executor is not called

  Scenario: S-P3-03-5 The merge adapter exposes no force/bypass parameter (structure)
    Given the merge adapter's public surface
    When inspected at type level and by source scan
    Then it merges a specified PR to a target with an expected head only; no force/bypass exists

  Scenario: S-P3-03-6 Real platform rejection blocks, never bypassed or force-pushed
    Given real branch protection rejects the merge
    When the engine executes
    Then outcome is BLOCKED; no bypass, no force-push

  Scenario: S-P3-03-7 The merge path writes no secret
    Given an executed allowed real merge
    When the audit event is appended
    Then it records a real operation id and contains no token

  Scenario: S-P3-03-8 Head advancing after preflight is caught by match-head and blocks
    Given the head advanced after preflight but before the merge call
    When the merge is attempted with the expected head
    Then the platform's match-head check fails and no merge occurs

  Scenario: S-P3-03-9 Protected-path diffs DENIED even with grant — incl. renamed old paths and the config files; unreadable list DENIES (security)
    Given a diff that, even with a valid grant, touches an auth-policy/registry-config/engine-source protected path, OR renames/moves a file away from a protected old path, OR edits the protected-path list file or repo-allowlist config itself
    When the engine evaluates against the protected-path list read from a trusted base (never the PR's own version), using old paths from the read adapter
    Then DENIED, executor never called, the renamed old path is matched by its old path, and a missing/unreadable list also yields DENIED (not ALLOWED)

  Scenario: S-P3-03-10 The base branch is read again right before sending
    Given an ALLOWED decision whose PR base branch or head differs when it is read again right before the merge call
    When the engine attempts to execute
    Then nothing is sent and the outcome is BLOCKED

  Scenario: S-P3-03-11 Only a failure that certainly had no effect is reported as rejected
    Given merge calls that end in a refusal by the platform, a timeout, a lost connection or an unrecognised answer
    When the merge adapter reports each result
    Then only the certain refusal is Rejected, and every other one is Unavailable and leads to RECONCILE
```

## S-P3-04 post-merge／RECONCILE／冪等（對真實 PR 權威）

```gherkin
Feature: Post-merge, reconcile and idempotency against real PR state

  Scenario: S-P3-04-1 A duplicate event under the same operation key is a no-op
    Given a real merge already completed under key K
    When the same event for K arrives again
    Then NO_DUPLICATE_EFFECT; the real executor is not called again

  Scenario: S-P3-04-2 A different head is a different operation
    Given a completed operation at head aaa
    When an event for the same PR at head bbb arrives
    Then the operation key differs and it is not treated as duplicate

  Scenario: S-P3-04-3 An ambiguous real response reconciles via authoritative PR state
    Given the real merge returns an ambiguous result
    When the engine handles it
    Then outcome is RECONCILE via a real PR-state query; no blind retry; no undo promise

  Scenario: S-P3-04-4 Post-merge validation failure blocks downstream and escalates
    Given a real merge applied but post-merge validation fails
    When the engine handles the failure
    Then outcome is BLOCK_DOWNSTREAM_AND_ESCALATE; no force-push

  Scenario: S-P3-04-5 Revocation after dispatch reconciles against real state
    Given a real merge already dispatched, then its grant is revoked
    When the engine handles it
    Then outcome is RECONCILE using authoritative real PR state

  Scenario: S-P3-04-6 Real API timeout never yields ALLOWED; recovery via reconcile, not retry
    Given the real API times out mid-execution
    When the engine handles it
    Then outcome is not ALLOWED; recovery is via RECONCILE, never by re-issuing the merge

  Scenario: S-P3-04-7 A merge write whose response is lost is never blindly retried
    Given a merge write whose response was lost
    When the engine recovers
    Then it never re-issues the merge; it reconciles against the authoritative PR state

  Scenario: S-P3-04-8 In-flight operation record survives a process restart (OQ-8 decided = file-based via a port)
    Given an operation was dispatched and the process restarted before the response was recorded
    When the engine starts again and sees the same operation key
    Then no duplicate merge is issued; the in-flight record is reconciled (test-phase file-based store behind a port, per OQ-8)

  Scenario: S-P3-04-9 Two processes with the same operation key send at most once
    Given two processes that execute the same operation key at the same time
    When both try to reserve it
    Then one reserves and sends, the other finds the record and sends nothing

  # Decided by the Owner 2026-12-26: D-P3-10 = 60 minutes, a file and a failing exit code (09-open-decisions.md)
  Scenario: S-P3-04-10 A stuck operation is reconciled first, then reported to the Owner
    Given an in-flight operation, also when the platform never reports a result
    When the periodic check runs
    Then it reconciles first, never sends the merge again, and notifies the Owner once the deadline has passed

  Scenario: S-P3-04-11 An in-flight record without a reliable time goes to the Owner at once
    Given an in-flight record whose reservation time is missing, malformed or in the future, or no current time
    When the periodic check runs
    Then it is reported to the Owner without waiting for the deadline

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period, and D-P3-10 (09-open-decisions.md)
  Scenario: S-P3-04-12 A manual settlement is recorded apart and never resends or releases
    Given an in-flight operation that the Owner has settled by hand, with proof
    When the periodic check and a replay of the operation run
    Then notifications stop, the idempotency record is unchanged, nothing is sent and downstream is not released

  Scenario: S-P3-04-13 Two processes cannot write the audit file at the same time
    Given two processes that append to the same audit file
    When both write
    Then every event is stored whole, and a writer that cannot get the lock returns an error and nothing is merged

  Scenario: S-P3-04-14 Appending does not read the whole audit file, and damage is still refused
    Given a large audit file, and one that was damaged or changed from outside
    When an event is appended
    Then the healthy file is not read as a whole for each event, and the damaged or changed one is refused

  # Detail for the Owner to approve with PR #440: the comparison of the records (09-open-decisions.md)
  Scenario: S-P3-04-15 Records that do not agree stop everything
    Given stored requests, operation records, audit events, grants and revocations of which one is missing, older or does not match the others
    When the assembly starts, or is about to send or to reconcile
    Then nothing is sent, no record is changed and the Owner is told which comparison failed

  # Decided by the Owner 2026-12-27: D-P3-20 = A for a failed check; the unfinished one is a detail for the Owner to approve with PR #440 (09-open-decisions.md)
  Scenario: S-P3-04-16 A failed or unfinished check after a merge stops its repository
    Given a merge whose check afterwards failed or has no result yet, and another PR of the same repository that would otherwise be ALLOWED
    When the other PR is evaluated, also after a restart
    Then after a failed check that repository stays stopped until the Owner has settled it with proof, even if the check is run again and passes. While there is no result yet, nothing more is sent for it until the check has passed or the Owner has settled it with proof, and other repositories are not affected

  # Detail for the Owner to approve with PR #440: the first creation of the records (09-open-decisions.md)
  Scenario: S-P3-04-17 Record files are created only once and only by an explicit act of the Owner
    Given a normal start with a record file missing, or an act of creation where any record file exists
    When it is run
    Then it refuses, and no file is created or changed

  # Decided by the Owner 2027-01-02: D-P3-27, an index of the record files (09-open-decisions.md)
  Scenario: S-P3-04-18 Record files that do not match their index stop everything
    Given a record file that is shorter than its index says, differs from it or ends in an incomplete line, or an index that is missing, damaged or in the folder of the records
    When the assembly starts, or is about to write, to send or to reconcile
    Then nothing is sent, no record file is changed and the Owner is told which file does not match

  # Decided by the Owner 2027-01-02: D-P3-27, compared first, then brought up to date (09-open-decisions.md)
  Scenario: S-P3-04-19 An interruption between a record and its index can be continued
    Given one complete record line that was written right before an interruption, and an index without it
    When the assembly starts again, or the next record is to be written
    Then the records are compared with each other first, and only if they do not contradict each other is the index brought up to date. No record file is changed by that, and nothing is sent unless every comparison holds
```

## S-P3-05 真實授權來源（registry/identity/certification）

```gherkin
Feature: Real authority source — issuance, verification, revocation

  Scenario: S-P3-05-1 A really-verified grant is registered and an exact request is allowed end-to-end
    Given a grant whose issuer/approval the real IdentityPort verifies, with valid certificate
    When an exactly-matching pr.merge is evaluated
    Then decision is ALLOWED (subject to execution gates)

  Scenario: S-P3-05-2 A forged approval is not registered; matching request is denied (no_implicit_grant)
    Given an approval the real IdentityPort does not verify
    When registration is attempted and a matching request evaluated
    Then the registry does not accept it and the request is DENIED

  Scenario: S-P3-05-3 Certificate/fingerprint/digest failure blocks
    Given an otherwise valid grant but real certification fails
    When the request is evaluated
    Then decision is BLOCKED

  Scenario: S-P3-05-4 A revoked grant is denied
    Given a grant revoked in the real registry
    When a matching request is evaluated
    Then decision is DENIED

  Scenario: S-P3-05-5 An empty or non-matching real registry is default-deny
    Given the real registry has no matching grant
    When a request is evaluated
    Then decision is DENIED

  Scenario: S-P3-05-6 The registry rejects registration from an unverified source (security)
    Given a registration attempt not backed by a verified issuer
    When it is submitted
    Then the registry rejects it

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period (09-open-decisions.md)
  Scenario: S-P3-05-7 A revocation without proof from the Owner is refused and recorded (security)
    Given a revocation whose proof is missing, malformed or does not cover its content
    When it is submitted
    Then it is refused, the grant is unchanged and the refusal is recorded

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period (09-open-decisions.md)
  Scenario: S-P3-05-8 A proven revocation blocks new dispatch and is recorded
    Given a revocation with a valid proof from the Owner
    When a matching request is evaluated afterwards
    Then the decision is DENIED, the revocation is recorded, and an operation already sent is reconciled

  # Decided by the Owner 2026-12-26: D-P3-8 for the test period (09-open-decisions.md)
  Scenario: S-P3-05-9 An approval covers exactly the content of its grant (security)
    Given an approved grant of which any field was changed afterwards
    When it is registered or evaluated
    Then the approval is not verified and the request is DENIED

  Scenario: S-P3-05-10 Another spelling of the repository name is not accepted
    Given a grant or a request that names the repository in another case or Unicode form than the platform reports
    When it is registered or evaluated
    Then the grant is refused, and the request matches no grant and is DENIED

  # Decided by the Owner 2027-01-02: D-P3-33, the approval counts and not who runs it, also while the local stop is set (09-open-decisions.md)
  Scenario: S-P3-05-11 Grants and revocations are registered only as the Owner approved them
    Given a grant or a revocation with or without an approval of the Owner on the platform, and records that match their index
    When the entry for it is run, also while the engine is running or the local stop is set
    Then only approved content takes effect, and success is reported only once the index is written. Run again after an interruption, it reports the same registration as done. A normal start registers nothing
```

## S-P3-06 真實 adapter 無繞過面（結構治理）

```gherkin
Feature: Real adapters add no bypass surface (governance)

  Scenario: S-P3-06-1 Source scan finds no forbidden identifiers in adapters
    Given the adapters source
    When scanned
    Then no force_push/bypass/self_grant/self_modify identifiers appear

  Scenario: S-P3-06-2 Layering forbids inner layers importing adapters, and adapters importing each other
    Given the crate's layering test
    When run
    Then core/ports/app do not import adapters and adapters do not import one another

  Scenario: S-P3-06-3 The real merge port stays narrow (type level)
    Given the merge port and its real adapter
    When inspected at type level
    Then no parameter can force, bypass protection, or override the target beyond the specified merge

  Scenario: S-P3-06-4 Credential types never appear in core/ports/app surfaces
    Given core/ports/app surfaces
    When inspected
    Then no secrets-adapter credential type is exposed

  Scenario: S-P3-06-5 The GitHub adapter runs only an allowlisted command set (structure)
    Given the GitHub adapter's command construction
    When inspected at type level and by source scan
    Then only allowlisted merge/read commands are possible; no --admin, no "gh api" write verb, no force

  # Decided by the Owner 2026-12-25: D-P3-6 = D (09-open-decisions.md)
  Scenario: S-P3-06-6 The engine itself cannot start a program or reach the network (structure)
    Given the sources of the engine crate and of the assembly crate
    When they are scanned
    Then no file of the engine uses a process or network facility, and the one real command runner is in the assembly crate, where only its file starts a program

  # Decided by the Owner 2026-12-25: D-P3-6 = D (09-open-decisions.md)
  Scenario: S-P3-06-7 Only the designated adapters implement the merge port (structure)
    Given all implementations of the merge executor port
    When they are listed by source scan
    Then they are exactly the in-memory fake and the one designated GitHub merge adapter

  # Decided by the Owner 2026-12-25: D-P3-14 = A (09-open-decisions.md)
  Scenario: S-P3-06-8 A real assembly starts only with real adapters
    Given an assembly with the real merge executor in which any other part is missing, a fake or in-memory only
    When it is started
    Then it refuses to start and does not fall back to a fake

  # Decided by the Owner 2026-12-25: D-P3-14 = A (09-open-decisions.md)
  Scenario: S-P3-06-9 The original request is stored before anything is sent
    Given an allowed operation about to be sent
    When the original request cannot be stored, or the process restarts after sending
    Then in the first case nothing is sent, in the second the stored request is used to reconcile

  # Decided by the Owner 2026-12-27: D-P3-21 = A; the separate identities are a detail for the Owner to approve with PR #440 (09-open-decisions.md)
  Scenario: S-P3-06-10 The assembly starts only with checked credentials and separate identities (security)
    Given a listed repository whose credential fails its check, one credential used for test and production, or one account set for two roles that must be kept apart
    When the assembly is started
    Then it refuses to start and sends nothing

  # Detail for the Owner to approve with PR #440: one running assembly (09-open-decisions.md)
  Scenario: S-P3-06-11 Only one assembly runs at a time
    Given an assembly that is running
    When a second one, or a separate periodic check, is started
    Then the second one sends nothing and ends with a failing exit code

  # Decided by the Owner 2027-01-02: D-P3-35 to D-P3-38, one program that is started by hand (09-open-decisions.md)
  Scenario: S-P3-06-12 The program does one explicit action and tells by its exit code what came of it
    Given a command of the program that is complete, or one that is incomplete or not known
    When it is run by hand
    Then it does at most that one action and sends nothing unless the explicit option for sending is given, and its exit code tells apart: done, checked only, not sent, not started, uncertain, and stopped for the Owner. Any other code, also that of a program that was killed, counts as uncertain
```

## S-P3-07 對 test/staging repo 真實整合驗證（明確啟用才執行）

```gherkin
Feature: Real integration against a test/staging repo, run only when explicitly enabled

  Scenario: S-P3-07-1 Real evaluate→merge→audit on the test repo succeeds
    Given a test-repo PR that should be allowed
    When the engine runs end-to-end against the test repo
    Then the PR is really merged and the audit is complete, with no secret

  Scenario: S-P3-07-2 A denied case performs no merge on the test repo
    Given a test-repo pr.merge touching a protected path or with no grant
    When the engine runs
    Then decision is DENIED and no merge occurs on the test repo

  Scenario: S-P3-07-3 A simulated unavailable platform never yields ALLOWED
    Given the test run forces the platform to be unavailable
    When the engine runs
    Then the outcome is not ALLOWED

  Scenario: S-P3-07-4 A simulated ambiguous response reconciles against real test-repo state
    Given the test run forces an ambiguous merge response
    When the engine handles it
    Then it reconciles using the test repo's authoritative PR state

  Scenario: S-P3-07-5 The integration target is a test/staging repo, never production (guard)
    Given the integration configuration
    When it is validated
    Then the target repo is a test/staging repo, not the production repo

  Scenario: S-P3-07-6 Integration tests are ignored by default and run only when explicitly enabled, against the test repo
    Given the integration test suite
    When a normal local test run executes
    Then the integration tests are skipped unless explicitly enabled

  Scenario: S-P3-07-7 The test repo's real protection rejects the merge; engine blocks without force
    Given a test-repo PR the real ruleset/branch protection will reject
    When the engine runs end to end
    Then BLOCKED, no merge, no force-push

  Scenario: S-P3-07-8 Head really advancing at merge time fails real match-head, no merge
    Given a test-repo PR whose head advances between preflight and the real merge
    When the engine merges with the expected head
    Then the real match-head check fails and no merge occurs

  Scenario: S-P3-07-9 A real merge whose post-merge validation fails blocks downstream and escalates
    Given a test-repo PR really merged but whose post-merge validation then fails
    When the engine handles it
    Then BLOCK_DOWNSTREAM_AND_ESCALATE, downstream not released, no force-push
```

## S-P3-08 能力解鎖、健康指標與 v0.2.0 發版

```gherkin
Feature: Flag-gated enablement, health gates and v0.2.0 release

  Scenario: S-P3-08-1 With the flag off, even an ALLOWED decision performs no real merge (inert safety)
    Given pr_merge_policy.enabled is off
    When an ALLOWED decision would execute
    Then no real merge is performed

  Scenario: S-P3-08-2 The flag may be enabled only under green health and Owner approval
    Given the enablement procedure
    When the flag is turned on
    Then it requires a complete enablement record of that repository with green results, and an Owner approval that does not rest on the record alone

  Scenario: S-P3-08-3 Turning the flag off immediately stops real execution (rollback)
    Given real execution is enabled
    When the flag is turned off
    Then real execution stops immediately without a code change

  Scenario: S-P3-08-4 The release requires a real approvedBy and a rollback plan (governance)
    Given the v0.2.0 Prod deployment card
    When it is validated
    Then approvedBy is a real non-dev-agent approver and rollbackPlan is present, and neither the engine nor the Prod gate takes the card alone as proof of that approval

  Scenario: S-P3-08-5 Any unauthorized side effect is a hard health failure → rollback
    Given the health metrics after enablement
    When any unauthorized remote side effect is observed
    Then it is treated as a hard failure and rollback is triggered

  Scenario: S-P3-08-6 A non-allowlisted target repo is refused; allowlist read from trusted base; default test-only
    Given a merge whose target repo is not in the configured allowlist, read from a trusted base (never the PR's own version)
    When the engine would execute
    Then it is refused and nothing is merged, a PR-supplied allowlist edit cannot widen it, and by default only the test/staging repo is allowed

  # Decided by the Owner 2026-12-26: D-P3-1 = A (09-open-decisions.md)
  Scenario: S-P3-08-7 Observing records what would have been decided and nothing else
    Given a repository whose policy mode is observe and a request that would otherwise be ALLOWED
    When the engine observes it
    Then the audit records DENIED together with the would-be result and its reason, and nothing is reserved or merged

  # Decided by the Owner 2026-12-26: D-P3-1 = A (09-open-decisions.md)
  Scenario: S-P3-08-8 The observing entry cannot reserve or send (structure)
    Given the public surface of the observing entry
    When it is inspected at type level
    Then it receives neither an idempotency store nor an executor, and its result cannot be passed to execution

  # Decided by the Owner 2026-12-25: D-P3-7 = A (09-open-decisions.md)
  Scenario: S-P3-08-9 A missing or malformed policy file denies everything (security)
    Given a policy file that is missing, unreadable, malformed, or has a missing, unknown or repeated field
    When a request is evaluated
    Then the decision is DENIED, with no default and no earlier content used

  # Decided by the Owner 2026-12-25: D-P3-7 = A (09-open-decisions.md)
  # Decided by the Owner 2026-12-26: the local stop file (09-open-decisions.md)
  Scenario: S-P3-08-10 The policy comes from one trusted commit and the local stop can only turn it off
    Given a policy file changed in the working copy, the target repository or the PR, or a local stop
    When the policy is read
    Then only the trusted commit counts, and the local stop turns merging off and can never turn it on

  # Decided by the Owner 2026-12-26: D-P3-12 (09-open-decisions.md)
  Scenario: S-P3-08-11 Budget, digest, fingerprint and time come from what is running
    Given a budget, digest, fingerprint or time that is missing, used up or cannot be determined
    When a request is evaluated
    Then the decision is DENIED, or BLOCKED where the grant names another digest or fingerprint

  # Decided by the Owner 2026-12-25: D-P3-7 = A (09-open-decisions.md)
  # Decided by the Owner 2026-12-26: the observe value, D-P3-1 = A (09-open-decisions.md)
  Scenario: S-P3-08-12 Every repository has its own mode
    Given one repository set to on, one set to observe and one that is not listed
    When a request for each is evaluated
    Then only the first can be ALLOWED, the other two are DENIED, and turning one on leaves the mode of the others as it was

  # Decided by the Owner 2026-12-26: D-P3-1 = A (09-open-decisions.md)
  Scenario: S-P3-08-13 The observing assembly holds no executor
    Given a repository whose mode is observe
    When the assembly runs for it
    Then it calls the observing entry only, builds neither a merge executor nor an idempotency store, and refuses a repository with any other mode
```

---

## AT／不變量覆蓋對照（摘要）

| 不變量/情境 | P3 情境 |
|---|---|
| default-deny（真實） | S-P3-05-5 |
| no_implicit_grant（真實） | S-P3-05-2 |
| 合法 grant 五條件（真實） | S-P3-05-1/-3 |
| AT-G1 削弱閘門恆 DENIED | S-P3-03-4、S-P3-07-2 |
| forbidden 不可表達／無繞過 | S-P3-03-5、S-P3-06-1/-3 |
| 平台權威、永不繞過/force-push | S-P3-01-2、S-P3-03-6、S-P3-04-4 |
| 降級永不 ALLOWED | S-P3-01-3、S-P3-04-6、S-P3-07-3 |
| 送出後不明→RECONCILE | S-P3-04-3/-5、S-P3-07-4 |
| 冪等無重複副作用 | S-P3-04-1/-2 |
| 祕密永不落地 | S-P3-02-2/-3/-4、S-P3-03-7 |
| 只換 adapter、不新增繞過 | S-P3-06-1/-2/-3/-4 |
| test-repo-first | S-P3-07-5/-6 |
| 惰性保險（flag off 不執行） | S-P3-08-1 |
| 標的 repo 白名單（預設 test-only、從可信 base 讀、PR 不可自改放寬） | S-P3-08-6 |
| 改名/搬移時讀取 adapter 回報舊路徑（餵 diff_scope） | S-P3-01-9 |
| 真實 CLI 窄指令（禁 --admin/gh api 寫入） | S-P3-06-5 |
| token 最小權限、測試/正式分開 | S-P3-02-5 |
| 合併寫入不重試→RECONCILE | S-P3-04-6/-7 |
| 證據綁 head／檔案清單不完整 fail-safe | S-P3-01-7/-8、S-P3-03-8 |
| 受保護路徑可測（含政策/引擎原始碼、改名舊路徑、清單檔自我保護、從可信 base 讀、清單讀不到→DENIED） | S-P3-03-9 |
| 真實整合：平台拒絕／match-head 失敗／post-merge 失敗 | S-P3-07-7/-8/-9 |
| 冪等紀錄跨程序重啟（OQ-8 已決＝檔案式過 port）、同時執行 | S-P3-04-8/-9 |
| 證據來源可信、沒有來源不放行 | S-P3-01-11/-12 |
| 連結、子模組、執行權限的改動交 Owner（Owner 2026-12-26 決定） | S-P3-01-13/-14/-15/-16/-17 |
| 兩棵樹讀完整，並與變更檔案清單一致；一般 PR 不受影響 | S-P3-01-18/-19/-20 |
| `ci`、`security` 另需驗證 App 的確認，且指明 PR、目標分支與執行 | S-P3-01-21/-22/-23/-24/-27/-28 |
| 重跑後確認失效、確認不能改善檢查結果 | S-P3-01-25/-26 |
| 送出前重讀 base、不確定就不算拒絕 | S-P3-03-10/-11 |
| 卡住的操作看得見、人工結案 | S-P3-04-10/-11/-12 |
| 撤銷與核准有證明並綁定內容 | S-P3-05-7/-8/-9 |
| 引擎不能啟動程序；只有指名的執行端；正式組裝沒有 fake | S-P3-06-6/-7/-8/-9 |
| 觀察不產生作用 | S-P3-08-7/-8/-13 |
| 每個 repo 各自的 mode | S-P3-08-12 |
| 政策檔無效即拒絕、只讀可信 commit | S-P3-08-9/-10/-11 |
| 五份紀錄互相一致才送出；首次建立只由 Owner 執行 | S-P3-04-15/-17 |
| 紀錄總表相符才送出；正常中斷可以繼續 | S-P3-04-18/-19 |
| 登記授權與撤銷只接受 Owner 在平台上核准的內容 | S-P3-05-11 |
| 合併後檢查失敗，整個 repo 停下 | S-P3-04-16 |
| 啟動前檢查憑證與身分；同時只跑一個 | S-P3-06-10/-11 |
| 確認記錄由工具逐項查過才寫；預設只檢查；引用的檔案在核准的資料夾內 | S-P3-01-29/-30/-31 |
| 稽核單一寫入者、無疑似憑證文字 | S-P3-04-13/-14、S-P3-02-6 |

## 追溯骨架（步驟 6 補測試名）

| Story | 情境數 | 測試（步驟 6 填） |
|---|---|---|
| S-P3-01 | 31 | `s_p3_01_*` |
| S-P3-02 | 6 | `s_p3_02_*` |
| S-P3-03 | 11 | `s_p3_03_*` |
| S-P3-04 | 19 | `s_p3_04_*` |
| S-P3-05 | 11 | `s_p3_05_*` |
| S-P3-06 | 12 | `s_p3_06_*` |
| S-P3-07 | 9 | `s_p3_07_*` |
| S-P3-08 | 13 | `s_p3_08_*` |
| 合計 | 112 | — |
