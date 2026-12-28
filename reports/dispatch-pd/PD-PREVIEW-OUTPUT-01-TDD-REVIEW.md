# PD-PREVIEW-OUTPUT-01 independent TDD review

**Verdict: TDD_PASS**

Date: 2026-12-28T08:14:51+00:00  
Implementation PR: https://github.com/roy791202/AIAD/pull/428 (merged 2026-12-26; head `3826ab73`, merge `08921479`)  
Reviewed working tree: `cursor/tdd-preview-output-e965` at `9c9467fd` (contains #428; `project_output.rs` last changed by that merge)

| Role | Identity |
|---|---|
| Implementer (not this agent) | `dev-agent` / Claude Opus 5.6 (`Co-Authored-By` on #428); GitHub author `roy791202` |
| Independent TDD verifier | Cursor Grok 4.6, cloud run `bc-6bf6eb98-7fb0-5f58-b90b-41ea412ea139` (`cursor/tdd-preview-output-e965`) |

Implementer and verifier are **different agents / different conversations**. The implementer's `READY_FOR_TDD` / “已測過” claim was **not trusted**. Product code, assertions, fixtures, expected values, and skip/ignore flags were **not modified**. Card stays **In Review**. Not Done / not blue. This agent did not merge.

High-tier review is **required** (path handling / output containment). This report is TDD verification only and does not replace that review.

## Packet vs tests

No `docs/bdd/PD-PREVIEW-OUTPUT-01.feature` (board note: no scenarioIds). Packet taken from the Task note, PR #428, and the RED commit tests (`63b7cb10`):

| Behaviour | Layer | Test | This run |
|---|---|---|---|
| Preview / design / scene write into the current project (special-character folder names; missing folder then overwrite) | unit | `output_goes_into_the_current_project` | **PASS** |
| Other folder / no project / missing project refused; nothing written | unit | `output_for_another_folder_is_refused` | **PASS** |
| Link on the output path that leaves the project is refused | unit | `output_through_a_linked_folder_stays_in_the_project` | **PASS** |
| Link whose target stays inside the project is written | unit | `output_through_a_link_inside_the_project_is_written` | **PASS** |
| Output file that is a folder or a file-link is refused | unit | `output_file_that_is_a_link_or_a_folder_is_refused` | **PASS** |
| Place confirmed again immediately before the file write | unit | `the_place_is_confirmed_again_right_before_the_file_is_written` | **PASS** |
| Write failure shown as an error on the Designer status line | ui | `a preview that could not be written shows the reason as an error` | **PASS** |

RED vs GREEN: the six Rust tests in `project_output.rs` are the same assertions as `63b7cb10`. GREEN (`125377f7`) added `ProjectOutput` confirmation and wired `write_preview` / `write_design` / `write_scene`. No skip / `#[ignore]` / `.only`. No `.feature` change. Guard / CI / hooks not in the PR.

The UI write-failure test was added in GREEN, not RED. Assertions were not weakened; it is extra coverage, not a skip.

## Commands (this agent)

Cwd `apps/sgenaxis-desktop/src-tauri` unless noted. Environment: Linux x86_64, rustc 1.101.0, cargo 1.101.0, node v22.24.0.

```
# GREEN (current tree)
cargo test --lib project_output --locked -- --nocapture
cargo test --lib --locked
node --test ui/designer-preview-open.test.cjs   # cwd apps/sgenaxis-desktop

# RED replay (worktree at 63b7cb10)
cargo test --lib project_output --locked -- --nocapture
```

## Counts (this agent, this run)

| Suite | Filter | Result |
|---|---|---|
| `eluslot-desktop` lib | `project_output` (GREEN) | **6 passed; 0 failed; 0 ignored; 0 measured; 301 filtered out** |
| `designer-preview-open.test.cjs` | all | **3 passed; 0 failed; 0 skipped** (includes write-failure UI) |
| RED `project_output` at `63b7cb10` | same 6 tests | **2 passed; 4 failed** — valid RED (feature not implemented) |
| `eluslot-desktop` `--lib` full, Linux | none | 258 passed; **49 failed**; 0 ignored — **not this card** (see Limits) |
| Native Tauri Designer (Build / Save / screenshots / recording) | UI packet | **NOT RUN** — no headed Tauri app in this environment |
| macOS / Windows desktop / network volumes | OS matrix | **NOT RUN** — this run is Linux only. PR #428 `rust-windows` check was success |

GREEN `project_output` result line:

```
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 301 filtered out; finished in 0.07s
```

RED result line (independent replay, not the implementer's log):

```
test result: FAILED. 2 passed; 4 failed; 0 ignored; 0 measured; 301 filtered out; finished in 0.01s
```

RED failures (expected: stubs write without confirming place):

- `output_for_another_folder_is_refused` — `unwrap_err()` on `Ok` (wrote into the other folder)
- `output_through_a_linked_folder_stays_in_the_project` — wrote through a link
- `the_place_is_confirmed_again_right_before_the_file_is_written` — wrote after the folder was replaced
- `output_file_that_is_a_link_or_a_folder_is_refused` — `Is a directory`

RED passes (pre-existing happy path, as the implementer described):

- `output_goes_into_the_current_project`
- `output_through_a_link_inside_the_project_is_written`

UI TAP:

```
# tests 3
# pass 3
# fail 0
# skipped 0
```

## Scenarios vs independent run

| ID | Expected | Holds? | Evidence |
|---|---|---|---|
| preview/design/scene into current project | files under project; special names `R&D`, `100%`, `中文 專案`, … | **HOLD** | `output_goes_into_the_current_project` ok |
| refuse other / missing / unbound project | error contains 不是目前開啟的專案 / 尚未開啟專案 / 無法讀取專案資料夾; no writes | **HOLD** | `output_for_another_folder_is_refused` ok |
| refuse output that leaves the project via a link | error 不在目前專案內 or 是連結 | **HOLD** | `output_through_a_linked_folder_stays_in_the_project` ok |
| confirm again before write | after `create_dir_all` replaces the folder with an outside link, write refused | **HOLD** | `the_place_is_confirmed_again_right_before_the_file_is_written` ok |
| UI shows write-failure reason | status `isError`, text includes `無法寫入檔案：輸出位置不在目前專案內。`, toast `Build 失敗` | **HOLD** | node test ok (vm slice of `cmdUidesignBuild`) |

`uidesign_build_preview`, `uidesign_save_design`, and `scene_save` all call the shared confirm (`write_preview` / `write_design` / `write_scene`). Catch paths in `app.js` already surface `String(err)` as an error for Build and Save.

## Limits

- Native Tauri click-path, screenshots, and recording: **NOT RUN**. Browser shell without IPC would only show `uidesign_build_preview NOT RUN（需 Tauri）`.
- Full `cargo test --lib --locked` on Linux: 49 failures in `git_index_commit` and `guard_authority_tests` (`project root must be a nonempty absolute path without NUL` and similar). Not in #428's file list; `project_output` tests were all `ok` in that same run. PR #428 CI: `tests`, `lint + test subset`, `guard`, `rust-windows` all **success**.
- UI write-failure test was not in the RED commit.
- Confirmation and write remain two OS operations (stated in the module comment and the Task).
- macOS, Windows headed app, and network-volume projects: **NOT RUN** here.
- No coverage / performance budget was in the packet: **NOT RUN**.
- High-tier review: **not done** (required for path handling).

Evidence: `reports/dispatch-pd/PD-PREVIEW-OUTPUT-01-evidence/`.

## Board

Task `PD-PREVIEW-OUTPUT-01` stays **In Review**, light **Green**, `tdd` **Green** because this verifier personally saw the six packet tests Green after a valid RED replay, plus the UI write-failure test Green. Not Done. Not blue. Do not merge from this report; #428 is already merged pending closeout after high-tier if Owner requires it.
