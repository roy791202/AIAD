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
3. （2026-12-03 新增，PREPROD-04，情境 02-14；2026-12-05 修訂，PREPROD-06，情境 03-1）`saved` 是 App 自己存過的完整預設路徑，回傳 `docs/board.json`。比對一律用下面的「規則 3 的路徑比對鍵」，四個條件都成立才算：
   - 是完整路徑：比對鍵的開頭是 `/` 或 `//`，或第一段是磁碟代號加 `:`（例如 `c:`）。一樣只用字串判斷，不用 `Path::is_absolute`（06 §7）。
   - 最後兩段是 `docs`、`board.json`。
   - （2026-12-05 新增）`saved` 的比對鍵裡沒有空的片段、`.` 片段或 `..` 片段。App 存的預設不會有這些，有就是手動設的自訂路徑，走規則 4。
   - 等於 `<project_root>/docs/board.json`，或者根本不在 `<project_root>` 底下。兩者都用片段比對，見比對鍵的第 5 點。
4. 其他值都原樣回傳，不改動使用者自訂的路徑。例如 `<project_root>/sub/docs/board.json`（不論根目錄的寫法，03-1）、`<other_root>/boards/team.json`、`<other_root>/docs/PROJECT-BOARD.html`（02-4）。

沒有另外寫一次設定。下次載入成功時，`persist_path` 會依下面的「存回設定的值」把路徑存回去，舊值就自然被換掉，不需要額外的遷移步驟。

**規則 3 的理由（2026-12-03，BOOT-01 事後審查 B-1）**
- #144 讓每次開機都存路徑，而且存的是 `<project_root>/docs/board.json` 這種完整路徑。完整路徑不會跟著專案走：綁 A、重開 App、再用 OPEN 換到 B 之後，UI 的路徑欄位和設定裡都還是 A 的完整路徑，host 原樣讀了 A 的看板，還顯示成功。
- 下面「存回設定的值」改成存相對路徑之後，新寫入的值不會再有這個問題。但已經用過 #144 的設定裡，還留著某個專案的完整路徑，所以讀的時候要認得它。
- 為什麼可以把它當成預設值：
  - 路徑欄位 `#board-path-input` 是 hidden，UI 沒有地方讓使用者自訂路徑。
  - 從 UI-01 起，UI 送出的預設路徑就是 `docs/board.json`。所以設定裡出現「某個資料夾 + `/docs/board.json`」的完整路徑，只會是 App 自己存的，跟 Q3 認得 `<project_root>/docs/PROJECT-BOARD.html` 的道理一樣。
  - 真的要讀別的專案的看板，可以用別的檔名或資料夾，規則 4 會原樣保留。
- 捨棄的方案：
  - 拒絕不在 `project_root` 底下的完整路徑，回一個 S6 類的錯誤（審查建議 b）。這會推翻 Owner 核准的 02-4：`<other_root>/docs/PROJECT-BOARD.html` 必須原樣讀取。而且路徑欄位是 hidden，被拒絕的使用者在 UI 上沒有地方改，只能手動編輯 `host-settings.json`，每次開機都看到錯誤。
  - 在設定裡多存一個「這個路徑屬於哪個專案」的欄位。要改設定的格式和版本，只為了處理一種舊值，過度設計。
- **已知限制**（2026-12-03，#149 高階審查 N-1。Owner 選 (1)，原話「N-1 選 (1)，請 PM 修 07 和 03」）：規則 3 認不出下面兩種 #144 時期留下的舊值。這次不處理，原因是 #144 只上線很短的時間，加窄條件或新情境的成本不划算。
  - **(a) 巢狀專案**：
    - 情況：先綁子資料夾 A（例如 `D:\AIAD\.claude\worktrees\x`），#144 時期再用 OPEN 換到上層 B（`D:\AIAD`）。設定裡會留下 `B/.claude/worktrees/x/docs/board.json`。
    - 為什麼漏掉：這個路徑在 B 底下，但不等於 `B/docs/board.json`，所以走規則 4 原樣保留。結果在 B 裡讀的是 A 的看板。
    - ⑦ 合併後的影響：「存回設定的值」會把它存成相對的 `.claude/worktrees/x/docs/board.json`，之後一直卡在這個值。
  - **(b) 被 #144 轉成完整路徑的自訂相對路徑**：
    - 情況：手動設的 `boards/team.json` 已經被 #144 存成 `A/boards/team.json`。
    - 為什麼漏掉：換到 B 之後，這個路徑算「專案外的自訂路徑」（規則 4、02-4），會一直指向 A 的檔案。
  - 遇到時的處理方式：關閉 App，把 `host-settings.json` 的 `board_path` 改成 `docs/board.json`（或清空），再重開 App。這兩種情況都不新增情境，也不改 `.feature` 或 patch。

