# PD-GIT-MERGE-FF-01 — Independent high-tier re-review (Section B, round 2)

**Verdict: `PASS` (Section B)**, with Owner pre-merge conditions listed below. Not merged, not Done, not blue.

Date: 2026-12-13T18:45Z
Draft PR: https://github.com/roy791202/AIAD/pull/181 (`PD-GIT-MERGE-FF-01: approval-gated GitWritePort.merge_ff_only`)
Reviewed HEAD: `cursor/git-merge-ff-only-bc24` @ `3b9c0ce6deadb610a8f325b319e4faac18b07794` (base `main` @ `962c0a6`, main is an ancestor)
Section A: `TDD_PASS` (4 tests) by `bc-ed6e6512-124d-5799-94ff-e0962cf86ce0` (branch `cursor/git-merge-ff-tdd-2-3afe`)
Prior Section B: `CHANGES_REQUIRED` @ `49f1b5f` by `bc-7d904dc0` (branch `cursor/git-merge-ff-high-tier-84be`)

## Identities

| Role | Identity |
|---|---|
| Developer | `bc-e14b4b8c-3f9d-5d12-9176-9151147fed7b` (board owner `cursor-grok-4.6-dev-pd-git-merge-ff-01`) |
| Independent TDD (round 1) | `bc-b0b87ba8-ceeb-5666-9aee-22a4c3325e80` |
| Independent TDD (round 2, current Section A) | `bc-ed6e6512-124d-5799-94ff-e0962cf86ce0` |
| Prior high-tier (round 1, CHANGES_REQUIRED) | `bc-7d904dc0` |
| **This high-tier reviewer** | `bc-17d46743-1bd9-538f-96f3-3b9e212cbf19` (branch `cursor/git-merge-ff-review-2-6e54`) |

All five differ. This reviewer did not change product code, tests, `.feature`, hooks, CI, or `docs/board.json`. It did not set Done or blue, and did not merge.

High-tier review is mandatory for this card: it adds a Port method, runs `git` with a caller-supplied branch name, and was already returned once.

## Prior must-fix items

### M1 (ref ambiguity): CLOSED

Fix commit `3b9c0ce` (`fix(git): merge --ff-only via refs/heads/<name>`):

- `std_git_write.rs:1304` now runs `self.run(repo, &["merge", "--ff-only", "--", &local_ref])`, where `local_ref = format!("refs/heads/{name}")`. This is the same ref that `show-ref --verify --quiet` validated just before. The unqualified name is no longer passed to git.
- The Port doc (`sgenaxis-ports/src/git.rs`) and the module doc in `std_git_write.rs` now say `refs/heads/<name>` and explain that tags and `FETCH_HEAD` would otherwise win git's name resolution.
- New Std temp-repo regression tests:
  - `std_write_merge_ff_only_uses_heads_ref_when_tag_shadows_branch`: tag `topic` at main, branch `topic` at the tip. After an approved merge, HEAD equals `refs/heads/topic` and has 1 parent.
  - `std_write_merge_ff_only_uses_heads_ref_when_name_is_fetch_head`: `.git/FETCH_HEAD` points at main and `refs/heads/FETCH_HEAD` points at topic. Merging `"FETCH_HEAD"` moves HEAD to the topic commit, not the fetched commit.

**Mutation check by this reviewer.** I temporarily reverted line 1304 to pass `name` instead of `&local_ref`, then ran `cargo test -p sgenaxis-adapters --lib merge_ff_only`:

```text
test tests_git::fake_git_write_merge_ff_only_denied_granted_and_diverged ... ok
test tests_git02::std_write_temp::std_write_merge_ff_only_uses_heads_ref_when_tag_shadows_branch ... FAILED
test tests_git02::std_write_temp::std_write_merge_ff_only_uses_heads_ref_when_name_is_fetch_head ... FAILED
test tests_git02::std_write_temp::std_write_merge_ff_only_denied_granted_and_diverged ... ok
test result: FAILED. 2 passed; 2 failed
```

Both new tests catch the original defect. I then restored the file (`git checkout --`, worktree clean). This also stands in for the missing RED log for M1.

### M2 (guard red because Story scenarios were not Green): CLOSED

PR-head `docs/board.json`:

