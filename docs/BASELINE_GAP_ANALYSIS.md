# 現況 vs AIAD Software Factory Baseline v1.0 — 落差分析與演進 Roadmap

| 項目 | 內容 |
|---|---|
| 狀態 | draft（供 Owner 審閱） |
| 日期 | 2026-12-21 |
| 範圍 | 現行 in-repo pipeline（`.agents/skills/ai-dev-*` + `.github/ai-dev-guard/` + `docs/board.json`）對照 baseline `docs/AIAD_SoftwareFactory_Document_Baseline_v1.0/AIAD-SoftwareFactory/` |
| 治理定位 | Owner 已確認：baseline 為高於現行 pipeline 的治理規格（產品要實現、開發要依循）。本文件為第一次落差盤點，非實作核准。 |

> 依憲章權威順序 **Constitution > Policy > Specification > Executable Definition > Task Definition**，baseline 在衝突處高於現行 skills 與 guard。惟 baseline 自身為 draft/未執行（VALIDATION.md：無 runtime/hook/CI/E2E 實跑，hooks 全 `unbound`），採用它本身即是「工廠規格變更」，依憲章需獨立評估 + 人工核准 + 版本化。

---

## 1. baseline 的本質

一份**平台無關、純靜態、尚未執行**的「控制平面 / FSM / 契約」規格。它定義工廠的formal目標骨架：

- **六大 Plane**：Control / Capability / Production / Assurance / Delivery / Knowledge。
- **12 階段 gated FSM**（G0–G11）+ 7 個 terminal 態。
- **6 角色權限矩陣**（PO/PM/TL/DEV/SV/RM，預設拒絕）。
- **一組 JSON-Schema 契約**（task / event / handoff / approval / artifact / validation_report / release_manifest / improvement_proposal）。
- **三權威資料來源**：Git（程式 + 已版本化規格）、State Store（當前任務狀態）、Evidence Store（不可覆寫的測試/稽核結果）。

baseline **不描述**看板、燈號、GitHub label、CHANGELOG/發版流程 —— 那些是現行 pipeline 自有的機制，與 baseline 不衝突，屬「在 baseline 的 gate/契約模型上層或替換」的關係，而非一對一欄位改名。

---

## 2. 現行已符合、甚至超過 baseline 的部分（要保留）

| 面向 | 現況 | 與 baseline 關係 |
|---|---|---|
| **驗證獨立性** | 硬規則「驗證角色≠開發角色」，獨立 TDD 代理 + 獨立高階審查代理 | **比 baseline 更嚴**（baseline 的 DEV 一人握 `test_write`+`production_write`，僅靠 SV 獨立；現行多一道代理牆） |
| 一 Task 一 PR、隔離分支 | `feature/<task-id>-<slug>`，squash merge | 符合 baseline「每任務隔離分支/worktree」 |
| 不自設 Done/藍燈 | 只有高階模型或 Owner 可設，且需 PR 合併後 | 符合「DEV 不得自我批准高風險交付」 |
| spec/guard 改動治理 | `spec-change` / `guard-change` / `board-closeout` label + CODEOWNERS | baseline 無等價機制；現行更具體 |
| 結構化 gate（非自述） | guard 檢查 board 狀態（status/tdd/scenario Green）而非代理文字聲稱 | 與 baseline「gate 依結構化證據」精神一致 |
| 三份 `validate-board.ps1` byte-identical | 跨 pre-commit / CI / AI-hook 一致 | 符合「規則單一權威、可重現」 |
| 禁止為過關降門檻 | 不得改 `.feature`、削弱斷言、skip 測試 | 符合 improvement 迴路「禁止為成功率降低 gate」 |

**結論**：現行在「驗證獨立性 + 治理 label」上是資產，演進時**不得被 baseline 的較鬆權限矩陣稀釋**。

---

## 3. 落差清單（baseline 更嚴 / 現行缺）

嚴重度：🔴 核心治理缺口｜🟡 應補強｜🟢 加值/範圍相依

