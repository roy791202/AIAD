# 桌面 App 看板改讀 docs/board.json：工單（預製期步驟 7）

- 依據：
  - [03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)
  - [06-tdd.md](06-tdd.md)、[06-tdd-red.patch](06-tdd-red.patch)，Owner 於 2026-11-29 核准
- 狀態：**Owner 已核准（2026-11-29）**

## 1. 切法和 04 §4 預估的差異

04 §4 預估了 4 張 Task。套用切片規則、核對實際相依之後，改成 5 張：

1. **原本的 ① 和 ② 合成一張**（04 §4 已預留這個選項）。
   - 解析器一換成 board.json 格式，`git_board_sync.rs` 和 `m2_e2e_loop.rs` 裡的舊 HTML fixture 就會讀不出來，既有測試會失敗。
   - 所以 fixture 必須跟解析器在同一張卡裡改，否則 ① 沒辦法單獨合併。
   - 合起來共 5 個檔案、1 層，仍在上限內。
2. **`commands.rs` 拆成獨立一張。**
   - §4 的 IPC 測試，包含 S-01 的 01-1、01-4、01-5、01-7、01-9，都是在「沒有存路徑」的情況下載入，所以要先有新的預設路徑（S-02）才能轉 Green。
   - 因此 `commands.rs` 的提示文字不能留在 S-01 的卡裡。整個 `commands.rs` 的改動集中成一張卡，掛在 S-02，`scenarioIds` 同時列出兩個 Story 的情境。
3. **原本的 ③ 拆成 host 路徑規則、IPC、UI 三張。**
   - 原本的 ③ 跨 host、API、渲染三層，共 6 個檔案，超過上限。

目前的 App 已經讀不到看板，因為 `docs/PROJECT-BOARD.html` 已經不存在。所以每張卡合併後，App 的可見行為只會變好或維持不變，不會出現新的退步。

## 2. 總覽

| # | ID | 標題 | Story | 層級 | 相依 | 工時 |
|---|---|---|---|---|---|---|
| ① | PD-BOARD-LIVE-JSON-HOST-01 | host 解析 board.json 與錯誤分類 | S-01 | 應用層（sgenaxis-host） | 無 | 4 h |
| ② | PD-BOARD-LIVE-JSON-PATH-01 | host 預設路徑與舊設定切換規則 | S-02 | 應用層（sgenaxis-host） | 無 | 1.5 h |
| ③ | PD-BOARD-LIVE-JSON-IPC-01 | IPC 載入看板改用新路徑與訊息 | S-02 | API 層（src-tauri） | ①、② | 3 h |
| ④ | PD-BOARD-LIVE-JSON-UI-01 | UI 預設值改成 docs/board.json | S-02 | 渲染層（ui） | ③ | 1 h |
| ⑤ | PD-BOARD-LIVE-JSON-TOOLS-01 | 驗證工具與 fixture 改成 board.json | S-02 | 工具（tools、fixtures） | ① | 1.5 h |
| ⑥ | PD-BOARD-LIVE-JSON-BOOT-01 | UI 開機載入看板：存回路徑、顯示 host 訊息 | S-02 | 渲染層（ui） | ③（建議排在 ④ 之後） | 1.5 h |
| ⑦ | PD-BOARD-LIVE-JSON-FIX-01 | IPC 存回相對路徑，路徑沒變不寫設定 | S-02 | API 層（src-tauri） | ③、⑥（都已合併） | 2 h |
| ⑧ | PD-BOARD-LIVE-JSON-FIX-02 | host 認得別的專案留下的完整預設路徑 | S-02 | 應用層（sgenaxis-host） | ⑦ | 1.5 h |
| ⑨ | PD-BOARD-LIVE-JSON-FIX-03 | 含 `..` 片段的看板路徑存完整路徑 | S-02 | API 層（src-tauri） | ⑦（已合併） | 1 h |
| ⑩ | PD-BOARD-LIVE-JSON-FIX-04 | host 規則 3 用路徑比對鍵，專案底下寫法不同的自訂路徑原樣讀取 | S-03 | 應用層（sgenaxis-host） | ⑧（已合併） | 1.5 h |

- 合計 15 小時，不含 PR 驗收（⑦、⑧ 補卡前是 9 小時，PREPROD-04 補 3.5 小時，PREPROD-05 補 1 小時，PREPROD-06 補 1.5 小時）。
- 合併順序：① 和 ② 可以同時做 → ③ → ④ → ⑥；⑤ 在 ① 合併後任何時候都可以做。
- ⑥ 是 2026-12-01 補的卡（Owner 指示「Add a UI card」）。
  - ③ 的 PR #136 驗收時，原本的 U-1、U-2 在實機上不成立。原因在 UI 開機路徑，不在 `commands.rs`，原本 5 張卡都沒有涵蓋。
  - Owner 選擇補卡，而不是降低 U-1、U-2 的預期。所以 06 §6 把 U-1、U-2 拆開：IPC 層能驗的部分留在 ③，toast、host 訊息、存回新路徑移到 ⑥，成為 U-6 到 U-8。
- 合併順序（2026-12-01 起）：#136（③）→ #135（④，需要 rebase）→ ⑥。⑥ 硬性相依的只有 ③。
- 2026-12-01 再補（PD-BOARD-LIVE-JSON-PREPROD-03，Owner 原話「改 #136 仍回傳看板」）：
  - PREPROD-02 的高階審查發現（B-1），路徑存不回設定時，`commands.rs` 的 `?` 會把已經讀到的看板一起丟掉，UI 顯示空板。⑥ 讓每次開機都會存路徑，所以這種狀況每次開機都會發生。
  - 修正放在 ③：新增情境 02-13，看板照常回傳，`message` 帶上警告。
  - **#136 要先實作 02-13，才能重驗**。⑥ 仍然只硬性相依 ③，不用改切片範圍，因為警告就在 `message` 裡。
