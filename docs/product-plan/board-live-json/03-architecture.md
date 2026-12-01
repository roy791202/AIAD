# 桌面 App 看板改讀 docs/board.json：架構（預製期步驟 3）

- 依據：
  - [01-requirements.md](01-requirements.md)，Owner 於 2026-11-28 核准。
  - [02-ui-ux.md](02-ui-ux.md)，Owner 於 2026-11-28 核准。
- 狀態：**Owner 已核准（2026-11-29）**

## 1. 架構選型

**沿用專案既有的六角形加洋蔥架構，不換架構、不加 CQRS。**

理由：
- 桌面 App 已經切成 `sgenaxis-ports`（Port）、`sgenaxis-core`（領域）、`sgenaxis-host`（應用與格式解析）、`src-tauri`（API／IPC）和 `ui`（渲染）。
- 這次只是換讀取格式，不需要動層級結構。

考慮過但沒採用的做法：

| 替代方案 | 不採用的理由 |
|---|---|
| 在 UI（`app.js`）直接讀 `board.json` | 渲染層會碰到檔案和格式，違反分層，也繞過唯讀契約和 `FileSystemPort` |
| 新增一個 `BoardSourcePort`，讓 HTML 和 JSON 各有一個 adapter | Q1 = A，只支援一種格式，不需要能抽換的實作，多一層抽象是過度設計 |
| 讀取和查詢分成兩條路徑（CQRS） | 只有唯讀的單一路徑，沒有讀寫比例或複雜查詢的需求 |

**未來的升級條件**：如果之後要同時支援兩種以上的看板來源（例如遠端 API），才把格式解析抽成 Port，讓各來源各自實作 adapter。

## 2. 分層與這次改動的位置

| 層 | 元件 | 這次的改動 | 對應需求 |
|---|---|---|---|
| 渲染 | `ui/app.js`、`ui/index.html` | 預設路徑字串改成 `docs/board.json`（`app.js` 4 處、`index.html` 1 處）。顯示邏輯不變，仍然讀 `result.board.tasks`。 | F-2 |
| API／IPC | `src-tauri/src/commands.rs` 的 `load_local_board`、`resolve_board_path_under_root` | ① 預設路徑改成 `docs/board.json`。② 決定要用的路徑之前，先呼叫 host 的 `effective_board_path`（見 §4）。③ 回傳的訊息直接用 host 錯誤的文字，不再加 `board:` 前綴。④ 成功和空看板的 message 改成 02 §3 S2、S3 的文字。 | F-2、F-3、F-4 |
| 應用 | `sgenaxis-host/src/settings.rs` | 新增純函式 `effective_board_path`（Q3 規則，沒有 I/O）。`DEFAULT_BOARD_PATH_HINT` 改成 `docs/board.json`。 | F-2、F-3 |
| 格式解析 | `sgenaxis-host/src/board_live.rs` | 解析 board.json 格式，取代 HTML `#board-snapshot` 和舊 snapshot 的解析。公開 API 名稱與型別不變，見 §3。 | F-1、F-4 |
| 錯誤 | `sgenaxis-host/src/error.rs` | 新增 `HostError::BoardLoad(BoardLoadError)`，帶錯誤種類、路徑和細節，Display 輸出 02 §3 的中文訊息。既有的 `HostError::Board(String)` 保留給其他用途。 | F-4 |
| 同步 | `sgenaxis-host/src/git_board_sync.rs` | 程式不改。`map_board` 已經有 `other =>` 的萬用分支，新的錯誤會變成 `SyncFailKind::Board(訊息)`。只把測試資料改成 board.json 格式。 | 非功能：相容 |
| 領域 | `sgenaxis-core`（`Zone`、`TaskRecord`） | 不改 | — |
| Port | `sgenaxis-ports`（`FileSystemPort`） | 不改。檔案一律經由這個 Port 讀取。 | 非功能：平台 |

依賴方向（由外往內，內層不引用外層）：

```
ui (app.js) ──IPC──▶ src-tauri commands ──▶ sgenaxis-host ──▶ sgenaxis-core
                                              │
                                              └──▶ sgenaxis-ports (FileSystemPort) ◀── adapters (StdFileSystem / 測試用 fake)
```

必要的耦合只有一處：`commands.rs` 呼叫 host 的 `load_board_file` 和 `effective_board_path`。這是 API 層呼叫應用層的既有方向。

## 3. 格式解析契約（`board_live.rs`）

**公開 API 維持不變**：`load_board_file`、`parse_board_snapshot`、`BoardSnapshot { as_of, version, tasks }`、`SnapshotTask { id, title, zone }`。

這樣 `commands.rs`、`git_board_sync.rs`、`lib.rs` 的呼叫端都不用改，`load_board_file` 回傳的錯誤型別也不變，仍然是 `HostError`。

`extract_snapshot_json` 是舊 HTML 專用的函式，移除，同時從 `lib.rs` 的 re-export 拿掉（Q1 = A）。

對應規則：

