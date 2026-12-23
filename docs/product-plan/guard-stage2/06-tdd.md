# guard 階段 2 — TDD 封包

測試已寫好，以 patch 提供；開發代理在自己的分支套用，**不可改斷言、預期值或新增 skip**。規格有誤時回報 `SPEC_CONFLICT`。

## 1. 測試與追溯

| Story | 情境 | 測試檔與名稱開頭 | Task | patch |
|---|---|---|---|---|
| S-GUARD-PROT-01 | -1～-6 | `tests/test_ai_dev_guard_protected.py`：`test_s_guard_prot_01_N_*` | PD-GUARD-PROT-LANE-01 | [06-tdd-red-prot.patch](06-tdd-red-prot.patch) |
| S-GUARD-PLAN-01 | -1～-9 | `tests/test_ai_dev_guard_planning.py`：`test_s_guard_plan_01_N_*` | PD-GUARD-PLAN-NEW-01 | [06-tdd-red-plan-new.patch](06-tdd-red-plan-new.patch) |
| S-GUARD-PLAN-02 | -1～-2 | `tests/test_ai_dev_guard_planning_edit.py`：`test_s_guard_plan_02_N_*` | PD-GUARD-PLAN-EDIT-01 | [06-tdd-red-plan-edit.patch](06-tdd-red-plan-edit.patch) |
| S-GUARD-LABEL-01 | -1～-4 | `tests/test_ai_dev_guard_labels.py`：`test_s_guard_label_01_N_*` | PD-GUARD-LABEL-LIVE-01 | [06-tdd-red-label.patch](06-tdd-red-label.patch) |
| S-GUARD-REQ-01 | -1 | `tests/test_main_ruleset_contract.py`：`test_s_guard_req_01_1_*` | PD-GUARD-REQUIRED-01 | [06-tdd-red-required.patch](06-tdd-red-required.patch) |
| S-GUARD-REQ-01 | -2 | 人工步驟（§4） | PD-GUARD-REQUIRED-01 | — |

層級皆為整合測試：建立暫時的 git repo，以 `pwsh` 真的執行 guard；標籤測試用假的 `gh`。規則檔與 workflow 是契約測試。測試沿用 `tests/test_ai_dev_guard_closeout.py` 的 fixture。

## 2. RED 證據（2026-12-23，Windows，對未修改的 guard）

| 測試檔 | 失敗 | 一開始就通過 |
|---|---|---|
| protected | 7 | 2 |
| planning | 31 | 10 |
| planning_edit | 13 | 0 |
| labels | 8 | 0 |
| ruleset | 2 | 0 |
| **合計** | **61** | **12** |

- 失敗原因都是功能未做：guard 回報沒有對應卡片、漏抓保護檔，或檔案尚未建立。
- 一開始就通過的 12 個是守護測試，防止新通道放行不該放行的 PR。
- PROT-01-4、-5 失敗時，guard 的實際結果是**通過**，證實漏洞存在。

## 3. 可達成性
試做版在暫存區執行：73 個新測試與 93 個既有 closeout 測試全部通過。試做版不隨附，也不可當作驗收證據；開發與驗證代理要各自執行。

固定訊息以測試斷言為準，通過時分別印出 `規劃 PR：…` 與 `護欄 PR：…`。

## 4. 人工步驟（S-GUARD-REQ-01-2）
Owner 更新規則後，獨立驗證代理以只讀方式確認：
1. `gh api repos/roy791202/AIAD/rules/branches/main` 的四項必要檢查與 stage2 檔一致，且只有一條 ruleset。
2. 找一個只有 `guard` 紅燈、無衝突的非草稿 PR，`mergeStateStatus` 是 `BLOCKED`。
3. 找一個四項全綠、無衝突的非草稿 PR，`mergeStateStatus` 不是 `BLOCKED`。

不以真的直推或合併來測試。
