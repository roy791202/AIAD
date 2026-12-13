# PD-GIT-SET-REMOTE-URL-01 — Independent TDD review (Section A)

**Verdict:** **TDD_FAIL**

**Date (UTC):** 2026-12-13T18:16:00Z  
**Verifier:** independent TDD agent `bc-a3223b73-323d-53a8-b61e-ab9efa6d09df` (Section A only; **not** implementer)  
**Implementer:** Cursor Agent commit `0792216` (`feat(git-workbench): gated remote set-url (no fetch)`); historical implementer identity on PR #76 / Composer `bc-e102cbed` — **distinct** from this verifier  
**Reviewed ref:** `main` @ **`962c0a6`** (`962c0a6fdced2317914510528f68bb69be1fe16d`) on branch `cursor/git-set-remote-url-tdd-82b9`  
**Task:** `PD-GIT-SET-REMOTE-URL-01` — approval-gated `GitWritePort.set_remote_url`  
**BDD:** `docs/bdd/PD-GIT-SET-REMOTE-URL-01.feature` (scenarios 01-1 denied / 01-2 approved no fetch / 01-3 unknown, empty, `-f`, `--push`, `--mirror` fail honestly)  
**Method on main:** `GitWritePort::set_remote_url` is present (`sgenaxis-ports/src/git.rs`); Std/Fake/Gated adapters implement it.

This verifier did **not** change product code, ports, adapters, or test assertions.

## Commands (independent re-run)

Toolchain: `rustc 1.83.0`, `cargo 1.83.0`; Linux x86_64 cloud verifier VM.

| Run | Command | Exit | Result |
|-----|---------|------|--------|
| 1 | `cargo test --features std-adapters --manifest-path apps/sgenaxis-desktop/crates/sgenaxis-adapters/Cargo.toml pd_git_set_remote_url_01` | **0** | **0 passed** (filter matched **0** tests; 200 filtered out) |
| 2 | same crate filter `set_remote_url` | **0** | **2 passed**: `fake_git_write_set_remote_url_records_when_approved`, `std_write_set_remote_url_without_fetch_when_approved` |
| 3 | same crate filter `gated_git_write_blocks_remote_set_url` | **0** | **1 passed**: `gated_git_write_blocks_remote_set_url_even_when_approved` |

| Log | Path |
|-----|------|
| Packet-named filter | `reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01-verifier-filter-named.txt` |
| Surviving set-url tests | `reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01-verifier-filter-set-remote-url.txt` |
| Gated adapter | `reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01-verifier-filter-gated.txt` |

## Packet vs tests (blocking)

Historical independent review PR #80 (`feature/PD-GIT-SET-REMOTE-URL-01-tdd-review`) recorded a TDD packet of **6** tests named with scenario IDs:

| Packet test name | Present on `962c0a6`? |
|---|---|
| `pd_git_set_remote_url_01_1_denied_approval_does_not_change_url` (Fake + Std) | **NO** |
| `pd_git_set_remote_url_01_2_approved_set_url_updates_without_fetch_side_effects` (Fake + Std) | **NO** |
| `pd_git_set_remote_url_01_3_ghost_and_option_like_inputs_fail_honestly` (Fake + Std) | **NO** |

On current `main` those names are gone. Coverage is collapsed into two unnamed (by scenario ID) tests plus a gated-deny test. Per `bdd-tdd.md`, each scenario needs ≥1 test whose name carries the scenario ID; collapsing/renaming away from the packet is a packet mismatch, not a pass.

RED evidence (`reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01-red.txt`) is **not** on this tree. Implementer dispatch report is also absent here.

`.feature` on this ref is unchanged from the assigned BDD. No `#[ignore]` / skip on the surviving tests.

## BDD scenario results

| BDD ID | Intent | Automated evidence on `962c0a6` | Result |
|---|---|---|---|
| PD-GIT-SET-REMOTE-URL-01-1 | Denied approval → permission denied; URL unchanged | Fake: `PermissionDenied` + URL unchanged. Std: `expect_err` + old URL still listed — **does not assert `PermissionDenied`**. Packet-named tests **missing**. | **FAIL** (packet + Std assertion gap) |
| PD-GIT-SET-REMOTE-URL-01-2 | Granted set-url → new URL; no fetch / prune / push | Fake: URL updated, `push_count == 0`; **no** `last_fetch_prune` assertion. Std: `git remote -v` shows new URL, **no `FETCH_HEAD`**; **no prune assertion**. Packet-named tests **missing**. | **FAIL** (packet + prune gap) |
| PD-GIT-SET-REMOTE-URL-01-3 | ghost / empty / `-f` / `--push` / `--mirror` fail without mutation | Std covers ghost, empty name/url, `-f`, `--push`, `--mirror`. Fake covers ghost, empty, `-f`, `--mirror` — **`--push` name is not asserted on Fake**. Packet-named tests **missing**. | **FAIL** (packet + Fake `--push` gap) |

Surviving tests that **did** execute (not packet tests):

| Test | Result |
|---|---|
| `tests_git::fake_git_write_set_remote_url_records_when_approved` | PASS (run 2) |
| `tests_git02::std_write_temp::std_write_set_remote_url_without_fetch_when_approved` | PASS (run 2) |
| `tests_git::gated_git_write_blocks_remote_set_url_even_when_approved` | PASS (run 3) — extra gate, not a BDD scenario ID |

**Do not treat surviving Green as TDD_PASS.** Behavior exists on main; packet and BDD traceability do not.

## Integrity checks

| Check | Result |
|---|---|
| `.feature` modified on this review branch | No (reviewer made no product/spec edits) |
| Skip / ignore on set-url tests | None found |
| Layer: `sgenaxis-ports` has empty deps (no adapters) | Observed in `Cargo.toml` |
| Layered dependency automated gate re-run | **NOT RUN** (no packet command for this card) |
| Coverage / security / perf regression suite | **NOT RUN** (no packet budget/command) |
| GUI / Tauri IPC (`git_write_remote_set_url`) | **NOT RUN** — BDD is Port-level; no TDD-packet UI steps; no headed app session in this VM |
| Windows StdGitWrite matrix | **NOT RUN** — Linux only |
| Section B high-tier review | **NOT RUN** — blocked by `TDD_FAIL`. Would be **required** after a future PASS: git command execution + untrusted name/URL input |

## Board / Done

- Independent TDD agent **must not** set Done or blue light.
- Card on `docs/board.json` at this ref is still `Todo` / Gray / `tdd: None` (not In Review).
- Historical PR #80 `TDD_PASS` was against a **different test inventory** that is **not** on `962c0a6`. This re-run supersedes it for current `main`.

## Outcome

**TDD_FAIL**

Return to implementation (do **not** implement in this review):

1. Restore or add tests named with scenario IDs (`pd_git_set_remote_url_01_1_*`, `_01_2_*`, `_01_3_*`) on Fake **and** Std, matching the TDD packet / PR #80 inventory.
2. Fake: assert `--push` as a remote name fails without mutation (BDD 01-3).
3. Std denied path: assert `PortError::PermissionDenied` (BDD 01-1).
4. Assert no prune (and keep no-fetch / no-push) on the approved path (BDD 01-2).
5. Store RED evidence before any further product change.

No product code was changed. Task must **not** be Done / blue.
