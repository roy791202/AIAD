# ALERT / Pipeline Monitor（產線監控告警）— 需求（預製期步驟 1）

> 層級標註：**[L0 範圍]**。本文件只到「要不要做、做到哪、哪些模組受影響」這一層。UI/UX、架構、Stories/Epics、BDD、TDD、工單、看板卡、發布規劃都是後續步驟，Owner 核准本文件後才逐一展開。

- 工作類型：新 **Feature**「ALERT / Pipeline Monitor」，掛在 EluSlot / AIAD「軟體工廠」治理 Epic 下。
- 來源：母 session 與 Owner 用分層對話把 L0 範圍盤過一遍，三個範圍決策已由 Owner 透過 AskUserQuestion 拍板（見 §1），當作本需求的固定前提。
- 對齊外部參考：`.agents/skills/ai-dev-factory-landscape`（軟體工廠的 ALERT／監控是目前產品最弱的一段）。
- 狀態：**草案，待 Owner 核准**。核准後才進預製期步驟 2（UI/UX）。

---

## 1. 固定前提（Owner 已拍板，本輪不重開）

這三項是 Owner 已選定的範圍決策，當作需求的固定前提，本文件不再提供選項：

- **前提 A — 監控範圍：只開發側。** 監控 dispatch／session 停滯、看板卡停滯、guard／CI 漏網。**不含**上線後部署健康（Deployment `healthChecks`／回滾）——那是另案。
- **前提 B — 停滯偵測：用現有訊號推斷，不加 session 心跳。** monitor 以「session 活著與否 + 卡片 `updatedAt` 停滯 + GitHub PR／CI 狀態」推斷停滯。**不改實作期 skill、dev-agent 零改動、不建心跳 sidecar。**
- **前提 C — 告警通道：看板燈 + Telegram escalate。** 日常停滯留看板 🔴／🟡 + `lightReason` + `notes`（`by:monitor`）；只有 escalate（🔴 且判定無可重試位置）才推 Telegram。

---

## 2. 問題（為什麼要做）

EluSlot 的開發產線（INTAKE → DISPATCH → BUILD → TEST → REVIEW → GATE → SHIP）目前沒有「產線自己盯著自己」的機制：

- 一張卡被派工後，若開發代理的 session 死掉、卡住或忘了收尾，卡片會停在 In Progress／In Review，**沒有任何人或程式會主動發現**，要等 Owner 下次打開看板才看到。
- GATE 後仍可能有漏網：PR 合併進 main 後 main 的 CI 轉紅、或 guard 的某一輪假性通過，**目前沒有回饋迴路**把這個紅狀態變成一張要有人處理的卡。
- 停滯與漏網只能靠 Owner 人工巡看板。沒人看的時段（例如半夜）等於完全沒有監控。

外部參考（factory-landscape）指出：同類軟體工廠裡，「派工後的停滯偵測 + 失敗回饋成卡」是最常見、也最常被忽略的一段，缺了它整條產線在無人值守時不可靠。

---

## 3. 目標使用者與核心情境

- **使用者**：用 EluSlot 管理本機 AI 開發產線的 Owner（單人、桌面環境、Windows）。
- **情境 1（停滯偵測）**：某張 Task 卡進了 In Progress，但負責的 session 已不活著、且卡片 `updatedAt` 超過門檻沒更新 → monitor 把卡設 🔴／🟡、寫 `lightReason` 與一則 `by:monitor` 的 `notes`，Owner 打開看板就看得到。
- **情境 2（GATE 後漏網 / gate-red）**：PR 合併進 main 後，main 的 CI 轉紅（或 guard 事後被判為漏網）→ monitor 亮燈並開（或點亮）一張 🔴 的 FIX 卡，指回擁有該分支的人。
- **情境 3（escalate）**：某個 🔴 狀態被判定為「無可重試位置」（對到流程圖右下的「失敗結束」，不是還能自動重跑的暫時性失敗）→ monitor 推一則 Telegram 告警給 Owner。
- **情境 4（降級／安靜）**：GitHub 讀不到（token 失效、離線、rate limit）時，monitor 不誤判、不亂設燈，留下可追的記事，下一個 tick 自動恢復。

