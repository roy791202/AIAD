# 桌面 App 看板改讀 docs/board.json：工作層級（預製期步驟 4）

- 依據：[01-requirements.md](01-requirements.md)、[02-ui-ux.md](02-ui-ux.md)、[03-architecture.md](03-architecture.md)，Owner 已在 2026-11-28 至 2026-11-29 核准。
- 狀態：**Owner 已核准（2026-11-29）**

## 1. 上層歸屬

看板只有 Epic → Story → Task 三層，沒有 Feature。`docs/board.json` 目前沒有 Feature 卡，所以這次不另建 Feature，Story 直接掛在 Epic 底下。

| 層級 | 卡片 | 理由 |
|---|---|---|
| Epic（既有） | **PRODUCT-WIRE-20261024**「SGenAxis 功能接通：開專案／根路徑／看板／Git／Agent（去示意）」 | 本案是讓桌機的看板功能真的接上資料，屬於這個 Epic 的範圍。其他 Epic 都不符合：PRODUCT-HARDEN 處理 CI 和文件，PRODUCT-M2-DEEPEN 處理 E2E 加深。 |
| 既有功能卡 | PD-BOARD-LIVE-01（In Progress／Green，沒有 parentId） | 不改這張卡的狀態，只在兩個 Story 的 notes 註明本案是修這張卡的資料來源 |
| 決策卡 | PD-BOARD-GAPS-LIVE-DEC-01 | 記錄 DEC-1 = A、DEC-2 = 同卡，紅燈解除，notes 指向本案的 Story |

## 2. Stories

### S-BOARD-LIVE-JSON-01：從 docs/board.json 載入看板

- **使用者故事**：身為使用桌面 App 的 Owner，我想要 App 從 `docs/board.json` 載入看板，看到每張卡的 ID、標題和燈號；載入失敗時看得出原因。這樣我不用另外開檔案，就能在 App 裡掌握專案進度。
- **Story Point**：3
- **涵蓋需求**：F-1、F-4、F-5，以及非功能需求：唯讀、平台、效能、同步相容
- **對應狀態**：02 §3 的 S2～S6
- **模組與層級**：
  - 格式解析和錯誤：`sgenaxis-host`（`board_live.rs`、`error.rs`、`lib.rs`）
  - 提示文字：API 層 `commands.rs` 的成功與錯誤 message
  - 測試資料：`git_board_sync.rs` 測試、`m2_e2e_loop.rs`
- **畫面**：既有的 `#panel-board`，包含燈號分區和 `#board-error`
- **驗收重點**：
  - 用一份合法的 board.json，畫面顯示全部 `items` 的 ID、標題和燈號（Q2 = A）。
  - 檔案不存在、JSON 無效、格式不符時，各自顯示 S4、S5、S6 的訊息。
  - 舊的 snapshot 格式被判為格式不符，不會變成空看板。
  - `write_back` 永遠是 `false`。
  - 用 repo 真實的 `docs/board.json`（約 380 張卡）測試：可以載入，而且在 1 秒內完成。
- **範圍外**：路徑預設值和舊設定的切換，這部分在 S-02。

### S-BOARD-LIVE-JSON-02：預設路徑改成 docs/board.json，舊設定自動切換

- **使用者故事**：身為之前用過舊版看板的 Owner，我想要 App 預設就讀 `docs/board.json`，而且之前存的舊路徑會自動換成新路徑。這樣我升級後不用自己改設定，看板就能正常顯示。
- **Story Point**：2
- **涵蓋需求**：F-2、F-3，加上 F-5 中跟路徑有關的部分（`seed_default_data.py`、`mock_tauri_bridge.js`）
- **對應狀態**：02 §4 的路徑取用順序
- **模組與層級**：
  - 應用層：`settings.rs` 的 `effective_board_path` 和 `DEFAULT_BOARD_PATH_HINT`
  - API 層：`commands.rs` 的路徑決定流程
  - 渲染層：`app.js`、`index.html` 的預設值
  - 工具：`tools/verify`、`tools/harness`