| # | 面向 | baseline 要求 | 現況 | 嚴重度 |
|---|---|---|---|---|
| D1 | **階段 / FSM** | 12 階段 gated FSM，G0–G11 每轉換需機器可驗證據；19 態含 `BUDGET_EXCEEDED`/`NO_PROGRESS`/`POLICY_VIOLATION`/`ESCALATED` terminal | 粗 3 階段 + `Backlog→…→Done` 看板；只有 `tdd: None/Red/Green` 與 scenarioIds 全 Green 檢查 | 🔴 |
| D2 | **契約（Schema）** | task 帶 `allowed_paths`/`spec_digest`/`baseline_commit`/`revision`；另有 approval / validation_report / event / artifact / handoff / release_manifest / improvement_proposal | 僅 `board.schema.json`；範圍靠 prompt 文字 + 分支名 + guard label | 🔴 |
| D3 | **證據庫** | append-only Event Store + 不可覆寫 Evidence Store；每個 gate 結果 = `validation_report` 引 ≥1 evidence id + reviewer + source_revision + spec_digest；缺證據=fail | 截圖/錄影/報告在 `reports/`（**gitignore，不進 PR、不進版控**）+ board `notes`/`history` | 🔴 |
| D4 | **核准綁定** | G5 + approval.schema：人工核准綁 `spec_digest(64-hex)`+`baseline_commit`+approver+decision；改規格要重核；`push_release` 需明確人工核准 | board 欄位 `approvedBy`（非空、不得為 dev），僅 closeout/Story 驗收 PR 檢查；無 digest、無 commit 綁定 | 🟡 |
| D5 | **任務範圍** | task.schema 強制 `allowed_paths` + `scope_match` + `red_evidence` 才允許 `production_write` | 無 per-task allowed_paths 契約；guard 無「寫到範圍外」檢查（除 closeout/Story 的「只能動 docs/board.json」） | 🟡 |
| D6 | **Loop 預算** | `max_iterations 5`/`max_identical_failures 2`/`max_wall_seconds 1800`/`max_tool_calls 100` → terminal；`reset_requires_human` | 只有軟規則「退回≥2 次高階親自診斷」；無時鐘/工具呼叫/迭代硬上限，無 terminal 態 | 🟡 |
| D7 | **狀態並發** | revision-keyed 原子更新 + event 冪等（拒絕舊 revision / 重複事件）；單寫者 | board 是 JSON 檔，靠「只改自己的卡」慣例；無 revision 欄、無 event 冪等 | 🟡 |
| D8 | **Checkpoint / Release** | Checkpoint = commit+state+digest+validation+risks；release_manifest 綁 validations + 單一 approval | 無 checkpoint/release_manifest 產物 | 🟢 |
| D9 | **改善迴路** | improvement_proposal 契約：RCA→候選→隔離評估→人工核准→版本化放量→量測→degraded 則 rollback | `docs/LESSONS.md` 失敗經驗記錄（最接近類比），無正式契約/隔離評估/rollback | 🟢 |
| D10 | **視覺 / Multimodal** | visual-classification skill + visual_taxonomy + MULTIMODAL_SPEC（未校準信心、拓樸/UV 須用 raw-data API 非截圖） | 僅 `ai-dev-genmedia-landscape`（外部研究）；無分類器/taxonomy | 🟢（範圍相依） |

---

## 4. 要 Owner 裁決的核心張力：角色 / 權限模型

- **baseline**：`permission_policy` 讓 **DEV 同時握 `test_write`（RED 階段）+ `production_write`（GREEN/REFACTOR 階段）**；驗證由獨立 **SV**（`test_execute`+`evidence_write`+`review`）負責。
- **現行憲章級硬規則**：**驗證角色絕對不可以是開發程式角色**，開發/實測/審查三代理各自獨立啟動、不共用對話。

兩者在「驗證獨立」上**不衝突**（baseline 的 SV 仍獨立）；差別僅在「誰寫 RED 測試」。

