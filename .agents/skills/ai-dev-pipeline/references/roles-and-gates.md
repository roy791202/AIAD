# 角色與關卡

## 角色
| 角色 | 模型 | 可做 | 不可做 |
|---|---|---|---|
| 高階模型（架構師／PM） | 高階 | 預製期全部產出；派工；處理 `SPEC_CONFLICT`／`REPLAN_REQUIRED`／`RESLICE_REQUIRED`；改 `.feature`（需記理由）；合併 PR；設 Done／藍燈 | 實作自己規劃的卡又自己驗收 |
| 開發代理 | 中低階 | 依 TDD 封包寫測試程式碼與產品程式；開 draft PR；標 `READY_FOR_TDD`；卡最多移到 In Review | 改 `.feature`、削弱斷言、skip；設 Done／藍燈／Released／`approvedBy`；驗收自己的卡 |
| 獨立 TDD 代理（驗證者） | 中低階 | 核對測試與 TDD 封包一致；親跑測試；依步驟實際操作介面並截圖錄影；寫驗收報告；回報 `TDD_PASS`／`TDD_FAIL` | 改產品程式；改測試斷言（測試基礎設施壞掉除外，需註明）；採信開發代理「已測過」的說法 |
| 獨立高階審查代理 | 高階 | 架構、分層、安全、品質審查；退回 | 改產品程式 |
| 使用者／Owner | — | 核准預製期產出；最終拍板；可代行高階模型的所有權限 | — |

- 開發、驗證、審查是**各自獨立啟動**的代理，不共用對話或工作階段。
- 代理的角色由啟動它的人設定（`.ai-hooks/config.json` 的 `role` 或環境變數 `AI_AGENT_ROLE`），AI 不可自己改。

## 什麼時候必須另起高階審查
預設只需獨立 TDD 代理；符合下列任一項時，高階審查為必要：
- 卡片動到 Port 介面、跨層、架構或新相依套件。
- 涉及安全（認證授權、外部輸入、機密、指令執行、路徑處理）。
- 同一張卡已被退回兩次以上。
- 發版（RC 或正式版）或 Hotfix。
其他情況可選用；不另起時，驗證報告要寫明「未經高階審查，理由：…」。

## PR 的生命週期
1. 開發代理在標 `READY_FOR_TDD` 時開 **draft PR**（分支 `feature/<task-id>-<slug>`，一個 Task 一個 PR），填 `prUrl`。
2. 驗證代理（必要時加審查代理）只讀 PR 與證據，不改程式；FAIL 就附證據退回。
3. 通過後由高階模型／Owner 把 PR 轉成 ready、合併（Squash and Merge）。

## Done（藍燈）條件 —— 三項同時成立
1. **有產出**：可指認的原始碼／報告／產物路徑；只改備註不算。
2. **獨立 `TDD_PASS`**：驗證者 ≠ 開發者，親跑通過；必要時審查也通過。
3. **PR 已合併**（沒有 PR 的純文件／決策卡免此項，需註明）。
只有高階模型或使用者能設 Done／藍燈；排程、腳本、輪詢一律不得批次改 Done。

## 結案 PR（設 Done）
- **只改 `docs/board.json`**；改到其他檔案，CI guard 直接失敗（不會退回一般 PR 的檢查）。
- 由 **Owner 加 `board-closeout` 標籤**，而且要在**推送前**加好：guard 讀的是觸發事件當下的標籤，推送後才加可能被取消的那一輪蓋掉（見 `docs/LESSONS.md` 2026-11-25 一則）。
- 一個結案 PR 可以結多張卡。guard 只檢查有變更的卡：必須是 Task 或 Story；base 為 In Review 且 `tdd` Green；結案後為 Done 並填 `completedAt`。
- 只可改 `status`、`light`、`updatedAt`、`completedAt`、`ci`、`approvedBy`、`lightReason`；`notes`、`history` 只能追加。不可新增或刪除卡片。
- 看板最上層只可改 `updatedAt`；`version`、`project`、`migration` 等其他最上層欄位不可新增、刪除或修改。
- `approvedBy` 有變更時，必須是非空字串，而且不可以是開發代理。

## Story 驗收 PR（Story 移到 In Review）
- Story 的子卡全部結案後，由**獨立 Story 驗收代理**（≠ 任何子卡的開發者）跑完 Story 的全部情境，再開 PR 把 Story 移到 In Review、綠燈、`tdd` Green。
- **PR 標題要包含完整 Story ID**（可列多個；ID 前後可接空白、`[ ] ( ) , / :`，大小寫要相符，Task ID 也一樣）。guard 只在**沒有任何 Task 對應**（分支或標題）時才改對應 Story；有 Task 對應就照一般 PR 檢查。
- 條件一律看 **base 看板**（`Test-StoryAcceptance`）：Story 在 base 尚未 In Review／Done；base 時 `bdd` 非空且全部 Green；base 時所有**子孫卡**（`parentId` 遞迴）都是 Done，且至少一張。子卡要先用結案 PR 設 Done，不能在同一個 PR 裡結案。子孫卡包含巢狀 Story（要先結案成 Done）。**Deployment 卡例外**：它的狀態是 Planned…Released、不會是 Done，所以不要求 Done、也不算進「至少一張」；但 Deployment 底下的卡仍要 Done。卡片 ID 一律大小寫相符；整個看板不可有只差大小寫的 ID。
- head 只可把標題列出的 Story 移到 In Review、`tdd` Green；這些 Story 只可改 `status`、`light`、`tdd`、`updatedAt`、`ci`、`lightReason`，`notes`、`history` 只能追加（`bdd` 不可改）。其他卡片不可新增、刪除或修改；看板最上層只可改 `updatedAt`。
- **只改 `docs/board.json`**；沒有 `BASE_SHA` 或讀不到 base 看板就失敗。驗收證據放 `reports/`（被 gitignore，不進 PR）或驗收紀錄。不需要標籤。
- Story 設 Done 仍走上面的結案 PR（base 要先是 In Review）。

