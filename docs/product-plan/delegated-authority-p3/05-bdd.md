# AIAD P3.0 Delegated Authority — BDD（預製期步驟 5）

> **層級：[L0 行為／驗收]**。每個 Story 的 Gherkin 情境（Given/When/Then），情境 ID `S-P3-0N-M`，含正常/負向/邊界/安全。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，唯 OQ-4 誤報率數值 Prod 前待補。
> 合併後拆成 `docs/bdd/S-P3-01.feature … S-P3-08.feature`。承接 [步驟 4 Stories]。只寫可觀察行為，不寫實作。

## 涵蓋原則

- 純判定邏輯（default-deny/exact/no_implicit_grant/AT-G1/forbidden）由 P2 core 設計、**待 P2 實作後落地**（P2 尚未實作）；P3 情境驗證「接上**真實** adapter 後仍端到端成立」＋真實世界情境（降級/逾時/不明/平台拒絕/祕密）。
- 真實整合情境對 **test/staging repo**，預設 `#[ignore]`、CI gated（S-P3-07）。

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
```

## S-P3-07 對 test/staging repo 真實整合驗證（CI gated）

```gherkin
Feature: Real integration against a test/staging repo (CI gated)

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

  Scenario: S-P3-07-6 Integration tests are ignored by default and run only in CI against the test repo
    Given the integration test suite
    When a normal local test run executes
    Then the integration tests are skipped unless explicitly enabled in CI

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
    Then it requires green health metrics and an Owner approval

  Scenario: S-P3-08-3 Turning the flag off immediately stops real execution (rollback)
    Given real execution is enabled
    When the flag is turned off
    Then real execution stops immediately without a code change

  Scenario: S-P3-08-4 The release requires a real approvedBy and a rollback plan (governance)
    Given the v0.2.0 Prod deployment card
    When it is validated
    Then approvedBy is a real non-dev-agent approver and rollbackPlan is present

  Scenario: S-P3-08-5 Any unauthorized side effect is a hard health failure → rollback
    Given the health metrics after enablement
    When any unauthorized remote side effect is observed
    Then it is treated as a hard failure and rollback is triggered

  Scenario: S-P3-08-6 A non-allowlisted target repo is refused; allowlist read from trusted base; default test-only
    Given a merge whose target repo is not in the configured allowlist, read from a trusted base (never the PR's own version)
    When the engine would execute
    Then it is refused and nothing is merged, a PR-supplied allowlist edit cannot widen it, and by default only the test/staging repo is allowed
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
| 冪等紀錄跨程序重啟（OQ-8 已決＝檔案式過 port） | S-P3-04-8 |

## 追溯骨架（步驟 6 補測試名）

| Story | 情境數 | 測試（步驟 6 填） |
|---|---|---|
| S-P3-01 | 9 | `s_p3_01_*` |
| S-P3-02 | 5 | `s_p3_02_*` |
| S-P3-03 | 9 | `s_p3_03_*` |
| S-P3-04 | 8 | `s_p3_04_*` |
| S-P3-05 | 6 | `s_p3_05_*` |
| S-P3-06 | 5 | `s_p3_06_*` |
| S-P3-07 | 9 | `s_p3_07_*` |
| S-P3-08 | 6 | `s_p3_08_*` |
| 合計 | 57 | — |
