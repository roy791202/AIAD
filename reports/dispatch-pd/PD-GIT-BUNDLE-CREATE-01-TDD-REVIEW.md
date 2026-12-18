# PD-GIT-BUNDLE-CREATE-01 independent TDD review (Windows dest-escape fixture re-review)

**Verdict: not TDD_PASS**

Linux `pd_git_bundle_create_01` **PASS**. GitHub `rust-windows` on head **ee396c0** is **NOT RUN** (never queued). TDD_PASS is allowed only when both are green. This is not a Linux product-test failure and is not invented as PASS.

Date: 2026-12-18T16:00:00Z (2026-12-19T00:00:00+08:00)  
Reviewed HEAD: `ee396c03f66ee02c9b330b56b119a724d58f2f1d` (`docs(board): READY_FOR_TDD after rust-windows dest-escape fixture`)  
Branch under test: `cursor/git-bundle-create-port-5ab9`  
Implementation PR: https://github.com/roy791202/AIAD/pull/261 (draft; `mergeable_state: dirty` vs `main`)  
This round: Std 01-3 Windows reparse fixtures (no `mklink /J` on file dest). Linux dest-escape product path unchanged.

| Role | Identity |
|---|---|
| Developer (not this agent) | `bc-e1198243-12b9-5206-8113-9359e4de9363` |
| Prior independent TDD (do not reuse) | `bc-6728047b`, `bc-93696249` |
| High-tier reviewer (not this agent) | `bc-cbb428dd-6c2a-532b-89bd-6001a0b53b6a` |
| Independent TDD verifier (this session) | `bc-8f52774d-09ad-57b5-818a-8c3df5211362` |

Developer ≠ verifier. This session is not a continuation of the prior TDD conversations. The developer's `READY_FOR_TDD` / self-test claim was **not trusted**. Product code and test assertions were not modified. Status stays **In Review**. Not Done / not blue. No merge.

## 1. Packet vs tests (assertions not weakened)

