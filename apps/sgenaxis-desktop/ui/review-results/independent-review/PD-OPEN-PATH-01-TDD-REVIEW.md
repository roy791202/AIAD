# PD-OPEN-PATH-01 independent TDD review

**Verdict:** `TDD_PASS`

Date: 2026-12-28 (UTC). Platform: Linux (cloud agent). Section A 实测 only.

PR https://github.com/roy791202/AIAD/pull/424 is **already merged** (`10e2f60d`, 2026-12-26). This run did **not** merge, did **not** set Done / Blue, and did **not** change product code or test assertions.

## Identity (must differ)

| Role | Identity |
|---|---|
| Developer (must not verify) | `dev-agent` / Claude Opus 5.6 (`Co-Authored-By` on `498e4b9e`, `431432ef`); commits and PR by `roy791202` |
| Independent verifier (this run) | Cursor Grok 4.6, cloud agent `bc-1b1bdbbb-b522-50a1-9f77-9dcab2aa2f4e` |

Identities are **not** the same. This verifier did not write the card.

PR: https://github.com/roy791202/AIAD/pull/424
PR head: `d8a34cde` (`fix/pd-open-path-01`)
Observed branch: `cursor/tdd-open-path-be67` at `9c9467fd` (main after #424 plus later merges)

## Packet vs tests

Card notes (no `scenarioIds`; no `.feature` for this Task): design package and design preview open via the OS-registered application; before open, the file must exist, sit inside the current project, and match the expected type; when open fails, the UI shows the reason.

| Packet item | Tests | Packet match |
|---|---|---|
| Open through OS API, not `cmd /C start` | `product_open_calls::product_code_opens_files_through_the_port`; `FileOpenPort` + `StdFileOpen` | Yes. `commands.rs` has no `Command::new("cmd")`. Host lock is dropped before `open_design_file`. |
| Special-character paths open the given file | `project_folders_with_special_characters_open_their_own_file`; Windows `system_open_opens_only_the_given_file`; Linux harness (this run) | Yes. FakeOpen asserts the canonical path. Windows marker-file test is `#![cfg(windows)]` → **NOT RUN** here. |
| Missing / not a file / wrong type / outside project / wrong root | `a_missing_file_or_a_folder_is_refused`, `another_file_type_or_folder_is_refused`, `a_file_of_another_folder_is_refused`, `a_project_folder_that_is_not_the_current_project_is_refused` | Yes. Expected Chinese reasons (`找不到檔案`, `不是檔案`, `不是預期的設計檔案`, `不在目前專案內`, `不是目前開啟的專案`, `尚未開啟專案`, `完整路徑`). |
| System error reaches the user | `the_reason_of_the_system_reaches_the_user`; `a_built_preview_tells_whether_it_opened` | Yes. |
| UI shows the reason as an error | `designer-preview-open.test.cjs` | Yes. `opened === false` → status error, warn badge, toast `預覽已建立，但無法開啟`. |

RED evidence (commit, not trusted GREEN log): `498e4b9e` (2026-12-26 14:41Z) adds failing tests and stubs (`StdFileOpen` / `open_design_file` / `preview_outcome` return `not connected yet`; `commands.rs` still used `cmd /C start`). GREEN `431432ef` (15:12Z) is later. RED vs GREEN test assertions were not weakened; the long-path fixture grew from 16 to 20 segments. No `#[ignore]`, skip, or `.feature` / hook / CI edits on the PR. `windows-sys` only gained features (same version).

Later main added a third UI test (`a preview that could not be written…`) — extra, not weaker.

## Commands re-run by verifier

Working directories: `apps/sgenaxis-desktop` and isolated `/tmp` crates that `[lib] path` the real `project_file_open.rs`. Full transcripts under `reports/dispatch-pd/`.

| Command | Result |
|---|---|
| `node --test ui/designer-preview-open.test.cjs` | **PASS** — 3 passed, 0 failed, 0 skipped |
| `cargo test -p eluslot-adapters --test product_open_calls --locked` | **PASS** — 2 passed, 0 failed, 0 ignored |
| `cargo test -p eluslot-adapters --test std_file_open --locked` | **NOT RUN** (compiled; `running 0 tests` because `#![cfg(windows)]`) |
| `cargo test -p eluslot-adapters --lib std_file_open --locked` | **NOT RUN** — 0 tests, 274 filtered (Windows `shell_form` tests) |
| Isolated `cargo test --lib` of `src-tauri/src/project_file_open.rs` (exact sources, `eluslot-ports` + uuid) | **PASS** — 7 passed, 0 failed, 0 ignored |
| Linux `StdFileOpen.open_file` harness (12 special-char folders + 4 refusals) | **PASS** — all 12 `OPEN_OK`; missing / folder / relative / empty refused with `not found` / `not a file` / `absolute` |
| `cargo test --lib --locked project_file_open` in `src-tauri` | **NOT RUN** — Cargo 1.83 cannot parse `edition2024`; with stable, `--offline` lacked `rfd`; no GTK3/WebKit, so a full Tauri host build was not attempted |

Unrelated: `cargo test -p eluslot-adapters --lib` (no filter) had 2 failures in `std_process::process_lifecycle_tests` (`proc_adapter_real_child_both_final_streams_before_explicit_eof`, `proc_adapter_real_inherited_pipe_exit_visible_before_eof`). Out of this card’s packet; not used for the verdict.

PR #424 CI on `d8a34cde` (not this re-run): `guard`, `lint + test subset`, `tests`, `rust-windows` all success. `rust-windows` is the environment that would have executed the `cfg(windows)` tests.

## Scenario mapping

| Behaviour | Observed |
|---|---|
| Special-character project folders resolve to their own design file | PASS (FakeOpen, 10 names including 20-segment UTF-16 length > 260) |
| Missing file / directory refused, nothing opened | PASS |
| Wrong type / folder refused | PASS |
| File outside current project (including `..`) refused | PASS |
| Requested root ≠ bound project / no project / relative root refused | PASS |
| Opener error text shown to the user | PASS |
| Preview DTO: built vs built-but-unopened | PASS |
| Product code does not open via shell `cmd`/`powershell`/`sh` | PASS (source scan) |
| Linux OS open of HTML under `&`, `%`, `^`, `!`, `,`, `()`, spaces, CJK | PASS (adapter spawn + Chrome showing `R&D ^%!,(混合) 1`) |
| Windows `ShellExecuteExW` marker-file uniqueness (12 names) | **NOT RUN** (not Windows) |
| Live Tauri Designer “Build 預覽” / open design package | **NOT RUN** |

## UI / interface

**Live Tauri app: NOT RUN.** Reason: no `webkit2gtk` / GTK3 on this VM; `src-tauri` did not compile. There is no on-screen Design package button (developer note; only preview “Build 預覽”). Not recorded as PASS.

**Linux OS-open (adapter, not the Tauri shell):** `StdFileOpen` spawned `xdg-open` for 12 HTML files under special-character folders. Chrome first-run dialogs covered the first batch (screenshot `linux-xdg-open-special-chars.png`). After dismissing those dialogs, Chrome showed:

- title `open-path`, body `ok`
- address `File /tmp/eluslot-linux-open-12568/R%26D%20%5E%25!,(混合)%201/index.html`

Evidence: `reports/dispatch-pd/PD-OPEN-PATH-01-evidence/`.

**Node UI contract:** PASS (error styling when `opened === false`).

## High-tier review

**Not this run.** Required by roles-and-gates: new `FileOpenPort`, path containment, and extra `windows-sys` Shell/COM features. TDD_PASS does not replace that review.

## Limits

- Windows-only adapter tests and live Tauri Designer were **NOT RUN**.
- Linux Chrome singleton reused one window for the 12 `xdg-open` calls; uniqueness of each open is proven in code by spawn success + FakeOpen canonical path, not by 12 Chrome tabs.
- macOS, network volumes, and disks without short names remain untested (same as the developer’s note).
- Design-package open has no UI control; only the shared `open_design_file` checks were re-run.
- Board was **not** moved. Owner / high-tier still owns merge-closeout (PR already merged).

## Evidence paths

- `reports/dispatch-pd/PD-OPEN-PATH-01-TDD-REVIEW.md` (required path; gitignored `reports/`)
- `reports/dispatch-pd/PD-OPEN-PATH-01-evidence/`
- `reports/dispatch-pd/host-project-file-open.log`
- `reports/dispatch-pd/product_open_calls.log`
- `reports/dispatch-pd/ui-test.log`
- `reports/dispatch-pd/linux-std-file-open.log`
- `apps/sgenaxis-desktop/ui/review-results/independent-review/PD-OPEN-PATH-01-TDD-REVIEW.md` (tracked copy)