- 2026-12-03 再補（PD-BOARD-LIVE-JSON-PREPROD-04，Owner 選擇用預製期規格卡修正，不回滾 #144）：
  - ⑥（#144，已合併）的事後高階審查發現 B-1：綁 A → 重開 App → OPEN 換到 B，載入的是 A 的看板而且顯示成功。根因在 02-12 和 03 §4 的規格：存回設定的是完整路徑，不是 ⑥ 的開發者偏離規格。
  - 修法見 03 §4（規則 3、存回設定的值）與 §5 情境 5。新增情境 02-14、02-15、02-16；02-5、02-12 改成只說存回的路徑「指向」哪個檔案（措辭修訂，仍是 Green）。
  - 切成兩張，依序合併：
    - ⑦ FIX-01（`commands.rs`）：存回相對路徑、路徑沒變就不寫。合併後新寫入的值都是相對路徑，而且只要在原專案開過一次，#144 留下的完整路徑就會被換掉。
    - ⑧ FIX-02（`settings.rs`）：讀的時候認得 #144 留下的、別的專案的完整預設路徑。處理「已經換到 B，設定裡還是 A 的完整路徑」這個狀態。
  - ⑦ 單獨合併就比現在好，不會出現新的退步；⑧ 合併後 B-1 才完全解決。
  - #144、#146、#148 都不改。⑥ 的 UI 測試 `s_board_live_json_02_12_startup_load_asks_host_to_persist_path` 仍然有效，因為 UI 的行為沒變。