- **畫面**：既有的 `#panel-board`，不新增設定項
- **驗收重點**：
  - 沒有設定路徑時，讀取 `docs/board.json`。
  - 設定值是 `docs/PROJECT-BOARD.html`，或是 `<project_root>` 加上 `docs/PROJECT-BOARD.html` 的完整路徑時，都改讀 `docs/board.json`。比對不分 `\` 和 `/`，也不分大小寫。
  - 使用者自訂的其他路徑維持原樣。
  - UI 和兩個測試工具裡都不再出現 `PROJECT-BOARD.html` 這個預設值。
- **相依**：S-01。路徑切過去之後，要能讀 board.json 才看得到東西。

### S-BOARD-LIVE-JSON-03：專案底下的自訂路徑，不論資料夾怎麼寫都原樣讀取（2026-12-05 補，PD-BOARD-LIVE-JSON-PREPROD-06）

- **使用者故事**：身為在專案裡放了自訂看板檔的 Owner，我想要 App 讀我設定的那個檔案，即使設定裡的路徑跟專案根目錄的寫法不同（大小寫、`\\?\` 前綴、`.`、兩個分隔符）。這樣 App 不會靜默顯示另一個看板，還告訴我載入成功。
- **Story Point**：1
- **為什麼是新的 Story，不是在 S-02 加情境**：
  - S-02 已經在 #160 驗收、#162 結案（Done／藍燈）。看板規則要求 Done 的 Story 情境全部 Green，`validate-board.ps1` 也會擋：在 S-02 加一個 Red 的 02-18，就得把已驗收的 Story 退回，推翻 Owner 的驗收。
  - 這個缺陷是 #156 審查 N-1 發現的新行為缺口，不是 S-02 的驗收出錯：02-4、02-14 的每一列到現在都成立。所以開新的 Story，02 的 `.feature` 不改。
  - S-03 只規定規則 3 怎麼判斷「這個專案的預設」和「在專案底下」，不改 S-02 任何情境的結果。
- **涵蓋需求**：F-3（舊設定切換）的路徑比對部分；非功能需求：平台（路徑比對）
- **對應狀態**：02 §4 的路徑取用順序，跟 S-02 相同
- **模組與層級**：應用層 `settings.rs` 的 `effective_board_path` 規則 3（03 §4「規則 3 的路徑比對鍵」）。API 層只加整合測試。
- **畫面**：沒有。路徑欄位 `#board-path-input` 是 hidden，這些寫法只有手動編輯 `host-settings.json` 才會出現。
- **驗收重點**：
  - 專案底下的自訂完整路徑，根目錄或路徑用了不同的寫法時原樣讀取：非 ASCII 大小寫、`\\?\`、`\\?\UNC\`、`\\.\`、`.` 片段、兩個分隔符、`..` 片段，以及根目錄是 `/`。
  - App 存的預設（這個專案的或別的專案的）照舊換成 `docs/board.json`，02-14 不退步。
  - 不碰檔案系統。
- **相依**：S-02（規則 3 是 FIX-02 加的，已合併）。
- **Task**：PD-BOARD-LIVE-JSON-FIX-04（07 §4 ⑩）。

## 3. 對照表

| 需求 | S-01 | S-02 | S-03（2026-12-05 補） |
|---|---|---|---|
| F-1 解析 board.json | ✓ | | |
| F-2 預設路徑 | | ✓ | |
| F-3 舊設定切換 | | ✓ | ✓ 規則 3 的路徑比對 |
| F-4 錯誤分類 | ✓ | | |
| F-5 測試資料 | `git_board_sync`、`m2_e2e_loop` | `seed_default_data`、`mock_tauri_bridge` | |
| 非功能：唯讀、效能、同步相容 | ✓ | | |
| 非功能：平台（路徑比對） | | ✓ | ✓ |

## 4. 預估 Task（步驟 7 再細切並估工時）

| Story | 預估 Task |
|---|---|
| S-01 | ① host 解析與錯誤分類，加上 `commands.rs` 的提示文字。② 測試資料改成 board.json 格式：`git_board_sync.rs`、`m2_e2e_loop.rs`。 |
| S-02 | ③ Q3 規則與預設路徑：`settings.rs`、`commands.rs`、`app.js`、`index.html`。④ 測試工具：`seed_default_data.py`、`mock_tauri_bridge.js`、fixture。 |

架構文件 §8 原本估三張 Task。現在依 Story 邊界把測試資料拆成兩張，分屬兩個 Story，每張都可以獨立合併。到步驟 7 套用切片上限後，如果 ①、② 合併起來仍在 5 個檔案以內，就合成一張。
