# PD-GIT-MERGE-FF-01 — Independent high-tier review (Section B)

**Verdict: `CHANGES_REQUIRED`** (return to In Progress; not Done, not blue, not merged)

Date: 2026-12-13T18:25Z
Draft PR: https://github.com/roy791202/AIAD/pull/181 (`PD-GIT-MERGE-FF-01: approval-gated GitWritePort.merge_ff_only`)
Reviewed HEAD: `cursor/git-merge-ff-only-bc24` @ `49f1b5fa62fcece23508e659a2f5bfd7ce7ef94d` (base `main` @ `962c0a6`, main is an ancestor)
Section A: `TDD_PASS` by `bc-b0b87ba8-ceeb-5666-9aee-22a4c3325e80` (RED evidence file NOT RUN)

## Identities

| Role | Identity |
|---|---|
| Developer | `bc-e14b4b8c-3f9d-5d12-9176-9151147fed7b` (board owner `cursor-grok-4.6-dev-pd-git-merge-ff-01`) |
| Independent TDD verifier (Section A) | `bc-b0b87ba8-ceeb-5666-9aee-22a4c3325e80` |
| Independent high-tier reviewer (this report) | this cloud agent, branch `cursor/git-merge-ff-high-tier-84be` |

All three differ. This reviewer did not change product code, tests, `.feature`, hooks, CI, or `docs/board.json`, and did not set Done/blue or merge.

High-tier review is mandatory here: the card adds a Port method and executes `git` with an untrusted branch name (roles-and-gates: Port change + command execution + external input).

## Must-fix (blocking)

### M1. Ref ambiguity: the adapter validates one ref but merges another (contract violation, including a remote merge)

`StdGitWrite::merge_ff_only` checks `refs/heads/{name}` with `show-ref --verify`, then runs `git merge --ff-only -- {name}` with the **unqualified** name. Git resolves an unqualified name in this order: `$GIT_DIR/<name>`, `refs/<name>`, `refs/tags/<name>`, `refs/heads/<name>`, … So the commit that gets merged can differ from the local branch that was validated.

Reproduced by this reviewer (git 2.43.0, scratch repos, same argv as the adapter):

| Setup | `show-ref refs/heads/<name>` | `git merge --ff-only -- <name>` moved HEAD to | `git merge --ff-only -- refs/heads/<name>` moved HEAD to |
|---|---|---|---|
| Branch `topic` plus a descendant tag `topic` | ok | **tag commit** (`tag-tip`; git prints "refname 'topic' is ambiguous") | branch tip (`topic-tip`) |
| Local branch `FETCH_HEAD` plus a prior `git fetch origin main` | ok | **remote-fetched commit** (`upstream-tip`), i.e. a remote merge | local branch tip (`local-branch-tip`) |

The card and the Port doc say `<local-branch>` and "Never remote merge". The second row breaks that. `branch_name_out_of_scope` rejects `HEAD` but not `FETCH_HEAD` / `ORIG_HEAD` / `MERGE_HEAD` / `CHERRY_PICK_HEAD`, and it does not stop tag shadowing.

Required:
- Pass the fully-qualified, already-validated ref to git: `self.run(repo, &["merge", "--ff-only", "--", &local_ref])`. That is a one-line change in `std_git_write.rs`.
- Add a regression test to the Std temp-repo test: a branch plus a same-named descendant tag. After an approved merge, HEAD must equal the branch tip and not the tag tip. A `FETCH_HEAD`-named local branch case is optional but welcome.
- Optionally, reject pseudo-ref names (`*_HEAD`) in the name guard as defence-in-depth.

### M2. CI `guard` fails on the PR (board data)

Run https://github.com/roy791202/AIAD/actions/runs/49146266303 (job `guard`) fails with 6 errors:

```text
docs/board.json：PD-GIT-MERGE-FF-01: TDD Green 但涵蓋的情境 PD-GIT-MERGE-FF-01-1|2|3 不是 Green
PD-GIT-MERGE-FF-01 涵蓋的 BDD 情境 PD-GIT-MERGE-FF-01-1|2|3 不是 Green
```