**規則 3 的路徑比對鍵（2026-12-05，PREPROD-06，情境 S-BOARD-LIVE-JSON-03-1，#156 高階審查 N-1、N-2）**

`saved` 和 `project_root` 用同一套步驟轉成比對鍵，只做字串處理，不碰檔案系統：
1. 去掉頭尾空白，`\` 換成 `/`。
2. 轉小寫，用 Unicode 規則（Rust 的 `str::to_lowercase`），非 ASCII 字母也轉。第 1、2 點跟 `commands.rs` 的 `board_path_key` 完全相同。
3. 去掉 Windows 的長路徑前綴：開頭是 `//?/unc/` 的換成 `//`；開頭是 `//?/` 或 `//./` 的去掉這四個字元。
4. 記下開頭：`//`（UNC）、`/`，或沒有（例如 `c:/...` 或相對路徑），剩下的部分用 `/` 切成片段。
   - `saved` 的片段原樣保留，包括空的片段、`.`、`..`。規則 3 的第 3 個條件用它們來判斷是不是手動設的路徑。
   - `project_root` 去掉空的片段和 `.` 片段，所以根目錄結尾的分隔符、兩個分隔符、`.` 都不影響比對。`..` 片段照原樣比對，不整理。
5. 比對：
   - 「等於 `<project_root>/docs/board.json`」：開頭相同，`saved` 的片段等於根目錄的片段再加上 `docs`、`board.json`。
   - 「在 `<project_root>` 底下」：開頭相同，根目錄的片段是 `saved` 片段的開頭部分，而且 `saved` 比根目錄多至少一段。整段比對，所以 `repo2` 不算在 `repo` 底下。
   - 根目錄是 `/` 時，片段是空的，所以每個以 `/` 開頭的路徑都在它底下（N-2）。根目錄是 `C:\` 時，片段是 `c:`。
   - `project_root` 去掉頭尾空白後的**原始字串**是空的（沒有綁專案）時，什麼都不算在它底下，跟原本一樣。實際上 `load_local_board_core` 在沒有根目錄時就先回錯誤了。
   - （2026-12-05 補，#171 審查 N-4）`project_root` 的比對鍵不是完整路徑時（例如相對的 `.` 或 `repo`：沒有開頭 `/`、`//`，第一段也不是磁碟代號），一樣什麼都不算在它底下。不能用「片段是空的」來判斷沒有根目錄：根目錄 `/` 的片段也是空的，但它是完整路徑，每個 `/` 開頭的路徑都在它底下。
- 做法：在 `settings.rs` 新增私有 helper，命名由開發代理決定。`normalize_board_path` 和規則 1、2 不變。

**為什麼這樣比（2026-12-05，PREPROD-06）**
- 原本的「在底下」只比對字串前綴，而且只轉 ASCII 小寫。專案底下的自訂完整路徑，只要寫法跟根目錄不同，就會被當成「別的專案留下的預設」，改讀 `<project_root>/docs/board.json`，還顯示成功（#156 審查 N-1）。審查者重現了兩種：非 ASCII 大小寫（`Ä`／`ä`），以及只有一邊帶 `\\?\`。
  - 這是錯誤資料：設定會靜默指到另一個看板，跟 BOOT-01 的 B-1、#152 的 N-1 同一類，所以修規則，不列成已知限制。Owner 決定修。
