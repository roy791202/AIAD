# 桌面 App 看板改讀 docs/board.json：TDD 封包（預製期步驟 6）

- 依據：
  - [03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)
  - [S-BOARD-LIVE-JSON-01.feature](../../bdd/S-BOARD-LIVE-JSON-01.feature)、[S-BOARD-LIVE-JSON-02.feature](../../bdd/S-BOARD-LIVE-JSON-02.feature)，Owner 於 2026-11-29 核准
  - [S-BOARD-LIVE-JSON-03.feature](../../bdd/S-BOARD-LIVE-JSON-03.feature)（2026-12-05 補，PD-BOARD-LIVE-JSON-PREPROD-06，待 Owner 核准），見 §3.2、§4.4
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

### 3.1 ⑧ FIX-02：完整預設路徑（02-14，2026-12-03 補，PD-BOARD-LIVE-JSON-PREPROD-04）

- 測試在 [06-tdd-red-fix-stale.patch](06-tdd-red-fix-stale.patch) 的 `settings.rs` hunk，接在 `board_path_tests` 模組最後。規則見 03 §4 規則 3。

| 情境 | 測試 | 輸入（saved, project_root） | 斷言與預期值 |
|---|---|---|---|
| 02-14 | `s_board_live_json_02_14_saved_default_of_any_project_uses_board_json` | 8 種：別的專案 `/work/repo_a/docs/board.json`（含前後空白）、`C:\work\repo_a\docs\board.json`、`\` 和 `/` 混用、大小寫混合的 `D:/Other/DOCS/Board.JSON`、自己專案的 `/work/repo/docs/board.json`、`C:\work\repo\docs\board.json`、`c:/WORK/Repo/docs/board.json`（root 用 `\`） | 都回傳 `docs/board.json` |
| 02-14 | `s_board_live_json_02_14_other_paths_still_kept` | 8 種：相對的 `docs/board.json`、`sub/docs/board.json`；專案底下別的資料夾 `/work/repo/sub/docs/board.json`、`C:\work\repo\sub\docs\board.json`；別的資料夾 `/other_root/boards/board.json`、`/other_root/mydocs/board.json`、`/other_root/docs/board.json.bak`、`/other_root/docs/PROJECT-BOARD.html` | 原樣回傳，一個字元都不改 |

- 第二個是保護性測試，RED 時就是 Green，用來守住 02-4：規則 3 只認「完整路徑 + `/docs/board.json`」這一種形狀。

### 3.2 ⑩ FIX-04：規則 3 用路徑比對鍵（03-1，2026-12-05 補，PD-BOARD-LIVE-JSON-PREPROD-06）

- 來源：#156（⑧ FIX-02）獨立高階審查的 N-1（專案底下寫法不同的自訂完整路徑被換掉）和 N-2（根目錄是 `/`）。規則見 03 §4 規則 3 與「規則 3 的路徑比對鍵」。
- 測試在 [06-tdd-red-fix-spelling.patch](06-tdd-red-fix-spelling.patch) 的 `settings.rs` hunk，接在 `board_path_tests` 模組最後（§3.1 的兩個測試之後）。基底 main `c7d2fd5e`（Rust 程式跟 `1a7fc6f1` 相同）。
- 下面表格裡的路徑都是字面值，`\` 就是一個反斜線字元，`\\` 就是兩個；Rust 測試用 `r"..."` 寫，內容相同。斷言用「完全等於」：保留的值一個字元都不改。

| 情境 | 測試 | 輸入（saved, project_root） | 斷言與預期值 |
|---|---|---|---|
| 03-1 | `s_board_live_json_03_1_custom_path_under_root_kept_however_written` | 21 種，見下方「保留」表 | 原樣回傳 `saved` |
| 03-1（保護性） | `s_board_live_json_03_1_saved_default_still_switches` | 11 種，見下方「照舊換掉」表 | 回傳 `docs/board.json`（`DEFAULT_BOARD_PATH_HINT`） |

**保留表（`s_board_live_json_03_1_custom_path_under_root_kept_however_written`）**

| # | saved | project_root | main 上 | 守住什麼 |
|---|---|---|---|---|
| 1 | `C:\w\ä\sub\docs\board.json` | `C:\w\Ä` | Red | N-1 重現：非 ASCII 大小寫 |
| 2 | `C:\w\Ä\sub\docs\board.json` | `C:\w\ä` | Red | 同上，反過來 |
| 3 | `C:\w\repo\sub\docs\board.json` | `\\?\C:\w\repo` | Red | N-1 重現：只有根目錄有 `\\?\` |
| 4 | `\\?\C:\w\repo\sub\docs\board.json` | `C:\w\repo` | Red | 只有路徑有 `\\?\` |
| 5 | `\\?\UNC\srv\share\repo\sub\docs\board.json` | `\\srv\share\repo` | Red | `\\?\UNC\` 等於 `\\` |
| 6 | `\\.\C:\w\repo\sub\docs\board.json` | `C:\w\repo` | Red | `\\.\` 前綴 |
| 7 | `C:\w\repo\sub\docs\board.json` | `C:\w\.\repo` | Red | 根目錄有 `.` 片段 |
| 8 | `C:\w\.\repo\sub\docs\board.json` | `C:\w\repo` | Red | 路徑有 `.` 片段（手動設的，算自訂） |
| 9 | `/w/repo/sub/docs/board.json` | `/w/./repo` | Red | 根目錄有 `.` 片段，`/` 寫法 |
| 10 | `C:\w\\repo\sub\docs\board.json` | `C:\w\repo` | Red | 路徑有兩個分隔符（空的片段） |
| 11 | `C:\w\repo\sub\docs\board.json` | `C:\w\\repo` | Red | 根目錄有兩個分隔符 |
| 12 | `C:\w\repo\.\docs\board.json` | `C:\w\repo` | Green | 保護性（2026-12-05 依 #171 TDD 驗證更正，原本誤標 Red）：長得像這個專案的預設，但有 `.` 片段。main 上因為字串前綴「在底下、不等於預設」而保留；FIX-04 之後因為 `.` 片段算手動設的而保留。守住「不可以把 `saved` 的 `.` 收掉」：收掉的話會等於這個專案的預設，被換成 `docs/board.json` |
| 13 | `C:\w\\repo\docs\board.json` | `C:\w\repo` | Red | 同上，空的片段；跟 02-17 一致：`<project_root>\\docs\board.json` 原樣讀取 |
| 14 | `C:\w\x\..\repo\sub\docs\board.json` | `C:\w\repo` | Red | `..` 片段：手動設的，不整理 |
| 15 | `C:\w\a\..\other\docs\board.json` | `C:\w\b` | Red | `..` 片段、不在根目錄底下：仍算自訂（03 §4「`..` 片段存完整路徑的理由」的修訂） |
| 16 | `/sub/docs/board.json` | `/` | Red | N-2：根目錄是 `/` |
| 17 | `d:\work\repo\sub\docs\board.json` | `D:\Work\Repo` | Green | 保護性：ASCII 大小寫 |
| 18 | `D:\work\repo\sub\docs\board.json` | `D:\work\repo\` | Green | 保護性：根目錄結尾有分隔符 |
| 19 | `D:\work\repo/sub\docs/board.json` | `D:/work/repo` | Green | 保護性：混用 `\` 和 `/` |
| 20 | `C:\sub\docs\board.json` | `C:\` | Green | 保護性：磁碟根當根目錄 |
| 21 | `\\srv\share\repo\sub\docs\board.json` | `\\srv\share\repo` | Green | 保護性：UNC |

**照舊換掉表（`s_board_live_json_03_1_saved_default_still_switches`，全部保護性，main 上就是 Green）**

| # | saved | project_root | 守住什麼 |
|---|---|---|---|
| 1 | `C:\w\a\docs\board.json` | `C:\w\b` | 02-14：別的專案的預設 |
| 2 | `\\?\C:\w\a\docs\board.json` | `C:\w\b` | 去掉 `\\?\` 之後仍不在根目錄底下 |
| 3 | `C:\w\repo2\docs\board.json` | `C:\w\repo` | 整段比對：`repo2` 不在 `repo` 底下 |
| 4 | `\\srv\share\a\docs\board.json` | `\\srv\share\b` | UNC 的別的資料夾（#156 審查 N-4） |
| 5 | `/w/a/docs/board.json` | `/w/b` | `/` 寫法的別的專案 |
| 6 | `C:\w\ä\docs\board.json` | `C:\w\Ä` | 這個專案的預設，非 ASCII 大小寫 |
| 7 | `\\?\C:\w\repo\docs\board.json` | `C:\w\repo` | 這個專案的預設，帶 `\\?\` |
| 8 | `C:\w\repo\docs\board.json` | `C:\w\repo\\` | 根目錄結尾兩個分隔符 |
| 9 | `C:\docs\board.json` | `C:\` | 磁碟根的預設 |
| 10 | `/docs/board.json` | `/` | 根目錄是 `/` 的預設（N-2 的另一面） |
| 11 | `C:\w\a\docs\board.json` | `.` | 2026-12-05 補（#171 審查 N-4）：根目錄的比對鍵不是完整路徑，什麼都不算在它底下。守住「不要用『片段是空的』判斷沒有根目錄」：照那樣寫，`.` 會把所有 `c:/...` 當成在它底下而保留 |

- 第 6、7 列在 main 上是因為「不在底下」被換掉，FIX-04 之後是因為「等於這個專案的預設」被換掉。結果相同，讀的都是這個專案的 `docs/board.json`。
- 規則 1、2 和 §3、§3.1 的測試都要維持 Green：`normalize_board_path` 不改。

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

### 4.1 ⑦ FIX-01：存回相對路徑、路徑沒變不寫（2026-12-03 補，PD-BOARD-LIVE-JSON-PREPROD-04）

- 測試在 [06-tdd-red-fix-ipc.patch](06-tdd-red-fix-ipc.patch)，基底 main `cc2236c3`。patch 做三件事：
  - 改寫既有的 02-5 測試斷言：原本是「存回的值結尾是 `/work/repo/docs/board.json`」，⑦ 改存相對路徑後一定會失敗。改成「存回的值用 `resolve_board_path_under_root` 組回完整路徑後，結尾是 `/work/repo/docs/board.json`」，也就是 02-5 改寫後的「指向」。修正前後都成立，所以 02-5 維持 Green。這是預製期依 02-5 的措辭修訂改的，不是削弱斷言：「存成什麼樣子」改由 02-16 的測試用更嚴格的「等於」來斷言。
  - 新增 helper `setup_at(proj, saved, files)`：專案根目錄用真正的完整路徑（Windows 是 `D:\work\repo`，其他系統是 `/work/repo`）。原本的 `ROOT = /work/repo` 在 Windows 上不算完整路徑，測不出「在根目錄底下」的判斷。
  - 新增 02-16、02-15 的測試，接在模組最後。
- 02-15 沿用 02-13 的 `WriteFailingFs`：只要有呼叫寫入，`message` 就會多出警告，所以「沒有警告」就代表沒有寫設定檔。
- 為什麼不直接改寫 02-5、02-12 的預期值：這兩個情境已經由 ③（#136）、⑥（#144）驗證為 Green。把它們改成新的行為，等於把已交付卡的情境改回 Red，`validate-board` 也會擋（tdd Green 的卡，情境都要 Green）。所以 02-5、02-12 只改成不限定寫法的「指向」，新的寫法放在新情境 02-16。

| 情境 | 測試 | 設定 | 斷言與預期值 |
|---|---|---|---|
| 02-5 | `s_board_live_json_02_5_success_persists_new_path`（改寫斷言） | 存 `/work/repo/docs/PROJECT-BOARD.html`，`persist_path = true` | `status = ok`；存回的值組回完整路徑後，把 `\` 換成 `/`，結尾是 `/work/repo/docs/board.json` |
| 02-16 | `s_board_live_json_02_16_persisted_path_is_relative_to_project_root` | `persist_path = true`，6 種（存的值／請求帶的路徑 → 預期存回的值）：空白 → `docs/board.json`；`<proj>\docs\PROJECT-BOARD.html` → `docs/board.json`；請求帶 `<proj>/docs/PROJECT-BOARD.html` → `docs/board.json`；#144 留下的 `<proj>` 底下完整路徑 `docs/board.json` → `docs/board.json`；`<proj>` 底下的 `boards/team.json` 完整路徑 → `boards/team.json`；請求帶別的資料夾 `<other_root>/boards/team.json` → 原樣的完整路徑 | 每一種都 `status = ok`；存回的值把 `\` 換成 `/` 後等於預期 |
| 02-15 | `s_board_live_json_02_15_unchanged_path_does_not_rewrite_settings` | 存 `docs/board.json` 或 `docs\board.json`，看板 3 張卡，`persist_path = true`，寫入一律失敗 | `status = ok`；3 張卡；`message` 完全等於 `已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）`，後面沒有警告；`board_path` 仍是原本的值 |

- 02-13 的 2 個測試不改，必須維持 Green：存的是 `docs/PROJECT-BOARD.html`，要存的 `docs/board.json` 不一樣，所以仍會寫入、仍會帶警告。
- 02-16 最後一種是保護性的：別的資料夾照舊存完整路徑。
- 02-5 改寫後在 main 上仍然 Green（保護性）。

### 4.2 ⑧ FIX-02：換專案讀新專案的看板（2026-12-03 補，PD-BOARD-LIVE-JSON-PREPROD-04）

- 測試在 [06-tdd-red-fix-stale.patch](06-tdd-red-fix-stale.patch) 的 `commands.rs` hunk，接在 §4.1 的測試之後，用 §4.1 的 `setup_at`。所以這份 patch 的基底是「main `cc2236c3` 套用 §4.1 的 patch 之後」，⑦ 合併後就是 main。

| 情境 | 測試 | 設定 | 斷言與預期值 |
|---|---|---|---|
| 02-14 | `s_board_live_json_02_14_switching_project_reads_new_project_board` | A、B 兩個專案根目錄（Windows `D:\work\repo_a`、`D:\work\repo_b`），A 的看板 5 張卡、B 的看板 2 張卡；綁定的是 B，`persist_path = true`。6 種（存的值, 請求帶的路徑）：(`docs/board.json`, 無)、(`docs/board.json`, `docs/board.json`)、(A 的完整路徑, 無)、(A 的完整路徑但用 `\`, 無)、(空白, A 的完整路徑)、(A 的完整路徑, A 的完整路徑) | 每一種都 `status = ok`；2 張卡；`path` 是 B 的 `docs/board.json`；`message = 已載入 2 張卡（資料時間 2026-11-29T10:00:00+08:00）`；存回的值是 `docs/board.json` |

- 前兩種是修正後的正常狀態，⑦ 合併後就通過；後四種是 #144 留下的值，要等 ⑧。
- 為什麼不加 UI 層的測試：UI 只是把路徑欄位原樣送出，`args.path` 原樣送出已經由 §5.1 的 02-12 UI 測試守住；`args.project_root` 是目前綁定的專案，也在同一個測試裡。B-1 的錯誤在 host 怎麼解讀這個路徑，所以測試放在 IPC 層。實機上的整條流程由 §6 的 U-10、U-11 驗證。

### 4.3 ⑨ FIX-03：第一段是空的或含 `..` 片段的路徑存完整路徑，與路徑邊界（2026-12-03 補，PD-BOARD-LIVE-JSON-PREPROD-05；同日依 #154 審查 B-2、N-1 修訂）

- 來源：#152（⑦ FIX-01）獨立高階審查的 N-1（`..` 片段）和 N-4（路徑邊界缺直接的單元測試）；#154 審查的 B-2（根目錄後面緊接分隔符，第一段是空的）和 N-1（邊界表補 `\\?\`、磁碟根、混用分隔符、非 ASCII）。N-2 是已知限制，沒有測試，見 03 §4「比對方式是 Windows 規則」。
- 測試在 [06-tdd-red-fix-dotdot.patch](06-tdd-red-fix-dotdot.patch)，基底 main `19c39405`。
- 放在新的測試模組 `board_path_for_settings_tests`，位置在 `board_live_json_ipc_tests` 之前，不放在後者的最後：
  - ⑧ 的 [06-tdd-red-fix-stale.patch](06-tdd-red-fix-stale.patch) 會在 `board_live_json_ipc_tests` 的最後追加測試，放在同一處兩份 patch 會互相擋住。
  - 已確認兩份 patch 在 main 上依任意順序疊加都能 `git apply --check`，所以 ⑧、⑨ 誰先合併都可以。
  - 模組自己帶一個最小的 `board_one()` 和 setup，不引用 `board_live_json_ipc_tests` 的私有 helper。
- 前兩個測試直接呼叫 `board_path_for_settings`（測試模組是 `commands` 的子模組，可以呼叫私有函式），斷言用「完全等於」，連 `\` 都要一樣：完整路徑一律原字串回傳。
- 下面表格裡的路徑都是字面值，`\` 就是一個反斜線字元，`\\` 就是兩個；Rust 測試用 `r"..."` 寫，內容相同。

| 情境 | 測試 | 輸入 | 預期值 |
|---|---|---|---|
| 02-16（邊界，保護性） | `s_board_live_json_02_16_board_path_for_settings_boundaries` | (根目錄, 完整路徑) 19 種，見下方邊界表 | 見下方邊界表 |
| 02-17 | `s_board_live_json_02_17_parent_segment_keeps_full_path` | 存完整路徑的 10 種，見下方 02-17 表的前 10 列；照舊存相對路徑的 5 種（保護性），見後 5 列 | 前 10 種：原樣回傳完整路徑；後 5 種：回傳去掉根目錄的相對路徑 |
| 02-17 | `s_board_live_json_02_17_parent_segment_path_is_saved_in_full` | 專案 `D:\work\repo`（其他系統 `/work/repo`），`persist_path = true`，看板 1 張卡。6 種（存的值, 請求帶的路徑）：(空白, `../other/board.json`)、(#152 存下的 `../other/board.json`, 無)、(空白, `<proj>/../other/board.json`)、(空白, `<proj>\..\other\board.json`)、(空白, 根目錄後面兩個分隔符：Windows `<proj>\\docs\board.json`，其他系統 `<proj>//docs/board.json`)、(空白, `<proj>/..data/board.json`，保護性) | 每一種都 `status = ok`、1 張卡；存回的值把 `\` 換成 `/` 後，前五種等於讀到的完整路徑，最後一種等於 `..data/board.json` |

