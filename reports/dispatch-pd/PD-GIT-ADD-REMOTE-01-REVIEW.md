# PD-GIT-ADD-REMOTE-01 — Independent high-tier review (Section B)

**Verdict:** **CHANGES_REQUIRED** (one blocking board finding; git/security behaviour PASS)

**Date (UTC):** 2026-12-13
**Draft PR:** https://github.com/roy791202/AIAD/pull/68 — open, draft, **not merged**
**Head reviewed:** `feature/PD-GIT-ADD-REMOTE-01-add-remote` @ `39400d692159f618d600958b413b9ec3cea3d292` (verified via `gh pr view` and `git rev-parse` after fetch)
**Base / merge-base:** `main` @ `962c0a6fdced2317914510528f68bb69be1fe16d`
**Section A input:** `TDD_PASS` by `bc-f79f66b9` (6/6 `pd_git_add_remote_01_*`)

## Identities

| Role | Identity |
|---|---|
| Developer (READY_FOR_TDD) | `bc-6a65a7eb-d3b4-5fad-be25-91fe747cebf8` (board: `dev-agent (Cursor Grok 4.6)`) |
| Independent TDD — `TDD_FAIL` | `bc-2f578811-131b-589a-804e-27cb4284eedb` |
| Independent TDD — `TDD_PASS` | `bc-f79f66b9-d93b-5905-a6b8-14114d55eaf0` |
| **Independent high-tier reviewer (this report)** | `bc-327600ca-cf36-5378-bad8-d3d3ec4db0b4` (Claude Opus, run "Git add-remote high-tier") |

All four identities differ. This reviewer did not change product code, tests, `.feature`, or board state, did not set Done/blue, and did not merge.

## Scope of PR #68

| Path | Allowed by card note? | Change |
|---|---|---|
| `crates/sgenaxis-adapters/src/tests_git.rs` | Yes | +3 Fake packet tests, import `GIT_WRITE_NOT_APPROVED_MSG` |
| `crates/sgenaxis-adapters/src/tests_git02.rs` | Yes | +3 Std packet tests, helpers `git_stdout`, `bare_head` |
| `docs/board.json` | Yes (card bookkeeping) | Task → In Review / Green, `prUrl`, notes, history, **new Task-level `bdd` array** (see B-1) |

No product adapter/port edits (`std_git_write.rs`, `fake.rs`, `git_write.rs`, `sgenaxis-ports/src/git.rs` unchanged vs `main`). No `.feature` edit (`docs/bdd/PD-GIT-ADD-REMOTE-01.feature` last touched by `a48841d`). No hook / workflow / `.github/ai-dev-guard` edits. **PASS.**

The card is a TDD-lock of behaviour already on `main`; the implementation under test was reviewed at the PR head.

## Requested review points

### 1. `git remote add --` only; never `-f` / fetch / `set-url` / push — **PASS**

`StdGitWrite::add_remote` (`std_git_write.rs` ~794–811):

```text
require_approval → trim → require_remote_name → require_remote_url
→ run(repo, ["remote", "add", "--", name, url])
```

- Single argv; no `-f`, `--fetch`, `--mirror`, `-t`, `set-url`, `fetch`, or `push` anywhere in the path. `Command::new(git).arg("-C").arg(repo).args(..)`: no shell, so no shell injection.
- Port doc (`sgenaxis-ports/src/git.rs:454–457`) states the same contract.
- Std test 01-2 proves no side effects: no `FETCH_HEAD`, no `refs/remotes/upstream`, `branch -r`, `origin/main`, local `HEAD`, and bare `HEAD` all unchanged.
- Reviewer probe (git 2.43, same argv): `git remote add -- …` creates no `FETCH_HEAD` and no `remote.*.mirror` config.

### 2. Duplicate `origin` — **PASS**

- Std: git exits 3 with `error: remote origin already exists.`, which `run` maps to `PortError::Git` (redacted). Test 01-3 asserts the `Git` variant and `remote -v` unchanged, and that `example.invalid` is not written.
- Fake: `PortError::Git("remote 'origin' already exists")`, and `configured_remotes` stays unchanged.

### 3. `--mirror` / `-f` / empty — **PASS** (validation here is load-bearing)