- 錯判的兩個方向風險不同：
  - 把專案底下的自訂路徑當成預設 → 讀錯看板，還顯示成功。這次要修的就是這個方向。
  - 把真的預設當成在專案底下 → 原樣讀取。只有在「別的專案的資料夾跟這個專案只差寫法」時才會發生，但那其實是同一個資料夾，讀到的就是正確的檔案。
  - 所以比對鍵寧可把更多寫法當成同一個資料夾。
  - （2026-12-05 修訂，#171 審查 N-1）「`saved` 有空的片段、`.` 或 `..` 就算自訂路徑」是另一條原樣讀取的路，讀到的是**使用者手動指定的檔案**，不保證是目前專案的看板。例如在 A 用 02-17 的請求 `<A>\\docs\board.json` 或 `<A>\.\docs\board.json` 載入，App 存下完整路徑；換到 B 之後，main 會換成 B 的 `docs/board.json`，FIX-04 之後會原樣讀 A 的看板並顯示成功。這跟 02-4「自訂路徑原樣保留」一致，而且要先手動帶這種寫法的路徑，所以接受，列在下面的已知限制。
- 為什麼有空的片段、`.`、`..` 就算自訂路徑，而不是先整理再比：
  - App 存的預設只有兩個來源：#144 時期把資料夾選擇器選的根目錄接上 `docs/board.json`，以及 02-17 存回使用者請求的完整路徑。資料夾選擇器的路徑不會有這些片段，`PathBuf::push` 也不會多加分隔符。所以有這些片段的值，一定是手動寫的。手動寫的就是自訂路徑，依 02-4 原樣保留。
  - 如果把空的片段收掉再比，`<project_root>\\docs\board.json` 會等於這個專案的預設，被換成 `docs/board.json`。這違反已驗收的 02-17：那個路徑要原樣讀取、存完整路徑。預製時的 GREEN 可行性測試抓到了這個衝突（06 §8 的 FIX-04 RED 紀錄）。
  - 整理 `..` 的理由跟 FIX-03 捨棄它的理由一樣：邊界多（超過開頭、磁碟代號、UNC），為了手動設定才會出現的寫法不划算。直接算成自訂路徑，就讀它指向的檔案，一定正確。
  - 連帶的行為：在 B 裡，存下的 `<A>/../other/docs/board.json` 現在會原樣讀取，不再換成 B 的 `docs/board.json`。這是使用者用 `..` 請求過的自訂路徑，原樣讀取比較符合 02-4。原本「跟規則 3 的關係」那一段寫的取捨，對有 `..` 的路徑不再成立。
- 根目錄的空的片段和 `.` 為什麼可以直接去掉：它們只影響「根目錄是哪個資料夾」，去掉後還是同一個資料夾。根目錄的 `..` 不整理，見下面的已知限制。
- 為什麼只改規則 3，規則 2 和 `commands.rs` 不改：
  - 規則 2（舊預設 `<project_root>/docs/PROJECT-BOARD.html`）認不出來時，會照原樣去讀那個 HTML 檔。檔案不在就是 S4，在的話格式不符是 S5／S6，畫面會顯示錯誤，不會靜默讀到別的看板。
  - `commands.rs` 的 `board_path_for_settings`（02-16）認不出「在底下」時，會存完整路徑，一樣指向同一個檔案；`board_path_key`（02-15）認不出「沒變」時，只是多寫一次設定檔。這兩個錯判都是安全的方向。
  - 只有規則 3 的錯判會讀錯看板，所以只修這裡，不擴大改動範圍。
- N-2（根目錄是 `/`）：一起修，不另外記成已知限制。片段比對自然涵蓋這種情況，不需要特別處理。
- 捨棄的方案：
  - 只把 N-1、N-2 記成已知限制。Owner 選擇修。
  - 用 `Path::canonicalize` 或 `GetFullPathNameW` 解析。要碰檔案系統，檔案不存在時會失敗，也會展開符號連結，違反 §4「純函式，沒有 I/O」。
  - 把 `board_path_key` 搬到 `sgenaxis-host` 讓兩邊共用。會讓 FIX-04 跨到 `commands.rs` 的產品程式，而 `commands.rs` 的兩個比對本來就是安全的方向（見上）。所以第 1、2 點寫成相同的步驟，不共用程式碼。