**02-17 表（`s_board_live_json_02_17_parent_segment_keeps_full_path`）**

| # | 根目錄 | 完整路徑 | 要存的值 | 守住什麼 |
|---|---|---|---|---|
| 1 | `/work/repo` | `/work/repo/../other/board.json` | 原字串 | `..` 離開根目錄 |
| 2 | `D:\work\repo` | `D:\work\repo\..\other\board.json` | 原字串 | 同上，Windows 寫法 |
| 3 | `D:\work\repo` | `D:\work\repo\../other/board.json` | 原字串 | `resolve_board_path_under_root` 在 Windows 組出來的樣子 |
| 4 | `/work/repo` | `/work/repo/docs/../../other/board.json` | 原字串 | `..` 在中間 |
| 5 | `/work/repo` | `/work/repo/docs/../board.json` | 原字串 | 其實在根目錄裡也存完整路徑（不整理 `..`） |
| 6 | `/work/repo` | `/work/repo/docs/..` | 原字串 | `..` 在結尾 |
| 7 | `\\server\share\repo` | `\\server\share\repo\..\other\board.json` | 原字串 | UNC 的 `..` |
| 8 | `D:\work\repo` | `D:\work\repo\\docs\board.json` | 原字串 | B-2：根目錄後面兩個 `\`，第一段是空的 |
| 9 | `/work/repo` | `/work/repo//docs/board.json` | 原字串 | B-2：根目錄後面兩個 `/` |
| 10 | `D:\work\repo\\` | `D:\work\repo\\docs\board.json` | 原字串 | B-2：根目錄本身結尾有兩個 `\` |
| 11 | `/work/repo` | `/work/repo/..data/board.json` | `..data/board.json` | 保護性：名稱含點不是 `..` 片段 |
| 12 | `/work/repo` | `/work/repo/docs/a..b.json` | `docs/a..b.json` | 保護性：同上 |
| 13 | `/work/repo` | `/work/repo/docs/.../board.json` | `docs/.../board.json` | 保護性：`...` 不是 `..` |
| 14 | `/work/repo` | `/work/repo/./docs/board.json` | `./docs/board.json` | 保護性：`.` 不離開根目錄 |
| 15 | `/work/repo` | `/work/repo/docs//board.json` | `docs//board.json` | 保護性：中間的空段組回去是同一個檔案 |

