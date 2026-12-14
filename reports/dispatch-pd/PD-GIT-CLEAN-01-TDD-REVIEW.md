# PD-GIT-CLEAN-01 TDD 驗收報告

- PR: https://github.com/roy791202/AIAD/pull/217 (branch feature/PD-GIT-CLEAN-01-clean @ 0bf68a6)
- 開發者: bc-c19efecf-b0b4-532f-a7a7-1b4db21cfcbf
- 驗證者: 獨立 TDD 驗證代理（cursor/tdd-git-clean-1757 session）— 開發者 ≠ 驗證者
- 結論: **TDD_PASS**

## 1. 測試 vs 封包
| 封包項目 | 測試 | 結果 |
|---|---|---|
| deny 留下 untracked | pd_git_clean_01_1_std_denied_clean_leaves_untracked_file（PermissionDenied、檔案在、porcelain 不變） | PASS |
| granted 僅 `git clean -d -f -- <path>`，單一相對 pathspec；tracked/index/HEAD/ignored 不變 | pd_git_clean_01_2_...（other.txt、ignored、dirty tracked 保留；ls-files --cached 與 HEAD 不變）；實作 `--literal-pathspecs clean -d -f -- rel`，無 -x/-X/-ff/--exclude | PASS |
| 誠實失敗：空、option-like、`..`、`.git` 成分、ignored-only、repo 外 | pd_git_clean_01_3_...（17 種路徑皆 Err，且無任何變動） | PASS |
| Fake 契約 | pd_git_clean_01_fake_clean_worktree_denies_then_records_single_path | PASS |

斷言未被削弱：本 PR 只新增測試，未修改既有斷言，無 skip/ignore/should_panic；實作無寫死回傳值。
變更範圍僅 adapters/ports 6 個檔（另有 std_git_write.rs 一處 rustfmt 純排版）。
備註：BDD 檔 docs/bdd/PD-GIT-CLEAN-01.feature 在協調者 PR #215，不在本 PR 分支，未能直接讀取，依任務封包比對（三個 Scenario 對應 -1/-2/-3）。

## 2. 重跑輸出
- `cargo test -p sgenaxis-adapters pd_git_clean` → 4 passed; 0 failed
- `cargo test -p sgenaxis-adapters`（預設環境）→ 202 passed; 2 failed。失敗為 proc_adapter_real_child_both_final_streams_before_explicit_eof 與 proc_adapter_real_inherited_pipe_exit_visible_before_eof，原因「HARNESS: rustc helper compiler unavailable」（測試找 $HOME/.cargo/bin/rustc，此 VM 不存在）。origin/main 同樣失敗，與本 PR 無關（環境問題）。
- `RUSTC=$(which rustc) cargo test -p sgenaxis-adapters` → 204 passed; 0 failed

## 3. 其他
- UI 實測：NOT RUN（本卡無 UI，僅 adapter/port）
- RED 證據：NOT RUN（PR 內無 RED 證據檔，未能核對）
- 高階審查：未執行；未合併、未設 Done、未改產品程式。