- **已知限制**（要碰檔案系統才分得出來，這次不處理）：
  - 8.3 短檔名（`PROGRA~1`）、符號連結、junction、`subst` 的磁碟代號、對應的網路磁碟機跟 UNC 路徑：同一個資料夾有兩種名字時，會被當成不同的資料夾。結果是規則 3 可能把專案底下的自訂路徑換掉。要觸發得先手動用另一種名字設路徑。
  - 名稱結尾的 `.` 或空白（Windows 會忽略），以及 Unicode 正規化（NFC 跟 NFD）：比對鍵不處理。NTFS 本身也把 NFC 和 NFD 當成不同的名字，所以不處理才是對的。
  - Unicode 轉小寫跟 NTFS 的大小寫對照表有少數差異（例如 `ẞ`、Kelvin 符號 `K`）。差異在「寧可當成同一個資料夾」那一邊，見上面的風險方向。
  - 根目錄裡的 `..` 片段照原樣比對（例如手動把 `project_root` 寫成 `C:\w\x\..\repo`）。這時專案底下的自訂完整路徑 `C:\w\repo\sub\docs\board.json` 會被當成不在底下，結尾又是 `/docs/board.json`，就會被換掉。根目錄來自資料夾選擇器，不會有 `..`，只有手動改設定檔才會出現。
  - （#171 審查 N-1）手動帶過空的片段、`.` 或 `..` 的完整路徑，存下後在別的專案裡也原樣讀取（見上面「錯判的兩個方向」的修訂），不會換成目前專案的 `docs/board.json`。#144 時期手動把 `project_root` 寫成含 `.` 的（例如 `C:\w\.\a`），存下的 `C:\w\.\a\docs/board.json` 也一樣。
  - （#171 審查 N-2）`saved` 結尾帶分隔符，例如 `C:\w\b\docs\board.json\`：比對鍵不去掉結尾，最後兩段變成 `board.json` 和空字串，規則 3 不成立，原樣讀取。在 Windows 上開檔失敗，畫面顯示 S4 錯誤。main 的 `normalize_board_path` 會去掉結尾的 `/`，所以這是行為改變；但它是看得到的錯誤，不會靜默讀錯，而且只有手動設定才會出現，所以接受，不另外處理。
  - （#171 審查 N-4）`\\.\UNC\` 前綴不處理：去掉 `//./` 之後第一段是 `unc`，不算完整路徑，規則 3 不成立，原樣讀取。App 不會存出這種值。
  - 遇到時的處理方式跟「規則 3 的理由」的已知限制相同：關閉 App，把 `host-settings.json` 的 `board_path` 改成相對路徑（例如 `sub/docs/board.json`）。

**存回設定的值（2026-12-03 修訂，PREPROD-04，情境 02-16、02-15；02-5、02-12 改成只寫「指向哪個檔案」）**

原本存的是 `resolve_board_path_under_root` 組出的完整路徑。改成：
1. 完整路徑在 `<project_root>/` 底下時，存去掉根目錄之後的相對路徑，一律用 `/` 分隔。例如 `docs/board.json`、`boards/team.json`。
   - 「在底下」的判斷跟 §4 一樣：`\` 換成 `/`、不分大小寫，根目錄後面要接 `/`，`/work/repo2` 不算在 `/work/repo` 底下。
   - （2026-12-03 新增，PREPROD-05，情境 02-17，#152 審查 N-1；同日依 #154 審查 B-2 修訂）去掉根目錄之後的部分，用 `/` 切開後，**第一段是空的，或任何一段剛好是 `..`**，就**不算**在底下，改走第 2 點存完整路徑。
     - `..` 的例子：`<project_root>/../other/board.json`、`<project_root>/docs/../board.json`。名稱裡只是含點的（`..data`、`a..b.json`、`...`）不算 `..` 片段，`.` 片段也不算，照舊存相對路徑。
     - 第一段是空的：根目錄後面緊接著分隔符，例如 `<project_root>\\docs\board.json`、`<project_root>//docs/board.json`，或設定裡的根目錄本身結尾就有兩個分隔符（`D:\work\repo\\`）。中間的空段（`docs//board.json`）組回去是同一個檔案，不用處理，照舊存相對路徑。