---

## 4. 功能清單（範圍內，初判）

> 以下是 in-scope 的功能邊界，**不是**實作設計。檔案／模組對應只是初判，架構步（步驟 3）才定案。

| ID | 功能 | 初判受影響模組 |
|---|---|---|
| F-1 | **monitor tick**：讀 `board.json` + GitHub（PR／CI）+ 門檻設定 → 判讀分類（正常／停滯／殭屍 session／gate-red）→ 寫回燈號（🔴／🟡）、`lightReason`、`notes`。一次 tick 是一個純粹的「讀訊號 → 判讀 → 寫回」循環。 | `serve-board.ps1`（tick host）、`validate-board.ps1` + board schema |
| F-2 | **停滯／殭屍判讀**：用「session 活著與否 + 卡片 `updatedAt` 停滯 + PR／CI 狀態」三個現有訊號推斷卡片是否停滯或其 session 是否已死。不加心跳、不改 dev-agent。 | monitor tick 邏輯 |
| F-3 | **gate-red → FIX 卡**：偵測 GATE 後漏網（如 main CI 紅）→ 亮燈／開一張 🔴 FIX 卡，送回擁有該分支的人。 | board schema（FIX 卡）、monitor tick |
| F-4 | **escalate → Telegram**：只有 🔴 且判定「無可重試位置」才推 Telegram；日常停滯不推，只留看板燈與記事。 | Telegram escalate 串接 |
| F-5 | **monitor 寫回的身分與約束**：monitor 以自己的 `by` 身分寫回，**只能設 🔴／🟡，絕不設 🔵／Done**，不觸發 guard 對 dev-agent 設 Blue／Done 的禁令（具體身分見 §8 Q4）。 | board 寫回、guard 相容性 |
| F-6 | **降級**：GitHub 不可用時不誤判、不亂設燈，留下可追的 `notes`，下個 tick 自動恢復。 | monitor tick 容錯 |

---

## 5. 非功能需求（初判）

- **治理不變量（硬規則，優先於一切）**：
  - 驗證者絕不可是開發者；monitor 是「觀測＋標記」角色，不是開發角色，也不是驗證／審查角色。
  - monitor **絕不設 🔵／Done**、絕不改 `approvedBy`、絕不碰 `.feature`／測試／guard／CI 設定。只有高階模型或 Owner 可設 Blue／Done，且須 PR 合併後。
  - monitor 只追加 `notes`／`history`，不刪改別人的記事（沿用看板「只追加」規則）。
- **dev-agent 零改動**：不改實作期 skill，不要求 session 回報心跳，不建心跳 sidecar（前提 B）。
- **沿用既有看板欄位**：盡量用既有 `light`／`lightReason`／`notes`／`history`，少加新欄位；任何新欄位都要能通過 `validate-board.ps1` 與 board schema（新增欄位的必要性在架構步寫明）。
- **降級與容錯**：外部依賴（GitHub、Telegram）失效時能降級，不讓單點故障拖垮 tick；tick 可重入、狀態可從 `board.json` 恢復。
- **冪等**：同一個停滯狀態在連續多個 tick 不應重複 escalate／重複灌記事；重複偵測要收斂（去抖動／節流策略在後續步驟定）。
- **平台**：Windows，PowerShell host；判讀核心邏輯不綁平台、外部依賴（檔案、GitHub、Telegram）經介面存取（分層細節在架構步）。
- **可觀測性**：每個 tick 的判讀結果與動作要留痕（看板 `notes` + log），Owner 能回看「monitor 為什麼在這個時間把這張卡設紅」。
- **安全**：GitHub token、Telegram token 只從環境變數讀，不進 git、不寫進 `board.json`、不寫進記事內文。

---