BDD file `docs/bdd/PD-GIT-BUNDLE-CREATE-01.feature` is **absent** on this head (board/BDD queued on #257). Packet used: board card `PD-GIT-BUNDLE-CREATE-01` notes + scenarios `PD-GIT-BUNDLE-CREATE-01-1/2/3` + this round's sealed dest-escape asserts.

| Packet / sealed assert | Where | Status |
|---|---|---|
| Tests named `pd_git_bundle_create_01_1/2/3` on Fake/Gated/Std | `tests_git.rs`, `tests_git02.rs` (`std_write_temp`) | **HOLD** — 6 tests, no `#[ignore]` / skip |
| Denied approval creates no dest | Fake + Gated + Std 01-1 | **HOLD** |
| Approved writes HEAD bundle; no `--all` / fetch / push | Fake + Std 01-2 | **HOLD** |
| Unborn HEAD / existing dest / option-like dest fail without overwrite | Fake + Std 01-3 | **HOLD** |
| Dangling dest dirent → `PortError::AlreadyExists` | Std 01-3 `matches!(err, PortError::AlreadyExists(_))` | **HOLD** — not skipped |
| Parent-symlink dest → `PortError::InvalidPath` | Std 01-3 `matches!(err, PortError::InvalidPath(_))` | **HOLD** — not skipped |
| Windows file dest: no `mklink /J` | `make_dangling_symlink` → `make_reparse(..., false)` → `symlink_file` / quoted `mklink` (empty flag) | **HOLD** on source review |
| Windows parent: `symlink_dir` / `mklink /D`, never `/J` | `make_dir_symlink` → `make_reparse(..., true)` | **HOLD** on source review |

No skip/only/ignore on these focused tests. Assertions were not edited by this verifier.

Historical RED (test-first failure before implementation) was **not independently replayed** (developer evidence is gitignored `reports/`; not in PR #261). This review is a current re-run plus GitHub status lookup.

## 2. Linux re-run (this agent)

Command (cwd `/tmp/aiad-bundle-tdd/apps/sgenaxis-desktop`, worktree at `ee396c0`):

```
cargo test -p sgenaxis-adapters pd_git_bundle_create_01 -- --nocapture
```

Environment: Linux, rustc 1.83.0, cargo 1.83.0, git 2.43.0. Exit **0**.

```
running 6 tests
test tests_git::pd_git_bundle_create_01_1_denied_approval_creates_no_dest ... ok
test tests_git::pd_git_bundle_create_01_2_approved_records_head_bundle_without_fetch_or_push ... ok
test tests_git::pd_git_bundle_create_01_3_unborn_existing_and_option_like_dest_fail ... ok
test tests_git02::std_write_temp::pd_git_bundle_create_01_1_denied_approval_creates_no_dest ... ok
test tests_git02::std_write_temp::pd_git_bundle_create_01_3_unborn_existing_and_option_like_dest_fail_without_overwrite ... ok
test tests_git02::std_write_temp::pd_git_bundle_create_01_2_approved_writes_bundle_of_head_without_all_or_force ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 209 filtered out; finished in 0.06s
```

| Suite | Filter | Result |
|---|---|---|
| `sgenaxis-adapters` lib | `pd_git_bundle_create_01` | **PASS** — 6 passed; 0 failed; 0 ignored |
| `sgenaxis-adapters` integration `phase1_file_commit` | same filter | 0 tests (filtered) |

Std 01-3 including dangling-dest `AlreadyExists` and parent-symlink `InvalidPath` ran on Linux (unix `symlink`) and passed. rust-windows fixture path (`symlink_file` / `mklink`) is **not** executed on this VM.

## 3. rust-windows (GitHub, required)

This Linux VM cannot run the Windows reparse fixtures. rust-windows must be taken from GitHub at **ee396c0**, not invented.

| Lookup @ `ee396c0` (polled through 2026-12-18T15:59:29Z) | Result |
|---|---|
| `GET /commits/ee396c0/check-runs` | `total_count: 0` |
| `GET /commits/ee396c0/status` | `state: pending`, `total_count: 0` (no status contexts) |
| `gh run list --commit ee396c0` | **empty** — no Actions workflow run for this SHA |
| Check suites | 1 suite, app `cursor`, status `queued`, `latest_check_runs_count: 0` (not `rust-windows`) |
| PR #261 `statusCheckRollup` | `[]` |
| PR #261 head | still `ee396c03f66ee02c9b330b56b119a724d58f2f1d` |
| PR #261 | draft; `mergeable: false`; `mergeable_state: dirty` (conflicts with `main`) |

**rust-windows @ ee396c0: NOT RUN.** Reason: GitHub never created a Checks API run, combined status, or Actions workflow run for this SHA in ~20 minutes after push (`ee396c0` at 2026-12-18T15:39:19Z; last poll 15:59:29Z). Other PRs' `Rust baseline gate` / `rust-windows` jobs ran and completed in that window (e.g. #262 success), so the runner pool was not globally dead — this SHA simply never queued.

Do **not** treat the previous SHA as this round:

- `973c56e` rust-windows **FAIL** (run [50327398923](https://github.com/roy791202/AIAD/actions/runs/50327398923), job `rust-windows`): Std 01-3 panicked `mklink /J` on file-like `dangle.bundle`. That is the fixture bug this head claims to fix. **Not** a result for `ee396c0`.
- Earlier rust-windows **SUCCESS** on `8acf0b45` / `c0c734d2` predated dest-escape fixtures. **Not** this round.

## 4. Interface / UI

| Check | Result | Reason |
|---|---|---|
| Desktop UI click-path, screenshots, recording | **NOT RUN** | This task is Port/adapter `bundle_create`; PR #261 does not change UI / src-tauri |
| src-tauri command tests | **NOT RUN** | No Tauri surface in this slice |
| Windows dest-escape fixtures on this VM | **NOT RUN** | Linux host; `#[cfg(windows)]` not compiled here |

## 5. Scenarios vs independent Linux run

| ID | Scenario | Holds on Linux? | Evidence |
|---|---|---|---|
| **PD-GIT-BUNDLE-CREATE-01-1** | Denied approval does not write a bundle | **HOLD** | Fake/Gated/Std 01-1 ok |
| **PD-GIT-BUNDLE-CREATE-01-2** | Approved bundle create writes one bundle of HEAD | **HOLD** | Fake/Std 01-2 ok |
| **PD-GIT-BUNDLE-CREATE-01-3** | Unborn / existing / option-like dest fail; dangling dest `AlreadyExists`; parent-symlink `InvalidPath`; no skip | **HOLD on Linux** | Std 01-3 ok including dest-escape asserts. **Windows fixture execution NOT RUN** (see §3) |

## 6. Limits / blockers

- **rust-windows NOT RUN** on `ee396c0` blocks `TDD_PASS`. Re-run this gate when GitHub queues `Rust baseline gate` / job `rust-windows` for this SHA (or a successor that still contains Std 01-3 dest-escape fixtures).
- PR #261 is draft and **dirty** vs `main` (conflicts). Not merged. Not this verifier's job to rebase or merge.
- `.feature` file missing on this head.
- High-tier review of this fixture SHA is out of scope for section A.

## Board

Task `PD-GIT-BUNDLE-CREATE-01` stays **In Review**. This verifier does **not** set Done / blue / `approvedBy`. `tdd` stays whatever the board already records until rust-windows is actually SUCCESS on `ee396c0` (or a documented successor) and a later independent session can upgrade to `TDD_PASS`.