The Task is `tdd: Green`, but Story `S-GIT-WRITE-MERGE-FF-01`'s `bdd[]` entries are still `"status": "None"`. Repo convention, as in #132 (`6c879b9`), is that the developer PR sets the covered Story scenarios to `Green` and lists their `tests`. Required: in the developer PR, set `bdd[].status = "Green"` for `PD-GIT-MERGE-FF-01-1..3` and add the test names. Do not drop the Task's `tdd: Green`. Do not edit the `.feature`. Per enforcement rules, a PR with a failing guard cannot merge.

### M3 (Owner action before any merge). Duplicate open PR for the same Task

PR https://github.com/roy791202/AIAD/pull/91 (`feature/PD-GIT-MERGE-FF-01-merge-ff-only`, head `2e19ace`, opened 2026-11-15) is **still open**. It implements the same Task with a wider slice: adapters plus host lease, IPC allowlist, Tauri ACL, and UI. It received high-tier re-review PASS in #100. Related docs PRs #94, #97, #100, #102 are also open.
- Both PRs add `fn merge_ff_only` to `GitWritePort`. Merging both breaks compilation. One PR per Task is a board rule.
- #91 is stale: it is based on pre-`a48841d` main, re-adds the `.feature` that main already has, and has failing `guard` and `rust-windows` checks.
- The Owner or high-tier must choose one and close the other, plus its docs PRs, before merging. If #181 is kept, record on the card that it supersedes #91, and that the host/IPC/Tauri/UI `BRANCH-MERGE` and the "Occupying Run/lease refuses" rule are deferred to a follow-up card.

## Checklist (Section B)

| Check | Result | Notes |
|---|---|---|
| Allowed paths only | **PASS** | 7 files: `sgenaxis-ports/src/git.rs`, adapters `fake.rs` / `git_write.rs` / `std_git_write.rs` / `tests_git.rs` / `tests_git02.rs`, `docs/board.json`. Within "same adapter/port/test paths". The optional host/tauri/ui part is not touched. |
| Developer ≠ verifier ≠ reviewer | **PASS** | See Identities. |
| Port / layering | **PASS** | Method added to `GitWritePort` in `sgenaxis-ports` (no framework deps). Implementations only in adapters (Std / Fake / Gated). No other `impl GitWritePort` exists in the repo (`rg`), so the required method breaks no other crate. Workspace builds. |
| Approval gate | **PASS** | Std `require_approval` returns `PermissionDenied` before any git call. Fake does the same. Gated returns `PermissionDenied` even when granted (`gated_git_write_blocks_fetch_even_when_approved` extended). |
| Argv: `merge --ff-only --`; never `--no-ff` / `-X` / `--squash` / pull / rebase / push | **PASS (argv)** / **FAIL (target resolution, M1)** | Literal argv is fixed. `Command` is used with no shell. The name is pre-validated (`starts_with('-')`, whitespace, `..`, `@{`, `:`, `^`, `~`, `HEAD`, …) and `--` stops option parsing. No `-X`, `--no-ff`, `--squash`, pull, rebase, or push path exists. Ref resolution is ambiguous; see M1. |
| Diverged fails honestly | **PASS** | Std temp-repo test: diverged `topic2` returns `PortError::Git`, HEAD unchanged, no `MERGE_HEAD`. `--ff-only` guarantees git aborts without writing. |
| In-progress operation refused | **PASS** | `require_conflict_kind(repo).is_ok()` returns `OPERATION_IN_PROGRESS` before merging (rebase / cherry-pick / revert / merge). Not covered by a test (suggestion S2). |
| Missing / empty / option-like names | **PASS** | Std and Fake tests cover `--no-ff`, `-X`, empty, and missing branch, with HEAD unchanged. |
| Error redaction | **PASS** | Failures go through `git_error_redacted` (existing helper). |
| BDD unchanged / traceability | **PASS** | `docs/bdd/PD-GIT-MERGE-FF-01.feature` has no diff against main (last change `a48841d`). Tests carry `PD-GIT-MERGE-FF-01-1/-2/-3` comments. Story `bdd[].status` is not updated (M2). |
| No skip / weaken / TODO stubs | **PASS** | No `#[ignore]`, `todo!`, or `unimplemented!`. |
| RED evidence | **NOT RUN** | `reports/dispatch-pd/PD-GIT-MERGE-FF-01.md` is absent (`reports/` is gitignored). Section A recorded the same. |
| Hooks / CI not modified or bypassed | **PASS (not modified)** / **FAIL (guard red, M2)** | No `.github/`, `.ai-hooks/`, or hook changes. |
| CI state @ `49f1b5f` | guard **FAIL**; tests **PASS**; lint + test subset **PASS**; rust-windows **pending** at 18:25Z | |
| Board | **FAIL (M2/M3)** | Card In Review / Green / `tdd` Green / `prUrl` #181, not Done/blue (correct). Story scenarios not Green; duplicate PR #91 open. |
| Commits | **PASS** | `feat(git): …`, `chore(board): …` (Conventional Commits). Branch name `cursor/…` is not `feature/<task-id>-<slug>`, but the guard maps the card by PR title. Minor. |
| Performance / memory | **N/A** | A single subprocess call; no performance claim. |

