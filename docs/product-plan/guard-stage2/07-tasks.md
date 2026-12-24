# guard 階段 2 — 工單與上線

**前置：** PR #311 改同一批檔案，先由 Owner 決定合併或關閉，再派第一張 Task。

| 順序 | Task | 內容 | 相依 | 工時 |
|---|---|---|---|---|
| 1 | PD-GUARD-PROT-LANE-01 | 變更檔案清單、護欄通道 | PR #311 已處理 | 3 h |
| 2 | PD-GUARD-PLAN-NEW-01 | 規劃通道：文件與新卡 | 1 | 4 h |
| 3 | PD-GUARD-PLAN-EDIT-01 | 規劃通道：修訂未開工的卡 | 2 | 2 h |
| 4 | PD-GUARD-LABEL-LIVE-01 | 即時標籤 | 1 | 2 h |
| 5 | PD-GUARD-REQUIRED-01 | 規則檔、Owner 套用、驗證 | 2、3、4 | 1 h |

第 3、4 張可並行。第 1、2 張的情境數超過建議的 3 個，但它們共用同一個判斷點；拆開會出現「已放行、但負向檢查未完成」的中間版本，所以不再切。

第 2 張完成而第 3 張未完成時，**必須拒絕所有既有卡的修改**，不可先放行。

## 允許修改

| Task | 檔案 |
|---|---|
| 1 | `guard.ps1`、`tests/test_ai_dev_guard_protected.py` |
| 2、3 | `guard.ps1`、三份 `validate-board.ps1`（逐位元組相同）、該 Task 的測試檔 |
| 4 | `get-pr-labels.ps1`、`.github/workflows/ai-dev-guard.yml`、`tests/test_ai_dev_guard_labels.py` |
| 5 | `docs/ci/main-ruleset.stage2.json`、`tests/test_main_ruleset_contract.py` |
| 全部 | `scripts/pd_ci_pr_gate.py`（只登記新測試）、`docs/CI-PR-GATE.md`、自己的看板卡 |
| 1～4 | `.agents/skills/ai-dev-pipeline/references/` 的 `enforcement.md`、`roles-and-gates.md`（只更新對應說明，並執行 `python tools/skills/sync_skills.py`） |

**保護：** `.feature`、既有測試的斷言、`scripts/check_added_test_disables.py`、其他 workflow、產品程式、其他卡片。

## 每張的完成定義
1. 套用自己的 patch，先存 RED 輸出，再做到全 Green。
2. 既有 `tests/test_ai_dev_guard_closeout.py`、`tests/test_validate_board_copies.py` 全部通過。
3. 新測試已登記到 PR gate。
4. **獨立 TDD 驗證＋獨立高階審查**（涉及安全與護欄）。驗證者不可是開發者。
5. 第 1～4 張：Owner 親自審查、加 `guard-change` 標籤並合併；代理不加標籤、不合併。

## 上線與回滾
1. 合併第 1～4 張後，挑選規劃、護欄、一般 Task、結案各一個 PR 試跑，四類都有通過的例子才繼續。
2. 合併第 5 張。
3. Owner 更新**現有**規則（ID 30334134）：

   ```powershell
   gh api -X PUT repos/roy791202/AIAD/rulesets/30334134 --input docs/ci/main-ruleset.stage2.json
   ```

4. 執行 [06-tdd.md](06-tdd.md) §4。

**回滾：** 用同一指令改送 `docs/ci/main-ruleset.stage1.json`，`guard` 就不再是必要檢查。程式問題再以 revert PR 還原。