**02-16 邊界表（`s_board_live_json_02_16_board_path_for_settings_boundaries`，#152 審查 N-4、#154 審查 N-1）**

| # | 根目錄 | 完整路徑 | 要存的值 | 守住什麼 |
|---|---|---|---|---|
| 1 | `/work/repo/` | `/work/repo/docs/board.json` | `docs/board.json` | 根目錄結尾有 `/` |
| 2 | `D:\work\repo\` | `D:\work\repo\docs\board.json` | `docs/board.json` | 根目錄結尾有 `\` |
| 3 | `/work/repo` | `/work/repo2/docs/board.json` | 原字串 | 共用字串前綴的兄弟資料夾 |
| 4 | `D:\work\repo` | `D:\work\repo2\docs\board.json` | 原字串 | 同上，Windows 寫法 |
| 5 | `\\server\share\repo` | `\\server\share\repo\docs\board.json` | `docs/board.json` | UNC 根目錄 |
| 6 | `\\server\share\repo` | `\\server\share\repo2\board.json` | 原字串 | UNC 的兄弟資料夾 |
| 7 | `/work/repo` | `/work/repo` | 原字串 | 路徑等於根目錄 |
| 8 | `/work/repo` | `/work/repo/` | 原字串 | 根目錄後面沒有東西 |
| 9 | `/` | `/docs/board.json` | 原字串 | `/` 不是專案資料夾 |
| 10 | 空白 | `/docs/board.json` | 原字串 | 沒有根目錄 |
| 11 | `D:/Work/Repo` | `d:\work\repo\docs\board.json` | `docs/board.json` | Windows 規則：不分大小寫、`\` 和 `/` 相同（N-2 已知限制，見 03 §4） |
| 12 | `D:/work/repo/` | `D:\work\repo/docs\board.json` | `docs/board.json` | 根目錄和路徑各自混用 `\` 和 `/` |
| 13 | `\\?\D:\work\repo` | `\\?\D:\work\repo\docs\board.json` | `docs/board.json` | 兩邊都有 `\\?\` |
| 14 | `\\?\D:\work\repo` | `D:\work\repo\docs\board.json` | 原字串 | 只有根目錄有 `\\?\`：字串比對不算在底下，存完整路徑一樣指向正確的檔案 |
| 15 | `D:\work\repo` | `\\?\D:\work\repo\docs\board.json` | 原字串 | 只有路徑有 `\\?\`：同上 |
| 16 | `D:\` | `D:\docs\board.json` | `docs/board.json` | 磁碟根當專案根目錄 |
| 17 | `/work/İ` | `/work/İ/docs/board.json` | `docs/board.json` | 非 ASCII 根目錄 |
| 18 | `/work/İ` | `/work/i̇/docs/board.json` | 原字串 | `İ` 小寫後是 `i̇`，位元組長度會變；不 panic，字串不同就不算在底下 |
| 19 | `/work/ab` | `/work/aaİ/board.json` | 原字串 | 根目錄長度落在多位元組字元中間：`str::get` 回傳 `None`，不 panic |

- 邊界表在 main 上就是 Green，是保護性測試，防止 ⑨ 的改動弄壞既有判斷（例如改用會 panic 的字串切片）。
- 02-17 表的第 8～10 列：去掉根目錄之後的部分以分隔符開頭，用 `/` 切開後第一段是空的。如果存成 `/docs/board.json`，下次 `resolve_board_path_under_root` 在 Windows 會把它接到磁碟根（`D:\docs\board.json`），在其他系統它本身就是完整路徑，都會讀到根目錄外的檔案（#154 審查 B-2）。
- 只比對「剛好是 `..`」的片段和「第一段是空的」，所以保護性的 5 種要維持相對路徑。
- `<root>/docs/../board.json` 其實在根目錄裡，也存完整路徑：不整理 `..` 是 03 §4 的決定，存完整路徑一樣指向正確的檔案。
- 沒有介面實測：路徑欄位 `#board-path-input` 是 hidden，UI 上做不出這些路徑；實機只會走手動編輯 `host-settings.json`，IPC 測試已經涵蓋這條路（第 2 種）。