| board.json | → BoardSnapshot | 規則 |
|---|---|---|
| 最上層 `updatedAt` | `as_of` | 可省略。沒有就是 `None` |
| 最上層 `version` | `version` | 數字或字串都轉成字串。沒有就是 `None` |
| 最上層 `items`（必填，必須是陣列） | `tasks` | 沒有這個欄位，或不是陣列，屬於 S6 格式不符 |
| `items[i].id` | `id` | 沒有、不是字串或是空白的卡略過，沿用現有行為 |
| `items[i].title` | `title` | 沒有或空字串時顯示 `(untitled)`，沿用現有行為 |
| `items[i].light` | `zone` | 轉成小寫，不在 gray／blue／yellow／red／green 之內的一律當 gray（沿用 `normalize_zone`） |
| `items[i]` 不是物件 | — | 略過，跟缺少 `id` 的處理一樣 |
| 其他欄位（`status`、`notes`、`project`、`migration`…） | — | 忽略（Q4 = A） |

錯誤分類（`BoardLoadError.kind`）：

| kind | 判斷 | 02 對應 |
|---|---|---|
| `NotFound` | `fs.exists(path)` 是 false | S4 |
| `InvalidJson { line, column }` | `serde_json` 錯誤分類是 Syntax 或 Eof，行號欄號直接取自 serde_json | S5 |
| `WrongFormat` | 是合法 JSON，但最上層不是物件，或 `items` 缺少、不是陣列 | S6 |
| `PathNotSet` | 路徑是空白 | 沿用現有訊息「board path not set…」 |

`fs.read_to_string` 本身失敗，例如權限不足，仍然走既有的 `HostError::Port`，不另外歸類。

**舊 snapshot 的處理**：例如 `{ "tasks": [...] }`，因為沒有 `items`，會被歸成 `WrongFormat`。不會回傳空看板，避免看起來像是載入成功。

## 4. Q3 路徑規則：`effective_board_path(saved, project_root) -> String`

這是純函式，放在 `settings.rs`，沒有任何 I/O。`load_local_board` 不論路徑是來自 `args.path` 還是設定裡存的值，都先經過它：

1. `saved` 去掉頭尾空白後是空的 → 回傳 `docs/board.json`。
2. `saved` 是舊預設，回傳 `docs/board.json`。比對前先把 `\` 換成 `/`，再做不分大小寫的比較（Windows 路徑不分大小寫）。符合以下任一種就算舊預設：
   - 等於 `docs/PROJECT-BOARD.html`。
   - 等於 `<project_root>/docs/PROJECT-BOARD.html`。載入成功時，現有程式會把完整路徑存回設定（`commands.rs:545-548`），所以要認得這種寫法。
3. 其他值都原樣回傳，不改動使用者自訂的路徑。

沒有另外寫一次設定。下次載入成功時，`persist_path` 會把新的完整路徑存回去，舊值就自然被換掉，不需要額外的遷移步驟。

## 5. 跨層資料流

**情境 1：預設路徑載入成功（S2）**

1. **ui**：送出 `load_local_board { path, project_root, persist_path }`。實際有三個呼叫端：
   - App 啟動：`wireBootLoadProjections({ reason: "boot" })`。使用者實際上走的是這一條。
   - 綁定專案：`onProjectBound` 呼叫 `wireBootLoadProjections({ reason: "bind" })`。
   - 手動載入：`cmdLoadLocalBoard`。按鈕 `#btn-load-local-board` 是 hidden，實機上點不到。
   - 2026-12-01 更正（PREPROD-02 高階審查 N-1）：原本只寫了 `cmdLoadLocalBoard`。切卡時照這句只涵蓋手動載入，結果 5 張卡都漏掉開機路徑，見 07 §2 的 ⑥。
2. **src-tauri**：
   1. `effective_board_path(path, root)` 得到 `docs/board.json`。
   2. `resolve_board_path_under_root` 組出完整路徑。
3. **host**：`load_board_file(fs, 完整路徑)` 經由 `FileSystemPort` 讀檔，用 serde_json 解析，依 §3 對應成 `BoardSnapshot`。
4. **src-tauri**：轉成 `TaskRecord` 和 `Zone`，`replace_projection_tasks`，回傳 `status=ok`，`message` 為 `已載入 <N> 張卡（資料時間 <updatedAt>）`。
5. **ui**：`renderBoard(result.board)`。

**情境 3：格式不符（S6）**

1. **host**：解析得到 `BoardLoadError { kind: WrongFormat, path }`。
2. **src-tauri**：`status=error`，`message = e.to_string()`，也就是 S6 的中文訊息，並清空投影。
3. **ui**：`showBoardError(message)`。

**情境 4：看板讀成功，但路徑存不回設定（02-13，2026-12-01 補）**

1. **src-tauri**：`persist_path = true`，`load_board_file` 成功，接著 `set_host_settings` 失敗。例如 `host-settings.json` 被防毒或同步軟體鎖住、唯讀，或磁碟滿了。
2. **src-tauri**：照常回傳看板和 `status=ok` 或 `empty`。`message` 是原本 S2 或 S3 的文字，後面接上 `；看板路徑沒有存回設定：<寫入錯誤的文字>`。
3. **ui**：照一般的 `ok`、`empty` 處理。`message` 已經帶著警告，所以 `#board-live-status` 和狀態列會一起顯示出來（⑥ BOOT-01）。

