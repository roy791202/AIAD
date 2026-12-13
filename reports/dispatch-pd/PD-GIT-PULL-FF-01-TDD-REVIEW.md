# PD-GIT-PULL-FF-01 — Independent TDD review

**Verdict:** **TDD_PASS** (workspace crates on `main`; `src-tauri` gated test and native UI are **NOT RUN**, not PASS)

**Date (UTC):** 2026-12-13T19:16:38Z  
**Verifier:** `bc-63a44347-f5e4-5db8-90a6-71e9e6656928` (`independent-tdd-PD-GIT-PULL-FF-01`; independent TDD agent; did **not** implement this slice)  
**Implementer (product on `main`):** `Cursor Agent` commit `9646da5` `feat(git): gated ff-only pull via GitWritePort (GIT-002)` — **distinct** from verifier  
**High-tier review:** **NOT RUN** (required later for Port + git-command security; this agent does not perform it)

**Reviewed tree:** `cursor/git-pull-ff-tdd-980b` at `962c0a6fdced2317914510528f68bb69be1fe16d` (same as `main` while tests ran)  
**BDD file:** `docs/bdd/PD-GIT-PULL-FF-01.feature` is **not on `main`**. Read from unmerged draft PR **#183** (`ae498bda`, branch `cursor/bc-98a27834-1993-4704-a7cd-78a8521225e0-dc24`) for scenario IDs `PD-GIT-PULL-FF-01-1` / `01-2` / `01-3`. That PR is preproduction (board + `.feature` only), not product code.

Implementer self-Green is **not** used as evidence. Named `pd_git_pull_ff_01_*` tests were **not** found on `main` or GitHub (`search_code` total 0). Per dispatch: treat them as **NOT RUN** if they exist only on an unmerged PR (none found).

## Commands (independent re-run)

Toolchain: `rustc 1.83.0 (90b35a623 2024-11-26)`, `cargo 1.83.0 (5ffbef321 2024-10-29)`, `git 2.43.0`.  
Cwd unless noted: `apps/sgenaxis-desktop`.

| Step | Command | Exit | Notes |
|------|---------|------|-------|
| 1 | `cargo test -p sgenaxis-adapters std_write_pull_ff_only_updates_head_or_refuses_diverged_and_dirty -- --nocapture` | **0** | **1 passed**, 0 failed, 0 ignored |
| 2 | `cargo test -p sgenaxis-adapters fake_git_write_pull_ff_only_denied_diverged_dirty_and_ff_success -- --nocapture` | **0** | **1 passed** (supporting Fake adapter) |
| 3 | `cargo test -p sgenaxis-adapters --lib gated_git_write_blocks_fetch_even_when_approved -- --nocapture` | **0** | **1 passed** — Gated adapter denies `pull_ff_only` even when granted |
| 4 | `cargo test -p sgenaxis-host --lib ipc::tests -- --nocapture` | **0** | **3 passed** — allowlist / authorize include `git_write_pull_ff_only` |
| 5 | `cd src-tauri && cargo test --lib git_write_pull_ff_only_gated_and_allowlisted -- --nocapture` | **101** (manifest parse) | Cargo **1.83.0** cannot parse `cssparser-macros-0.7.1` (`edition2024`). **NOT RUN**, not PASS |
| 6 | Native Tauri UI (REMOTE-FETCH / pull ff-only) | — | **NOT RUN** — no headed Tauri app in this environment |
| 7 | `pd_git_pull_ff_01_*` | — | **NOT RUN** — names not present on `main`; none found on unmerged PRs |

No `#[ignore]` / skip / only on the executed tests. This verifier did not change product code or assertions.

### Step 1 output (StdGitWrite)

```
running 1 test
test tests_git02::std_write_temp::std_write_pull_ff_only_updates_head_or_refuses_diverged_and_dirty ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 199 filtered out; finished in 0.20s
```

### Step 2 output (FakeGitWrite)

```
running 1 test
test tests_git::fake_git_write_pull_ff_only_denied_diverged_dirty_and_ff_success ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 199 filtered out; finished in 0.00s
```

### Step 3 output (GatedGitWrite)

```
running 1 test
test tests_git::gated_git_write_blocks_fetch_even_when_approved ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 199 filtered out; finished in 0.00s
```

### Step 4 output (host ipc::tests)

```
running 3 tests
test ipc::tests::allowlist_contains_host_commands_only ... ok
test ipc::tests::authorize_accepts_allowlisted ... ok
test ipc::tests::authorize_rejects_arbitrary_shell ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 129 filtered out; finished in 0.00s
```

Read-then-rerun (ipc assertions covering this command):

- `is_allowed("git_write_pull_ff_only")` is true
- `authorize("git_write_pull_ff_only")` → `AllowedIpcCommand::GitWritePullFfOnly`

`host.toml` on `main` includes `allow-git-pull-ff` → `git_write_pull_ff_only` (ACL present; not executed as a Tauri runtime test).

### Step 5 output (src-tauri) — NOT RUN