### 4.4 ⑩ FIX-04：專案底下寫法不同的自訂路徑經 IPC 原樣讀取（03-1，2026-12-05 補，PD-BOARD-LIVE-JSON-PREPROD-06）

- 測試在 [06-tdd-red-fix-spelling.patch](06-tdd-red-fix-spelling.patch) 的 `commands.rs` hunk，接在 `board_live_json_ipc_tests` 模組最後（§4.2 的測試之後），用 §4.1 的 `setup_at`、`board_with`、`load`、`norm`。

| 情境 | 測試 | 設定 | 斷言與預期值 |
|---|---|---|---|
| 03-1 | `s_board_live_json_03_1_custom_path_under_root_is_read_through_ipc` | 根目錄自己的 `docs/board.json` 放 1 張卡，存的自訂路徑放 2 張卡，請求不帶路徑，`persist_path = true`。2 種（根目錄, 存的值）：Windows 是 (`D:\work\Ä`, `D:\work\ä\sub\docs\board.json`)、(`D:\work\repo`, `D:\work\.\repo\sub\docs\board.json`)；其他系統是 (`/work/Ä`, `/work/ä/sub/docs/board.json`)、(`/work/repo`, `/work/./repo/sub/docs/board.json`) | 每一種都 `status = ok`；2 張卡；`path` 等於存的值；`message = 已載入 2 張卡（資料時間 2026-11-29T10:00:00+08:00）`；存回的值把 `\` 換成 `/` 後，第 1 種是 `sub/docs/board.json`，第 2 種是存的值本身 |

- 存回的值是 02-16 的既有行為，這張卡不改：`board_path_for_settings` 用 Unicode 小寫比對前綴，所以第 1 種存成相對路徑；第 2 種的 `.` 讓字串前綴對不上，存完整路徑，一樣指向同一個檔案（03 §4「規則 3 的路徑比對鍵」：`commands.rs` 的比對錯判是安全的方向）。
- 只放兩種，因為其他寫法在 IPC 層走的是同一條路；`\\?\` 在其他系統上不是完整路徑，`resolve_board_path_under_root` 會把它接到根目錄底下，放進 IPC 測試會跟平台有關。完整的寫法清單由 §3.2 的單元測試守住。
- 沒有介面實測，理由跟 §4.3 相同：路徑欄位是 hidden，這些寫法只有手動編輯 `host-settings.json` 才會出現，IPC 測試已經涵蓋「設定裡存的值」這條路。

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
- 2026-12-03（PREPROD-04）：02-12 改成只說「指向」之後，這個 UI 測試不用改，仍然有效。存成什麼樣子由 §4.1 的 IPC 測試 `s_board_live_json_02_16_persisted_path_is_relative_to_project_root` 負責。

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
| U-7 | 02-2、02-5、02-12、02-16 | ⑥；⑦ 依修訂重跑 | 同 U-2；看板出現後關閉 App，打開 `host-settings.json` | （2026-12-03 修訂）`board_path` 是 `docs/board.json`；再重開一次 App，看板照常顯示，`board_path` 不變。⑥ 在 #146 是依修訂前的預期「開頭是專案根目錄、結尾是 `/docs/board.json`」驗過的，那份紀錄不改。 |
| U-8 | 01-5、02-11 | ⑥ | 同 U-3 | 同 U-3；狀態列包含同一段「找不到看板檔案：…missing.json」；沒有出現「已載入本機看板投影」 |
| U-9 | 02-13、02-10 | ⑥ | 先照 U-2 把 `board_path` 改成舊預設，再把 `host-settings.json` 設成唯讀（檔案內容 → 內容 → 唯讀），重開 App。做完要把唯讀取消。 | 看板照常顯示，卡片數跟 U-1 相同；toast 顯示「已載入本機看板投影」；狀態列包含「已載入 <N> 張卡（資料時間 …）；看板路徑沒有存回設定：」和寫入失敗的原因；關掉 App 後 `host-settings.json` 的 `board_path` 仍是舊值。如果系統在唯讀下仍然寫入成功，這一步記為 N/A 並附上截圖，02-13 改由 §4 的整合測試證明。 |
| U-10 | 02-14、02-16 | ⑦；⑧ 重跑 | 準備專案 B（見下方）。1. 用 OPEN 綁定 AIAD repo（專案 A），看板出現後關閉 App。2. 重開 App，確認看板是 A 的。3. 用 OPEN 換到專案 B。4. 關閉 App，打開 `host-settings.json`。5. 再重開 App。 | 第 3 步：工項表只有 B 的 2 張卡（`U10-1`、`U10-2`），沒有 A 的卡；toast 顯示「已載入本機看板投影」；載入完成當下狀態列包含「已載入 2 張卡（資料時間 2026-12-03T00:00:00+08:00）」（之後可能被場景訊息蓋掉，見 02-10 註解）。第 4 步：`board_path` 是 `docs/board.json`，`project_root` 是 B。第 5 步：看板仍是 B 的 2 張卡。修正前的錯誤結果是第 3 步顯示 A 的卡數。 |
| U-11 | 02-14 | ⑧ | 模擬 #144 留下的設定：關閉 App，把 `host-settings.json` 的 `project_root` 設成專案 B，`board_path` 設成 `<AIAD repo>\docs\board.json`（A 的完整路徑，用 `\`），存檔後開 App。看板出現後關閉 App，再打開 `host-settings.json`。 | 工項表只有 B 的 2 張卡；狀態列包含「已載入 2 張卡（資料時間 2026-12-03T00:00:00+08:00）」；關閉後 `board_path` 是 `docs/board.json`。只有 ⑦、沒有 ⑧ 時，這一步會顯示 A 的卡數。 |
| U-12 | 02-15 | ⑦ | 接在 U-10 之後（`board_path` 已經是 `docs/board.json`）。關閉 App，記下 `host-settings.json` 的修改時間，把它設成唯讀，重開 App。看板出現後關閉 App。做完要把唯讀取消。 | 看板照常顯示；狀態列是「已載入 2 張卡（資料時間 …）」，後面**沒有**「；看板路徑沒有存回設定：」；`host-settings.json` 的修改時間沒有變。 |

**U-10 到 U-12 用的專案 B**（2026-12-03 補）：
- 開一個新資料夾，例如 `%TEMP%\aiad-u10-b`，在裡面建 `docs\board.json`，內容如下：

```json
{"version": 1, "updatedAt": "2026-12-03T00:00:00+08:00", "items": [
  {"id": "U10-1", "title": "B project card 1", "light": "Green"},
  {"id": "U10-2", "title": "B project card 2", "light": "Yellow"}
]}
```

- 這個資料夾不需要是 Git repo。Git 投影顯示 NOT RUN 不影響這三步。
- 做完後把 App 綁回 AIAD repo。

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

**2026-12-03 再修訂（PD-BOARD-LIVE-JSON-PREPROD-04，BOOT-01 事後審查 B-1）**
- 原本的 U-7 只在同一個專案裡重開 App，所以抓不到「重開後換專案讀到上一個專案的看板」。新增 U-10（正常流程）和 U-11（#144 留下的舊設定），都要換到另一個真的有看板的專案。
- U-7 的預期改成 `board_path` 是 `docs/board.json`，由 ⑦ 依修訂重跑。⑥ 在 #146 的 U-7 結果是依當時的規格驗的，不回頭改。
- U-12 是審查 N-2 的實機驗證：路徑沒變就不寫設定檔。
- U-10 要用 OPEN 換專案，不能只重開 App，因為 B-1 只在換專案時出現。換專案後狀態列可能被場景訊息蓋掉，所以第 3 步以工項表和 toast 為主，狀態列只看載入完成當下。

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

**⑦ FIX-01、⑧ FIX-02 的 RED（2026-12-03，PD-BOARD-LIVE-JSON-PREPROD-04，基底 main `cc2236c3`）**
- 做法：在 `cc2236c3` 開一個臨時 detached worktree，Windows 本機執行，依序做下面幾步。產品程式的改動只用來確認 GREEN 可行，做完都已還原，臨時 worktree 也已刪除。
- 第 1 步，套用 [06-tdd-red-fix-ipc.patch](06-tdd-red-fix-ipc.patch)（`git apply --check` 在 main 上通過），在 `src-tauri` 跑 `cargo test --lib board_live_json_ipc_tests --no-fail-fast`：**14 個通過、2 個失敗**，失敗的就是 §4.1 新增的 2 個，都是斷言失敗，不是編譯錯誤。改寫斷言的 02-5 通過（保護性）。

| 測試 | 失敗訊息（節錄） |
|---|---|
| `s_board_live_json_02_16_persisted_path_is_relative_to_project_root` | `""／None 存回的路徑`：`left: "D:/work/repo/docs/board.json"`，`right: "docs/board.json"` |
| `s_board_live_json_02_15_unchanged_path_does_not_rewrite_settings` | `left: Some("已載入 3 張卡（…）；看板路徑沒有存回設定：port: io: disk locked")`，`right: Some("已載入 3 張卡（…）")` |

- 第 2 步，⑦ 的 GREEN 可行性：`commands.rs` 增加 25 行、刪除 3 行（一個字串比對用的正規化 helper、一個算出要存的值的 helper、存回那一段先比對再寫）。
- 第 3 步，在第 2 步的狀態上套用 [06-tdd-red-fix-stale.patch](06-tdd-red-fix-stale.patch)（patch 就是在「main 套用 fix-ipc patch」之上產生的）：
  - `cargo test -p sgenaxis-host board_path_tests --no-fail-fast`：6 個通過、1 個失敗。失敗的是 `s_board_live_json_02_14_saved_default_of_any_project_uses_board_json`：`"/work/repo_a/docs/board.json" under "/work/repo"`，`left: "/work/repo_a/docs/board.json"`，`right: "docs/board.json"`。保護性的 `s_board_live_json_02_14_other_paths_still_kept` 通過。
  - `src-tauri` 的 `cargo test --lib board_live_json_ipc_tests --no-fail-fast`：16 個通過、1 個失敗。通過的 16 個包含 ⑦ 的 02-15、02-16、改寫的 02-5，以及 02-13，所以第 2 步的 ⑦ 實作是 GREEN。失敗的是 `s_board_live_json_02_14_switching_project_reads_new_project_board`：`"D:\\work\\repo_a\\docs/board.json"／None：要載入 B 的看板，不是 A 的`，`left: 5`，`right: 2`。這正是審查的 B-1：在 B 專案讀到 A 的 5 張卡。
- 第 4 步，⑧ 的 GREEN 可行性：`settings.rs` 增加 9 行（03 §4 規則 3）。`cargo test -p sgenaxis-host --lib` 130 個全部通過；`src-tauri` 的 `cargo test --lib` 289 個全部通過。
- 沒有跑的：`cargo clippy`、Linux 上的測試（CI 的 `tests` job 會跑）、實機 U-10 到 U-12。
- 這兩份 patch 只改 `commands.rs` 的測試模組和 `settings.rs` 的 `board_path_tests`，不碰 UI，不會跟 ⑥ 的 `board-live-boot.test.cjs` 衝突。

**⑨ FIX-03 的 RED（2026-12-03，PD-BOARD-LIVE-JSON-PREPROD-05，基底 main `19c39405`；同日依 #154 審查 B-2、N-1 改 patch 後重做）**
- 做法：在預製分支直接套用 [06-tdd-red-fix-dotdot.patch](06-tdd-red-fix-dotdot.patch)（就是從這份改動產生的），Windows 本機執行。確認完把 `commands.rs` 還原，分支上只留文件和 patch。
- 第 1 步，產品程式不動，在 `src-tauri` 跑 `cargo test --lib board_path_for_settings_tests --no-fail-fast`：**1 個通過、2 個失敗**，都是斷言失敗，不是編譯錯誤。通過的是保護性的邊界測試（19 種，包含 #154 審查 N-1 新增的 8 種）。

| 測試 | 失敗訊息（節錄） |
|---|---|
| `s_board_live_json_02_17_parent_segment_keeps_full_path` | 第 1 種 `"/work/repo" + "/work/repo/../other/board.json"`：`left: "../other/board.json"`，`right: "/work/repo/../other/board.json"` |
| `s_board_live_json_02_17_parent_segment_path_is_saved_in_full` | `""／Some("../other/board.json")`：`left: "../other/board.json"`，`right: "D:/work/repo/../other/board.json"` |

- 第 2 步，確認 B-2 的新案例自己也會失敗：只加上原本的 `..` 條件 `!rest.split('/').any(|seg| seg == "..")`，再跑一次：仍然 **1 個通過、2 個失敗**，這次失敗在 B-2 的案例，也是斷言失敗：
  - `..._keeps_full_path`：`left: "/docs/board.json"`，`right: "D:\\work\\repo\\\\docs\\board.json"`（Rust 的除錯輸出，實際字串是 02-17 表第 8 列）
  - `..._path_is_saved_in_full`：`left: "/docs/board.json"`，`right: "D:/work/repo//docs/board.json"`
- 第 3 步，GREEN 可行性：`board_path_for_settings` 的判斷多加兩個條件 `!rest.starts_with('/')`（第一段是空的）和 `!rest.split('/').any(|seg| seg == "..")`（`commands.rs` 增加 5 行、刪除 1 行）。`src-tauri` 的 `cargo test --lib`：**291 個全部通過**（main 的 288 個加上新的 3 個）。之後已還原。
- 第 4 步，跟 ⑧ 的 patch 疊加：在 main 上「先 dotdot 再 stale」「先 stale 再 dotdot」兩種順序，`git apply --check` 都通過。
- 沒有跑的：`cargo clippy`、Linux 上的測試（CI 的 `tests` job 會跑；測試裡的 Windows 寫法只用字串比對，Linux 上也會成立）。

**⑩ FIX-04 的 RED（2026-12-05，PD-BOARD-LIVE-JSON-PREPROD-06，基底 main `1a7fc6f1`，再確認 `c7d2fd5e`）**
- 做法：在預製分支直接套用 [06-tdd-red-fix-spelling.patch](06-tdd-red-fix-spelling.patch)（就是從這份改動產生的），Windows 本機執行。確認完把 `settings.rs`、`commands.rs` 還原，分支上只留文件和 patch。`1a7fc6f1` 到 `c7d2fd5e` 之間只改 UI 和 `board.json`，Rust 程式相同；patch 在 `c7d2fd5e` 上 `git apply --check` 通過。
- 第 1 步，產品程式不動：
  - `cargo test -p sgenaxis-host --lib board_path_tests`：**8 個通過、1 個失敗**，斷言失敗，不是編譯錯誤。失敗的是 `s_board_live_json_03_1_custom_path_under_root_kept_however_written`，第 1 種 `"C:\\w\\ä\\sub\\docs\\board.json" 在 "C:\\w\\Ä" 底下`：`left: "docs/board.json"`，`right: "C:\\w\\ä\\sub\\docs\\board.json"`（Rust 的除錯輸出）。保護性的 `s_board_live_json_03_1_saved_default_still_switches` 和既有 7 個都通過。
  - `src-tauri` 的 `cargo test --lib`：**292 個通過、1 個失敗**。失敗的是 `s_board_live_json_03_1_custom_path_under_root_is_read_through_ipc`：`"D:\\work\\Ä"／"D:\\work\\ä\\sub\\docs\\board.json"：要讀自訂的看板，不是根目錄的 docs/board.json`，`left: 1`，`right: 2`。這正是審查的 N-1：讀到根目錄自己的 1 張卡，還顯示成功。
- 第 2 步，逐列確認哪些是 Red：用暫時的列印測試對兩張表的每一列呼叫 `effective_board_path`。§3.2 保留表**第 1～11、13～16 列**在 main 上被換成 `docs/board.json`（Red），**第 12、17～21 列**原樣回傳（Green）；照舊換掉表 11 列都回傳 `docs/board.json`（Green）。列印測試已刪除。
  - 更正（2026-12-05，#171 獨立 TDD 驗證 TDD_FAIL AC-2）：第一版寫「第 1～16 列 Red」是錯的。我先跑列印測試，之後才把第 12 列從照舊換掉表移到保留表，沒有重跑。這次在最後的表上重跑，結果如上。
- 修訂（2026-12-05，#171 審查 N-4）：照舊換掉表加第 11 列（根目錄 `.`），patch 重新產生。重跑結果：host `board_path_tests` 仍是 8 passed／1 failed，src-tauri `cargo test --lib` 仍是 292 passed／1 failed，失敗的測試和訊息跟第 1 步相同。變異檢查：GREEN 草稿拿掉「根目錄不是完整路徑就什麼都不在底下」，`s_board_live_json_03_1_saved_default_still_switches` 會失敗。
- 第 3 步，GREEN 可行性：`settings.rs` 把規則 3 改成 03 §4「規則 3 的路徑比對鍵」（一個轉比對鍵的 helper 加上片段比對，約 30 行）。`cargo test -p sgenaxis-host --lib` **132 個全部通過**；`src-tauri` 的 `cargo test --lib` **293 個全部通過**。之後已還原。
  - 這一步抓到一個規格衝突，已在規格裡改掉：第一版的比對鍵把 `saved` 的空的片段和 `.` 也收掉，結果 02-17 的 `s_board_live_json_02_17_parent_segment_path_is_saved_in_full` 失敗（`<project_root>\\docs\board.json` 被當成這個專案的預設換掉，`找不到看板檔案：D:\work\repo\docs/board.json`）。所以規則改成「`saved` 有空的片段、`.` 或 `..` 就算自訂路徑」，只有根目錄的空的片段和 `.` 收掉。§3.2 的保留表第 12、13 列就是這個決定。
- 沒有跑的：Linux 上的測試（CI 的 `tests` job 會跑。單元測試只用字串；IPC 測試在其他系統用 `/work/Ä`、`/work/./repo` 這兩種寫法）、實機步驟（沒有，理由見 §4.4）。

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
| 兩者 | 01-1、01-5、02-1、02-2、02-5、02-10、02-11、02-12、02-13 | §6 U-6 到 U-9（介面實測） | ⑥ 驗收 | #144 |
| S-BOARD-LIVE-JSON-02 | 02-15、02-16（另改寫 02-5 的測試斷言，02-5 仍屬 ③） | §4.1，`06-tdd-red-fix-ipc.patch`（整合）；§6 U-7（修訂）、U-10、U-12 | ⑦ FIX-01 | — |
| S-BOARD-LIVE-JSON-02 | 02-14 | §3.1（單元）、§4.2（整合），`06-tdd-red-fix-stale.patch`；§6 U-11、重跑 U-10 | ⑧ FIX-02 | — |
| S-BOARD-LIVE-JSON-02 | 02-17（另加 02-16 的邊界測試，02-16 仍屬 ⑦） | §4.3 `board_path_for_settings_tests`（單元與整合），`06-tdd-red-fix-dotdot.patch`；沒有介面實測 | ⑨ FIX-03 | — |
| S-BOARD-LIVE-JSON-03 | 03-1 | §3.2 `board_path_tests` 的 2 個（單元）、§4.4 `board_live_json_ipc_tests` 的 1 個（整合），`06-tdd-red-fix-spelling.patch`；沒有介面實測 | ⑩ FIX-04 | — |