2. 不在 `<project_root>/` 底下（自訂的其他資料夾），照舊存完整路徑。
   - 存的是 `resolve_board_path_under_root` 組出來的原字串（去掉頭尾空白），不另外整理 `..`、`\`。
3. 要存的值跟設定裡現在的值相同時（同樣的比對方式），不寫設定檔（審查 N-2）。所以平常開機不會寫 `host-settings.json`，設定檔被鎖住時也不會每次都出現 02-13 的警告。
4. 回傳給 UI 的 `path` 和 `message` 裡的路徑不變，仍然是完整路徑，跟 02 §3 的「`<path>` 一律顯示完整路徑」一致。
- 做法：在 `commands.rs` 新增私有的 helper，只做字串處理，例如 `board_path_for_settings(project_root, full_path) -> String`。命名由開發代理決定。

**`..` 片段存完整路徑的理由（2026-12-03，PREPROD-05，#152 高階審查 N-1）**
- #152 的前綴比對只看字串，`<project_root>/../other/board.json` 會被當成在根目錄底下，存成 `../other/board.json`。換專案之後，這個相對路徑會接到新的根目錄，指向新專案旁邊的兄弟資料夾。
  - 這是錯誤資料，不只是少一個功能：設定會靜默指到別的檔案。如果那裡剛好也有合法的看板，App 會讀它並顯示成功，跟 BOOT-01 的 B-1 是同一類問題。所以修規則，不列為已知限制。
- `..` 從哪裡來：路徑欄位 `#board-path-input` 是 hidden，只有手動編輯 `host-settings.json`，或用 `args.path` 帶進來時才會出現。`resolve_board_path_under_root` 不整理 `..`，所以相對的 `../other/board.json` 會組成 `<project_root>/../other/board.json`。
- 為什麼存完整路徑：含 `..` 的路徑可能離開根目錄，存完整路徑一定指向同一個檔案（跟 #152 之前的行為一樣）。代價是它不跟著專案走，跟第 2 點「其他資料夾的自訂路徑」一樣。
  - 連帶的行為：使用者手動設的相對值 `../other/board.json`，第一次載入成功後會變成目前專案的完整路徑。這跟 #152 之前所有路徑都存完整路徑的行為相同，`..` 路徑本來就是「相對於某個專案的別的資料夾」，固定成完整路徑才不會換專案後指錯。
  - #152 已經存下的 `../other/board.json`：在原專案載入一次就會換成完整路徑（02-17 的第 2 種）。如果已經換到別的專案才載入，會固定成新專案旁邊的資料夾，App 無從分辨。#152 合併到 FIX-03 合併之間很短，而且只影響手動設了 `..` 路徑的人，處理方式跟 §4「規則 3 的理由」的已知限制相同：改 `host-settings.json`。
- 跟規則 3（⑧ FIX-02）的關係：規則 3 的「在底下」也是字串比對。存下的 `<A>/../other/docs/board.json` 在 A 裡算「在底下但不等於預設」，走規則 4 原樣讀取；換到 B 之後算「不在 B 底下」，結尾又剛好是 `/docs/board.json`，會被當成 App 存的預設換成 `docs/board.json`。這是規則 3 已經接受的取捨（其他資料夾裡叫 `docs/board.json` 的自訂路徑都一樣），不另外處理。
  - （2026-12-05 修訂，PREPROD-06）FIX-04 合併後，含 `..` 片段的 `saved` 一律算自訂路徑，所以 `<A>/../other/docs/board.json` 在 B 裡也原樣讀取，見「規則 3 的路徑比對鍵」。沒有 `..` 的其他資料夾自訂路徑，取捨不變。