```
error: failed to parse manifest at `/usr/local/cargo/registry/src/index.crates.io-6f17d22bba15001f/cssparser-macros-0.7.1/Cargo.toml`

Caused by:
  feature `edition2024` is required

  The package requires the Cargo feature called `edition2024`, but that feature is not stabilized in this version of Cargo (1.83.0 (5ffbef321 2024-10-29)).
```

`git_write_pull_ff_only_gated_and_allowlisted` in `src-tauri/src/commands.rs` was **not executed**. Log: `reports/dispatch-pd/PD-GIT-PULL-FF-01-evidence/src-tauri-edition2024.txt`.

## Scenario results (BDD from PR #183; coverage on `main`)

| Scenario | Result | Coverage used for this verdict |
|----------|--------|--------------------------------|
| **PD-GIT-PULL-FF-01-1** Denied approval does not pull | **TDD_PASS** | Std: `pull_ff_only(..., denied)` errors; `HEAD` and worktree (`a.txt` = `v1`) unchanged. Fake: denied; `last_pull_ff_only` none; HEAD unchanged. |
| **PD-GIT-PULL-FF-01-2** Approved ff-only pull fast-forwards HEAD | **TDD_PASS** | Std: real clone/bare fixture; granted pull moves HEAD; worktree becomes `v2-remote`; `origin/main` matches HEAD (fast-forward, not a merge commit). Fake: HEAD changes; `last_pull_ff_only` is `("origin", None)`. `--rebase` / `--no-ff` refused before mutation. |
| **PD-GIT-PULL-FF-01-3** Diverged, dirty overwrite, option-like names | **TDD_PASS** | Std: diverged histories error as `PortError::Git`; HEAD stays local; remote-only file not added. Dirty unstaged `a.txt` blocks pull; dirty content preserved. `--rebase` / `--no-ff` error. Fake: diverged / dirty / `--rebase` / `--no-ff` / missing remote. Gated adapter: granted still `PermissionDenied`. |

Packet-named tests `pd_git_pull_ff_01_*`: **NOT RUN**.

## Test inventory

| Crate | Test | Result |
|-------|------|--------|
| `sgenaxis-adapters` | `std_write_pull_ff_only_updates_head_or_refuses_diverged_and_dirty` | **PASS** |
| `sgenaxis-adapters` | `fake_git_write_pull_ff_only_denied_diverged_dirty_and_ff_success` | **PASS** |
| `sgenaxis-adapters` | `gated_git_write_blocks_fetch_even_when_approved` (includes `pull_ff_only`) | **PASS** |
| `sgenaxis-host` | `ipc::tests::allowlist_contains_host_commands_only` | **PASS** |
| `sgenaxis-host` | `ipc::tests::authorize_accepts_allowlisted` | **PASS** |
| `sgenaxis-host` | `ipc::tests::authorize_rejects_arbitrary_shell` | **PASS** |
| `sgenaxis-desktop` (src-tauri) | `git_write_pull_ff_only_gated_and_allowlisted` | **NOT RUN** (edition2024 / Cargo 1.83) |
| (none) | `pd_git_pull_ff_01_*` | **NOT RUN** (not on `main`; not found on unmerged PRs) |
| Native UI | Tauri desktop pull --ff-only | **NOT RUN** (no Tauri runtime) |
| High-tier | Port / security review | **NOT RUN** (separate agent) |

## Integrity checks (verifier)

- Did **not** modify product source, tests, `.feature`, or `docs/board.json`.
- Did **not** set Done / blue / `approvedBy`.
- Did **not** merge.
- Did **not** treat any developer “already tested” note as pass evidence.
- Developer ≠ verifier.

## Gaps and limits

1. **`src-tauri` command test** `git_write_pull_ff_only_gated_and_allowlisted`: **NOT RUN** on rustc/cargo 1.83. Re-run on a toolchain with `edition2024` before claiming Tauri-layer PASS. Source on `main` asserts allowlist, denied/no mutation, `--rebase`/`--no-ff` out of scope, diverged, dirty, ghost remote, and empty remote defaulting to `origin` success.
2. **Native UI**: **NOT RUN**.
3. **BDD `.feature` not merged**: scenario text lives only on PR #183. Product `GitWritePort.pull_ff_only` is already on `main`.
4. **Empty remote:** unmerged BDD 01-3 says empty remotes fail; Std/Fake adapters reject empty names; `perform_git_write_pull_ff_only` on `main` maps empty remote to `origin` and the unrun Tauri test expects success. High-tier should confirm. Not a failing re-run of the executed adapter tests.
5. **No `pd_git_pull_ff_01_*` tests** on this tree.
6. Std fixture asserts behavior (HEAD/worktree/errors), not the exact spawned argv `pull --ff-only -- <remote>`.

## Board / PR

- Do **not** set Done / Blue / `approvedBy`.
- High-tier review is still required; this report is TDD only.
- Product implementation is already on `main` (`9646da5`); this TDD run is a re-verification, not a merge of a feature PR.
