# PD-GIT-SUBMODULE-UPDATE-01 — Independent TDD review (re-run after RETURN)

**Verdict: TDD_PASS**

Date (UTC): 2026-12-20T15:26:00Z  
Reviewed HEAD: `b91fe3015188b78e04199be73961633d9aef8e3f`  
(`fix(git): tighten submodule_update local URL allowlist`)  
Branch under test: `feature/PD-GIT-SUBMODULE-UPDATE-01-submodule-update`  
Implementation PR: [#295](https://github.com/roy791202/AIAD/pull/295) (draft; **not merged**)

This is a **second** independent TDD Gate after high-tier RETURN. Tests changed vs `fda2f40`. Prior TDD_PASS on `fda2f40` was **not** reused as pass/fail.

| Role | Identity |
|---|---|
| Implementer (not this agent) | `bc-49bbf32e-e46c-5138-aa21-f406315ba15b` |
| Independent TDD verifier (this agent) | `bc-9b07f39c-5e9b-54fe-8ff4-16a84e37d23f` |

Implementer ≠ verifier. Product code, test assertions, fixtures, expected values, `.feature` files, and skip/ignore flags were **not** modified by this verifier. **Not Done. Not blue. PR not merged.**

## Command (independent re-run on `b91fe30`)

Cwd: `/tmp/pd-git-submodule-update-tdd/apps/sgenaxis-desktop` (worktree detached at `b91fe30`).

```
cargo test -p eluslot-adapters --lib pd_git_submodule_update -- --nocapture
cargo test -p eluslot-adapters --lib submodule_url_local -- --nocapture
```

Environment: Linux, rustc 1.83.0, cargo 1.83.0, git 2.43.0.

The `submodule_url_local` filter is extra confirmation of the RETURN allowlist unit tests (names do not contain `pd_git_submodule_update`).

## Counts (this agent, this run)

| Suite | Filter | Result |
|---|---|---|
| `eluslot-adapters` lib | `pd_git_submodule_update` | **6 passed; 0 failed; 0 ignored; 0 measured; 237 filtered out; finished in 0.20s** |
| `eluslot-adapters` lib | `submodule_url_local` | **2 passed; 0 failed; 0 ignored; 0 measured; 241 filtered out; finished in 0.00s** |
| UI / E2E / screenshots | desktop invoke | **NOT RUN** — Port/adapter only |

`pd_git_submodule_update` tests that ran:

- `tests_git::pd_git_submodule_update_01_fake_records_only_when_approved_and_valid` … ok
- `tests_git::pd_git_submodule_update_01_gated_blocks_even_when_approved` … ok
- `tests_git02::std_write_temp::pd_git_submodule_update_01_1_denied_approval_keeps_gitlink_and_worktree` … ok
- `tests_git02::std_write_temp::pd_git_submodule_update_01_2_approved_checks_out_gitlink_sha_without_remote_or_force` … ok
- `tests_git02::std_write_temp::pd_git_submodule_update_01_3_missing_path_force_and_remote_fail_without_mutation` … ok
- `tests_git02::std_write_temp::pd_git_submodule_update_01_scp_and_network_urls_fail_without_mutation` … ok

Allowlist unit tests that ran:

- `git_write::submodule_url_local_unit::allows_absolute_unix_drive_and_localhost_file_urls` … ok
- `git_write::submodule_url_local_unit::rejects_scp_network_relative_unc_and_file_hosts` … ok

Raw `pd_git_submodule_update` result:

```
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 237 filtered out; finished in 0.20s
```

Exit **0**. No `#[ignore]`, skip, or weakened asserts on these tests. This verifier did not edit assertions.

## RETURN items vs this run

| Item | Holds? | Evidence |
|---|---|---|
| Windows-safe `file_url` | **HOLD** | Fixture strips `\\?\` / `\\?\UNC\` before building `file://`. `make_local_module` asserts the URL is on the local allowlist and `!url.contains('?')` (extended prefix must not leak). |
| Local URL allowlist rejects scp / https / ssh / `./` / `../` / `file://host` / UNC | **HOLD** | Unit: rejects `user@host:path`, `github.com:org/repo.git`, `git@github.com:…`, `https://`, `http://`, `ssh://`, `git://`, `file://example.invalid/…`, `file://host/…`, `./mod`, `../mod`, `vendor/mod`, `//server/share`, `\\server\share`, `file:////server/share`, `file:////?/C:/…`. Std: `pd_git_submodule_update_01_scp_and_network_urls_fail_without_mutation` records those URLs then fails without mutating gitlink, submodule HEAD, super HEAD, `.gitmodules`, or `.git/config`. |
| Original **01-1 / 01-2 / 01-3** still present and Green | **HOLD** | Same named std tests as `fda2f40`; all ok on this run. Fake + gated still ok. |

Allowed local forms (unit): `/tmp/…`, `C:/…`, `D:\…`, `file:///…`, `file://localhost/…`.

## Scenario results (`b91fe30`)

| ID | Scenario | Result | Evidence from this run |
|---|---|---|---|
| **PD-GIT-SUBMODULE-UPDATE-01-1** | Denied approval does not update; gitlink / worktree / HEAD unchanged | **PASS** | Std: `PermissionDenied`; gitlink, drifted submodule HEAD, super HEAD unchanged. |
| **PD-GIT-SUBMODULE-UPDATE-01-2** | Approved update checks out recorded gitlink SHA; no `--remote` / `--force` | **PASS** | Submodule HEAD == gitlink ≠ drifted; super HEAD unchanged; bare refs unchanged. |
| **PD-GIT-SUBMODULE-UPDATE-01-3** | Missing path, `-f`, `--remote`, option-like names fail honestly | **PASS** | `vendor/ghost`, `-f`, `--remote`, `--force`, `--`, `--recursive` fail without mutation. |
| Extra (RETURN) | scp / network / relative / UNC recorded URLs fail honestly | **PASS** | Std scp/network test + allowlist unit tests. |
| Extra | `GatedGitWrite` default-denies | **PASS** | gated test ok. |

## NOT RUN

| Item | Reason |
|---|---|
| UI / E2E screenshots / recording | Port/adapter only. **Not PASS.** |
| Native Windows rust-windows execution of `file_url` | This VM is Linux. Windows prefix strip is asserted in fixture logic and unit strings; **not** executed on Windows. |
| Historical RED replay | Current Green re-run only. |

## Integrity checks (verifier)

- Did **not** modify product source, tests, `.feature`, or assertions.
- Did **not** skip tests.
- Did **not** set Done / blue / merge PR #295.
- Distinct from implementer `bc-49bbf32e-e46c-5138-aa21-f406315ba15b`.
- Did not accept implementer GREEN or the prior `fda2f40` TDD_PASS as sole evidence.

## Prior run (superseded)

Independent TDD_PASS on `fda2f401aedeb0f6f7e25f8a73527d82225fd36f` (2026-12-20T15:20Z): `pd_git_submodule_update` **5 passed**. Tests have since changed; this re-run on `b91fe30` is the current verdict.

## Outcome

**TDD_PASS** for `eluslot-adapters` `pd_git_submodule_update` (6) plus local-URL allowlist units (2) on **PR #295 HEAD `b91fe30`**, covering original **01-1 / 01-2 / 01-3**, Windows-safe `file_url` construction, and reject of scp / https / ssh / `./` / `../` / `file://host` / UNC.

UI steps **NOT RUN**. High-tier re-review still required. Do **not** merge. Do **not** set Done.