- 捨棄的方案：
  - 先用字串把 `..` 整理掉（`a/b/../c` → `a/c`）再判斷。可以讓 `<project_root>/docs/../board.json` 存成相對的 `board.json`，但要處理 `..` 超過開頭、磁碟代號、UNC 等邊界，為了一個手動設定才會出現的寫法不划算。直接存完整路徑一樣正確。
  - 用 `Path::canonicalize` 解析。要碰檔案系統，違反「只做字串處理」，也會把符號連結展開。

**第一段是空的也存完整路徑的理由（2026-12-03，#154 高階審查 B-2）**
- 去掉根目錄之後的部分以分隔符開頭時（`<project_root>\\docs\board.json`，或根目錄本身結尾有兩個分隔符），原本會存成 `/docs/board.json`。
- 下次 `resolve_board_path_under_root` 讀到它：在 Windows 上 `PathBuf::push` 一個以 `\` 或 `/` 開頭的路徑，會換到磁碟根，組成 `D:\docs\board.json`；在其他系統上它本身就是完整路徑。兩種都會讀到根目錄外的另一個檔案，跟 `..` 是同一類錯誤（字串在底下，檔案不在底下），所以照同樣的標準修規則，不列為已知限制。
- 觸發方式一樣是手動：`args.path` 帶兩個分隔符，或手動把設定的 `project_root` 寫成結尾兩個分隔符。
- 這不是 #154 新增的問題，#152 就有；放在 FIX-03 一起修，因為改的是同一個判斷。

**比對方式是 Windows 規則（已知限制，2026-12-03，PREPROD-05，#152 高階審查 N-2）**
- 上面第 1 點「在底下」和第 3 點「跟現在的值相同」都用同一套比對：`\` 和 `/` 視為相同、不分大小寫。這是照 Windows 檔案系統的規則，App 目前的目標平台是 Windows。
- 在大小寫敏感的檔案系統上（Linux，或設成大小寫敏感的 macOS），會有兩種誤判：
  - `/work/Repo` 和 `/work/repo` 是不同的資料夾，但 `/work/repo/docs/board.json` 會被當成在根目錄 `/work/Repo` 底下，存成相對的 `docs/board.json`。之後組回 `/work/Repo/docs/board.json`，讀的是另一個檔案。
  - 新路徑跟設定裡的值只差大小寫時（例如 `Docs/board.json` 和 `docs/board.json`），會被當成「沒變」而不寫設定檔，設定裡留著舊的寫法。
- 這次不處理，原因：
  - 專案根目錄是由資料夾選擇器選出來的，路徑大小寫跟磁碟上的一致；要觸發誤判，得手動把設定或請求寫成只差大小寫的另一個資料夾。
  - 依平台切換比對方式，要在這個純字串 helper 引入平台判斷（`cfg!(windows)` 或 Port），而且 §4 規則 2、3 的 `effective_board_path` 也用同一套比對，要一起改。等 App 真的要支援 Linux／macOS 時，再把這三處一起改成依平台比對。
  - （2026-12-05 補，PREPROD-06）規則 3 改用「規則 3 的路徑比對鍵」之後，一樣是 Windows 規則，只是更完整：非 ASCII 大小寫、`\\?\` 前綴、根目錄的 `.` 和兩個分隔符也算同一個資料夾。這段已知限制對它一樣適用，改成依平台比對時要一起改。
- 遇到時：第一種沒有設定上的繞法。手動填的完整路徑在那一次會讀對，但存回時又會被當成在根目錄底下、存成相對路徑，下次就讀錯。要等改成依平台比對才會解決。第二種：這次讀的是請求帶的路徑，沒問題；但設定裡留著舊寫法，下次沒帶路徑時，在大小寫敏感的系統上讀的是舊寫法指向的另一個檔案。在 Windows 上兩種寫法是同一個檔案，不受影響。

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

**情境 5：重開 App 後換專案（02-14，2026-12-03 補，BOOT-01 事後審查 B-1）**

1. **ui**：專案 A 綁定過，App 重開後 `prefBoardPath` 把設定裡的 `board_path` 填進 `#board-path-input`。接著用 OPEN 換到專案 B：
   - `host_set_settings` 帶著原本的 `board_path`，把 `project_root` 換成 B（`app.js` 的 OPEN 流程，不改）。
   - `onProjectBound(B)` → `wireBootLoadProjections({ reason: "bind" })`，送出 `{ path: <路徑欄位的值>, project_root: B, persist_path: true }`。