## 一般模式只改 `docs/board.json` 的 PR（對應到 Task）
- 沒有 `board-closeout` 標籤、不是 `release`/`hotfix`、對應到一張 Task（分支或標題）、而且**變更檔案剛好只有 `docs/board.json`** 的 PR，除了現行檢查（對應的 Task 在 head 為 In Review、`tdd` Green、涵蓋情境 Green）外，還會加做 base 看板比對（`Test-BoardTaskUpdate`）。改到看板以外的檔案，或沒有任何變更檔案的 PR，改用下一節的比對。
- 比對一律看 **base 看板**：對應的 Task 必須在 base 已存在；**只可改這一張 Task**，`status` 不可變成 Done（結案走 `board-closeout`），`notes`／`history` 只能追加，其餘只可改 `status`、`light`、`tdd`、`ci`、`updatedAt`、`startedAt`、`lightReason`、`prUrl`、`scenarioIds`。其他卡片不可新增、刪除或修改；看板最上層只可改 `updatedAt`。
- **沒有 `BASE_SHA` 或讀不到 base 看板就失敗**（fail closed）。這擋掉「標題掛任一張 In Review＋Green 的 Task ID，就能在只改看板的 PR 裡把別張卡移到 Done、改 `tdd`／`bdd`、改標題或刪卡／加卡」的漏洞（PD-GUARD-BOARD-ONLY-01）。

## 其他對應到 Task 的 PR 可以改看板的哪些部分
程式與文件 PR 都適用（`Test-BoardTaskScope`，PD-GUARD-BOARD-SCOPE-01；Owner 2027-01-01 定案）。只比內容，不看排版與欄位先後；沒列出的一律不可修改。

| 對象 | 可以改 |
|---|---|
| 自己的卡 | `status`、`light`、`tdd`、`ci`、`updatedAt`、`startedAt`、`lightReason`、`prUrl`；`notes`、`history` 只能接在最後面。base 已是 Done 就不可再改 |
| 自己的卡（新增） | 一張，`parentId` 是 base 已有的卡；不可有 `approvedBy`、`completedAt`、`bdd`；`scenarioIds` 列出 base 已屬於別張 Task 的情境時需要 `spec-change` 標籤 |
| 自己 `scenarioIds` 列出的情境 | `status` 由 None 改成 Red；`tests` 只能增加 |
| 父 Story、含自己情境的 Story | `updatedAt`；`notes` 只能接在最後面 |
| 看板最上層 | `updatedAt` |

- **`spec-change` 標籤**（規格 PR）另外可以：新增未開工的卡（後續工單也是）與 None 情境、修改情境內容、在其他卡追加 `notes`、改未完成卡的 `title`／`estimate`、改未開工卡的 `scenarioIds`／`parentId`。
- **`story-evidence` 標籤**（獨立驗收後，由 Owner 加）另外可以：把任何 Story 的情境轉成 Green、增加 `tests`、追加這些 Story 的 `notes`。
- **一個 PR 只對應一張 Task**：標題加分支合起來寫了兩張已有的 Task 就失敗，不論前後的標點、大小寫、順序、分支前綴。只提到別張 Task 時寫在 PR 內文，不寫在標題。
- **`release/`、`hotfix/` 分支**只可新增或修改 Deployment 卡，以及最上層 `updatedAt`。
- **比對基準**是 PR 合併時的目標分支，main 前進不影響結果；讀不到就失敗。
- 標籤由 **Owner** 加，推送前先加好（同結案 PR）。
- **每一種 PR 都先檢查整個看板的格式**，不看標籤也不看模式；有任何一處不符就結束，其他檢查不執行。允許的寫法列在 `board-scope.ps1` 開頭的表，沒列出的都不符：
  - 檔案是沒有 BOM 的 UTF-8，最外層是物件。
  - 每個欄位只能是表上的名稱（含大小寫）與型別，不可重複；新增欄位要先改這張表。
  - `status`、`light`、`tdd`、`ci` 等固定選項是一個字串，和其中一個選項完全相同。
  - 卡片 ID、情境 ID 在整個看板不可重複（不分大小寫）；已有的 ID 不可只改大小寫。
  - 卡片 ID 不可用程式保留的名稱（`Keys`、`Values`、`Count` 等字典屬性，不分大小寫）。
  - 數字最多 15 位，不用指數。
  - `parentId`、`scenarioIds`、`includes` 要和看板上已有的 ID 完全相同，清單內不可重複。
- 結案、Story 驗收、只改看板的 PR：不可修改的內容逐字比對。標籤名稱也要完全相同。

## 驗收紀錄必填
開發代理身分、驗證代理身分（審查代理身分）、BDD ID、執行的指令與結果、截圖錄影路徑、`TDD_PASS`／`TDD_FAIL`、NOT RUN 清單與原因。