**建議裁決**：**保留現行更嚴的獨立性**，把 baseline 的 DEV 權限視為**下限而非上限**；角色映射：
現行高階模型 → PO（核准）+ TL（架構）+ PM（排程）；現行開發代理 → DEV；現行獨立 TDD/審查代理 → SV；發版角色 → RM。**SV 不得與 DEV 同一代理**（保留現行，覆寫 baseline 的較鬆矩陣）。

> **✅ Owner 裁決（2026-12-21）：採上述建議。** 保留「驗證≠開發」更嚴獨立性，baseline DEV 權限為下限；角色映射如上。此裁決覆寫 baseline `permission_policy` 的較鬆部分，並維持為憲章級硬規則。

---

## 5. 演進 Roadmap（增量、不破壞現行可運作 pipeline）

> **✅ Owner 裁決（2026-12-21）：核准整條 A→E 為演進計畫**，依序推進。惟依憲章，**每一階段實作前仍需各自走一次「工廠規格變更」核准（獨立評估 + Owner 核准 + 版本化）**；「核准整條 roadmap」是方向定案，不等於立即動工全部階段。
>
> 原則：先低風險、純加值、硬化既有；重活（FSM）後做。

### Phase A — 契約與證據硬化（低風險，高價值；對應 D2/D3/D4/D5）
1. 引入 JSON-Schema 契約：先 `task`（加 `allowed_paths`/`spec_digest`/`baseline_commit`/`revision`）、`approval`、`validation_report`，與現行 board.json **並存**（board 當投影）。
2. 證據進版控：把 `reports/` 的驗收證據改為雜湊綁定、版本化的 Evidence 產物（或移出 gitignore + 加 manifest），guard 檢查 `validation_report` 引 evidence id。
3. 核准綁 `spec_digest`+`baseline_commit`，改規格即失效需重核（擴充現行 `approvedBy`）。

### Phase B — 預算與終止態（中風險；對應 D6/D7）
4. 在 orchestration 層加強制 loop 預算計數 + `NO_PROGRESS`/`BUDGET_EXCEEDED`/`POLICY_VIOLATION` terminal。
5. board 卡加 `revision` 欄，寫入做樂觀並發檢查（單寫者 + event 冪等）。

### Phase C — Gated FSM（重活；對應 D1）
6. 把看板狀態映射到 12 階段 FSM，逐轉換掛 G0–G11 gate 證據（RED 證據 G6、refactor 行為不變 G8、regression vs baseline G9、獨立 review G10、checkpoint G11）。guard 由「In Review + tdd Green + scenario Green」升級為逐 gate 驗據。

### Phase D — 交付與改善迴路（對應 D8/D9）
7. merge/commit 產出 checkpoint + release_manifest 產物。
8. LESSONS.md 正式化為 improvement_proposal 迴路（RCA→隔離評估→核准→放量→rollback）。

### Phase E — 視覺 / Multimodal（範圍相依；對應 D10）
9. 僅當視覺工作進入產品範圍才採用 visual_taxonomy + MULTIMODAL_SPEC。

---

## 6. 待 Owner 決定事項

1. ~~**角色裁決**~~ → **✅ 已決（2026-12-21）**：保留現行更嚴獨立性，baseline DEV 權限為下限（見 §4）。
2. ~~**採用節奏**~~ → **✅ 已決（2026-12-21）**：核准整條 A→E 為計畫，依序推進；每階段實作前仍需各自核准（見 §5）。
3. **baseline 正式化**（未決，延後）：baseline 目前為 draft。實作 Phase A 前須先走一次「工廠規格變更」核准流程，把它（或其採用範圍）升為 `approved` 版本並版本化（憲章要求）。此項待 ALERT 收尾、接近 Phase A 時再處理。
4. ~~**與進行中 ALERT 實作的關係**~~ → **✅ 已決（2026-12-21）**：ALERT/Monitor 的 T02–T14 **沿用現行 pipeline 完成後再動 Phase A**；baseline 演進此前停泊，不改現行 guard。

---

*本文件僅為落差盤點與建議，未變更任何現行規則或 guard。任何實作需另行核准。*