## 6. 範圍外（明確不做）

- **guard 的「擋」職責**：完全不動。monitor 是事後觀測與回饋，不取代也不修改 guard 的攔截。
- **自動回滾／自動修復**：monitor 只標記與告警，不自動改程式、不自動 revert、不自動重跑以外的修復動作。
- **容器／網路白名單隔離**：不在本 Feature 範圍。
- **部署健康（Deployment `healthChecks`／回滾、上線後監控）**：另案（前提 A）。
- **session 心跳 / sidecar**：不建（前提 B）。
- **看板 UI 版面重新設計**：沿用現有看板；本 Feature 不改看板畫面樣式。
- **多專案、多使用者的告警路由**：單人 Owner、單專案，不做團隊路由。

---

## 7. 里程碑（草案）

1. **預製期**：需求（本文件）→ UI/UX → 架構骨架 → Stories/Epics → BDD → TDD 封包 → 工單 → Backlog 看板卡 → 發布規劃。每一步 Owner 核准才進下一步。
2. **實作**（三個里程碑，實作期才派工）：
   - **M1**：讀訊號 + 看板設燈（tick 能讀 `board.json` + GitHub，依門檻設 🔴／🟡 並寫記事）。
   - **M2**：停滯／殭屍判讀 + 門檻（三訊號推斷、門檻設定、冪等與降級）。
   - **M3**：Telegram escalate（gate-red → FIX 卡、escalate 判定、推 Telegram）。
3. 每個里程碑獨立 TDD 驗收、PR 合併後結案。

---

## 8. 待 Owner 決定的問題（本輪不自己定，供後續步驟拍板）

> 這些是進下一步前、或在對應步驟拍板時需要 Owner 決定的開放問題。本文件只列問題與選項，不預設答案。

### Q1 — tick host 的可用性：要不要與看板 UI 脫鉤？

- **問題**：若 monitor 只在 `serve-board.ps1`（看板 UI 伺服器）開著時才跑 tick，「半夜沒人開看板」的時段就完全不會告警——這正是本 Feature 最想補的無人值守缺口。
- **選項**：
  - A：改成獨立排程（Windows scheduled task / `mcp__scheduled-tasks`），讓 tick 與看板 UI 脫鉤，無人開看板時也跑。
  - B：維持只在 `serve-board.ps1` 開著時跑，接受「沒開看板＝不監控」。
  - C：兩者都支援（UI 開著時由 UI host 跑；另有獨立排程當後備）。
- **影響**：直接決定架構步裡「tick host」是誰、以及 §4 F-1 的受影響模組。**建議在進架構步之前先定這題。**

### Q2 — 停滯門檻的具體數值

- **問題**：各狀態／節點要多久沒動才算停滯？目前沒有具體值。
- **需定**：
  - In Progress 卡 `updatedAt` 多久沒更新算停滯（🟡）？多久算嚴重（🔴）？
  - In Review / In QA 停留多久算過久？
  - 其他節點（Todo、Backlog）要不要設門檻，還是只盯 In Progress／In Review？
  - escalate 的時間門檻（🔴 持續多久才推 Telegram）。
- **影響**：BDD 的邊界情境與 TDD 的預期值直接取這些數字。可在 BDD／TDD 步前定。
- **決議（已決，Owner 2026-12-20，採建議案）**：
  - **In Progress**：🟡 2h、🔴 4h。
  - **In Review / In QA**：🟡 4h、🔴 12h。
  - **只盯 In Progress 與 In Review / In QA**；Todo／Backlog 不設門檻。
  - **escalate 時間門檻**：🔴 持續 1h 才推 Telegram。

### Q3 — escalate 的「無可重試位置」判定準則

