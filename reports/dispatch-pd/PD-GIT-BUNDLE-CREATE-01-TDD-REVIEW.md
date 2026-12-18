# PD-GIT-BUNDLE-CREATE-01 independent TDD review (Windows dest-escape fixture re-review)

**Verdict: TDD_PASS**

Linux `pd_git_bundle_create_01` **PASS** and GitHub `rust-windows` **SUCCESS** at head **be8f867**. Prior SHAs `973c56e` and `ee396c0` are **not** this head and are not used as this result.

Date: 2026-12-18T16:15:00Z (2026-12-19T00:15:00+08:00)  
Reviewed HEAD: `be8f867d8519fb1b395897aae6f876b8a8ee36f1` (`docs(board): record rebase onto origin/main for rust-windows`)  
Branch under test: `cursor/git-bundle-create-port-5ab9`  
Implementation PR: https://github.com/roy791202/AIAD/pull/261 (draft; `mergeable_state: clean`)  
This round: Std 01-3 Windows reparse fixtures (no `mklink /J` on file dest). Linux dest-escape product path unchanged.

| Role | Identity |
|---|---|
| Developer (not this agent) | `bc-e1198243-12b9-5206-8113-9359e4de9363` |
| Prior independent TDD (do not reuse) | `bc-6728047b`, `bc-93696249` |
| High-tier reviewer (not this agent) | `bc-cbb428dd-6c2a-532b-89bd-6001a0b53b6a` |
| Independent TDD verifier (this session) | `bc-8f52774d-09ad-57b5-818a-8c3df5211362` |

Developer ≠ verifier. This session is not a continuation of the prior TDD conversations. The developer's `READY_FOR_TDD` / CI-green claim was **not trusted**; Linux tests were re-run here and rust-windows was read from GitHub by this verifier. Product code and test assertions were not modified. Status stays **In Review**. Not Done / not blue. No merge.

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
| Windows file dest: no `mklink /J` | `make_dangling_symlink` → `make_reparse(..., false)` → `symlink_file` / quoted `mklink` (empty flag) | **HOLD** on source review + Windows run |
| Windows parent: `symlink_dir` / `mklink /D`, never `/J` | `make_dir_symlink` → `make_reparse(..., true)` | **HOLD** on source review + Windows run |

No skip/only/ignore on these focused tests. Assertions were not edited by this verifier.

Historical RED (test-first failure before implementation) was **not independently replayed** (developer evidence is gitignored `reports/`; not in PR #261). This review is a current Green re-run plus GitHub rust-windows lookup at `be8f867`.

## 2. Linux re-run (this agent)

Command (cwd `/tmp/aiad-bundle-tdd/apps/sgenaxis-desktop`, worktree at `be8f867`):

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
test tests_git02::std_write_temp::pd_git_bundle_create_01_2_approved_writes_bundle_of_head_without_all_or_force ... ok
test tests_git02::std_write_temp::pd_git_bundle_create_01_3_unborn_existing_and_option_like_dest_fail_without_overwrite ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 215 filtered out; finished in 0.06s
```

| Suite | Filter | Result |
|---|---|---|
| `sgenaxis-adapters` lib | `pd_git_bundle_create_01` | **PASS** — 6 passed; 0 failed; 0 ignored |
| `sgenaxis-adapters` integration `phase1_file_commit` | same filter | 0 tests (filtered) |

Std 01-3 including dangling-dest `AlreadyExists` and parent-symlink `InvalidPath` ran on Linux (unix `symlink`) and passed.

## 3. rust-windows (GitHub, this verifier)

This Linux VM cannot execute `#[cfg(windows)]` reparse fixtures. rust-windows was read from GitHub by **this** verifier at **be8f867**, not from the developer and not from `973c56e` / `ee396c0`.

| Lookup @ `be8f867d8519fb1b395897aae6f876b8a8ee36f1` | Result |
|---|---|
| Workflow run | [50333312954](https://github.com/roy791202/AIAD/actions/runs/50333312954) — `status: completed`, **`conclusion: success`**, `headSha` matches |
| Job `rust-windows` | [155266418282](https://github.com/roy791202/AIAD/actions/runs/50333312954/job/155266418282) — **`conclusion: success`** (started 16:02:33Z, completed 16:13:28Z) |
| Step `Rust workspace` (`cargo test --workspace --locked`) | **success** |
| Checks API | `rust-windows` completed **success** among 4/4 green (`guard`, `tests`, `lint + test subset`, `rust-windows`) |
| PR #261 | draft; `mergeable: true`; `mergeable_state: clean` |

Windows dest-escape evidence from this job's `Rust workspace` log (this verifier pulled the log):

```
test tests_git02::std_write_temp::pd_git_bundle_create_01_1_denied_approval_creates_no_dest ... ok
test tests_git02::std_write_temp::pd_git_bundle_create_01_2_approved_writes_bundle_of_head_without_all_or_force ... ok
test tests_git02::std_write_temp::pd_git_bundle_create_01_3_unborn_existing_and_option_like_dest_fail_without_overwrite ... ok
test tests_git::pd_git_bundle_create_01_1_denied_approval_creates_no_dest ... ok
test tests_git::pd_git_bundle_create_01_2_approved_records_head_bundle_without_fetch_or_push ... ok
test tests_git::pd_git_bundle_create_01_3_unborn_existing_and_option_like_dest_fail ... ok
```

Std 01-3 on Windows includes dangling dest `AlreadyExists` and parent-symlink `InvalidPath` with file reparse (`symlink_file` / `mklink`, never `/J` on file dest). It did not panic.

Not this head (do not reuse):

- `973c56e` rust-windows **FAIL** — `mklink /J` on file dest.
- `ee396c0` rust-windows **NOT RUN** — GitHub never queued checks for that SHA.

## 4. Interface / UI

| Check | Result | Reason |
|---|---|---|
| Desktop UI click-path, screenshots, recording | **NOT RUN** | This task is Port/adapter `bundle_create`; PR #261 does not change UI / src-tauri |
| src-tauri command tests | **NOT RUN** | No Tauri surface in this slice |

UI NOT RUN does not block TDD_PASS for this Port slice (no UI in the allowed range).

## 5. Scenarios vs independent run

| ID | Scenario | Holds? | Evidence |
|---|---|---|---|
| **PD-GIT-BUNDLE-CREATE-01-1** | Denied approval does not write a bundle | **HOLD** | Linux Fake/Gated/Std 01-1 ok; Windows Fake/Std 01-1 ok |
| **PD-GIT-BUNDLE-CREATE-01-2** | Approved bundle create writes one bundle of HEAD | **HOLD** | Linux Fake/Std 01-2 ok; Windows Fake/Std 01-2 ok |
| **PD-GIT-BUNDLE-CREATE-01-3** | Unborn / existing / option-like dest fail; dangling dest `AlreadyExists`; parent-symlink `InvalidPath`; no skip | **HOLD** | Linux Std 01-3 ok; Windows Std 01-3 ok (no `mklink /J` panic) |

## 6. Limits

- Historical RED was not independently replayed.
- `.feature` file missing on this head (queued on #257).
- High-tier review of this SHA is out of scope for section A (Port/path/security already triggered a prior high-tier pass).
- PR remains **draft**. This verifier does not merge.

## Board

Task `PD-GIT-BUNDLE-CREATE-01` stays **In Review**. Independent `TDD_PASS` is recorded here. This verifier does **not** set Done / blue / `approvedBy` and does **not** merge PR #261.