| Card | Field | Observed |
|---|---|---|
| Story `S-GIT-WRITE-MERGE-FF-01` | `status` / `light` / `tdd` / `prUrl` | **Todo** / Gray / None / null (Story correctly not advanced) |
| Story `bdd` `PD-GIT-MERGE-FF-01-1` | `status`, `tests` | **Green**: Fake and Std denied/granted/diverged tests |
| Story `bdd` `PD-GIT-MERGE-FF-01-2` | `status`, `tests` | **Green**: Fake, Std, and the tag-shadow test |
| Story `bdd` `PD-GIT-MERGE-FF-01-3` | `status`, `tests` | **Green**: Fake and Std denied/granted/diverged tests |
| Task `PD-GIT-MERGE-FF-01` | `status` / `light` / `tdd` / `prUrl` | In Review / Yellow ("returned once") / Green / #181 |

CI `guard` on `3b9c0ce` is **success** (https://github.com/roy791202/AIAD/actions/runs/49146990346/job/151184883045). At `49f1b5f` it failed with 6 errors.

### M3 (duplicate PR #91): OWNER, note only

PR https://github.com/roy791202/AIAD/pull/91 (head `2e19ace`) is still **OPEN**, as are its docs PRs #94, #97, #100, and #102. This PR does not touch them, which is correct. The card's notes record that the Owner must pick one. See the pre-merge conditions below.

## Checklist (Section B)

| Check | Result | Notes |
|---|---|---|
| Allowed paths only | **PASS** | 7 files, the same set as round 1: ports `git.rs`; adapters `fake.rs`, `git_write.rs`, `std_git_write.rs`, `tests_git.rs`, `tests_git02.rs`; `docs/board.json`. No changes under `docs/bdd`, `.github`, `.ai-hooks`, or `tools`. |
| Developer ≠ verifiers ≠ reviewers | **PASS** | See Identities. |
| BDD unchanged | **PASS** | `docs/bdd/PD-GIT-MERGE-FF-01.feature` SHA-256 `85d0bf9e…d1db3b` is the same on PR head and main. |
| Argv: `merge --ff-only -- refs/heads/<name>` only | **PASS** | Fixed argv; `Command` is run without a shell. `--` ends option parsing. The name passes `require_branch_name` and `branch_name_out_of_scope` (leading `-`, whitespace, NUL/newline, `..`, `@{`, `:`, `^`, `~`, `?`, `*`, `[`, `\`, `HEAD`, `.git` segments). |
| No `--no-ff` / `-X` / `--squash` / pull / rebase / push | **PASS** | I grepped the added lines for these strings. They appear only as **test inputs** that must be rejected (`"--no-ff"`, `"-X"`), never in an argv. The merge path makes no fetch, pull, rebase, or push call. Fake test asserts `push_count == 0`, no pull, no fetch. |
| Approval gate | **PASS** | Std: `require_approval` runs before any git call. Fake: `PermissionDenied` when denied. Gated: `PermissionDenied` even when granted (`gated_git_write_blocks_fetch_even_when_approved` passes). |
| Diverged / missing / option-like fail honestly | **PASS** | Std: diverged `topic2` returns `PortError::Git`, HEAD unchanged, no `MERGE_HEAD`. `--no-ff`, `-X`, empty, and missing names return errors with HEAD unchanged. Fake mirrors this. |
| In-progress operation refused | **PASS (untested)** | Returns `OPERATION_IN_PROGRESS` before merging when rebase, cherry-pick, revert, or merge state exists. No test (suggestion S2). |
| Port / layering | **PASS** | Method added to `GitWritePort` (ports crate has no framework deps). Implemented only in the Std, Fake, and Gated adapters. |
| Error redaction | **PASS** | Failures go through the existing `run` → `git_error_redacted` path. |
| No skip / weakened assertions / TODO stubs | **PASS** | No `#[ignore]`, `todo!`, or `unimplemented!`. The round-2 diff only adds tests and assertions. |
| Hooks / CI not modified or bypassed | **PASS** | No hook or workflow changes. |
| Commits | **PASS** | `feat(git)`, `chore(board)` ×2, `fix(git)`: Conventional Commits. |
| Performance / memory | **N/A** | One extra `show-ref` subprocess. No performance claim. |

## Independent re-run (this reviewer)

Linux, `cargo 1.83.0`, `git 2.43.0`. Clean worktree of `3b9c0ce`, cwd `apps/sgenaxis-desktop`.

| Command | Result |
|---|---|
| `cargo test -p sgenaxis-adapters --lib merge_ff_only` | **4 passed, 0 failed, 0 ignored** |
| `cargo test -p sgenaxis-adapters --lib gated_git_write_blocks_fetch_even_when_approved` | **1 passed** |
| Mutation: argv `name` instead of `&local_ref` | **2 failed**: the tag-shadow and FETCH_HEAD tests (expected). Restored afterward. |
| `cargo test --workspace --exclude sgenaxis-desktop --no-fail-fast` | All suites ok except adapters lib **202 passed / 2 failed**: `std_process::process_lifecycle_tests::proc_adapter_real_child_both_final_streams_before_explicit_eof` and `proc_adapter_real_inherited_pipe_exit_visible_before_eof`. Both **also fail on `main` @ `962c0a6`** in this VM (re-run here). They predate this PR and are unrelated to it. |
| `cargo clippy -p sgenaxis-adapters -p sgenaxis-ports --all-targets` | Exit 0. The one adapters warning (`fake.rs:2402`, `as_deref`) comes from commit `9646da5b` (pull_ff_only), not this PR. |

CI on `3b9c0ce` at review time (18:45Z):

| Check | State |
|---|---|
| guard | success |
| tests | success |
| lint + test subset | success |
| rust-windows | **in progress** (https://github.com/roy791202/AIAD/actions/runs/49146990297/job/151184882589) |

## Owner pre-merge conditions (not developer rework)

1. **rust-windows must finish green on `3b9c0ce`.** It was still running at review time. If it fails because of this PR, this PASS no longer applies; return the card to In Progress.
2. **Resolve the duplicate PR.** Close #91 and its docs PRs (#94, #97, #100, #102), or close #181. They cannot both merge because both add `fn merge_ff_only` to `GitWritePort`. If #181 is kept, record on the card that it supersedes #91, and that the host/IPC/Tauri/UI `BRANCH-MERGE` entry point and the "Occupying Run/lease refuses" rule are deferred to a follow-up card.
3. Only the Owner or high-tier may move the draft PR to ready and merge. Done and blue come after the merge.

## Suggestions (non-blocking)

- **S1.** In the Std test, match the denied result as `PortError::PermissionDenied(_)` instead of a bare `expect_err`, to mirror the Fake test (carried over from round 1).
- **S2.** Add a Std test with `MERGE_HEAD` or `rebase-merge` present that asserts `OPERATION_IN_PROGRESS` and an unchanged HEAD (carried over).
- **S3.** Add `std_write_merge_ff_only_uses_heads_ref_when_name_is_fetch_head` to the Story `bdd` `PD-GIT-MERGE-FF-01-2` `tests` list. It exists and passes but is not listed.
- **S4.** As defence in depth, the name guard could reject pseudo-ref names (`FETCH_HEAD`, `ORIG_HEAD`, `MERGE_HEAD`, …). `refs/heads/` qualification already makes them safe, so this is optional.
- **S5.** When the host slice lands, enforce "Occupying Run/lease refuses" before the port call. This PR has no host entry point, so the port is not reachable from the UI yet.

## NOT RUN

| Item | Reason |
|---|---|
| Developer RED log replay | Not on the branch (`reports/` is gitignored). The M1 mutation check above covers the new regression tests. |
| Windows / macOS locally | Linux VM only. CI `rust-windows` was still in progress. |
| `src-tauri` (`sgenaxis-desktop`) tests | Not among the PR's files. |
| Local `guard.ps1` | `pwsh` is not installed in this VM. CI `guard` passed on `3b9c0ce`. |
| UI / screenshots / recording | No UI in this slice. |

## Outcome

- M1: **closed** (argv `refs/heads/<name>`; tag-shadow and FETCH_HEAD regressions pass and fail under mutation).
- M2: **closed** (Story `bdd` 01-1..3 Green with test names; Story still Todo; guard green).
- M3: Owner decision, note only (#91 still open).
- Section B: **PASS**. The PR may go to the Owner for merge once rust-windows is green and #91 vs #181 is decided. This reviewer did not merge and did not set Done or blue.
