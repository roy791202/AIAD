# PD-GIT-FETCH-PRUNE-01 — Independent high-tier review

**Verdict:** **PASS** on PR #186 @ `e119de4` (after the D1 fix; first pass on `main`/`926fe2a` was CHANGES_REQUIRED — see the sections below)

**Date (UTC):** 2026-12-13T19:45:00Z  
**Reviewer:** `bc-ea8bcc63-da06-5e98-a2c7-2e46850c387b` (high-tier; did **not** implement; did **not** run the TDD verification)  
**Implementer:** `Cursor Agent` / `cursoragent@cursor.com` on `af0b0f2` (`Add gated git fetch --prune as its own GitWritePort command.`, landed on `main` 2026-11-14)  
**TDD verifier (separate):** `bc-035d31f2-edea-54de-8c3d-1c63cc1701e5` — `reports/dispatch-pd/PD-GIT-FETCH-PRUNE-01-TDD-REVIEW.md` on `cursor/git-fetch-prune-tdd-b077` @ `6cd9710` (**TDD_PASS**)

**Reviewed HEAD:** `main` @ `962c0a6fdced2317914510528f68bb69be1fe16d` (no implementation PR exists for this card; the code under review is already on `main`)  
**BDD:** `docs/bdd/PD-GIT-FETCH-PRUNE-01.feature` on unmerged draft PR [#183](https://github.com/roy791202/AIAD/pull/183) @ `ae498bd` — `PD-GIT-FETCH-PRUNE-01-1` / `01-2` / `01-3`

Reviewer did **not** modify product code, tests, `.feature`, hooks, CI, or `docs/board.json`. Did **not** merge any PR or set Done / blue / `approvedBy`.

## Identity separation

| Role | Agent | Valid for acceptance? |
|------|-------|------------------------|
| Implementation | `Cursor Agent` (`af0b0f2`) | — |
| TDD re-run | `bc-035d31f2-edea-54de-8c3d-1c63cc1701e5` | **TDD_PASS** (adapters + host); src-tauri **NOT RUN** there |
| High-tier review | `bc-ea8bcc63-da06-5e98-a2c7-2e46850c387b` | This document |

The three identities are distinct. TDD_PASS is not used as this review's evidence; every check below was rerun or probed independently.

## Independent checks (this review)

| Check | Source | Result |
|-------|--------|--------|
| Port contract | `sgenaxis-ports/src/git.rs` `GitWritePort::fetch_prune` | Doc says `git fetch --prune -- <remote>`, never `--prune-tags` / force / `+refspec` / `--update-head-ok` / pull / merge / rebase; HEAD and worktree unchanged; unknown remotes fail. Ports crate has no dependencies ✓ |
| Std argv | `std_git_write.rs:1225-1244` | `require_approval` → `require_remote_name` → `git remote` membership check → `run(repo, &["fetch", "--prune", "--", name])` ✓ literal argv |
| Denied approval | Std / Fake / Tauri `perform_git_write_fetch_prune` | Approval checked before any git call; Tauri returns `ok:false, "approval denied; no mutation"` before calling the Port ✓ |
| Option-like / refspec names | `remote_name_out_of_scope` (leading `-`, `:`, space, `\`), Fake also `fetch_refspec_out_of_scope`; Tauri `reject_remote_scope` + `fetch_refspec_out_of_scope` | `--force`, `--prune-tags`, `+refs/…:…` rejected before git runs ✓ |
| Unknown remote | Std `git remote` exact-line match; Fake remote table | `PortError::Git("No such remote: 'ghost'")`, no fetch executed ✓ |
| Empty remote (Port) | Std `require_remote_name`; Fake `name.is_empty()` | Returns `empty remote name` ✓ in code — **no test asserts it** (see D2) |
| Empty remote (Tauri) | `perform_git_write_fetch_prune` + `GitWriteFetchPruneArgs` doc | `""` → `origin`, asserted by `git_write_fetch_prune_gated_and_allowlisted` (see D2) |
| Gated adapter | `git_write.rs:576` | `PermissionDenied(GIT_WRITE_GATED_MSG)` even when approved ✓ |
| IPC / ACL | `sgenaxis-host/src/ipc.rs`, `src-tauri/src/lib.rs`, `permissions/host.toml` | `git_write_fetch_prune` allowlisted + `allow-git-fetch-prune` in `host-default`; `git_fetch_prune` rejected ✓ |
| Layering | Tauri → `&dyn GitWritePort` → Std/Fake/Gated | Inward dependencies; no git CLI in host/Tauri ✓ |
| Hooks / CI | `af0b0f2` file list; `std_git_write.rs` | No hook, CI, or guard file touched; no `--no-verify` / `core.hooksPath` override ✓ |
| No pull / merge / rebase | Std argv; Fake asserts `push_count == 0`, `last_fetch` none, `switched_branch` none | ✓ |

### Tests rerun by this reviewer

| Command (cwd `apps/sgenaxis-desktop`) | Result |
|---|---|
| `cargo test -p sgenaxis-adapters fetch_prune` | **2 passed**, 0 failed, 198 filtered |
| `cargo test -p sgenaxis-host ipc` | 4 passed, 0 failed |
| `src-tauri`: `cargo +stable test --lib --locked git_write_fetch_prune` (rustc stable, webkit2gtk-4.1 2.52.6, gtk+-3.0 3.24.41 installed for this run) | **1 passed** (`commands::git_ui_tests::git_write_fetch_prune_gated_and_allowlisted`) — was NOT RUN for the TDD agent |

Note: `src-tauri/Cargo.lock` pins `hashbrown 0.17.1` (edition 2024), so the default `1.83.0` toolchain cannot build src-tauri; `+stable` with `--locked` was used, leaving the lockfile unchanged.

## Defects

### D1 (blocking) — config-driven tag pruning violates "never `--prune-tags`"

The adapter never passes `--prune-tags` itself, but git turns it on implicitly when `fetch.pruneTags=true` (any scope: repo, user, system) or `remote.<name>.pruneTags=true` is set. Git's documentation recommends these settings, so users really do have them. With either one set, the approved operation **deletes local-only tags**. Tags have no reflog, so the user loses them without warning.

Reproduced with the exact adapter argv on git 2.43.0:

```
git tag v-local-only                      # never pushed
git config fetch.pruneTags true
git fetch --prune -- origin
#  - [deleted]         (none)     -> v-local-only
git tag                                   # (empty)

git config remote.origin.pruneTags true   # same result
git fetch --prune --no-prune-tags -- origin
git tag                                   # v-local-only  (kept)
```

This contradicts the Port doc ("Never `--prune-tags`"), the card title ("不 --prune-tags"), and BDD `01-2` ("no --prune-tags … runs"). Required fix: run `git fetch --prune --no-prune-tags -- <remote>` in `StdGitWrite::fetch_prune`. Add a Std regression test that sets `fetch.pruneTags=true` (and/or `remote.origin.pruneTags=true`) in the temp repo, creates a local-only tag, runs `fetch_prune`, and asserts the tag still exists. Write the test RED first.

### D2 (blocking for traceability) — BDD `01-3` "empty remotes fail the same way" is not locked, and the host layer does the opposite

- Neither `fake_git_write_fetch_prune_…` nor `std_write_fetch_prune_…` calls `fetch_prune` with `""` (or whitespace). The Port code rejects it, but no test locks the behavior, so `01-3` is only partly traced.
- `perform_git_write_fetch_prune` maps `""` to `origin`, and the Tauri test asserts that an empty remote **succeeds** and prunes `origin`. That follows the existing `git_write_fetch` convention and is documented on `GitWriteFetchPruneArgs`. But the `.feature` says "empty remotes fail the same way" without limiting it to the Port.
- Required: (a) add Port-level assertions (Fake + Std) that `""` and `"   "` fail with no ref mutation. (b) The high-tier/Owner must decide whether the BDD covers only the Port (amend the `.feature` wording on #183 to say the host defaults empty to `origin`) or end-to-end (change the Tauri default). Raise this as `SPEC_CONFLICT`, not as a developer guess.

### D3 (blocking for completeness) — no scenario-tagged packet tests exist

The card note says "TDD-lock GitWritePort.fetch_prune", but no `pd_git_fetch_prune_01_*` tests exist on `main` or on any PR, and no implementation PR exists for the card. The `PD-GIT-REMOVE-REMOTE-01` lock (`13f007f`, PR #182) added scenario-named tests; this card has none. The existing tests cover most of `01-1`/`01-2`/`01-3` by behavior, but there is no RED evidence and no scenario-ID traceability. A dev agent must deliver the lock tests, including D1's regression and D2(a), on a draft PR.

## Recommendations (non-blocking)

1. **Configured refspec into `refs/heads/`.** If a user has configured a fetch refspec whose destination is a local branch namespace (e.g. `remote.origin.fetch = refs/heads/feature/*:refs/heads/feature/*`), `git fetch --prune -- origin` **deletes local branches**. Reproduced: `- [deleted] (none) -> feature/local-only`. When the checked-out branch falls inside the destination, git refuses and nothing is pruned. This config is uncommon. Consider failing closed when any `remote.<name>.fetch` destination is outside `refs/remotes/<name>/` (or `remote.<name>.mirror=true`), or record it as a known limit.
2. **Std test strength for `01-3`.** In `std_write_fetch_prune_…`, the rejected `--force` / `--prune-tags` / `+refspec` / `ghost` calls are not followed by `assert!(ref_exists(repo, "refs/remotes/origin/stale"))` before the approved call, so the Std test does not prove "without mutating refs". The Fake test does assert it. Add the assertion.
3. **Fake/Std parity.** Fake also rejects names matching `fetch_refspec_out_of_scope` (e.g. leading `+`). Std relies on the `git remote` membership check instead, so it accepts a real remote literally named `+foo` (safe: after `--`, git treats it as a repository, not a refspec). Optional alignment.
4. **Duplicated validator.** `src-tauri/src/commands.rs:3616` copies `fetch_refspec_out_of_scope` from `sgenaxis-adapters::git_write`. This predates the card (DRY); consider exposing one helper.
5. **Credential prompts.** `StdGitWrite::run` does not set `GIT_TERMINAL_PROMPT=0`. The same applies to `fetch` and `pull_ff_only`, so this predates the card. Consider setting it for network operations so failures are honest and never wait on a prompt.

## BDD alignment

| ID | Scenario | Assessment |
|----|----------|------------|
| `PD-GIT-FETCH-PRUNE-01-1` | Denied approval does not prune | **Met** (code + Fake/Std/Tauri tests) |
| `PD-GIT-FETCH-PRUNE-01-2` | Approved prune deletes stale tracking refs; HEAD/worktree unchanged; no `--prune-tags`/force/pull/merge/rebase | **Not met** under `fetch.pruneTags` / `remote.<name>.pruneTags` config (D1); met under default config |
| `PD-GIT-FETCH-PRUNE-01-3` | ghost / `--force` / `+refspec` / `--prune-tags` fail without mutation; empty fails the same | Met in code for named inputs; empty remote **not locked** and host default contradicts the wording (D2) |

## Re-review on draft PR #186 (2026-12-13T20:00Z)

PR [#186](https://github.com/roy791202/AIAD/pull/186) (`cursor/git-fetch-prune-write-4d79`): `8031ef3` adds tests (`tests_git.rs` +87, `tests_git02.rs` +144); `a4757c0` and `926fe2a` touch only the board (adds `S-GIT-WRITE-FETCH-PRUNE-01` + `PD-GIT-FETCH-PRUNE-01`, In Review / Green, `approvedBy` unset). **No product code changed.** Implementer: `cloud-dev-agent-pd-git-fetch-prune-01`. Independent TDD `bc-035d31f2-…` reported 6 passed on `a4757c0`.

| Check (this reviewer, PR head in a separate worktree) | Result |
|---|---|
| `cargo test -p sgenaxis-adapters pd_git_fetch_prune_01` | **6 passed** (3 Fake + 3 Std) |
| Same Std `01_2` test, `GIT_CONFIG_GLOBAL` without `pruneTags` | 1 passed |
| Same Std `01_2` test, `GIT_CONFIG_GLOBAL` with `fetch.pruneTags = true` | **FAILED** at `tests_git02.rs:1627` "fetch-prune must not --prune-tags" (`left: ""`, `right: "keep-local-tag"`) |
| CI on PR #186 | `guard` pass, `tests` pass; `lint + test subset` and `rust-windows` pending at review time |

| Defect | Status on #186 |
|---|---|
| **D1** config-driven tag pruning | **OPEN.** The product argv is unchanged. The new `keep-local-tag` assertion only holds when no `pruneTags` config is present, so it does not lock the defect, and the test's result depends on the global git config of whatever machine runs it. Fix: `StdGitWrite::fetch_prune` → `["fetch", "--prune", "--no-prune-tags", "--", name]`. In the Std `01_2` test, set `git config fetch.pruneTags true` in the temp repo before calling `fetch_prune` (RED without the flag, GREEN with it). |
| **D2(a)** empty remote not locked at Port | **Resolved** — Fake and Std `01_3` assert `""` fails with no mutation. Optional: also assert whitespace-only `"   "`. |
| **D2(b)** Tauri `""` → `origin` vs `.feature` wording | **OPEN, Owner/high-tier decision.** Not a developer fix. Either amend the #183 wording to cover only the Port, or change the host default. |
| **D3** scenario-tagged lock tests | **Resolved** — `pd_git_fetch_prune_01_{1,2,3}` (Fake + Std). The Std `01_3` test now asserts the stale ref survives rejected names, which also covers recommendation 2. |

Sibling note (PD-GIT-FETCH-01 review D2: plain `fetch` must add `--no-prune` because `fetch.prune=true` makes it prune): keep `fetch_prune` as the only path that prunes. If both commands end up sharing an argv helper, `fetch_prune` must not inherit `--no-prune`, and plain `fetch` must not inherit `--prune`. The two fixes are independent and the same kind of defect: an implicit config setting overrides a stated "never". The `.feature` for this card is still only on #183, so #183 must merge before #186, or #186 must carry the feature file.

### Coordinator ruling on D2(b) (2026-12-13T19:24Z)

Same ruling as PD-GIT-FETCH-01: `GitWritePort.fetch_prune` rejects an empty remote (locked by `01_3`). The host command `git_write_fetch_prune` mapping `""` to `origin` is shipped UX and is kept. The #183 BDD wording will be scoped to the Port only. **D2(b) closed — the host is not required to reject an empty remote.** D1 (`--no-prune-tags`) is the only blocking product fix.

## D1 re-review on PR #186 @ `e119de4` (2026-12-13T19:35Z) — **PASS**

New commits: `ee95d45 fix(git): pass --no-prune-tags on fetch_prune (D1)` and `e119de4` (board only: In Review / Green, `approvedBy` unset, not Done). The independent TDD agent `bc-035d31f2-…` reported TDD_PASS on `e119de4` (7 `pd_git_fetch_prune_01_*` passed). This re-review reran everything itself:

| # | Check | Result |
|---|---|---|
| 1 | `StdGitWrite::fetch_prune` argv | `self.run(repo, &["fetch", "--prune", "--no-prune-tags", "--", name])` (`std_git_write.rs:1239`). Approval, name validation, and the `git remote` membership check still run first ✓ |
| 2 | Regression test proves the fix (fails without it) | New `pd_git_fetch_prune_01_2_std_local_only_tags_survive_prune_tags_config` sets `fetch.pruneTags=true` and `remote.origin.pruneTags=true` in the temp repo. With **only the argv reverted** to `--prune --`, it fails at `tests_git02.rs:1668` ("fetch-prune must keep local-only tags when fetch.pruneTags is true"). At PR head it passes ✓ |
| 3 | Independent of host git config | `cargo test -p sgenaxis-adapters fetch_prune`: **9 passed** in the default environment and **9 passed** with `GIT_CONFIG_GLOBAL` containing `fetch.pruneTags = true`. Earlier, without the fix, the existing `01_2` test failed in that environment ✓ |
| 4 | No leakage between plain fetch and fetch_prune | Plain `fetch` on #186 is still `vec!["fetch", "--", name]` (no `--prune`). `fetch_prune` has no `--no-prune`. The new test also checks that `fetch(.., Some("--prune"))` is still rejected. Sibling `--no-prune` lives on #185 ✓ |

Other checks:

- src-tauri `cargo +stable test --lib --locked git_write_fetch`: `git_write_fetch_gated_and_allowlisted` and `git_write_fetch_prune_gated_and_allowlisted` pass (2 passed). The host's `""` → `origin` behavior stays, per the ruling.
- The doc and UI text updates (Port, host IPC, Tauri, DTO, `app.js`, `git-ux-mock.js`) only add `--no-prune-tags` to the fetch-prune description. Character-level diff of the mock: two insertions, both in fetch-prune text.
- The `run_with_editor` reformatting in `std_git_write.rs` is rustfmt-only (no behavior change), inside an allowed file.
- No hook, CI, or guard files changed. CI on `e119de4`: `guard` pass, `tests` pass; `lint + test subset` and `rust-windows` still pending at review time — the Owner should confirm they pass before merging.
- Merge note: `git merge-tree pr185 pr186` merges `std_git_write.rs` cleanly but conflicts on `ui/git-ux-mock.js` (the OPS table is one line) and `docs/board.json`. Whichever PR merges second needs a rebase. The #183 `.feature` (reworded to cover only the Port) should land before #186.

Advisory recommendations 1 (configured refspec into `refs/heads/`), 3, 4, and 5 above remain non-blocking.

## Result

**PASS (high-tier review)** for PR #186 @ `e119de4`. D1 is fixed and locked by a regression test that fails without the fix. D2(a) and D3 are resolved; D2(b) is closed by the coordinator ruling. The Owner/high-tier may move the draft to ready and merge once the pending CI checks pass. Only after the merge may the card be set Done/blue. This reviewer did not merge and did not set Done/blue/`approvedBy`.

## Earlier result (superseded)

**CHANGES_REQUIRED** — D1 is still open on PR #186 (proven through the product adapter with the PR's own test), and D2(b) needs an Owner decision. D2(a) and D3 are resolved. Return the card to In Progress (yellow; reason: D1 `fetch.pruneTags` / `remote.<name>.pruneTags` deletes local tags; fix with `--no-prune-tags` plus a config-seeded RED test). After the fix, a new independent TDD rerun and high-tier re-review are required. Card stays not Done; nothing merged by this reviewer.
