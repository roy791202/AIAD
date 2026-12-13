# PD-GIT-CHERRY-PICK-01 — Independent high-tier review (Section B)

**Verdict: PASS** (advisories below do not block). Merge gate: wait for the pending `rust-windows` check.
This review does not merge, does not set Done/blue, and does not change product code.

| Field | Value |
|---|---|
| Task | PD-GIT-CHERRY-PICK-01 (Story S-GIT-WRITE-CHERRY-PICK-01) |
| PR | [#180](https://github.com/roy791202/AIAD/pull/180) (draft, open) |
| Head reviewed | `cursor/git-cherry-pick-write-8bce` @ `3562bc6f1cdd4f756abb2fd95349fabe1d679646` |
| Base | `origin/main` @ `962c0a6` |
| Developer | bc-bbf78318-2330-5559-8043-44aa5524fa3e (dev-agent, Cursor Grok 4.6) |
| TDD verifier (Section A) | bc-8328c6f9-9f59-550b-8c7e-ee2ae90f6ceb — `TDD_PASS` |
| Reviewer (this report) | bc-c02dfa67-59bc-5cea-b9a1-246afe919f17 (high-tier review agent, Claude Opus) |
| Role separation | Reviewer ≠ developer ≠ TDD verifier — **valid** |

## Checklist

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Allowed paths only | PASS | 7 files: `sgenaxis-ports/src/git.rs`, adapters `fake.rs`, `git_write.rs`, `std_git_write.rs`, `tests_git.rs`, `tests_git02.rs`, `docs/board.json`. All are in the card's allowlist (or the board). No host / tauri / UI / hook / CI / `.feature` changes. |
| 2 | Port contract `GitWritePort::cherry_pick(repo, oid, approval)` | PASS | One required trait method added to `sgenaxis-ports/src/git.rs`, with documentation listing what it never does. All three implementors updated: `StdGitWrite`, `FakeGitWrite`, `GatedGitWrite` (gated always returns `PermissionDenied(GIT_WRITE_GATED_MSG)`). `cargo build --workspace` is green, so no other implementors are broken. Domain/ports stay framework-free. |
| 3 | Command is exactly `git cherry-pick -- <oid>` | PASS | `std_git_write.rs`: `self.run(repo, &["cherry-pick", "--", name])`. No `--ff`, `-n`/`--no-commit`, `--continue`/`--abort`/`--skip`, `-x`, `-m`, `rebase`, or `push`, and no `-X` strategy. It uses plain `run` (no editor injection), and cherry-pick does not open an editor by default. `--` is consumed by `parse_options` before `setup_revisions(assume_dashdash)`, so the oid is still parsed as a revision (proven by the approved-path test). |
| 4 | Approval first | PASS | Std: `require_approval` runs before validation or any spawn. Fake: checks `is_granted()` before taking the lock. Denied → `PermissionDenied`, and HEAD, commits, and worktree are unchanged (fake test `_01_1`; std test checks HEAD, `b.txt` absent, `a.txt` content). |
| 5 | Untrusted oid input | PASS | `cherry_pick_oid_out_of_scope` (after trim) rejects a leading `-`, NUL, newline, space, `\`, `..`, length outside 4–64, and any non-hex character. That closes off option injection, ranges (`A..B`), revision expressions (`HEAD~1`, `@{u}`, `^`), and refnames that contain non-hex characters. Combined with `--`, there is no flag-injection path. |
| 6 | Honest failures, no mutation | PASS | Missing oid → git error (redacted via `git_error_redacted`), HEAD unchanged, no `CHERRY_PICK_HEAD` (std test). Option-like inputs (`-n`, `--ff`, `--continue`, `--abort`) → `PortError::Other` with no spawn. |
| 7 | Dirty overwrite | PASS | Std test: local uncommitted edit to `a.txt` plus a pick touching `a.txt` → error, HEAD unchanged, `a.txt` keeps `"dirty local\n"`, no `CHERRY_PICK_HEAD`. Fake mirrors this with `mark_cherry_pick_dirty_overwrite`. |
| 8 | No fast-forward onto the source | PASS | The std fixture diverges `main` before picking, and the test asserts `HEAD != oid`, branch still `main`, `b.txt` content applied, no `rebase-merge`/`rebase-apply`, no `CHERRY_PICK_HEAD`. |
| 9 | BDD unchanged and traceable | PASS | `docs/bdd/PD-GIT-CHERRY-PICK-01.feature` is not in the diff. Scenario ids `-1/-2/-3` map to fake tests `_01_1`, `_01_2`, `_01_3`, and the std test covers all three. The Story's `bdd` array is untouched. The Task gained a copy of it whose given/when/then text is identical; only `status` reads `Green` (see advisory A6). |
| 10 | Coding standards / clippy / fmt | PASS | `rustfmt --check` passes on all 6 changed `.rs` files. The only unrelated-looking hunk (`run_with_editor` args collapsed onto one line) fixes a rustfmt diff that already exists on `main`. `cargo clippy --no-deps -p sgenaxis-adapters -p sgenaxis-ports --all-targets -D warnings` reports the same 6 findings on `main` and on the PR (the `fake.rs` line just shifts 2352→2410, inside `pull_ff_only`), so this PR adds no new lint. |
| 11 | Tests rerun by reviewer | PASS | `cargo test -p sgenaxis-adapters -- cherry`: **4 passed, 0 failed**. Full `-p sgenaxis-adapters`: same 2 `process_lifecycle_tests` failures as `main` (environmental, pre-existing). `std_process_echo_stdout_and_exit_code` failed once under full-suite parallel load, then passed 3/3 in isolation on the PR branch: flaky, unrelated. |
| 12 | RED replay (reviewer) | PASS (compile-level) | Applying only `tests_git.rs` and `tests_git02.rs` from the PR onto `main` → 23 × `E0599` (`cherry_pick`, `seed_reachable_oid`, `last_cherry_pick`, `mark_cherry_pick_dirty_overwrite` missing). The tests depend on the new surface. A behavioral RED (mutated implementation) was **NOT RUN**. |
| 13 | Hooks / CI not bypassed | PASS | No changes to `.ai-hooks/`, `.github/`, or the guard scripts. CI on `3562bc6`: AI Dev Guard `guard` ✅ ("Board / Task / BDD / spec / version checks — AI Dev Guard 通過"), `tests` ✅, PR gate `lint + test subset` ✅, `rust-windows` **pending** at review time. |
| 14 | Board | PASS | One Task, one PR. The developer set `status: "In Review"`, `light: Green`, `tdd: Green`, with no Done/blue/`approvedBy`. Notes and history are appended, not rewritten. Board validation passed in CI (`pwsh` is not available locally: **NOT RUN** locally). |
| 15 | Completeness | PASS | No TODO stubs. Host/tauri/ADV-CHERRY UI wiring was marked optional on the card and is explicitly deferred in the dev note. |
| 16 | Conventional Commits | PASS | `feat(PD-GIT-CHERRY-PICK-01): add approval-gated GitWritePort.cherry_pick`. Not a release, so CHANGELOG/version are N/A. |

## Advisories (non-blocking; suggested follow-ups)

- **A1 — A conflicting pick leaves an in-progress cherry-pick.** I probed git 2.43: a content conflict returns a non-zero exit, so the port honestly returns `Err(Git)` and HEAD does not move. However, `CHERRY_PICK_HEAD` and the `UU` markers stay in place. This matches the card's design (resolve/continue/abort belong to `conflict_*`), but the port documentation only promises "no HEAD mutation" for missing/dirty/option-like inputs and says nothing about conflicts. Suggest documenting "conflict → error, repo left in cherry-pick state for `conflict_*`" and adding a std test. The BDD does not require it.
- **A2 — An already-applied (empty) pick also leaves `CHERRY_PICK_HEAD`.** It returns an error, but the in-progress state remains. Same suggestion as A1.
- **A3 — A hex-looking branch name passes the oid filter.** A local branch named e.g. `cafe` or `beef` passes `cherry_pick_oid_out_of_scope`, and git resolves it as a ref (probe confirmed). There is no injection risk because it is still a single local commit-ish after `--`. If a strict "oid only" guarantee is wanted, resolve with `rev-parse --verify --end-of-options <oid>^{commit}` and pass the full oid, or require a full 40/64-character oid.
- **A4 — Dead or redundant checks.** The `matches!(…"-n" | "--ff" | …)` list and the `..`/space/`\` checks are unreachable once the hex-only rule applies (a leading `-` is already rejected). In `require_cherry_pick_oid`, the `\n`/`\0` checks duplicate the shared helper. Harmless, but could be trimmed.
- **A5 — Misleading error text.** A non-hex but benign input (e.g. `main`) is rejected with "ff/no-commit/continue/abort/skip cherry-pick writes are out of scope". Something like "cherry-pick oid must be 4–64 hex chars" would be clearer.
- **A6 — Board duplication.** The Task now carries a copy of the Story's `bdd` array with `status: Green`, while the Story still says `None`. That is not a scenario change, but it duplicates the source of truth (only 2 Tasks on `main` carry `bdd`). The Owner may prefer to keep scenarios on the Story and only `scenarioIds` on the Task.
- **A7 — Fake ordering differs from real git.** `FakeGitWrite::apply_cherry_pick` checks dirty-overwrite before reachability, and inserts a default `local_head` entry before failing. This doesn't change any observable result in the current tests, so it is noted only.

## Commands run (reviewer)

```text
git fetch origin cursor/git-cherry-pick-write-8bce main
git worktree add /tmp/cp-review origin/cursor/git-cherry-pick-write-8bce   # 3562bc6
cargo test -p sgenaxis-adapters -- cherry                                  # 4 passed
cargo build --workspace                                                    # ok
cargo test -p sgenaxis-adapters -p sgenaxis-ports                          # only pre-existing std_process failures
cargo clippy --no-deps -p sgenaxis-adapters -p sgenaxis-ports --all-targets -- -D warnings   # same 6 findings as main
rustfmt --check --edition 2021 <6 changed .rs files>                       # clean
# RED replay: PR tests onto origin/main worktree → 23 × E0599 (reverted afterwards)
# git probe (/tmp/cp-probe.sh, git 2.43.0): conflict / empty / hex-branch behaviours for A1–A3
gh pr checks 180                                                           # guard/tests/PR gate pass; rust-windows pending
```

## Result

`PASS` → hand back to Owner/high-tier. Merge only after `rust-windows` is green; Done/blue only after merge.