- **問題**：前提 C 說只有「🔴 且判定無可重試位置」才 escalate。需要把「無可重試位置」定義清楚（對到流程圖右下的「失敗結束」）。
- **需定**：哪些狀態算「還能自動重試／暫時性」（例如 CI 正在重跑、PR 可 rebase 重試），哪些算「走到失敗結束、要人介入」（例如同一張卡退回 ≥2 次、`RESLICE_REQUIRED`、殭屍 session 且無人接手）。
- **影響**：F-4 escalate 的判讀邏輯與 BDD 情境。
- **決議（已決，Owner 2026-12-20，採建議案）**：
  - **判「無可重試＝需人介入、要推 Telegram」**（下列任一）：同一張卡退回 ≥2 次、`RESLICE_REQUIRED`、殭屍（超過 severe 門檻無進展且無 PR／CI 活動）。
  - **判「還能自動重試＝不推」**（下列任一）：CI 正在重跑、PR 可 rebase 重試、首次退回。

### Q4 — monitor 寫回看板時的 `by` 身分與角色

- **問題**：monitor 寫回 `light`／`lightReason`／`notes`／`history` 時用什麼 `by` 身分？這個身分在 `.ai-hooks/config.json`／`AI_AGENT_ROLE` 與 guard 眼中是什麼角色？必須確保**不觸發 guard 對 dev-agent 設 Blue／Done 的禁令**，也不被當成 verifier／high-tier。
- **需定**：
  - `by` 字串（例如 `monitor`）。
  - 對應的 guard 角色與 guard 要放行哪些寫入（只准設 🔴／🟡 + 加 notes/history + 開 FIX 卡；明確禁 🔵／Done／approvedBy／改 `.feature`/測試/CI）。
  - guard 是否需要為這個新角色加一條規則（這會動到 guard，屬治理敏感變更，要走對應標籤與審核）。
- **影響**：F-5 的核心約束、以及是否需要改 guard（若需要，牽涉 `guard-change` 類標籤與 Owner 審核）。
- **決議（已決，Owner 2026-12-20）**：`by` ＝ `monitor`；沿用既有允許設 🟡／🔴＋append notes 的角色，**優先路 1（不動 guard）**。實作期由 T04（OQ-3，`PD-ALERT-GUARD-CHECK-01`）先核對 guard 現行規則是否放行 `by:monitor` 設 🟡／🔴＋append notes；若核對發現不放行，才走路 2（保護檔變更，`guard-change` 標籤＋CODEOWNERS）。

---

## 9. 已知風險（參考 `docs/LESSONS.md`）

- **PR 標籤要先加再推**：若後續步驟要新增 BDD `.feature`，需要 `spec-change` 標籤；若動到 `.github/ai-dev-guard/`／guard 規則（Q4 可能觸及），需要對應的 guard 變更標籤——都必須**推送前先加好**（LESSONS 2026-11-25）。
- **不用 `gh pr merge --auto`**：合併前先確認該 head sha 所有檢查 SUCCESS，再用 `--match-head-commit` 合併（LESSONS 2026-11-23）。
- **路徑比對陷阱**：monitor 若要比對分支／專案路徑（gate-red 指回「擁有分支的人」時），別只用字串前綴判斷；邊界清單沿用 LESSONS 2026-12-03／12-05 的規則（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫）。
- **存設定值要寫明相對於什麼**：門檻設定、排程設定若存檔，寫明相對基準並考慮「換專案」後是否仍正確（LESSONS 2026-12-03）。

---

## 10. 本步驟交付與下一步

- **交付**：本需求文件（`docs/product-plan/alert-monitor/01-requirements.md`）+ §8 待決問題清單。
- **未做（刻意留給後續步驟）**：UI/UX（步驟 2）、架構骨架（步驟 3）、Stories/Epics（步驟 4）、BDD（步驟 5）、TDD 封包（步驟 6）、工單（步驟 7）、Backlog 看板卡（步驟 8）、發布規劃（步驟 9）。
- **下一步需要 Owner**：核准本文件後才進步驟 2（UI/UX）。建議 Owner 順手先給 Q1 的方向（tick host 要不要脫鉤），因為它會影響架構步的起點；Q2–Q4 可在對應步驟再拍板。
