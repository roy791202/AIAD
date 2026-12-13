# PD-GIT-PULL-FF-01 — Independent TDD review

**Verdict:** **TDD_FAIL** — prior **TDD_PASS** on `d662139` is **withdrawn** and **not valid for merge**.

High-tier **RETURN WITH DEFECTS** on draft PR **#184**:
- **D1:** `+refspec` in the **branch** slot must be refused
- **D2:** `--no-autostash` / dirty overwrite must fail honestly

Named `pd_git_pull_ff_01_*` 6/6 PASS on `d662139` did **not** cover D1/D2. Independent TDD will re-run named tests **after** the implementer pushes those fixes. Until that re-run, do not merge.

**Date (UTC):** 2026-12-13T19:22:30Z (TDD_PASS withdrawn; waiting for D1/D2)  
**Prior named-test re-run:** 2026-12-13T19:20:17Z on `d662139` (PASS, superseded)  
**Verifier:** `bc-63a44347-f5e4-5db8-90a6-71e9e6656928` (`independent-tdd-PD-GIT-PULL-FF-01`; did **not** implement this slice)  
**Implementer:** `dev-agent (cursor-grok-4.6, PD-GIT-PULL-FF-01)` — test commit `2886976` (`Cursor Agent`), READY_FOR_TDD board commit `d662139` — **distinct** from verifier  
**High-tier review:** **RETURN WITH DEFECTS** (`bc-a47dbce0`). This TDD agent does not merge or implement D1/D2.

**Reviewed implementer tree:** `feature/PD-GIT-PULL-FF-01-pull-ff-only` / `cursor/git-pull-ff-only-3e1a` at **`d6621395dfdee7f40ee0fb91754457feebf9412c`** (detached checkout; product/tests not edited)  
**Draft PR:** https://github.com/roy791202/AIAD/pull/184  
**BDD:** scenarios `PD-GIT-PULL-FF-01-1` / `01-2` / `01-3`. `.feature` is on unmerged preprod PR **#183**, not on `d662139`.

Implementer board `tdd=Green` / “6 passed” is **not** used as evidence. This file records an independent re-run.

## Commands (independent re-run)

Toolchain: `rustc 1.83.0 (90b35a623 2024-11-26)`, `cargo 1.83.0 (5ffbef321 2024-10-29)`, `git 2.43.0`.  
Cwd unless noted: `apps/sgenaxis-desktop`.

### A. Named tests on `d662139` (required for this verdict)

| Step | Command | Exit | Notes |
|------|---------|------|-------|
| A1 | `git checkout --detach d662139` then `cargo test -p sgenaxis-adapters --lib pd_git_pull_ff_01_ -- --nocapture` | **0** | **6 passed**, 0 failed, 0 ignored |

Log: `reports/dispatch-pd/PD-GIT-PULL-FF-01-evidence/named-tests-d662139.txt`.

```
running 6 tests
test tests_git::pd_git_pull_ff_01_1_denied_approval_does_not_pull ... ok
test tests_git::pd_git_pull_ff_01_2_granted_ff_only_fast_forwards_head ... ok
test tests_git::pd_git_pull_ff_01_3_diverged_dirty_rebase_noff_ghost_empty_fail_honestly ... ok
test tests_git02::std_write_temp::pd_git_pull_ff_01_1_std_denied_does_not_move_head ... ok
test tests_git02::std_write_temp::pd_git_pull_ff_01_2_std_granted_fast_forwards_without_merge_commit ... ok
test tests_git02::std_write_temp::pd_git_pull_ff_01_3_std_diverged_dirty_rebase_noff_ghost_empty_fail_honestly ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 200 filtered out; finished in 0.19s
```

No `#[ignore]` / skip / only on these six tests. Assertions require `PermissionDenied` on deny, HEAD/worktree unchanged, ff-only HEAD move without merge commit (`parent_oids` length 1), `--rebase`/`--no-ff`/`--force`/`+refspec`/ghost/empty fail, diverged and dirty refuse without rewrite.

### B. Prior re-run on `main` (`962c0a6`) — named tests were NOT RUN

| Step | Command | Exit | Notes |
|------|---------|------|-------|
| B1 | `cargo test -p sgenaxis-adapters std_write_pull_ff_only_updates_head_or_refuses_diverged_and_dirty -- --nocapture` | **0** | **1 passed** |
| B2 | `cargo test -p sgenaxis-adapters fake_git_write_pull_ff_only_denied_diverged_dirty_and_ff_success -- --nocapture` | **0** | **1 passed** |
| B3 | `cargo test -p sgenaxis-adapters --lib gated_git_write_blocks_fetch_even_when_approved -- --nocapture` | **0** | **1 passed** |
| B4 | `cargo test -p sgenaxis-host --lib ipc::tests -- --nocapture` | **0** | **3 passed** |
| B5 | `cd src-tauri && cargo test --lib git_write_pull_ff_only_gated_and_allowlisted -- --nocapture` | **101** | **NOT RUN** (Cargo 1.83 / `edition2024` on `cssparser-macros-0.7.1`) |
| B6 | Native Tauri UI | — | **NOT RUN** |
| B7 | `pd_git_pull_ff_01_*` on `main` | — | **NOT RUN** (names not on `main`) |