2. **src-tauri**：
   1. `effective_board_path(path, B)`：
      - 路徑欄位是 `docs/board.json`（修正後存的值）：原樣回傳，接著組成 `B/docs/board.json`。
      - 路徑欄位是 #144 留下的 `A/docs/board.json`：§4 規則 3 換成 `docs/board.json`，一樣組成 `B/docs/board.json`。
   2. 讀到 B 的看板，回傳 `status=ok`、`message = 已載入 <N> 張卡（…）`。
   3. 存回設定：`docs/board.json`。跟原本的值相同就不寫（§4「存回設定的值」第 3 點）。
3. **ui**：照情境 1 顯示 B 的看板。UI 不用改。

為什麼只改 host 和 src-tauri，不改 UI：
- UI 只是把路徑欄位的值原樣送出，交給 host 決定（02-12 的 UI 測試已經守住這點）。問題出在 host 把別的專案的完整路徑原樣讀取和存回。
- 在 UI 換專案時清空路徑欄位，只能修好「OPEN 換專案」這一條路，開機和設定頁的綁定仍然會帶舊值，而且要多改 `app.js` 一層。

**情境 4、5 的非阻擋項（2026-12-03，BOOT-01 事後審查）**
- **N-1（綁定時 02-13 的警告被場景訊息蓋掉）：這次不改，理由如下。**
  - 照上面第 3 點，只有存的值改變時才會寫設定檔。修正後所有專案存的都是 `docs/board.json`，換專案不會再寫設定檔，也就不會在綁定時出現 02-13 的警告。
  - 真的寫失敗時，磁碟上還是舊值。下次開機會再寫一次，警告會出現在開機的狀態列，開機路徑不會被場景訊息蓋掉，U-9 已經驗證過。
  - 讓 toast 也帶上警告，要改 `app.js` 的 ⑥ 切片和 §5.1 的測試，只為了一個罕見、而且下次開機就看得到的狀況。等以後有第二種警告，再跟 §5 情境 4 的 `warning` 欄位一起考慮。
- **N-2（路徑沒變也寫設定檔）：已處理**，見 §4「存回設定的值」第 3 點與情境 02-15。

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
| 資料一致性（2026-12-03 補） | 換專案後讀的一定是目前專案的看板，除非使用者自訂了其他資料夾的路徑（§4 規則 3、存回設定的值、§5 情境 5、02-14）。例外是 §4「規則 3 的理由」列的兩種 #144 時期舊值（已知限制），以及 §4「比對方式是 Windows 規則」列的大小寫敏感檔案系統誤判（已知限制，PREPROD-05）。含 `..` 片段、或根目錄後面緊接分隔符的路徑存完整路徑，不跟著專案走（02-17）。讀 `project_root` 以外的完整路徑是 Q3／02-4 核准的既有行為，這次不收緊，理由見 §4「規則 3 的理由」。專案底下的自訂完整路徑，不論根目錄怎麼寫都原樣讀取（2026-12-05，PREPROD-06，03-1）；要碰檔案系統才分得出的寫法列在 §4「規則 3 的路徑比對鍵」的已知限制。 |

## 8. 留給後續步驟

- 工單切片（步驟 7）預估切成三張：
  - ① host 解析與錯誤：`board_live.rs`、`error.rs`、`lib.rs` 和它們的測試。
  - ② 預設路徑與 Q3 規則：`settings.rs`、`commands.rs`、`app.js`、`index.html`。
  - ③ 測試資料：`git_board_sync.rs` 測試、`m2_e2e_loop.rs`、`seed_default_data.py`、`mock_tauri_bridge.js`。

  ② 和 ③ 依賴 ①。①、②、③ 都要符合「修改檔案約 5 個以內」的上限，步驟 7 再確認。
- 空殼：這次不新增模組或 crate，現有專案已經能在 Windows 編譯、啟動，所以這一步不另外建空殼。
