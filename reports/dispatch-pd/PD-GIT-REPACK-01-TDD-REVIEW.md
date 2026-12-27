# PD-GIT-REPACK-01 independent TDD review (section A only)

**Conclusion: `TDD_PASS`**

- Card: `PD-GIT-REPACK-01`
- Draft PR: https://github.com/roy791202/AIAD/pull/457
- Branch verified: `cursor/git-repack-objects-ac17`
- PR HEAD: `814fb9cbd74e23a10a1061e7aade791471e36ddf`
- Date: 2026-12-27 (UTC)
- Platform: Linux only (this verifier VM)

## Identities

| Role | ID |
|---|---|
| Developer | `bc-2967c78a-9287-5c02-b854-ce2bf12fed19` |
| Independent TDD verifier | `bc-1fa09c69-8049-5c97-984c-7add16334a69` |

Developer ≠ verifier. This report is not a merge, not Done/blue, and is not a GitHub PR approval.

Verifier did not change product code or test assertions (one scratch assertion invert was applied, proven failing, then restored with `git checkout --`; working tree clean before this report).

## 1. Packet vs tests (no weaken / no skip / .feature)

Packet names required:

| Packet | Present |
|---|---|
| `pd_git_repack_01_1_denied_approval_keeps_loose_objects` | YES — `tests_git02.rs` `std_write_temp` |
| `pd_git_repack_01_2_approved_repacks_without_unpack_unreachable_now` | YES — `tests_git02.rs` `std_write_temp` |
| `pd_git_repack_01_3_option_like_extra_names_fail_without_mutation` | YES — `tests_git02.rs` `std_write_temp` |
| fake records only when approved+valid | YES — `pd_git_repack_01_fake_records_only_when_approved_and_valid` |
| gated always blocks | YES — `pd_git_repack_01_gated_blocks_even_when_approved` |

Assertions observed (not weakened vs packet):

- Denied: `PermissionDenied`, HEAD unchanged, loose count unchanged, unreachable loose object still on disk, packed unreachable still exists, pack names unchanged.
- Granted: HEAD reachable, loose count **decreases**, packed unreachable remains (no `-A` / `--unpack-unreachable=now`), unreachable loose remains (no prune/gc `--expire=now`).
- Option-like extras (`-A`, `-f`, `--unpack-unreachable`, `--force`): fail honestly, no mutation of HEAD/loose/packs.
- Fake: denied leaves `last_repack` none; option-like extras fail and do not record; granted records `Some(true)` and does not push/commit.
- Gated: `PermissionDenied` with `GIT_WRITE_GATED_MSG` even when approved.

Skip / ignore: **none**. Grep of `tests_git.rs` / `tests_git02.rs` found no `#[ignore]` / skip on these tests. Cargo reported `0 ignored`.

`.feature`: `docs/bdd/PD-GIT-REPACK-01.feature` is **new vs `main`** (not present on `main`). Content matches the three specified scenarios (1 denied / 2 granted `git repack -d --` / 3 option-like extras fail). Not rewritten to drop assertions. Std adapter actually runs `["repack", "-d", "--"]`.

Crate under test: `eluslot-adapters` (`apps/sgenaxis-desktop/crates/sgenaxis-adapters/Cargo.toml` `name = "eluslot-adapters"`).

RED evidence file `reports/dispatch-pd/PD-GIT-REPACK-01.md` was **not present** (path is gitignored; not in this workspace). Discrimination was proven by a live inverted assertion instead (section 3).

## 2. Re-run (independent)

Working directory: `apps/sgenaxis-desktop`

Command:

```
cargo test -p eluslot-adapters -- pd_git_repack_01 --nocapture
```

Result: **PASS** (exit 0). 5 named tests passed; 0 failed; 0 ignored.

```
   Compiling eluslot-adapters v0.1.0 (/agent/repos/AIAD/apps/sgenaxis-desktop/crates/sgenaxis-adapters)
warning: variant `Unsupported` is never constructed
   --> crates/sgenaxis-adapters/src/conpty_fixture.rs:273:21
    |
273 | enum PipeApiError { Unsupported, Create, Transfer, Close }
    |      ------------   ^^^^^^^^^^^
    |      |
    |      variant in this enum
    |
    = note: `PipeApiError` has derived impls for the traits `Debug` and `Clone`, but these are intentionally ignored during dead code analysis
    = note: `#[warn(dead_code)]` on by default

warning: `eluslot-adapters` (lib test) generated 1 warning
    Finished `test` profile [unoptimized + debuginfo] target(s) in 1m 08s
     Running unittests src/lib.rs (target/debug/deps/eluslot_adapters-fb76a6fc289cb2a2)

running 5 tests
test tests_git::pd_git_repack_01_fake_records_only_when_approved_and_valid ... ok
test tests_git::pd_git_repack_01_gated_blocks_even_when_approved ... ok
test tests_git02::std_write_temp::pd_git_repack_01_1_denied_approval_keeps_loose_objects ... ok
test tests_git02::std_write_temp::pd_git_repack_01_2_approved_repacks_without_unpack_unreachable_now ... ok
test tests_git02::std_write_temp::pd_git_repack_01_3_option_like_extra_names_fail_without_mutation ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 274 filtered out; finished in 0.30s
```

| Item | Result |
|---|---|
| `pd_git_repack_01_1_denied_approval_keeps_loose_objects` | PASS |
| `pd_git_repack_01_2_approved_repacks_without_unpack_unreachable_now` | PASS |
| `pd_git_repack_01_3_option_like_extra_names_fail_without_mutation` | PASS |
| `pd_git_repack_01_fake_records_only_when_approved_and_valid` | PASS |
| `pd_git_repack_01_gated_blocks_even_when_approved` | PASS |
| Windows / macOS matrix | NOT RUN — verifier environment is Linux only |
| Coverage / perf regression | NOT RUN — not in this card’s packet |
| Layered-dependency CI gate | NOT RUN — packet asked for `eluslot-adapters` filter only |

## 3. Discrimination (scratch mutate, not committed)

Temporarily inverted scenario 2’s loose-count assertion in `tests_git02.rs`:

- original: `loose_count(&fx.work) < fx.loose_before`
- scratch: `loose_count(&fx.work) > fx.loose_before`

Command:

```
cargo test -p eluslot-adapters -- pd_git_repack_01_2_approved_repacks_without_unpack_unreachable_now --nocapture
```

Result: **FAIL** (exit 101). Tests are not tautological.

```
thread 'tests_git02::std_write_temp::pd_git_repack_01_2_approved_repacks_without_unpack_unreachable_now' panicked at crates/sgenaxis-adapters/src/tests_git02.rs:3686:9:
DISCRIMINATION SCRATCH: inverted loose-count assertion; before=4 after=1
test tests_git02::std_write_temp::pd_git_repack_01_2_approved_repacks_without_unpack_unreachable_now ... FAILED

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 278 filtered out; finished in 0.11s
```

Restored with `git checkout -- apps/sgenaxis-desktop/crates/sgenaxis-adapters/src/tests_git02.rs`. Working tree clean after restore.

## 4. Product UI

**NOT RUN** — this card is Port/adapter only (`GitWritePort.repack`). No product UI in the packet.

## 5. Out of scope (this agent)

- Did not merge PR #457
- Did not set Done / blue
- Did not approve the GitHub PR as a substitute for this report
- Did not execute skill section B (high-tier review)

## Outcome

**TDD_PASS**

HEAD sha verified: `814fb9cbd74e23a10a1061e7aade791471e36ddf`
