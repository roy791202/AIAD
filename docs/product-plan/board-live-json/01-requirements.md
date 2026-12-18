# 桌面 App 看板改讀 docs/board.json — 需求（預製期步驟 1）

- 來源決策：PD-BOARD-GAPS-LIVE-DEC-01
  - DEC-1 = A：`board_live.rs` 改讀 `docs/board.json`。
  - DEC-2：測試資料跟 DEC-1 同一張卡處理。
  - Owner 於 2026-11-28 決定。
- 影響功能：PD-BOARD-LIVE-01（桌機載入本機看板投影，唯讀）
- 狀態：**Owner 已核准（2026-11-28）**，Q1–Q4 的決定見 §7。

## 1. 問題

桌面 App 的「載入本機看板」預設讀 `docs/PROJECT-BOARD.html` 裡的 `#board-snapshot`。這個檔案已經不存在，看板資料現在在 `docs/board.json`。所以：

- 用預設路徑載入，會得到「board file not found」。
- 手動把路徑改成 `docs/board.json` 也不行。程式會把整份檔案當成舊 snapshot 格式解析，但兩者格式不同：
  - `board.json` 的 `version` 是數字 1，舊格式要字串，所以直接解析失敗。
  - 就算解析得過，`board.json` 沒有 `tasks` 欄位，結果會是空的看板。

| | 舊 snapshot | `docs/board.json` |
|---|---|---|
| 卡片清單 | `tasks[]` | `items[]`（目前 382 張：Task 349、Epic 21、Story 12） |
| 燈號 | `zone`（小寫） | `light`（`Gray`／`Blue`／`Yellow`／`Red`／`Green`） |
| 時間 | `asOf` | `updatedAt` |
| 版本 | `version`（字串） | `version`（數字） |
| 大小 | — | 約 1.8 MB |

## 2. 目標使用者與核心情境

- **使用者**：用桌面 App 管理本機專案的 Owner。
- **情境 1**：在 App 綁定專案後，按「載入本機看板」，用預設路徑就能看到 `docs/board.json` 每張卡的 ID、標題和燈號。
- **情境 2**：專案的看板放在別的路徑時，在設定裡指定路徑後一樣能載入。
- **情境 3**：檔案不存在、內容不是合法 JSON，或格式不是 board.json 時，畫面顯示清楚的錯誤，App 不會當掉。

## 3. 功能清單（範圍內）

| ID | 功能 |
|---|---|
| F-1 | 只解析 `docs/board.json` 格式，舊 HTML 和舊 snapshot 不再支援（Q1）：把 `items[]` 每張卡對應成畫面上的一列（`id`、`title`、`light` → 燈號），`updatedAt` 對應「資料時間」。 |
| F-2 | 預設路徑從 `docs/PROJECT-BOARD.html` 改成 `docs/board.json`。要改的地方：host `settings.rs`、`src-tauri/commands.rs`、`ui/app.js`、`ui/index.html`。 |
| F-3 | 使用者設定裡存的若是舊預設值 `docs/PROJECT-BOARD.html`，載入時自動改用新預設（見 Q3）。 |
| F-4 | 錯誤狀態要分得出來：檔案不存在、JSON 無效、格式不符（例如缺少 `items`）。看不懂的燈號值一律當灰燈，跟現有行為一致。 |
| F-5 | 改用 `board.json` 格式的測試資料：host 單元測試、`tests/m2_e2e_loop.rs`、`git_board_sync.rs` 測試、`tools/verify/seed_default_data.py`、`tools/harness/portable/mock_tauri_bridge.js`。 |

## 4. 非功能需求

- **唯讀**：
  - 不寫回 `board.json`，回傳的 `write_back` 永遠是 `false`。
  - 不開網路連線，不依賴 `:8788`、`:28789`。
  - 這些都是現有契約，維持不變。
- **平台**：Windows，CI 的 `rust-windows` 必須通過。程式碼本身不綁特定平台，檔案一律經 `FileSystemPort` 讀取。
- **效能**：1.8 MB、約 400 張卡，從按下載入到畫面顯示完成在 1 秒內（本機 SSD）。
- **相容性**：`git_board_sync.rs` 要能同時處理 `board.json` 格式，同步前後的 byte 比對邏輯維持不變。
- **分層**：解析邏輯放在 host crate，不依賴 Tauri。Tauri 指令層只轉送參數，UI 只負責顯示。

## 5. 範圍外

- 舊 HTML 看板工具（board_watch、`board.py`、派工工具）的移除。這是 PD-BOARD-GAPS-RETIRE-01 的範圍，兩張卡改的檔案不重疊。
- 在 App 裡編輯看板，或寫回 `board.json`。
- 顯示 `status`、`notes`、`history`、上下層關係等新欄位（見 Q4）。
- 改看板畫面的版面或樣式。現有面板沿用，不重新設計。
- 檔案變動時自動重新載入。

## 6. 里程碑

1. 預製期：需求 → UI（只確認現有畫面的狀態文字）→ 架構 → Story → BDD → TDD → 工單。每一步都要 Owner 核准。
2. 實作：依工單切片，預計 2–3 張 Task：host 解析、預設路徑與設定遷移、測試資料。
3. 獨立 TDD 驗收，PR 合併，結案。
4. PD-BOARD-GAPS-LIVE-DEC-01 在第一個預製期 PR 記錄決策並解除紅燈。

## 7. Owner 決定（2026-11-28，全部採建議）

- [x] Q1 = A：只認 `board.json` 格式，不保留舊 HTML 和舊 snapshot 的解析。
- [x] Q2 = A：顯示全部 `items`（Epic、Story、Task）。
- [x] Q3 = A：設定值等於舊預設 `docs/PROJECT-BOARD.html` 時，自動改用 `docs/board.json`。使用者自訂的其他路徑不動。
- [x] Q4 = A：不加 `status` 欄位，只顯示 ID、標題和燈號。

原始選項與理由：

- **Q1：舊格式要不要保留相容**
  - 選項：
    - A：不保留，只認 `board.json` 格式。
    - B：保留舊的 HTML `#board-snapshot` 和舊 JSON 解析當作後備。
  - **建議 A**：舊檔已經不存在，RETIRE-01 也會移除產生它的工具，保留只會多一條沒人用的路徑。
- **Q2：要顯示哪些卡**
  - 選項：
    - A：全部 `items`，包含 Epic 和 Story。
    - B：只顯示 Task。
  - **建議 A**：投影就是看板原樣，跟現在顯示 snapshot 全部 `tasks` 的行為一致。
- **Q3：已存的舊路徑設定**
  - 選項：
    - A：設定值等於舊預設 `docs/PROJECT-BOARD.html` 時，自動改用 `docs/board.json`。
    - B：不自動改，讓使用者自己改。
  - **建議 A**：舊路徑一定讀不到，自動改不會蓋掉使用者自訂的其他路徑。
- **Q4：要不要多顯示 `status`（Backlog…Done）**
  - 選項：
    - A：不加，只顯示 ID、標題、燈號，跟現在一樣。
    - B：加一欄 `status`。
  - **建議 A**：需求只是讓看板恢復正常顯示，加欄位屬於新功能。

## 8. 已知風險（參考 docs/LESSONS.md）

- 開 PR 時就要確認是否需要標籤。這張卡只改 `apps/`、`tools/`、`docs/`，不需要 `guard-change`。如果要加 BDD `.feature`，需要 `spec-change` 標籤，而且必須在推送前加好（LESSONS 2026-11-25）。
- 不用 `gh pr merge --auto`（LESSONS 2026-11-23）。
