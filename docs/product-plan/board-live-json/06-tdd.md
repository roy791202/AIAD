# 桌面 App 看板改讀 docs/board.json：TDD 封包（預製期步驟 6）

- 依據：
  - [03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)
  - [S-BOARD-LIVE-JSON-01.feature](../../bdd/S-BOARD-LIVE-JSON-01.feature)、[S-BOARD-LIVE-JSON-02.feature](../../bdd/S-BOARD-LIVE-JSON-02.feature)，Owner 於 2026-11-29 核准
- 狀態：**Owner 已核准（2026-11-29）**

## 1. 共用約定

**預寫測試**
- 所有測試都已經寫好，放在 [06-tdd-red.patch](06-tdd-red.patch)。開發代理套用 patch 中屬於自己工單的測試，不另外重寫。
- 斷言和預期值以 patch 和本文件為準。開發代理不可以改斷言或預期值，也不可以加 skip、ignore。覺得情境有錯就回報 `SPEC_CONFLICT`。

**命名與層級**
- 測試名稱一律以情境 ID 開頭，例如 `s_board_live_json_01_5_*` 對應 `@S-BOARD-LIVE-JSON-01-5`。
- 層級：
  - 單元：`sgenaxis-host` 裡的純函式和解析。用 `FakeFileSystem`，不碰 OS。
  - 整合：`src-tauri` 的 IPC 主體。用 `CompositionRoot::boot_fake()`。
  - E2E：讀 repo 真實的 `docs/board.json`（`StdFileSystem`），以及 Python 靜態檢查和 UI 實測。

**測試接縫**
- `load_local_board` 是 Tauri command，參數有 `State`，沒辦法直接測。
- 所以把主體抽成 `pub(crate) fn load_local_board_core(dispatch_host: &Mutex<DispatchHost>, root: &mut CompositionRoot, args: LoadLocalBoardArgs) -> Result<LoadLocalBoardResult, String>`。
- command 只負責上鎖再呼叫它。上鎖順序不變：先鎖 host root，dispatch 只短暫上鎖。
- 這個抽取是純重構，不改行為。它屬於 Task ③（PD-BOARD-LIVE-JSON-IPC-01）的骨架，RED 時已經先做過一次（見 §8）。