This verifier did not change product code or assertions.

## Scenario results

| Scenario | Result | Coverage on `d662139` |
|----------|--------|------------------------|
| **PD-GIT-PULL-FF-01-1** Denied approval does not pull | **PASS** | Fake `pd_git_pull_ff_01_1_denied_approval_does_not_pull`; Std `pd_git_pull_ff_01_1_std_denied_does_not_move_head` — `PermissionDenied`; HEAD and worktree unchanged; no `MERGE_HEAD`. |
| **PD-GIT-PULL-FF-01-2** Approved ff-only pull fast-forwards HEAD | **PASS** | Fake `pd_git_pull_ff_01_2_granted_ff_only_fast_forwards_head`; Std `pd_git_pull_ff_01_2_std_granted_fast_forwards_without_merge_commit` — HEAD moves; `origin/main` matches HEAD; worktree `v2-remote`; parent count 1; no `MERGE_HEAD`/`REBASE_HEAD`; Fake `push_count` 0. |
| **PD-GIT-PULL-FF-01-3** Diverged, dirty, option-like names, ghost, empty | **PASS** | Fake+Std `pd_git_pull_ff_01_3_*` — `--rebase`/`--no-ff`/`--force`/`+refspec` error without mutation; diverged `PortError::Git` keeps local HEAD; dirty overwrite preserves local file; ghost `No such remote`; empty remote `PortError::Other`. |

## Test inventory

| Crate | Test | SHA | Result |
|-------|------|-----|--------|
| `sgenaxis-adapters` | `pd_git_pull_ff_01_1_denied_approval_does_not_pull` | `d662139` | **PASS** |
| `sgenaxis-adapters` | `pd_git_pull_ff_01_2_granted_ff_only_fast_forwards_head` | `d662139` | **PASS** |
| `sgenaxis-adapters` | `pd_git_pull_ff_01_3_diverged_dirty_rebase_noff_ghost_empty_fail_honestly` | `d662139` | **PASS** |
| `sgenaxis-adapters` | `pd_git_pull_ff_01_1_std_denied_does_not_move_head` | `d662139` | **PASS** |
| `sgenaxis-adapters` | `pd_git_pull_ff_01_2_std_granted_fast_forwards_without_merge_commit` | `d662139` | **PASS** |
| `sgenaxis-adapters` | `pd_git_pull_ff_01_3_std_diverged_dirty_rebase_noff_ghost_empty_fail_honestly` | `d662139` | **PASS** |
| `sgenaxis-adapters` | `pd_git_pull_ff_01_*` | `main` `962c0a6` | **NOT RUN** (absent) |
| `sgenaxis-adapters` | `std_write_pull_ff_only_updates_head_or_refuses_diverged_and_dirty` | `main` | **PASS** |
| `sgenaxis-adapters` | `fake_git_write_pull_ff_only_denied_diverged_dirty_and_ff_success` | `main` | **PASS** |
| `sgenaxis-host` | `ipc::tests::*` (allowlist includes `git_write_pull_ff_only`) | `main` | **PASS** |
| `sgenaxis-desktop` (src-tauri) | `git_write_pull_ff_only_gated_and_allowlisted` | `main` | **NOT RUN** (edition2024) |
| Native UI | Tauri desktop pull --ff-only | — | **NOT RUN** |
| High-tier | Port review `bc-a47dbce0` | — | **NOT RUN** (this agent) |

## Integrity checks (verifier)

- Did **not** modify product source, tests, `.feature`, or `docs/board.json`.
- Did **not** set Done / blue / `approvedBy`.
- Did **not** merge.
- Did **not** treat implementer READY_FOR_TDD / Green as pass evidence.
- Developer ≠ verifier.

## Gaps and limits

1. **`src-tauri`** `git_write_pull_ff_only_gated_and_allowlisted`: still **NOT RUN** on Cargo 1.83. HOST maps empty remote to `origin` (success) while named adapter tests require empty remote to fail. High-tier (`bc-a47dbce0`) owns Port/security follow-up.
2. **Native UI**: **NOT RUN**.
3. **BDD `.feature` not on `d662139`**: scenario IDs match PR #183 / board `scenarioIds`.
4. **RED evidence**: implementer notes RED NOT RUN because `pull_ff_only` already exists on `main`. Independent TDD did not fabricate RED.
5. Implementer also touched `apps/sgenaxis-desktop/ui/git-ux-mock.js` (REMOTE-PULL copy). No UI test re-run.

## Board / PR

- Do **not** set Done / Blue / `approvedBy`.
- Do **not** merge. Draft PR **#184** from `feature/PD-GIT-PULL-FF-01-pull-ff-only`.
- High-tier **RETURN WITH DEFECTS** (`bc-a47dbce0`). Waiting for implementer D1/D2; named tests will be re-run then.