- 2026-12-03 再補（PD-BOARD-LIVE-JSON-PREPROD-05，Owner 指示開預製卡處理 #152 獨立高階審查的 N-1、N-2）：
  - N-1：⑦（#152）的「在底下」只比對字串前綴，`<project_root>/../other/board.json` 會存成 `../other/board.json`，換專案後指向新專案旁邊的資料夾。修規則：含 `..` 片段就存完整路徑（03 §4「存回設定的值」第 1 點、`..` 片段的理由），新增情境 02-17，由 ⑨ FIX-03 實作。
  - N-2：比對採 Windows 規則（不分大小寫、`\` 與 `/` 相同），在大小寫敏感的檔案系統上會誤判。記成已知限制（03 §4「比對方式是 Windows 規則」），不新增情境，也沒有工單。
  - N-4：路徑邊界的直接單元測試（結尾分隔符、共用前綴的兄弟資料夾、UNC、等於根目錄、`/` 根）一起放進 ⑨ 的 TDD 封包（06 §4.3），在 main 上就是 Green，屬保護性測試。
  - 同日依 #154 獨立高階審查（REQUEST CHANGES，Owner 指示交給作者修）：
    - B-2：根目錄後面緊接分隔符（第一段是空的）也會讀到根目錄外的檔案，規則改成「第一段是空的，或任何一段剛好是 `..`，就存完整路徑」，02-17 與 patch 一併補案例。
    - N-1：邊界表補 `\\?\`、磁碟根、混用分隔符、非 ASCII，都是保護性測試。
  - ⑨ 跟 ⑧ 互不相依，可以任意順序合併：⑨ 的測試放在新的測試模組 `board_path_for_settings_tests`，位置在 `board_live_json_ipc_tests` 之前，不碰 ⑧ 的 patch 追加的那幾行。⑨ 的產品改動只在 `board_path_for_settings`，⑧ 不碰它。
- 2026-12-05 再補（PD-BOARD-LIVE-JSON-PREPROD-06，Owner 選擇修 #156 獨立高階審查的 N-1，不只記成限制）：
  - N-1：⑧（#156）的規則 3 判斷「在專案底下」只比對字串前綴、只轉 ASCII 小寫。專案底下的自訂完整路徑寫法跟根目錄不同（非 ASCII 大小寫、`\\?\`、`.`、兩個分隔符）時，會被當成別的專案的預設，改讀根目錄的 `docs/board.json`，還顯示成功。修法見 03 §4「規則 3 的路徑比對鍵」。
  - N-2：根目錄是 `/` 時規則 3 永遠認為「不在底下」。片段比對一起涵蓋，不另外記限制。
  - N-3：`settings.rs` 的 `effective_board_path` 文件註解沒寫規則 3、`commands.rs` 呼叫端的註解過時。放進 ⑩ 的「要做的事」，只改註解。
  - S-02 已經 Done（#160 驗收、#162 結案），看板規則和 `validate-board.ps1` 不允許 Done 的 Story 掛 Red 的情境，所以開新的 Story S-BOARD-LIVE-JSON-03（04 §2），情境 03-1，由 ⑩ FIX-04 實作。S-02 的 `.feature` 和卡片都不改。
  - ⑩ 只相依已合併的 ⑧，跟其他卡都沒有衝突。
- 共用檔案：
  - `lib.rs`：① 移除 `extract_snapshot_json` 的 re-export，② 新增 `effective_board_path` 的 re-export。兩者改的是不同行；後合併的那張 rebase 時再處理。
  - `tests/test_board_live_json_02.py`：④ 只放 02-8，⑤ 只放 02-9。先合併的那張建立檔案，連同 patch 裡的檔頭（import、`ROOT`、`FIXTURE_BOARD`）一起放；後合併的那張只補上自己的測試。

## 3. 共用規則（每張都適用）

**TDD 封包**
- 測試從 [06-tdd-red.patch](06-tdd-red.patch) 取出屬於自己這張的部分套用，不另外重寫。
- 不可以修改斷言或預期值，也不可以加 skip 或 ignore。覺得情境有錯，就回報 `SPEC_CONFLICT` 並停下。
- 開工時先跑一次自己這張的測試，記下 RED 的結果，再開始實作。

**保護的檔案（每張都不可以改）**
- `docs/board.json`：唯讀，只能拿來讀。
- `docs/bdd/S-BOARD-LIVE-JSON-0*.feature`、`docs/product-plan/board-live-json/*`
- `.ai-hooks/**`、`.github/**`
- 別張卡的檔案範圍

**完成定義（每張共通）**
1. 這張卡的 `scenarioIds` 對應的測試全部 Green。
2. 既有測試全部仍然 Green：
   - `apps/sgenaxis-desktop` 底下跑 `cargo test --workspace`
   - `apps/sgenaxis-desktop/src-tauri` 底下跑 `cargo test --lib`
   - repo 根目錄跑 `python -m pytest tests -q`
3. `cargo clippy` 沒有新增警告。
4. CI 的 4 個檢查都是 SUCCESS：`guard`、`tests`、`lint + test subset`、`rust-windows`。
5. PR 描述列出：涵蓋的情境、RED 和 GREEN 的指令與結果、移除的測試和取代它的新測試（只有 ① 有）。
6. 卡片標成 `READY_FOR_TDD`，交給獨立的驗證代理。開發代理不可以自己驗收。

## 4. 工單內容

### ① PD-BOARD-LIVE-JSON-HOST-01：host 解析 board.json 與錯誤分類

- **所屬**：Epic PRODUCT-WIRE-20261024 → Story S-BOARD-LIVE-JSON-01
- **層級**：應用層（`sgenaxis-host`），單元測試加 E2E 測試
- **scenarioIds**：S-BOARD-LIVE-JSON-01-1 到 01-12
- **TDD 封包**：06-tdd.md §2、§5 的 01-11、01-12；patch 中 `board_live.rs`、`git_board_sync.rs`、`m2_e2e_loop.rs` 的 hunk
- **允許修改的檔案**（5 個）：
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/board_live.rs`
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/error.rs`
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/lib.rs`：只動 board_live 的 re-export 那一行
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/git_board_sync.rs`：只動 `#[cfg(test)]` 裡的 fixture 和新測試
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/tests/m2_e2e_loop.rs`
- **要做的事**：
  1. 解析：依 03 §3 讀 `items[]`。`light` 轉成 zone，未知值一律 gray；略過無法使用的 id；缺 title 時用 `(untitled)`；`version` 可以是數字、字串或 null。
  2. 錯誤：依 03 §3 新增 `HostError::BoardLoad(BoardLoadError)`，Display 輸出 02 §3 S4 到 S6 的中文文字。既有的 `HostError::Board(String)` 保留。
  3. 公開 API 不變：`load_board_file`、`parse_board_snapshot`、`BoardSnapshot`、`SnapshotTask`。移除 `extract_snapshot_json`，以及 `lib.rs` 裡它的 re-export。
  4. 移除舊 HTML 格式的 6 個測試（06 §2 有清單），保留 `empty_path_errors`。
  5. fixture 改成 board.json 格式（06 §5）：
     - `git_board_sync.rs` 的 `BOARD_PATH`、`MINI_BOARD`，以及 `parse_error_classified_as_board` 用的壞檔
     - `m2_e2e_loop.rs` 的 `BOARD_PATH`、`MINI_BOARD`
     - 移除 `m2_e2e_std_board_load_or_not_run`，改由 01-11 取代
- **不用改的地方**：`git_board_sync.rs` 的 `map_board` 已經有 `other => SyncFailKind::Board(other.to_string())`，新的錯誤種類會自動歸到 Board，不需要調整。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test -p sgenaxis-host s_board_live_json` 全部 Green，01-11 的耗時少於 1 秒。
  - 既有測試的斷言沒有被修改。
- **合併後 App 的狀態**：預設路徑還是舊的，看板仍然顯示「找不到看板檔案」。這跟合併前一樣，不算退步。
- **工時**：4 小時

### ② PD-BOARD-LIVE-JSON-PATH-01：host 預設路徑與舊設定切換規則

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：應用層（`sgenaxis-host`），單元測試
- **scenarioIds**：S-BOARD-LIVE-JSON-02-1、02-2、02-4、02-7、02-8（host 的部分）
- **TDD 封包**：06-tdd.md §3；patch 中 `settings.rs` 的 hunk 和 `lib.rs` 的 `effective_board_path` re-export
- **允許修改的檔案**（2 個）：
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/settings.rs`
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/lib.rs`：只加 `effective_board_path` 的 re-export
- **要做的事**：
  1. 新增 `effective_board_path(saved, project_root) -> String`，依 03 §4 的 Q3 規則實作：
     - 空白一律回傳 `docs/board.json`。
     - 舊預設值回傳 `docs/board.json`：相對路徑，或 `<project_root>` 加上 `docs/PROJECT-BOARD.html`。比對前去掉前後空白，不分 `\` 和 `/`，也不分大小寫。
     - 其他路徑原樣回傳。
  2. 只能用字串比對，不可以用 `Path::is_absolute`，因為 Windows 寫法在 Linux 上也要通過（06 §7）。
  3. `DEFAULT_BOARD_PATH_HINT` 改成 `docs/board.json`。
  4. 網路位址照樣要被拒絕：`validate()` 的既有規則不可以放寬（02-7）。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test -p sgenaxis-host board_path_tests` 全部 Green。
  - 保護性測試 02-4、02-7 仍然 Green。
- **合併後 App 的狀態**：還沒有任何呼叫端，App 行為不變。
- **工時**：1.5 小時

### ③ PD-BOARD-LIVE-JSON-IPC-01：IPC 載入看板改用新路徑與訊息

- **所屬**：Story S-BOARD-LIVE-JSON-02。另外也涵蓋 S-01 中 IPC 部分的情境，理由見 §1 第 2 點。
- **層級**：API 層（`src-tauri`），整合測試加介面實測
- **scenarioIds**：
  - S-01：01-1、01-4、01-5、01-7、01-9
  - S-02：02-1 到 02-6、02-8（IPC 的部分）、02-13（2026-12-01 補）
- **TDD 封包**：06-tdd.md §1 的測試接縫、§4、§6 U-1 到 U-5；patch 中 `commands.rs` 的兩個 hunk（接縫抽取和 `board_live_json_ipc_tests`）；02-13 的 2 個測試在 [06-tdd-red-persist.patch](06-tdd-red-persist.patch)
- **允許修改的檔案**（1 個）：`apps/sgenaxis-desktop/src-tauri/src/commands.rs`，只動 `load_local_board`、`resolve_board_path_under_root`、新的 `load_local_board_core`，以及測試模組
- **保護的範圍**：`commands.rs` 裡其他所有 command、`dto.rs`、`dispatch.rs`。只改註解也不行。
- **要做的事**：
  1. 套用接縫：先抽出 `load_local_board_core`。上鎖順序不變：先鎖 host root，dispatch 只短暫上鎖。
  2. `resolve_board_path_under_root` 的預設值改成 `docs/board.json`。
  3. 決定路徑之前，先把「請求帶的路徑，或存的路徑」交給 `effective_board_path`。
  4. 成功時才存路徑（02-5、02-6），存的是換過之後的新路徑。
  5. message 依 02 §3 改成：
     - S2：`已載入 <N> 張卡（資料時間 <updatedAt>）`
     - S3：`看板沒有卡片：<path>`
     - 錯誤：直接用 host 錯誤的文字，不加 `board:` 前綴
  6. `write_back` 維持 `false`。
  7. （2026-12-01 補，02-13）存路徑失敗時不回傳 `Err`：
     - 照常回傳看板，`status` 照常是 `ok` 或 `empty`。
     - `message` 是第 5 點的 S2 或 S3 原文，後面接 `；看板路徑沒有存回設定：<寫入錯誤的文字>`。
     - 做法見 03 §5 情境 4。不新增 DTO 欄位，`dto.rs` 仍然受保護。
     - 讀檔失敗的分支不變，仍然不存路徑（02-6）。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test --lib board_live_json_ipc_tests`（在 `src-tauri`）全部 Green，包含 02-13 的 2 個測試。
  - 驗證代理依 06 §6 跑 U-1 到 U-5，每步都要截圖。依 2026-12-01 修訂，U-1、U-2 只驗 IPC 層：卡片數正確，舊路徑有換掉。toast、host 訊息、存回新路徑由 ⑥ 的 U-6 到 U-8 驗收，見 §2。
- **合併後 App 的狀態**：開啟 AIAD repo 就看得到大約 380 張卡。這是使用者第一次看到改善。
- **工時**：3 小時

### ④ PD-BOARD-LIVE-JSON-UI-01：UI 預設值改成 docs/board.json

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：渲染層（`ui`），靜態測試
- **scenarioIds**：S-BOARD-LIVE-JSON-02-8（UI 的部分）
- **TDD 封包**：06-tdd.md §5 的 `test_s_board_live_json_02_8_ui_defaults_are_board_json`
- **允許修改的檔案**（3 個）：
  - `apps/sgenaxis-desktop/ui/app.js`：只動 5 處預設值，在 2037、16115、16124、16128、16458 行附近
  - `apps/sgenaxis-desktop/ui/index.html`：只動 `#board-path-input` 的 `value`
  - `tests/test_board_live_json_02.py`：只加 02-8，規則見 §2「共用檔案」
- **保護的範圍**：`app.js` 的其他邏輯、`ui/review-results/**`（歷史證據，不改）
- **這張的完成定義**：共通完成定義之外，再加上：
  - `python -m pytest tests/test_board_live_json_02.py -k 02_8` Green。
  - 驗證代理重跑 U-1，確認畫面上的預設路徑是 `docs/board.json`。
- **工時**：1 小時

### ⑤ PD-BOARD-LIVE-JSON-TOOLS-01：驗證工具與 fixture 改成 board.json

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：工具（`tools`、`fixtures`），靜態測試
- **scenarioIds**：S-BOARD-LIVE-JSON-02-9
- **TDD 封包**：06-tdd.md §5 的兩個 02-9 測試
- **允許修改的檔案**（5 個）：
  - `tools/verify/seed_default_data.py`：`BOARD` 常數、說明文字和輸出文字
  - `tools/harness/portable/mock_tauri_bridge.js`：只動 `board_path`
  - `fixtures/sgenaxis-verify-default/board.json`：新增，內容是 board.json 格式，至少 3 張卡，燈號各不相同
  - `fixtures/sgenaxis-verify-default/PROJECT-BOARD.html`：刪除
  - `tests/test_board_live_json_02.py`：只加 02-9，規則見 §2「共用檔案」
- **保護的範圍**：`fixtures/sgenaxis-verify-default/` 底下的其他檔案（README 沒有提到舊檔名，不用改）
- **這張的完成定義**：共通完成定義之外，再加上：
  - `python -m pytest tests/test_board_live_json_02.py -k 02_9` Green。
  - 在 repo 裡搜尋 `PROJECT-BOARD.html`，`tools/verify`、`tools/harness`、`fixtures/sgenaxis-verify-default` 底下都沒有結果。
  - 不執行 `seed_default_data.main()`，因為它會寫入 `%LOCALAPPDATA%`。
- **工時**：1.5 小時

### ⑥ PD-BOARD-LIVE-JSON-BOOT-01：UI 開機載入看板，存回路徑並顯示 host 訊息

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：渲染層（`ui`），UI 行為測試（node）加介面實測
- **scenarioIds**：S-BOARD-LIVE-JSON-02-10、02-11、02-12
  - 2026-12-01 修訂：原本掛 02-1、02-5，但這兩個情境的 IPC 部分已經由 ③ 負責。⑥ 改掛自己的 3 個情境，Story 的追溯才不會重複。
- **TDD 封包**：
  - 06-tdd.md §5.1 的 5 個測試，檔案 `apps/sgenaxis-desktop/ui/board-live-boot.test.cjs`，patch 是 [06-tdd-red-boot.patch](06-tdd-red-boot.patch)
  - 06 §6 的 U-6 到 U-8
- **為什麼要補這張**：App 開機和綁定專案時走的是 `wireBootLoadProjections`，不是手動載入。手動載入按鈕 `#btn-load-local-board` 是 hidden，所以使用者實際上只會走開機這條路。目前開機時：
  - 用 `persist_path: false` 載入，舊路徑換成新路徑後不會存回設定（原 U-2 不成立）。
  - 成功時 `#board-live-status` 是 UI 自己組的「已載入 N 工項 — 路徑」，不是 host 的 S2 訊息；也不跳 toast（原 U-1 不成立）。
  - `#board-live-status` 是 `visually-hidden`，實機上讀不到。狀態列顯示的是 `wire-boot (boot) → load_local_board＋…`，看不到 host 的結果。
- **相依**：
  - ③ IPC-01（#136）必須先合併。host 的 message 文字、`effective_board_path`、成功才存路徑都在 ③。
  - 建議排在 ④ UI-01（#135）之後合併。④ 改的是預設值（`boardPathFromInput`、`prefBoardPath` 等），不在 ⑥ 的切片範圍內，所以沒有文字衝突。但 ④ 先上線，U-6 看到的預設路徑才會跟 02 §1 一致。
- **允許修改的檔案**（2 個）：
  - `apps/sgenaxis-desktop/ui/app.js`：只能改兩段。
    - 從 `async function wireBootLoadProjections(` 到 `/** Bind seam for OPEN` 註解之前。
    - 從 `async function cmdLoadLocalBoard(` 到 `async function cmdUpsertTask(` 之前。
    - 要新增 helper 的話，必須放在這兩段裡面，因為 §5.1 的測試只會載入這兩段。
  - `apps/sgenaxis-desktop/ui/board-live-boot.test.cjs`：新增，內容就是 patch，不可以修改。
- **保護的範圍**：
  - `app.js` 的其他部分，包括 `toast`、`setStatus`、`setBoardLiveStatus`、`showBoardError`、`boardPathFromInput`、Git 投影，以及 `quiet` 對「已自動載入看板＋Git 投影」這個 toast 的作用。
  - `index.html`（不新增元素，不改 `#board-live-status` 的 class）。
  - `commands.rs`、`tests/test_board_live_json_02.py`、`ui/review-results/**`。
- **要做的事**：
  1. 開機和綁定載入時帶 `persist_path: true`。`path` 原樣送出，由 host 換成新路徑，而且只在成功時存（③ 的 02-5、02-6）。UI 不自己改路徑，也不自己寫設定。
  2. `ok`、`empty`、`error` 三種結果，`#board-live-status` 都直接顯示 host 回傳的 `result.message`，不再自組文字。手動載入 `cmdLoadLocalBoard` 也一樣。
  3. 開機和綁定的 toast：
     - `ok`：「已載入本機看板投影」
     - `empty`：「本機看板為空」
     - `error`：維持現有的 `showBoardError(message)`，toast 內容就是 host 的訊息
     - 這些 toast 不受 `quiet` 影響。
  4. 狀態列 `#status-msg` 要包含 host 的 `message`，讓實機可以驗證。例如 `wire-boot (boot) → 看板：<message>＋git_workbench_summary`，格式可以自己決定，但 message 要原文出現。
     - message 可能帶有 ③ 02-13 的警告 `；看板路徑沒有存回設定：…`。要整段原文顯示，不可以截斷或拿掉警告。
  5. 錯誤和契約違規的處理不變：工項表清空、`write_back` 違規時擋下。
- **這張的完成定義**：共通完成定義之外，再加上：
  - 在 `apps/sgenaxis-desktop` 跑 `node --test ui/*test.cjs`，全部 Green，包含 §5.1 的 5 個測試。
  - 驗證代理依 06 §6 跑 U-6 到 U-9，並重跑 U-3。每一步都要截圖，狀態列要截得到。
- **派工時注意**（2026-12-01 補，審查 N-4）：看板上 BOOT-01 的第一則 note 已經過時。它寫的允許檔案和情境，已經被第二則 note 和本節取代。派工指示要寫明「以 07 §4 ⑥ 為準」。
- **合併後 App 的狀態**：
  - 開 App 會看到成功 toast，狀態列顯示「已載入 N 張卡（資料時間 …）」。
  - 舊設定在第一次成功載入後，會改存成 `<repo>/docs/board.json`。
  - 2026-12-03 註：這個完整路徑就是事後審查 B-1 的來源，由 ⑦、⑧ 修正。
- **工時**：1.5 小時

### ⑦ PD-BOARD-LIVE-JSON-FIX-01：IPC 存回相對路徑，路徑沒變不寫設定

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：API 層（`src-tauri`），整合測試加介面實測
- **scenarioIds**：S-BOARD-LIVE-JSON-02-15、02-16
  - 02-5 的測試斷言會被 patch 改寫成不限定寫法的「指向」（06 §4.1），修正前後都是 Green。02-5、02-12 仍掛在 ③、⑥，不重複列。
- **TDD 封包**：06-tdd.md §4.1；patch 是 [06-tdd-red-fix-ipc.patch](06-tdd-red-fix-ipc.patch)，基底 main `cc2236c3`；06 §6 的 U-7（修訂）、U-10、U-12
- **為什麼要補這張**：見 §2 的 2026-12-03 說明。02-12 原本要求存完整路徑 `<project_root>/docs/board.json`，換專案後會讀到上一個專案的看板（BOOT-01 事後審查 B-1）。
- **相依**：③ IPC-01（#136）、⑥ BOOT-01（#144），都已合併。
- **允許修改的檔案**（1 個）：`apps/sgenaxis-desktop/src-tauri/src/commands.rs`
  - 產品程式只動 `load_local_board_core` 裡「存回設定」那一段，可以在 `load_local_board_core` 附近新增一個私有 helper。
  - 測試模組 `board_live_json_ipc_tests` 的改動就是 patch 的內容，套用後不可以再改。patch 會改寫既有的 02-5 測試斷言（「存的值結尾是完整路徑」→「存的值組回完整路徑後指向同一個檔案」，06 §4.1），這是預製期依 02-5 的措辭修訂做的，不算開發代理削弱斷言。
- **保護的範圍**：`commands.rs` 裡其他所有 command、`resolve_board_path_under_root`、`resolve_bound_project_root`、`dto.rs`、`dispatch.rs`、`settings.rs`、`app.js`。只改註解也不行。
- **要做的事**（依 03 §4「存回設定的值」）：
  1. 要存的值：完整路徑在 `<project_root>/` 底下時，存相對路徑，用 `/` 分隔；不在底下時存完整路徑。判斷時 `\` 換成 `/`、不分大小寫，根目錄後面要接 `/`。
  2. 要存的值跟 `root.host_settings().board_path` 用同樣方式比對相同時，不呼叫 `set_host_settings`（02-15）。
  3. 回傳的 `path`、`message` 不變，仍然是完整路徑。02-13 的警告行為不變。
  4. 讀檔失敗的分支不變，仍然不存路徑（02-6）。
  5. 只用字串處理，不呼叫 `std::fs`，也不用 `Path::canonicalize`。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test --lib board_live_json_ipc_tests`（在 `src-tauri`）全部 Green，包含 06 §4.1 的 3 個測試，以及既有的 02-13。
  - 驗證代理依 06 §6 跑 U-7（修訂）、U-10、U-12，並重跑 U-6。每一步都要截圖；看 `host-settings.json` 的步驟要截到 `board_path` 那一行。
- **合併後 App 的狀態**：開機後設定裡存的是 `docs/board.json`。在原專案開過一次之後，換專案會讀新專案的看板。已經換到別的專案、設定裡卻還是上一個專案完整路徑的人，要等 ⑧。
- **工時**：2 小時

### ⑧ PD-BOARD-LIVE-JSON-FIX-02：host 認得別的專案留下的完整預設路徑

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：應用層（`sgenaxis-host`），單元測試；IPC 整合測試只新增測試、不改產品程式
- **scenarioIds**：S-BOARD-LIVE-JSON-02-14
- **TDD 封包**：06-tdd.md §3.1、§4.2；patch 是 [06-tdd-red-fix-stale.patch](06-tdd-red-fix-stale.patch)，基底是 main `cc2236c3` 套用 ⑦ 的 patch 之後（⑦ 合併後就是 main）；06 §6 的 U-11
- **相依**：⑦ FIX-01。02-14 的 IPC 測試要求存回 `docs/board.json`，這是 ⑦ 的行為。
- **允許修改的檔案**（2 個）：
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/settings.rs`：只動 `effective_board_path`（可以新增私有 helper）和 `board_path_tests` 模組。
  - `apps/sgenaxis-desktop/src-tauri/src/commands.rs`：只套用 patch 在 `board_live_json_ipc_tests` 模組最後新增的測試，產品程式一行都不改。
- **保護的範圍**：`settings.rs` 的 `validate`、`normalize_board_path` 的既有行為、`HostSettings` 的欄位和版本；`commands.rs` 測試模組以外的全部內容；`app.js`。
- **要做的事**：依 03 §4 規則 3，在 `effective_board_path` 的規則 2 之後、規則 4 之前，加上「App 自己存過的完整預設路徑 → `docs/board.json`」：
  1. 完整路徑：正規化後開頭是 `/`，或是磁碟代號加 `:/`。只用字串判斷。
  2. 結尾是 `/docs/board.json`。
  3. 等於 `<project_root>/docs/board.json`，或不在 `<project_root>/` 底下。
  4. 02-4 的保護性測試和 §3.1 的 `s_board_live_json_02_14_other_paths_still_kept` 要維持 Green：其他路徑一個字元都不改。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test -p sgenaxis-host board_path_tests` 全部 Green，包含 §3.1 的 2 個測試。
  - `cargo test --lib board_live_json_ipc_tests`（在 `src-tauri`）全部 Green，包含 §4.2 的 1 個測試。
  - 驗證代理依 06 §6 跑 U-11，並重跑 U-10。每一步都要截圖。
- **合併後 App 的狀態**：B-1 的主要情況解決。設定裡留著 #144 存的某個專案的完整預設路徑 `<那個專案>/docs/board.json` 時，換到別的專案會讀新專案的看板，之後存回 `docs/board.json`。
  - **不含巢狀專案的情況**：先綁子資料夾、再換到上層專案時，留下的路徑在上層專案底下，規則 3 認不出來。
  - **也不含被 #144 轉成完整路徑的自訂相對路徑**。
  - 這兩種是已知限制（#149 審查 N-1，Owner 選 (1)），處理方式見 03 §4「規則 3 的理由」的「已知限制」。
- **工時**：1.5 小時

### ⑨ PD-BOARD-LIVE-JSON-FIX-03：含 `..` 片段（或根目錄後面緊接分隔符）的看板路徑存完整路徑

- **所屬**：Story S-BOARD-LIVE-JSON-02
- **層級**：API 層（`src-tauri`），單元測試加整合測試；沒有介面實測（路徑欄位是 hidden，UI 上做不出這些路徑）
- **scenarioIds**：S-BOARD-LIVE-JSON-02-17
  - patch 另外加一個 02-16 的邊界測試 `s_board_live_json_02_16_board_path_for_settings_boundaries`（#152 審查 N-4），main 上就是 Green，屬保護性測試。02-16 仍掛在 ⑦，不重複列。
- **TDD 封包**：06-tdd.md §4.3；patch 是 [06-tdd-red-fix-dotdot.patch](06-tdd-red-fix-dotdot.patch)，基底 main `19c39405`
- **為什麼要補這張**：見 §2 的 PREPROD-05 說明。
- **相依**：⑦ FIX-01（#152，已合併）。跟 ⑧ FIX-02 互不相依。
- **允許修改的檔案**（1 個）：`apps/sgenaxis-desktop/src-tauri/src/commands.rs`
  - 產品程式只動 `board_path_for_settings`（可以新增私有 helper）。
  - 測試模組 `board_path_for_settings_tests` 就是 patch 的內容，套用後不可以再改。
- **保護的範圍**：`board_path_key`、`load_local_board_core`、`resolve_board_path_under_root`、`commands.rs` 裡其他所有 command 和測試模組（包括 `board_live_json_ipc_tests`）、`settings.rs`、`app.js`。只改註解也不行。
- **要做的事**（依 03 §4「存回設定的值」第 1 點新增的那一項）：
  1. 去掉根目錄之後的部分用 `/` 切開（`\` 先換成 `/`），**第一段是空的**（根目錄後面緊接分隔符，例如 `<project_root>\\docs\board.json`，或根目錄本身結尾有兩個分隔符），**或任何一段剛好等於 `..`**，就回傳 `full_path.trim()` 原字串。
  2. 只看這兩種：名稱含點的 `..data`、`a..b.json`、`...`、`.` 片段，以及中間的空段（`docs//board.json`），都照舊回傳相對路徑。
  3. 其他情況的回傳值不變，02-16、02-15、02-13、02-5 的測試全部維持 Green。
  4. 只用字串處理，不整理 `..`，不呼叫 `std::fs`、`Path::canonicalize`。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test --lib board_path_for_settings_tests`（在 `src-tauri`）3 個全部 Green。
  - `cargo test --lib board_live_json_ipc_tests`（在 `src-tauri`）全部 Green，沒有退步。
  - 驗證代理不跑實機步驟，理由見「層級」；改看 PR diff 確認只動了 `board_path_for_settings`。
- **合併後 App 的狀態**：含 `..` 片段、或根目錄後面緊接分隔符的路徑存完整路徑，換專案後仍指向原本的檔案。#152 已經存下的 `../other/board.json`，在原專案載入一次就會換成完整路徑；已經換到別的專案的情況見 03 §4「`..` 片段存完整路徑的理由」。
  - **已經換專案才載入的舊設定，要手動改 `host-settings.json`，這不算 FIX-03 的失敗**：App 無從分辨那個相對值原本屬於哪個專案，驗證代理不要把它當成退回理由。
- **工時**：1 小時

### ⑩ PD-BOARD-LIVE-JSON-FIX-04：host 規則 3 用路徑比對鍵，專案底下寫法不同的自訂路徑原樣讀取

- **所屬**：Story S-BOARD-LIVE-JSON-03（2026-12-05 新增，見 04 §2）
- **層級**：應用層（`sgenaxis-host`），單元測試；IPC 整合測試只新增測試、不改產品程式。沒有介面實測（路徑欄位是 hidden，UI 上做不出這些寫法）
- **scenarioIds**：S-BOARD-LIVE-JSON-03-1
- **TDD 封包**：06-tdd.md §3.2、§4.4；patch 是 [06-tdd-red-fix-spelling.patch](06-tdd-red-fix-spelling.patch)，基底 main `c7d2fd5e`
- **為什麼要補這張**：見 §2 的 PREPROD-06 說明。
- **相依**：⑧ FIX-02（#156，已合併）。跟其他卡都沒有衝突。
- **允許修改的檔案**（2 個）：
  - `apps/sgenaxis-desktop/crates/sgenaxis-host/src/settings.rs`：只動 `effective_board_path` 的規則 3、`is_saved_full_default`（可以改寫或換成新的私有 helper）、`effective_board_path` 的文件註解，以及 patch 在 `board_path_tests` 模組最後新增的 2 個測試（套用後不可以再改）。
  - `apps/sgenaxis-desktop/src-tauri/src/commands.rs`：套用 patch 在 `board_live_json_ipc_tests` 模組最後新增的 1 個測試（套用後不可以再改）；另外只可以改 `load_local_board_core` 呼叫 `effective_board_path` 前面那兩行註解（#156 審查 N-3）。產品程式一行都不改。
- **保護的範圍**：`normalize_board_path` 和規則 1、2 的行為；`validate`、`HostSettings` 的欄位和版本；`commands.rs` 的 `board_path_key`、`board_path_for_settings`、`resolve_board_path_under_root`、`load_local_board_core` 的程式碼；其他測試模組；`app.js`。
- **要做的事**（依 03 §4 規則 3 與「規則 3 的路徑比對鍵」）：
  1. `saved` 和 `project_root` 用同一套步驟轉成比對鍵：去掉頭尾空白、`\` 換成 `/`、Unicode 小寫（`str::to_lowercase`）、去掉 `//?/unc/`（換成 `//`）、`//?/`、`//./` 前綴，再記下開頭（`//`、`/` 或沒有）並用 `/` 切成片段。
  2. `saved` 的片段原樣保留；有空的片段、`.` 或 `..` 時，規則 3 不成立（走規則 4，原樣回傳）。
  3. `project_root` 的片段去掉空的和 `.`，`..` 照原樣。
  4. 完整路徑（開頭 `/`、`//`，或第一段是「一個 ASCII 字母加 `:`」）、最後兩段是 `docs`、`board.json`，而且「等於根目錄片段加上 `docs`、`board.json`」或「不在根目錄底下」（開頭不同，或根目錄片段不是 `saved` 片段的開頭部分），才回傳 `docs/board.json`。根目錄是 `/` 時片段是空的。`project_root` 去掉頭尾空白後的原始字串是空的，或它的比對鍵不是完整路徑（例如 `.`），都算「不在底下」（#171 審查 N-4；不要用「片段是空的」判斷，根目錄 `/` 的片段也是空的）。
  5. 文件註解（#156 審查 N-3）：`effective_board_path` 的註解補上規則 3，把「anything else is returned unchanged」改成規則 4 的說法；`commands.rs` 呼叫端的「custom paths pass through unchanged」改成也提到規則 3。只改註解。
  6. 只用字串處理，不呼叫 `std::fs`、`Path::canonicalize`，不引入平台判斷（`cfg!(windows)`）。
  7. §3、§3.1 的測試、02-17 的測試（`board_path_for_settings_tests`）和 `board_live_json_ipc_tests` 全部維持 Green。
- **這張的完成定義**：共通完成定義之外，再加上：
  - `cargo test -p sgenaxis-host board_path_tests` 全部 Green，包含 §3.2 的 2 個測試。
  - `cargo test --lib`（在 `src-tauri`）全部 Green，包含 §4.4 的 1 個測試和 02-17 的 3 個測試。
  - 驗證代理不跑實機步驟，理由見「層級」；改看 PR diff，確認 `settings.rs` 只動規則 3、helper 和註解，`commands.rs` 只多了測試和那兩行註解。
- **合併後 App 的狀態**：專案底下的自訂完整路徑，不論根目錄怎麼寫，都原樣讀取；App 存的預設（這個專案的或別的專案的）照舊換成 `docs/board.json`。含 `..` 的自訂路徑在別的專案裡也原樣讀取（03 §4 的修訂）。要碰檔案系統才分得出的寫法（8.3 短檔名、符號連結、`subst`、網路磁碟機跟 UNC）、根目錄裡的 `..` 是已知限制，見 03 §4「規則 3 的路徑比對鍵」，驗證代理不要把它們當成退回理由。
- **工時**：1.5 小時

## 5. 切片規則檢查

| 規則 | ① | ② | ③ | ④ | ⑤ | ⑥ | ⑦ | ⑧ | ⑨ | ⑩ |
|---|---|---|---|---|---|---|---|---|---|---|
| 情境 1–3 個 | ✗ 12 個（見下方例外） | ✗ 5 個（見下方例外） | ✗ 13 個（見下方例外） | ✓ 1 | ✓ 1 | ✓ 3 | ✓ 2 | ✓ 1 | ✓ 1 | ✓ 1 |
| 修改檔案約 5 個 | ✓ 5 | ✓ 2 | ✓ 1 | ✓ 3 | ✓ 5 | ✓ 2 | ✓ 1 | ✓ 2（`commands.rs` 只加測試） | ✓ 1 | ✓ 2（`commands.rs` 只加測試和改註解） |
| 最多跨 2 層 | ✓ 1 層 | ✓ 1 層 | ✓ 1 層 | ✓ 1 層 | ✓ 1 層 | ✓ 1 層 | ✓ 1 層 | ✓ 1 層產品程式＋1 層測試 | ✓ 1 層 | ✓ 1 層產品程式＋1 層測試 |
| 可以獨立合併 | ✓ | ✓ | ✓（①、② 合併後） | ✓（③ 合併後） | ✓（① 合併後） | ✓（③ 合併後） | ✓（③、⑥ 已合併） | ✓（⑦ 合併後） | ✓（⑦ 已合併；跟 ⑧ 無關） | ✓（⑧ 已合併） |
| 不開「第 1/N 部分」 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| 不需要 Feature Flag | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |

- ⑦、⑧ 為什麼不合成一張：合起來是 3 個情境、2 個檔案、2 層，仍在上限內；但工單內容要求「盡量一張只動一層」，所以依層切開：⑦ 只動 API 層，⑧ 只動應用層的產品程式。⑦ 單獨合併就是可觀察的改善（新寫入的值跟著專案走、不再每次寫設定檔），⑧ 只處理 #144 留下的舊值，兩張各自完整，不是同一個改動的前後半。

**情境數的例外**

①、②、③ 的情境數超過 3 個。三張的理由相同：都是同一個函式或同一個 IPC 主體的一次改動，再拆只會留下半成品。
- ①：同一個解析器從 HTML 換成 board.json。
  - 01-1 到 01-10 是同一個函式的成功和錯誤分支，01-11、01-12 是同一個解析器的呼叫端。
  - 如果只換格式、不換錯誤文字，01-7 的「舊格式」就沒有正確的錯誤可以回報。
- ②：同一個純函式 `effective_board_path` 的分支。其中 02-4、02-7 是保護性測試，RED 時就是 Green，不算實作量。
- ③：同一個 `load_local_board` 主體的路徑決定、存檔和 message。其中 02-4、02-6 是保護性測試，RED 時就是 Green。02-13 改的也是同一段存檔程式，拆成另一張卡的話，兩張卡會改到同樣幾行。

這三張都只有 1 層、1 到 5 個檔案，一個代理的上下文放得下。

## 6. 範圍外

- PD-BOARD-GAPS-RETIRE-01：移除舊的看板 HTML 工具和歷史檔案，另外處理。
- `ui/review-results/**` 和 `tools/board/**` 裡出現的 `PROJECT-BOARD.html`：那是歷史證據或其他工具的內容，本案不改。