## Independent re-run (this reviewer, Linux, cargo 1.83.0, git 2.43.0)

Cwd `apps/sgenaxis-desktop` in a clean worktree of `49f1b5f`:

| Command | Result |
|---|---|
| `cargo test -p sgenaxis-adapters --lib merge_ff_only` | **2 passed, 0 failed** (`fake_git_write_merge_ff_only_denied_granted_and_diverged`, `std_write_merge_ff_only_denied_granted_and_diverged`) |
| `cargo test --workspace --exclude sgenaxis-desktop --no-fail-fast` | All suites ok except adapters lib **200 passed / 2 failed**: `process_lifecycle_tests::proc_adapter_real_child_both_final_streams_before_explicit_eof` and `proc_adapter_real_inherited_pipe_exit_visible_before_eof`. Both **fail identically on `origin/main` @ `962c0a6`**: the harness compiles a helper with `rustc` and fails in this VM. Pre-existing and unrelated to this PR. |
| `cargo clippy -p sgenaxis-adapters -p sgenaxis-ports --all-targets` | exit 0; no warnings in the changed files |
| Ref-ambiguity probes (M1) | Reproduced; see the M1 table |

## Suggestions (non-blocking)

- **S1.** In the Std test, match the denied result as `PortError::PermissionDenied(_)` instead of a bare `expect_err`, to mirror the Fake test.
- **S2.** Add a Std test where `MERGE_HEAD` or `rebase-merge` is present and assert `OPERATION_IN_PROGRESS` with HEAD unchanged.
- **S3.** The Fake does not model ref shadowing. That is fine, but the M1 regression must live in the Std temp-repo test.
- **S4.** When the host/IPC slice is built (or #91 is kept), the card's "Occupying Run/lease refuses" must be enforced before the port call. This PR has no host entry point, so the port is not reachable from UI yet.

## NOT RUN

| Item | Reason |
|---|---|
| RED-before-GREEN replay | Developer RED log absent (gitignored `reports/`) |
| Windows / macOS | Linux VM only; CI `rust-windows` was still pending at review time |
| `src-tauri` (`sgenaxis-desktop`) tests | Not in PR files; Cargo 1.83 / edition2024 limitation noted in earlier reviews |
| UI / screenshots / recording | No UI in this slice |

## Return items for the developer (In Progress, Yellow: high-tier returned once)

1. M1: merge `&local_ref` (`refs/heads/<name>`), and add a tag-shadow regression test to the Std temp-repo test.
2. M2: set Story `S-GIT-WRITE-MERGE-FF-01` `bdd[]` statuses for `PD-GIT-MERGE-FF-01-1..3` to Green, with test names, so `guard` passes.
3. M3 (Owner): decide between #181 and #91 and close the loser, plus its docs PRs, before any merge.

After the fixes, re-run Section A and then this Section B review. Do not merge, set Done, or set blue on this report.