**路徑寫法**
- 測試用的專案根目錄是 `/work/repo`。
- 比對路徑前一律把 `\` 換成 `/`，因為 Windows 上 `PathBuf::push` 會插入 `\`。
- `FakeFileSystem` 本身也會把 `\` 換成 `/` 當作 key。

**錯誤訊息的斷言**
- 測試只斷言 `to_string()` 的完整文字，不斷言錯誤型別的內部欄位。
- 這樣 `BoardLoadError` 的欄位怎麼設計留給開發代理決定，但文字必須完全符合 02 §3。

## 2. S-BOARD-LIVE-JSON-01：`board_live.rs` 單元測試

位置：`crates/sgenaxis-host/src/board_live.rs`，新模組 `board_json_tests`。
fixture 路徑是 `/repo/docs/board.json`，以 `FakeFileSystem::seed` 放入內容。

| 情境 | 測試 | 輸入 | 斷言與預期值 |
|---|---|---|---|
| 01-1 | `s_board_live_json_01_1_valid_board_loads_every_item` | 3 張卡 E-1／S-1／T-1，light 分別是 Green／Yellow／Red，另含 `level`、`status`、`notes` 等其他欄位 | `tasks` 依序是 `(E-1, Epic one, green)`、`(S-1, Story one, yellow)`、`(T-1, Task one, red)`；`as_of` 是 `2026-11-29T10:00:00+08:00` |
| 01-2 | `s_board_live_json_01_2_light_maps_to_zone_unknown_is_gray` | 9 種 light：Gray、Blue、Yellow、Red、Green、green、Purple、空字串、沒有欄位 | 依序得到 gray、blue、yellow、red、green、green、gray、gray、gray |
| 01-3 | `s_board_live_json_01_3_unusable_ids_skipped_missing_title_untitled` | 5 個項目：正常、缺 title、id 空白、缺 id、不是物件 | 載入成功；`tasks` 只有 `(T-1, Kept)`、`(T-2, (untitled))` |
| 01-4 | `s_board_live_json_01_4_empty_items_loads_with_no_cards` | `{"version": 1, "items": []}` | 載入成功；`tasks` 是空的 |
| 01-5 | `s_board_live_json_01_5_missing_file_reports_not_found` | 不放檔案 | 錯誤文字 = `找不到看板檔案：/repo/docs/board.json` |
| 01-6 | `s_board_live_json_01_6_malformed_json_reports_line_and_column` | `{\n  "items": [\n    {"id": "T-1",\n  ]\n}` | 錯誤文字開頭 = `看板檔案不是有效的 JSON（第 4 行第 3 欄）`，結尾 = 路徑 |
| 01-7 | `s_board_live_json_01_7_valid_json_wrong_format_is_format_mismatch` | 5 種：沒有 items、items 不是陣列、最上層是陣列、舊 snapshot、舊 HTML | 每一種的錯誤文字都 = `看板檔案格式不符（需要 docs/board.json 格式，缺少 items）：/repo/docs/board.json` |
| 01-8 | `s_board_live_json_01_8_version_number_string_or_null` | version 為 `1`、`"1"`、`null` | 都載入成功；`version` 依序是 `Some("1")`、`Some("1")`、`None` |
| 01-9 | `s_board_live_json_01_9_load_never_writes_board_file` | 合法看板 | 載入前後 `write_count`、`mkdir_count` 不變，檔案 byte 完全相同 |
| 01-10 | `s_board_live_json_01_10_title_kept_as_data` | title = `<img src=x onerror=alert(1)> & "quotes"` | `tasks[0].title` 與輸入完全相同，沒有轉義也沒有被截斷 |

舊 HTML 的測試要一起處理：
- `extract_and_parse_html_snapshot`、`parse_raw_json_without_html`、`missing_marker_errors`、`load_via_fake_fs`、`missing_file_errors`、`unknown_zone_becomes_gray` 都是針對舊格式，跟著 `extract_snapshot_json` 一起移除。
- 這些行為已經由 01-1 到 01-7 取代。PR 描述要列出移除清單和對應的新測試，讓驗收代理核對這不算削弱斷言。
- `empty_path_errors`（路徑空白）保留，訊息沿用現有的「board path not set」。

## 3. S-BOARD-LIVE-JSON-02：`settings.rs` 單元測試

位置：`crates/sgenaxis-host/src/settings.rs`，新模組 `board_path_tests`。
新的純函式 `effective_board_path(saved: &str, project_root: &str) -> String`，從 `lib.rs` re-export。

| 情境 | 測試 | 輸入 | 斷言與預期值 |
|---|---|---|---|
| 02-1 | `s_board_live_json_02_1_empty_saved_path_uses_board_json` | `""`、`"   "` | 回傳 `docs/board.json` |
| 02-2 | `s_board_live_json_02_2_old_default_switches_to_board_json` | 7 種：相對、前後空白、`\`、大小寫混合、`/work/repo/...`、`C:\work\repo\...`（root 也是 `C:\work\repo`）、`C:/work/repo/...`（root 用 `\`） | 都回傳 `docs/board.json` |
| 02-4 | `s_board_live_json_02_4_custom_path_is_kept` | `boards/team.json`、`docs/PROJECT-BOARD.json`、`other/docs/PROJECT-BOARD.html`、`/other_root/docs/PROJECT-BOARD.html`、`D:\other_root\docs\PROJECT-BOARD.html` | 原樣回傳，一個字元都不改 |
| 02-7 | `s_board_live_json_02_7_network_board_path_rejected` | `http://127.0.0.1:8788/`、`https://example.com/b.json` | `validate()` 失敗，訊息含 `local file path` |
| 02-8 | `s_board_live_json_02_8_host_default_hint_is_board_json` | — | `DEFAULT_BOARD_PATH_HINT == "docs/board.json"` |

02-4 和 02-7 是保護性測試，RED 時就是 Green，用來防止改動後退步：
- 02-4：骨架原樣回傳，所以會通過。
- 02-7：現在的程式已經會拒絕網路位址。

## 4. IPC 整合測試（`commands.rs`）

位置：`src-tauri/src/commands.rs`，新模組 `board_live_json_ipc_tests`。
每個測試用 `CompositionRoot::boot_fake()`，設定 `project_root = /work/repo` 和存好的 `board_path`，再以 `root.fs().write_atomic` 放入看板檔，最後呼叫 `load_local_board_core`。

| 情境 | 測試 | 設定 | 斷言與預期值 |
|---|---|---|---|
| 01-1 | `s_board_live_json_01_1_ok_message_counts_cards_and_data_time` | 3 張卡，updatedAt `2026-11-29T10:00:00+08:00` | `status = ok`；3 張卡；`message = 已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）` |
| 01-4 | `s_board_live_json_01_4_empty_board_status_and_message` | `items: []` | `status = empty`；`message = 看板沒有卡片：<result.path>`；path 結尾是 `/work/repo/docs/board.json` |
| 01-5 | `s_board_live_json_01_5_missing_file_error_message_and_no_cards` | 沒有檔案 | `status = error`；`message = 找不到看板檔案：<result.path>`；沒有卡片 |
| 01-7 | `s_board_live_json_01_7_format_mismatch_message_has_no_prefix` | 舊 snapshot 內容 | `status = error`；`message` 是 S6 全文，不帶 `board:` 前綴；沒有卡片 |
| 01-9 | `s_board_live_json_01_9_result_reports_no_write_back` | 合法看板 | `status = ok`；`write_back = false`；檔案 byte 不變 |
| 02-1 | `s_board_live_json_02_1_no_saved_path_reads_board_json` | 沒有存路徑，請求也沒帶 | 讀的是 `/work/repo/docs/board.json`；`status = ok` |
| 02-2 | `s_board_live_json_02_2_old_default_saved_path_switches` | 存的是 6 種舊預設寫法 | 都讀 `/work/repo/docs/board.json`；`status = ok` |
| 02-3 | `s_board_live_json_02_3_old_default_request_path_switches` | 請求帶 `docs/PROJECT-BOARD.html` | 讀的是 `/work/repo/docs/board.json` |
| 02-4 | `s_board_live_json_02_4_custom_saved_path_kept` | 存的是 4 種自訂路徑（另一個專案的路徑在 Windows 用 `D:\other_root\...`） | 讀的路徑就是自訂路徑 |
| 02-5 | `s_board_live_json_02_5_success_persists_new_path` | 存 `/work/repo/docs/PROJECT-BOARD.html`，`persist_path = true` | `status = ok`；存回的 `board_path` 結尾是 `/work/repo/docs/board.json` |
| 02-6 | `s_board_live_json_02_6_failed_load_keeps_saved_path` | 存 `boards/missing.json`，`persist_path = true` | `status = error`；`board_path` 仍是 `boards/missing.json` |
| 02-8 | `s_board_live_json_02_8_ipc_default_is_board_json` | `resolve_board_path_under_root("/work/repo", "")` | 結尾是 `/work/repo/docs/board.json` |

02-6 是回歸測試，RED 時就是 Green。

**02-13：路徑存不回設定（2026-12-01 補，PD-BOARD-LIVE-JSON-PREPROD-03）**
- 測試寫在 [06-tdd-red-persist.patch](06-tdd-red-persist.patch)，接在同一個 `board_live_json_ipc_tests` 模組的最後。
- patch 的基底是 #136 的 head `3e793b14`，因為 `load_local_board_core` 和這個測試模組都是 ③ 新增的，main 上還沒有。
- 怎麼讓寫入失敗：
  - 測試裡定義 `WriteFailingFs`，包住原本的 fake 檔案系統。讀取照常轉給原本的，`write_atomic` 一律回傳 `PortError::Io("disk locked")`。
  - `setup` 放好看板檔之後，把 `root.ports.fs` 換成它。這兩個欄位本來就是 `pub`，不用改產品程式。
  - 這樣模擬的是真實情況：看板讀得到，`host-settings.json` 寫不進去。

| 情境 | 測試 | 設定 | 斷言與預期值 |
|---|---|---|---|
| 02-13 | `s_board_live_json_02_13_persist_failure_still_returns_board` | 存 `docs/PROJECT-BOARD.html`，看板 3 張卡，`persist_path = true`，寫入一律失敗 | 不回傳 `Err`；`status = ok`；3 張卡；path 結尾是 `/work/repo/docs/board.json`；`message` 開頭是 `已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）；看板路徑沒有存回設定：`，而且包含 `disk locked` |
| 02-13 | `s_board_live_json_02_13_persist_failure_empty_board_still_returns` | 同上，但 `items: []` | 不回傳 `Err`；`status = empty`；`message` 開頭是 `看板沒有卡片：<result.path>；看板路徑沒有存回設定：`，而且包含 `disk locked` |

- 斷言只要求「開頭」和「包含原因」，錯誤文字怎麼包（例如 `HostError` 的前綴）留給開發代理決定。

## 5. E2E 與工具測試

| 情境 | 測試 | 位置 | 斷言與預期值 |
|---|---|---|---|
| 01-11 | `s_board_live_json_01_11_real_repo_board_loads_within_one_second` | `crates/sgenaxis-host/tests/m2_e2e_loop.rs` | repo 的 `docs/board.json` 一定要存在（不再有 NOT RUN 的退路）；載入成功；卡片數 = 用 `serde_json` 另外算出 id 不是空白的項目數（必須超過 300）；耗時少於 1 秒 |
| 01-12 | `s_board_live_json_01_12_git_board_sync_reads_board_json` | `crates/sgenaxis-host/src/git_board_sync.rs` | fixture 是 `/fixture/docs/board.json`，2 張卡；同步成功；看板是 `(PD-A, yellow)`、`(PD-B, blue)`；`as_of` 正確；沒有寫入 |
| 02-8 | `test_s_board_live_json_02_8_ui_defaults_are_board_json` | `tests/test_board_live_json_02.py` | `app.js` 和 `index.html` 都不含 `docs/PROJECT-BOARD.html`；`#board-path-input` 的 value 是 `docs/board.json`；`app.js` 至少有 5 處 `"docs/board.json"` |
| 02-9 | `test_s_board_live_json_02_9_seed_tool_uses_board_json_fixture` | 同上 | `seed_default_data.BOARD` 指向 `fixtures/sgenaxis-verify-default/board.json`；這個檔案是 board.json 格式，`items` 不是空的，每張卡都有 id 和 light |
| 02-9 | `test_s_board_live_json_02_9_mock_bridge_reports_board_json` | 同上 | `mock_tauri_bridge.js` 含 `board_path: "docs/board.json"`，而且不含 `PROJECT-BOARD.html` |

Task ①（PD-BOARD-LIVE-JSON-HOST-01）同時要把既有的 fixture 改成 board.json 格式，讓既有測試繼續有意義：
- `git_board_sync.rs` 的 `BOARD_PATH` 和 `MINI_BOARD`；`parse_error_classified_as_board` 的壞檔改成壞掉的 JSON。
- `m2_e2e_loop.rs` 的 `BOARD_PATH` 和 `MINI_BOARD`。
- `m2_e2e_std_board_load_or_not_run` 由 01-11 取代，移除。
- 既有測試的斷言不變。

Python 測試只做靜態檢查，不執行 `seed_default_data.main()`，因為它會寫入 `%LOCALAPPDATA%` 的設定。

### 5.1 ⑥ BOOT-01：UI 開機／綁定載入的行為測試（2026-12-01 補）

- 位置：`apps/sgenaxis-desktop/ui/board-live-boot.test.cjs`，patch 是 [06-tdd-red-boot.patch](06-tdd-red-boot.patch)。CI 的 `tests` job 已經會跑 `node --test ui/*test.cjs`，不用改 CI。
- 做法：從 `app.js` 切出真正的函式原始碼，在 `node:vm` 裡執行。切片有兩段：
  - `async function wireBootLoadProjections(` 到 `/** Bind seam for OPEN`
  - `async function cmdLoadLocalBoard(` 到 `async function cmdUpsertTask(`
- 執行時用假的 `invoke` 回傳 host 結果，DOM 也是假的。斷言只看可觀察的結果：
  - 送給 host 的 `args`
  - `#board-live-status` 的文字
  - 狀態列 `#status-msg` 的文字
  - toast 的內容
- 切片外的函式（`toast`、`setStatus`、`setBoardLiveStatus`、`showBoardError`、`renderBoard` 等）由測試提供替身。替身寫入的元素跟真的函式一樣，所以不管實作是呼叫 helper 還是直接改元素，都測得到。
- 限制：實作要新增 helper 時，必須放在切片範圍內，否則 vm 會報 `ReferenceError`。這條寫進 07 §4 ⑥ 的允許範圍。
- 為什麼不用字串比對：原本 #138 的兩個 Python 測試只檢查原始碼字串，例如 `persist_path: true`、`result.message` 至少出現 3 次。這會讓不同但正確的寫法失敗，也會讓字串對了但行為錯的寫法通過。所以改成行為測試，原本的 Python 測試不採用。

共用的 host 結果（測試專案根目錄是 `/work/repo`）：
- OK：`status = ok`，`message = 已載入 1 張卡（資料時間 2026-11-29T10:00:00+08:00）`，1 張卡
- EMPTY：`status = empty`，`message = 看板沒有卡片：/work/repo/docs/board.json`
- MISSING：`status = error`，`message = 找不到看板檔案：/work/repo/docs/missing.json`，`board = null`

開機和綁定兩種情況都要測：`{reason: "boot", quiet: true}` 和 `{reason: "bind", quiet: false}`。

| 情境 | 測試 | 輸入 | 斷言與預期值 |
|---|---|---|---|
| 02-10 | `s_board_live_json_02_10_startup_ok_shows_host_message_and_toast` | OK | 工項表收到 1 張卡；`#board-live-status` 等於 `message`；`#status-msg` 包含 `message`；toast 有「已載入本機看板投影」 |
| 02-10 | `s_board_live_json_02_10_startup_empty_shows_host_message_and_toast` | EMPTY | `#board-live-status` 等於 `message`；`#status-msg` 包含 `message`；toast 有「本機看板為空」，沒有「已載入本機看板投影」 |
| 02-11 | `s_board_live_json_02_11_startup_error_shows_host_message` | MISSING | toast 有 `message`；`#board-live-status` 等於 `message`；`#status-msg` 包含 `message`；沒有「已載入本機看板投影」 |
| 02-12 | `s_board_live_json_02_12_startup_load_asks_host_to_persist_path` | OK，路徑欄位是 `/work/repo\docs\PROJECT-BOARD.html` | 只呼叫 1 次 `load_local_board`；`args.persist_path === true`；`args.path` 原樣送出，由 host 換成新路徑；`args.project_root = /work/repo` |
| 02-10（手動） | `s_board_live_json_02_10_manual_load_shows_host_message` | OK、EMPTY | 手動載入 `cmdLoadLocalBoard` 的 `#board-live-status` 等於 `message`；toast 分別是「已載入本機看板投影」「本機看板為空」；維持 `persist_path: true` |

- 02-12 只驗證 UI 有要求 host 存路徑。「成功才存」「存的是換過之後的路徑」由 §4 的 IPC 測試 02-5、02-6 負責，這裡不重複測。

## 6. 介面實測步驟（PR 驗收時由驗證代理執行）

先跑 `cargo tauri dev`，或用安裝版。每一步都要截圖。

| 步驟 | 對應情境 | 驗收卡 | 操作 | 預期 |
|---|---|---|---|---|
| U-1 | 01-1、02-1（IPC 層） | ③ | 開啟 AIAD repo 當專案，清空設定中的 `board_path`，重開 App | 看板區的卡片數 = `docs/board.json` 中 id 不是空白的卡數（目前約 390） |
| U-2 | 02-2、02-3（IPC 層） | ③ | 把 `host-settings.json` 的 `board_path` 改成 `<repo>\docs\PROJECT-BOARD.html`，重開 App | 看板照常顯示，卡片數跟 U-1 相同 |
| U-3 | 01-5 | ③ | 把 `board_path` 改成 `docs/missing.json`，重開 App | 工項表清空；toast 顯示「找不到看板檔案：…missing.json」 |
| U-4 | 01-7 | ③ | 把 `board_path` 指向舊的 `docs/PROJECT-BOARD.pre-m2-green.bak.html` | 工項表清空；toast 顯示 S6 格式不符訊息 |
| U-5 | 01-10 | ③ | 用 fixture 專案，看板裡放一張 title 含 `<img src=x onerror=alert(1)>` 的卡 | 畫面上顯示原始文字；沒有出現圖片，也沒有跳出 alert |
| U-6 | 01-1、02-1、02-10 | ⑥ | 同 U-1 | 同 U-1；toast 顯示「已載入本機看板投影」；畫面最下方的狀態列包含「已載入 <N> 張卡（資料時間 <updatedAt>）」，N 等於看板卡片數，`updatedAt` 等於 `docs/board.json` 的 `updatedAt` |
| U-7 | 02-2、02-5、02-12 | ⑥ | 同 U-2；看板出現後關閉 App，打開 `host-settings.json` | `board_path` 把 `\` 換成 `/` 之後，開頭是專案根目錄、結尾是 `/docs/board.json`；再重開一次 App，看板照常顯示，`board_path` 不變 |
| U-8 | 01-5、02-11 | ⑥ | 同 U-3 | 同 U-3；狀態列包含同一段「找不到看板檔案：…missing.json」；沒有出現「已載入本機看板投影」 |
| U-9 | 02-13、02-10 | ⑥ | 先照 U-2 把 `board_path` 改成舊預設，再把 `host-settings.json` 設成唯讀（檔案內容 → 內容 → 唯讀），重開 App。做完要把唯讀取消。 | 看板照常顯示，卡片數跟 U-1 相同；toast 顯示「已載入本機看板投影」；狀態列包含「已載入 <N> 張卡（資料時間 …）；看板路徑沒有存回設定：」和寫入失敗的原因；關掉 App 後 `host-settings.json` 的 `board_path` 仍是舊值。如果系統在唯讀下仍然寫入成功，這一步記為 N/A 並附上截圖，02-13 改由 §4 的整合測試證明。 |

**2026-12-01 修訂（PD-BOARD-LIVE-JSON-PREPROD-02）**
- 原因：PR #136（③）驗收時，原本的 U-1、U-2 在實機上不成立。問題出在 UI 開機路徑 `wireBootLoadProjections`，不在 `commands.rs`：
  - 用 `persist_path: false` 載入
  - 不跳 toast
  - 狀態文字是 UI 自己組的
  - 原本 5 張卡都沒有涵蓋這部分
- 拆法：
  - U-1、U-2 只留 ③ 在 IPC 層就能驗的部分：host 讀對檔案，卡片數正確，舊路徑有換掉。
  - toast、host 訊息、存回新路徑移到 ⑥，成為 U-6、U-7。U-8 是 ⑥ 的錯誤分支回歸。
  - 02-5「成功才存新路徑」的 IPC 行為，仍由 ③ 的整合測試 `s_board_live_json_02_5_success_persists_new_path` 證明。
- ③ 依修訂後的 U-1 到 U-5 重驗。#136 的驗證報告中，U-1 的卡片數（390）和 U-2 的看板照常顯示都已經 PASS，所以只要依修訂後的表重新判定，不必改程式。
- 可觀察性：`#board-live-status` 是 `visually-hidden`，實機上看不到，PR #136 的驗證代理也讀不到。所以 ⑥ 另外把 host 的 `message` 顯示在狀態列 `#status-msg`（畫面最下方，本來就看得到），讓 U-6 到 U-8 可以截圖驗證。`#board-live-status` 的文字由 §5.1 的自動化測試驗證。
- U-6、U-7 要用「重開 App」觀察，不要用「綁定專案」。綁定之後 `tryLoadProjectSceneQuiet` 可能用場景訊息蓋掉狀態列；綁定的行為由 §5.1 的自動化測試涵蓋。

**2026-12-01 再修訂（PD-BOARD-LIVE-JSON-PREPROD-03）**
- 新增 U-9，屬於 ⑥：路徑存不回設定時，看板照常顯示，狀態列看得到警告。
- ③ 的 02-13 由 §4 的整合測試證明，不另外加 ③ 的介面步驟。原因是 ③ 合併前沒有任何實機入口會帶 `persist_path: true`，跟 02-5 一樣要等到 ⑥。
- ③ 的重驗條件因此多了一項：#136 要先讓 02-13 的 2 個測試 Green，再依修訂後的 U-1 到 U-5 重新判定。

## 7. 分層與平台

- 分層：`board_live.rs`、`settings.rs` 只依賴 `sgenaxis-ports` 和 `serde_json`。新程式不得引用 `src-tauri` 或 Tauri 型別。crate 的依賴方向本身就會擋住反向引用，`cargo build` 會失敗。
- 平台：02-2 的 Windows 寫法（`\`、磁碟代號）在 Linux 上也要通過。函式只做字串比對，不依賴 `Path::is_absolute`。CI 的 `rust-windows` 要 Green。

## 8. 有效 RED 紀錄（2026-11-29）

**做法**
- 在本分支套用 [06-tdd-red.patch](06-tdd-red.patch)，裡面是全部測試，再加上兩個最小骨架：
  - `effective_board_path` 先原樣回傳 `saved`，還沒有 Q3 規則。
  - 抽出 `load_local_board_core`，行為不變。
- 跑完後把原始碼還原。分支上只留文件和 patch，因為 hook 不允許 commit 失敗中的測試。
- 完整輸出存在 `reports/dispatch-pd/S-BOARD-LIVE-JSON-RED-{host,ipc,py}.log`（本機，不進 git）。

| 指令 | 結果 | 失敗原因 |
|---|---|---|
| `cargo test -p sgenaxis-host s_board_live_json --no-fail-fast` | lib：14 個失敗、2 個通過；`m2_e2e_loop`：1 個失敗 | 都是斷言失敗，或舊解析器讀到 board.json 時報錯，例如 `invalid type: integer 1, expected a string`。訊息仍是舊文字 `board: board file not found: …`。 |
| `cargo test --lib s_board_live_json --no-fail-fast`（在 `src-tauri`） | 10 個失敗、2 個通過 | 預設路徑仍是 `docs/PROJECT-BOARD.html`，結果是 `board file not found`，`status` 是 `error`，不是 `ok` 或 `empty`。 |
| `python -m pytest tests/test_board_live_json_02.py -q` | 3 個失敗 | `app.js` 仍含舊預設；`BOARD.name` 是 `PROJECT-BOARD.html`；mock bridge 沒有 `docs/board.json`。 |

**RED 時就通過的 4 個是保護性測試**，用來防止改動後退步，不需要讓它們先失敗：

| 測試 | 為什麼現在就通過 |
|---|---|
| `settings::s_board_live_json_02_4_custom_path_is_kept` | 骨架原樣回傳。Q3 規則做完後，自訂路徑仍然必須原樣回傳。 |
| `settings::s_board_live_json_02_7_network_board_path_rejected` | 現有規則已經會拒絕網路位址 |
| `commands::s_board_live_json_02_4_custom_saved_path_kept` | 同上，自訂路徑 |
| `commands::s_board_live_json_02_6_failed_load_keeps_saved_path` | 現有程式只在成功時存路徑 |

**沒有編譯錯誤，也沒有打錯字**：
- 第一次執行時有兩個字串跳脫寫錯，已經修正後重跑。
- 上表是修正後的結果。

**01-6 的行號和欄號已經確認**：serde_json 對這段輸入實際回報 `key must be a string at line 4 column 3`，跟情境寫的「第 4 行第 3 欄」相同，`.feature` 不用改。

**⑥ BOOT-01 的 RED（2026-12-01，基底 main `05ccb280`，取代原本 #138 的 Python 靜態測試）**
- 套用 [06-tdd-red-boot.patch](06-tdd-red-boot.patch)，在 `apps/sgenaxis-desktop` 跑 `node --test ui/board-live-boot.test.cjs`：**5 個測試全部失敗**，沒有任何 `ReferenceError` 或語法錯誤，都是斷言失敗：

| 測試 | 失敗訊息（節錄） |
|---|---|
| 02-10 ok | `boot: #board-live-status 要等於 host 的 message`（實際值是 `已載入 1 工項 — /work/repo/docs/board.json`） |
| 02-10 empty | `boot: #board-live-status 要等於 host 的 message` |
| 02-11 error | `boot: 狀態列要包含 host 的 message，實際是：wire-boot (boot) → load_local_board＋git_workbench_summary` |
| 02-12 | `boot: 開機／綁定載入要帶 persist_path: true` |
| 02-10 手動 | `ok: 手動載入的 #board-live-status 要等於 host 的 message` |

- 02-11 原本只有 toast 和 `#board-live-status` 是對的。它會失敗，是因為新規定的「狀態列包含 host 訊息」還沒做。
- GREEN 可行性已確認：在同一份工作副本做了最小改動，`app.js` 增加 8 行、刪除 12 行，內容是：
  - 開機改成 `persist_path: true`
  - 開機與手動載入成功時改用 `result.message`
  - 開機成功時跳 toast
  - 狀態列改成 `wire-boot (<reason>) → 看板：<message>＋…`
  - 結果：這 5 個測試全部通過，`node --test ui/*test.cjs` 也是 28 個全部通過。之後已還原。
- 還原後 `node --test ui/*test.cjs` 的結果是 23 個通過、5 個失敗，失敗的就是新的 5 個，既有的 UI 測試不受影響。
- 這份 patch 只新增 `ui/board-live-boot.test.cjs`，不碰 `tests/test_board_live_json_02.py`，所以不會跟 ④ UI-01（#135）衝突。

**③ IPC-01 的 02-13 RED（2026-12-01，基底 #136 head `3e793b14`）**
- 在 `3e793b14` 開一個臨時 detached worktree，套用 [06-tdd-red-persist.patch](06-tdd-red-persist.patch)，在 `src-tauri` 跑 `cargo test --lib board_live_json_ipc_tests --no-fail-fast`。#136 的分支本身沒有動。
- 結果：12 個通過，2 個失敗。失敗的就是新的 2 個，原有 12 個不受影響。

| 測試 | 失敗訊息 |
|---|---|
| `s_board_live_json_02_13_persist_failure_still_returns_board` | `command body never returns Err for load outcomes: "port: io: disk locked"` |
| `s_board_live_json_02_13_persist_failure_empty_board_still_returns` | 同上 |

- 失敗原因正是審查指出的 B-1：`set_host_settings(...)?` 把讀到的看板丟掉，改回傳 `Err`。不是編譯錯誤，也不是測試寫錯。
- 在 main 上：這份 patch 套不上（`git apply --check` 回報 `patch does not apply`），因為 `load_local_board_core` 和 `board_live_json_ipc_tests` 都是 ③ 新增的，main 還沒有。所以 RED 一律以 #136 的 head 為準。等 #136 合併後，main 上也一樣會失敗。
- GREEN 可行性：在同一個臨時 worktree 把 `?` 改成 `if let Err(e)`，再把警告接到 `message` 後面。`commands.rs` 增加 6 行、刪除 1 行，`board_live_json_ipc_tests` 14 個全部通過。之後已還原，臨時 worktree 也已刪除。

## 9. 追溯表

Task 編號依 [07-tasks.md](07-tasks.md)（步驟 7 定案）。

| Story | 情境 | 測試 | Task | PR |
|---|---|---|---|---|
| S-BOARD-LIVE-JSON-01 | 01-1 到 01-12 | §2 `board_json_tests`（單元）；§5 `m2_e2e_loop`、`git_board_sync`（E2E 與整合） | ① HOST-01 | — |
| S-BOARD-LIVE-JSON-02 | 02-1、02-2、02-4、02-7、02-8 | §3 `board_path_tests`（單元） | ② PATH-01 | — |
| 兩者 | 01-1、01-4、01-5、01-7、01-9、02-1 到 02-6、02-8、02-13 | §4 `board_live_json_ipc_tests`（整合）；02-13 在 `06-tdd-red-persist.patch` | ③ IPC-01 | #136 |
| S-BOARD-LIVE-JSON-02 | 02-8 | §5 的 02-8（靜態） | ④ UI-01 | — |
| S-BOARD-LIVE-JSON-02 | 02-9 | §5 的 02-9（靜態） | ⑤ TOOLS-01 | — |
| S-BOARD-LIVE-JSON-02 | 02-10、02-11、02-12 | §5.1 `board-live-boot.test.cjs`（UI 行為） | ⑥ BOOT-01 | #138（預製） |
| 兩者 | 01-1、01-5、01-7、01-10、02-1、02-2、02-3 | §6 U-1 到 U-5（介面實測，U-1、U-2 只驗 IPC 層） | ③ 驗收；④ 驗收重跑 U-1 | #136 |
| 兩者 | 01-1、01-5、02-1、02-2、02-5、02-10、02-11、02-12、02-13 | §6 U-6 到 U-9（介面實測） | ⑥ 驗收 | — |