決定與理由：
- 不回傳 `Err`。看板檔案本身沒問題，存路徑只是附帶動作，不該讓整次載入失敗。原本 `?` 會把讀到的看板一起丟掉。BOOT-01 讓每次開機都會存路徑，所以每次開機都會看到空板，而且訊息也不會說是設定檔寫不進去。
- 警告接在 `message` 後面，不另外加 `warning` 欄位：
  - 不用改 `dto.rs`，也不用改 UI，維持 ③ 只改 1 個檔案。
  - UI 本來就把 `message` 原文顯示在狀態列（02 §3 補充），使用者自然看得到。
  - 捨棄的方案：新增 `warning` 欄位。要多改 `dto.rs` 和 `app.js` 兩層，而且只為了一種罕見狀況。等以後有第二種警告，再一起改成欄位。
- 寫入失敗時，記憶體裡的設定可能已經換成新路徑，因為 `update_and_save` 會先換值再存檔。這不影響本次載入；下次 App 啟動時，會從磁碟上的舊值重新走 §4 的切換。

**舊設定遷移（Q3）**

1. 設定裡存的是 `D:\proj\docs\PROJECT-BOARD.html`。
2. `effective_board_path` 把 `\` 換成 `/` 後，跟 `<root>/docs/PROJECT-BOARD.html` 比對相符，回傳 `docs/board.json`。
3. 接著走情境 1。

## 6. 測試資料與目錄

測試資料改成 board.json 格式，只放測試需要的最少欄位：`version`、`updatedAt`、`items[{id,title,light}]`。

| 位置 | 改動 |
|---|---|
| `board_live.rs` 單元測試 | `MINI_HTML` 換成 `MINI_BOARD_JSON`，再加入 §3 每一條規則和每一種錯誤的測試 |
| `git_board_sync.rs` 測試 | `BOARD_PATH` 改成 `/fixture/docs/board.json`，內容改成 board.json 格式 |
| `tests/m2_e2e_loop.rs` | 常數 `BOARD_PATH` 和用真實檔案測試的路徑都改成 `docs/board.json` |
| `tools/verify/seed_default_data.py` | fixture 檔改成 `fixtures/sgenaxis-verify-default/board.json` |
| `tools/harness/portable/mock_tauri_bridge.js` | `board_path` 改成 `docs/board.json` |
| `commands.rs` 測試 | 預設路徑相關的斷言改成 `docs/board.json`，再補 `effective_board_path` 的呼叫端測試 |

**用真實檔案的測試**：`m2_e2e_std_board_load_or_not_run` 原本讀 `docs/PROJECT-BOARD.html`，檔案不存在時只會印「NOT RUN」，所以這個問題一直沒有被測試抓到。路徑改成 `docs/board.json` 之後，它會改讀 repo 裡真實的看板（約 380 張卡）。

## 7. 非功能需求的處理

| 需求 | 做法 |
|---|---|
| 唯讀 | 只呼叫 `FileSystemPort` 的 `exists` 和 `read_to_string`。`write_back` 永遠是 `false`，沿用現有斷言。 |
| 不連網 | 沒有新增依賴；`settings.rs` 既有的 http／`:8788` 拒絕規則保留 |
| 平台 | 路徑比對時先把 `\` 換成 `/`，不分大小寫。CI 的 `rust-windows` 要通過。 |
| 效能 | serde_json 一次解析整份 1.8 MB。TDD 加一個約 400 張卡的測試，限制 1 秒內完成（同步 I/O，本機）。 |
| 可觀測性 | 錯誤訊息帶完整路徑和錯誤種類；不新增 log 管道 |
| 可用性（2026-12-01 補） | 路徑存不回設定時，看板照常顯示，`message` 帶上原因（§5 情境 4、02-13） |
| 安全 | 路徑仍然只能在 `project_root` 底下或是絕對路徑，沿用既有的 `resolve_board_path_under_root`。不執行檔案裡的任何內容，JSON 只當資料處理。 |

## 8. 留給後續步驟

- 工單切片（步驟 7）預估切成三張：
  - ① host 解析與錯誤：`board_live.rs`、`error.rs`、`lib.rs` 和它們的測試。
  - ② 預設路徑與 Q3 規則：`settings.rs`、`commands.rs`、`app.js`、`index.html`。
  - ③ 測試資料：`git_board_sync.rs` 測試、`m2_e2e_loop.rs`、`seed_default_data.py`、`mock_tauri_bridge.js`。

  ② 和 ③ 依賴 ①。①、②、③ 都要符合「修改檔案約 5 個以內」的上限，步驟 7 再確認。
- 空殼：這次不新增模組或 crate，現有專案已經能在 Windows 編譯、啟動，所以這一步不另外建空殼。