Reviewer probe: **after `--`, git accepts `--mirror` as a literal remote name** (`git remote add -- --mirror x` exits 0 and creates a remote called `--mirror`). So `--` alone is not enough. The adapter guard `remote_name_out_of_scope` (rejects a leading `-`, NUL, newline, space, `\`, `:`, and reserved words) is what blocks this. It runs in both Std and Fake **before** any git call or state change. Whitespace-only name/URL is rejected with `PortError::Other` after `trim`.

Std 01-3 drives `--mirror`, `-f`, `"  "` name, and `"  "` URL through the real adapter, then asserts `remote -v`, `branch -r`, and absence of `FETCH_HEAD`. This locks the guard against regression.

### 4. Std `PermissionDenied` — **PASS**

`require_approval` runs first, before trimming, validation, or spawning a process, and returns `PortError::PermissionDenied(GIT_WRITE_NOT_APPROVED_MSG)`. Std 01-1 matches the exact variant and message and asserts no remote, no tracking change, and no `FETCH_HEAD`. Fake 01-1 matches the same. `GatedGitWrite::add_remote` always returns `PermissionDenied(GIT_WRITE_GATED_MSG)` (pre-existing test `gated_git_write_blocks_remote_even_when_approved`).

### 5. Untrusted name / URL — **PASS**, with advisories

- Name: leading `-`, control characters, space, `\`, `:`, and reserved verbs are rejected; git itself rejects `..`-style names (probe: `'a..b' is not a valid remote name`).
- URL: rejects leading `-`, whitespace or control characters, and shell metacharacters ``; | & $ ` < > ( ) ' " \ * ?``.
- Errors pass through `git_error_redacted`, which redacts the context, including the argv echo that contains the URL (`redact_url_userinfo`, keyed secrets, bearer).
- Advisory A-1: `ext::sh` and `https://user:token@host/…` are **accepted** (probe confirmed). Adding a remote is local-config only, and git's default `protocol.ext.allow=never` blocks `ext::` on a later fetch, so the BDD is not violated. A scheme allowlist (`https`, `ssh`, `git@`, local path) and a refusal or warning for userinfo credentials stored in `.git/config` should be considered in a follow-up card, not this one.

### 6. Allowed paths — **PASS** (see Scope)

### 7. BDD unchanged — **PASS**

`.feature` blob is identical to `main`. All three scenarios have a Fake and a Std test whose assertions match the Then clauses. No `#[ignore]`, skip, `todo!`, or weakened assertions.

## Other Section B checks

| Check | Result |
|---|---|
| Architecture / layering | PASS: tests sit in the adapter crate; no new Port methods; Port has no adapter dependency; no platform hard-coding beyond the existing `\`→`/` URL normalisation in the fixture. |
| Clean code | PASS: tests are readable and named for the packet. `git_stdout` ignores the exit status (acceptable in a fixture, since it is only used for before/after equality). |
| Readiness: concurrency, memory, logging | N/A: no runtime code change. Fake uses the existing mutex. Temp dirs are cleaned up best-effort. |
| Performance claims | None made. |
| Completeness / TODO stubs | PASS: none. |
| Hooks / CI not modified | PASS. CI @ `39400d6`: `guard` pass, `tests` pass, `lint + test subset` pass, **`rust-windows` pending** at review time. |
| Conventional Commits | PASS: `test(git): …`, `chore(board): …`. No release, so CHANGELOG is N/A. |
| Board: one PR, one Task; lights | **FAIL: see B-1** |

## Blocking finding

### B-1. Task-level `bdd` array shadows the Story and is the only reason `guard` passes

`board-and-lights.md`: *"Story 用 `bdd` … Task 用 `scenarioIds` 列出涵蓋的情境."* PR #68 leaves Story `S-GIT-WRITE-ADD-REMOTE-01` `bdd[].status` at **`None`** for all three scenarios. It instead adds a **second** `bdd` array with the same IDs and status `Green` to Task `PD-GIT-ADD-REMOTE-01`.

Both `validate-board.ps1:157` and `guard.ps1:72` build the scenario→status map with **last-writer-wins** over all items. The Task (index 347) comes after the Story (index 343), so the Task's `Green` overwrites the Story's `None`. Reviewer simulation of the guard map:

```text
as-is:                     PD-GIT-ADD-REMOTE-01-{1,2,3} = Green
without Task shadow bdd:   PD-GIT-ADD-REMOTE-01-{1,2,3} = None   → guard: "TDD Green 但涵蓋的情境 … 不是 Green"
```

A scan of all of `docs/board.json` finds these three IDs are the **only** duplicated scenario IDs on the board, and their statuses conflict. This is the same guard failure the 2026-11-15 high-tier review flagged (Story `bdd` still `None`). It has now been satisfied by item ordering instead of by fixing the canonical Story record. That gives the board two contradictory sources of truth. It also conflicts with principle 8 (do not get around enforcement): the guard passing here is accidental, not evidence.

**Required fix (developer, not reviewer):**
1. Remove the `bdd` array from Task `PD-GIT-ADD-REMOTE-01`. Keep `scenarioIds`.
2. On Story `S-GIT-WRITE-ADD-REMOTE-01`, set `bdd[].status` to `Green` for `PD-GIT-ADD-REMOTE-01-{1,2,3}` and fill `tests` with the six packet test names.
3. Re-run CI `guard` (and `validate-board.ps1`); it must pass without any Task-level duplicate.

After the fix, no test re-run is needed: the board change is the only delta. A board-only diff can be re-checked by any independent reviewer.

## Advisories (non-blocking)

- **A-1** URL scheme allowlist and credential-in-URL policy (see point 5), as a follow-up card.
- **A-2** Std 01-3: the duplicate check `contains("already exists") || contains("origin")` is weak, because the redacted context always echoes `origin` in the argv. Prefer `contains("already exists")` alone. The `--mirror`/`-f`/empty cases use bare `expect_err`; matching `PortError::Other` (as the Fake does) would pin the rejection to adapter validation rather than a git failure.
- **A-3** RED evidence: `reports/dispatch-pd/PD-GIT-ADD-REMOTE-01.md` is cited in the board note but `reports/` is gitignored and the file is not on the branch. The implementation predates this card, so a "fails because not implemented" RED cannot exist. The independent `TDD_FAIL` (`bc-2f578811`, missing packet tests) is the de-facto RED for the test packet. The Owner should accept this explicitly for TDD-lock cards, or record the convention in `docs/LESSONS.md`.
- **A-4** Story `S-GIT-WRITE-ADD-REMOTE-01` is still `Todo` while its only Task is In Review. Consider `In Progress`.
- **A-5** Task `ci: Pending` correctly reflects `rust-windows` still running. Update after it completes.

## Commands run by this reviewer

Worktree at `39400d6` (`/tmp/pr68`), Linux x86_64, `cargo 1.83.0`, `git 2.43.0`, cwd `apps/sgenaxis-desktop`.

| Command | Result |
|---|---|
| `cargo test -p sgenaxis-adapters -- pd_git_add_remote_01` | **6 passed, 0 failed, 0 ignored** |
| `cargo test -p sgenaxis-adapters` | 204 passed, 2 failed: `process_lifecycle_tests::proc_adapter_real_*`. **Pre-existing**: they fail identically on `main` @ `962c0a6`, because the helper looks for `rustc` at `~/.cargo/bin` and this VM has `/usr/local/cargo`. Unrelated to this PR. |
| `rustfmt --check` on `tests_git.rs`, `tests_git02.rs` | clean. The crate-wide `cargo fmt --check` diff is in `examples/ea_fixture.rs`, pre-existing and not in this PR. |
| `cargo clippy -p sgenaxis-adapters --tests` | no findings in changed files |
| Raw git probe of `remote add --` (dup, `--mirror`, `ext::`, credentials, `a..b`) | as reported in points 2, 3, 5 |
| Guard scenario-map simulation over `docs/board.json` | as reported in B-1 |
| `gh pr checks 68` | guard / tests / lint pass; rust-windows pending |

## NOT RUN

| Check | Reason |
|---|---|
| Windows / macOS adapter run | Linux VM only. CI `rust-windows` still pending at review time. |
| UI screenshots / recording | No UI/host change; adapter-only card. |
| `pwsh` guard locally | `pwsh` not installed. Guard logic was read and simulated in Python; CI guard result used. |
| RED replay | Implementation predates the card (see A-3). |

## Decision

- **Git behaviour, security, layering, scope, BDD traceability:** PASS.
- **Board integrity (B-1):** FAIL, which blocks merge.

**CHANGES_REQUIRED.** Return the card to In Progress (yellow, reason: "B-1 Task-level bdd shadows Story; fix Story bdd and remove Task bdd") so the developer can fix it. Once B-1 is fixed, guard is green without the shadow, and `rust-windows` passes, the Owner may mark the PR ready and merge. Only after the merge may Done/blue be set, via board-closeout.

Reviewer did **not** merge, did **not** set Done/blue, and did **not** modify product code or tests.
