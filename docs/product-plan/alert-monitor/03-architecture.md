# ALERT / Pipeline Monitor — 架構骨架（預製期步驟 3）

> 層級標註：**[L1 架構]**。本文件只到「選哪種架構、切哪些模組與層、定哪些 Port、資料怎麼流、目錄長怎樣、依賴往哪個方向」這一層。各函式的實作、演算法、具體程式碼（L3）留給實作期；本文件不寫 code。
>
> 依據：[01-requirements.md](01-requirements.md)、[02-ui-ux.md](02-ui-ux.md)（Owner 2026-12-19 皆核准）。狀態：**Owner 已核准；三項主決策已折入（見 §0.5，2026-12-19）**。

## 0. 本步驟最關鍵的設計主張（先講結論）

1. **「誰觸發 tick」是一個 driving adapter（輸入埠的實作），不是核心結構。** Q1 已於 2026-12-19 拍板＝**ScheduledTick（獨立 Windows 排程、與看板 UI 脫鉤）**（§0.5）；此設計本就把「誰驅動」放最外層 adapter，核心（判讀引擎）完全不受影響。
2. **判讀是純領域邏輯**：給它一份「訊號快照」（看板卡 + GitHub 狀態 + 門檻 + 現在時間 + 上次 monitor 狀態），它產出一組「裁決」（哪張卡→什麼燈＋原因、哪個 gate-red→開 FIX 卡、哪個→escalate）。它不碰檔案、不連網、不綁平台、可純單元測試。
3. **治理安全靠「窄的輸出埠」在結構上保證**：寫回看板的 Port 在型別上就**只能**設 🔴/🟡、追加 notes/history、開 FIX 卡；**結構上無法**設 🔵/Done、改 `approvedBy`、搬 `status`、碰 `.feature`/測試/CI。這比「靠紀律不要那樣做」強。
4. **此架構有一處治理敏感相依**：Q4（monitor 的 `by`/`role` 身分）若最後需要讓 guard 認得一個新角色，那會動到 `.github/ai-dev-guard/`／`.githooks/`——**保護檔變更，需 `guard-change` 標籤＋CODEOWNERS 審核**。見 §7，本架構先設計成「盡量不需要改 guard」的方向。

## 0.5 已拍板決策（2026-12-19，Owner 核准）

本步驟原列為待決的主決策，Owner 已拍板（都採建議選項）。以下為決策與連帶修訂，後續各節依此為準：

1. **技術棧＝Rust**（§2 選項 A）。核心與 adapters 用 Rust，靠型別在編譯期擋違規寫入、與現有 `sgenaxis-*` 六角形一致。→ §2 定案、§9 空殼改為「現在可建」。
2. **Q1 tick host＝ScheduledTick（獨立排程、與看板 UI 脫鉤）**。半夜沒人開看板也會跑、會告警。**UiHostTick 不在這批**（未來才可能加）。→ §3.2、§4、里程碑 M1 起點依此。
3. **OQ-1＝只用 `updatedAt` + PR/CI 推斷停滯，不另判 session 活性**。因此 **`SessionLivenessPort` 不保留**（否則成空殼）；原「三訊號」收斂成「**兩訊號**」。→ §3.1 移除該埠、§3.2 移除其 adapter、§5 UC-1、§8 OQ-1 結案；BDD 的 `S-ALERT-02` 同步改。

連帶：
- **D-1（monitor 自身 last-tick/降級可見性）因 tick host 脫鉤而更必要，升為 `04-stories.md` 的一張正式 Story**（不再是條件性）。
- **OQ-3（guard 核對）明確圈進 Story 範圍**（`04-stories.md` 的 S-ALERT-01），優先路 1（不動 guard）。

## 1. 架構選型

**採用專案既有的六角形（Ports & Adapters）＋ 洋蔥，不換、不加 CQRS。**

為什麼六角形特別適合這個 Feature（對照選型規則）：

- **多種入口（driving）**：tick 由「獨立 Windows 排程（ScheduledTick）」驅動；六角形把「誰驅動」放最外層 adapter，日後若要再加「看板 UI 開著時也即時跑」只是多一個 driving adapter，核心不改。
- **多種外部輸出（driven）**：要讀/寫 `board.json`（檔案）、讀 GitHub（PR/CI）、推 Telegram、取現在時間。每個都是一個輸出埠，各自一個 adapter，任一失效可降級（需求 §5 高可用）。
- **可測試性**：判讀規則（門檻、停滯、無可重試位置）是這個 Feature 的風險核心，必須能在不碰檔案/網路下跑純單元測試，並涵蓋降級情境——洋蔥式的純領域層正是為此。

考慮過但不採用：

| 替代方案 | 不採用的理由 |
|---|---|
| 把判讀邏輯直接寫在 `serve-board.ps1`（或 `board_watch.py`）的 tick 迴圈裡 | 判讀規則與「檔案 I/O＋GitHub＋排程」綁死，無法純單元測試，且被 host 選擇綁架。違反分層與「非必要不耦合」。 |
| 三層式（表現→業務→資料） | 沒有單一「資料庫」核心；外部依賴是多個異質來源（檔案、GitHub、Telegram）＋排程，三層撐不住替換與降級需求。 |
| CQRS 讀寫分離 | tick 是「讀訊號→判讀→寫回」的單一流程，沒有讀寫效能懸殊或複雜查詢；拆兩套資料模型是過度設計。 |
| 把 monitor 的燈直接存成新的資料庫／狀態機服務 | 看板狀態的 canonical 就是 `board.json`＋git 版本史；再引入一個狀態儲存會造成雙真相來源。monitor 的「去抖動狀態」用最小的 MonitorStatePort 承載即可（§3）。 |

**未來升級條件**：若之後要同時監控多專案、多 Owner，或要對接第二種告警通道（Slack/email）且需要複雜路由，再在 NotifierPort 之上加路由層；若判讀需要歷史趨勢查詢（不只當下快照），再考慮把「訊號歷史」讀端拆出（往 CQRS 的讀端靠），目前不做。

## 2. 技術棧：核心語言（**已拍板 2026-12-19 ＝ Rust**）

判讀核心要能純單元測試、跨平台、不綁 host。候選與取捨：

| 選項 | 判讀核心語言 | 優點 | 代價 |
|---|---|---|---|
| **A（已採用）** | **Rust**（新 crate，沿用既有 `sgenaxis-*` 六角形慣例，`cargo test` + 分層依賴檢查已有基礎設施） | 與現有 host 架構一致、強型別讓「窄輸出埠」在編譯期就擋掉違規寫入、測試與 guard 基礎設施現成 | tick host 是排程，需要一個薄的 driving adapter（Rust 執行檔或薄排程腳本）去呼叫 Rust 核心 |
| B（不採用） | Python（沿用 `board_watch.py` 生態） | 膠水快 | 分層與「編譯期擋違規」較弱、與現有 Rust 核心不一致 |
| C（不採用） | PowerShell（沿用 `serve-board.ps1`） | 部署省 | 純領域邏輯難測、風險核心最不該放這 |

**已採用 A（Rust 核心）**（Owner 2026-12-19，§0.5）。理由：判讀規則是本 Feature 的風險核心，Rust 的型別系統能把 §0.3 的「窄輸出埠」變成編譯期保證，且與現有六角形、測試與 guard 基礎設施一致。tick host 以 **ScheduledTick** 驅動（Windows scheduled task → Rust 執行檔／薄腳本呼叫 Rust 核心）。

## 3. 模組、層次與職責

> 以下用中性名稱描述職責與契約（輸入/輸出），不是最終型別名；命名在實作期定。箭頭依賴方向一律由外往內。

| 層 | 模組（暫名） | 職責 | 碰不碰 I/O / 平台 |
|---|---|---|---|
| 領域 / 核心 | **monitor-core（判讀引擎）** | 純函式：吃一份 `SignalSnapshot`，吐一份 `TickVerdicts`。內含停滯判讀、gate-red 判讀、escalate「無可重試位置」判讀、收斂/去抖動的**規則**（門檻值由外部帶入，規則不內嵌數字） | 否（零依賴、可純單元測試） |
| 應用 / Use Case | **run-tick（流程編排）** | 一次 tick：經各輸出埠收集訊號→組 `SignalSnapshot`→呼叫 monitor-core→把 `TickVerdicts` 經輸出埠落地（寫看板、開 FIX 卡、推 Telegram、更新 monitor 狀態）。負責冪等/收斂的「落地時檢查」、降級時的略過與記錄 | 只透過 Port，不直接碰 I/O |
| 輸入埠（driving） | **TickTrigger** | 「觸發一次 tick」的入口契約。driving adapter 呼叫它 | — |
| 輸出埠（driven） | 見 §3.1 | 對外部世界的契約，由應用層呼叫、adapter 實作 | — |
| Adapter（最外層） | 見 §3.2 | 各 Port 的實作；**唯一**碰檔案、GitHub、Telegram、時鐘、排程、host 的地方 | 是 |

### 3.1 輸出埠（driven ports）— 契約（職責／輸入／輸出，不是程式碼）

| Port（暫名） | 職責 | 讀/寫 | 治理約束 |
|---|---|---|---|
| **BoardReadPort** | 讀目前 `board.json`：卡片的 `id/level/status/light/lightReason/updatedAt/owner/role/notes/history/parentId` | 讀 | — |
| **BoardWritePort** | **窄寫入**：只提供「設 🔴/🟡 + 寫 lightReason」「追加一則 notes（`by`=monitor）」「追加一筆 history」「建立一張 FIX 卡（🔴, level=Task, 指定 owner）」。**契約上不提供**設 🔵/Done、改 `approvedBy`、改 `status`、改 `.feature`/測試/CI 的任何方法 | 寫 | §0.3 的結構保證；落地一律經 `validate-board.ps1` 能通過的形狀 |
| **GitHubStatusPort** | 讀 PR 狀態、CI/checks 結果、分支擁有者推斷所需資料 | 讀 | token 只從環境變數；失效時回「不可用」而非拋錯讓 tick 崩 |
| ~~SessionLivenessPort~~ | **2026-12-19 移除**（OQ-1 決定只用 `updatedAt`+PR/CI 推斷停滯，不另判 session 活性，本埠會成空殼） | — | — |
| **ClockPort** | 提供「現在時間」（判門檻用） | 讀 | 可注入假時鐘做測試 |
| **NotifierPort** | 推一則 escalate 告警（Telegram） | 寫 | 只推 escalate；訊息不含 token/祕密（需求 §5） |
| **MonitorStatePort** | 承載 monitor 的最小去抖動/last-tick 狀態（哪些卡已 escalate 過、上次成功 tick 時間），供收斂與 D-1 | 讀寫 | 存放形式見 D-1 Story／§8；預設用既有 `notes` 推而不新增 board 欄位 |
| **ThresholdConfigPort** | 提供門檻設定（Q2 的數值） | 讀 | 設定值相對基準要寫明（LESSONS 2026-12-03） |

### 3.2 Adapter（最外層）

| Adapter（暫名） | 實作哪個 Port | 備註 |
|---|---|---|
| **ScheduledTickAdapter**（本批採用） | TickTrigger | **Q1 拍板 2026-12-19**：Windows scheduled task 驅動 tick、與看板 UI 脫鉤（`mcp__scheduled-tasks` 或原生 schtasks）。M1 的 driving adapter |
| ~~UiHostTickAdapter~~ | TickTrigger | **不在這批**（2026-12-19 Q1＝脫鉤）；未來若要「開看板時也即時跑」再加 |
| **BoardJsonFileAdapter** | BoardRead/WritePort | 讀寫 `docs/board.json`，寫回形狀相容 `board.schema.json` 與 `validate-board.ps1` |
| **GitHubAdapter** | GitHubStatusPort | 經 `gh` CLI 或 REST；token 從 `GITHUB_TOKEN` |
| ~~SessionLivenessAdapter~~ | — | **2026-12-19 移除**（OQ-1＝只用 updatedAt+PR/CI） |
| **SystemClockAdapter** | ClockPort | 包 OS 時鐘 |
| **TelegramAdapter** | NotifierPort | 經現有 `plugin_telegram` 通道 |
| **ConfigFileAdapter** | ThresholdConfigPort | 讀門檻設定檔（位置/格式待 Q2 連帶定） |
| **MonitorStateAdapter** | MonitorStatePort | 預設從 `board.json` 的 notes 推；若 D-1 選「看板可見」才可能加 top-level 欄位 |

### 3.3 執行檔、檔案位置與排程（S-ALERT-06，2026-12-24 補）

**執行檔**：`eluslot-alert-monitor` crate 內的 `alert-monitor`，是 driving adapter 的進入點，只負責解析參數與接線。跑一次 tick 就結束，不常駐、沒有 UI。

| 指令 | 作用 |
|---|---|
| `alert-monitor tick --root <專案根目錄> [--scheduled]` | 跑一次 tick。`--scheduled` 只由排程工作帶入，讓 `last-run.json` 記在排程那一格 |
| `alert-monitor enable --root …`／`disable --root …` | 開／關總開關；`enable` 同時記下啟用基準。由關到開時記新的基準，並提示「停用期間停住的卡不再追蹤，要等它們再次更新」 |
| `alert-monitor schedule install --root … [--every-minutes N] [--dry-run]` | 安裝排程（N 為 5～60 的整數，預設 15） |
| `alert-monitor schedule remove [--dry-run]`／`schedule status` | 移除排程／查狀態 |
| `alert-monitor board restore --root … [--dry-run]` | 由使用者手動執行：去掉看板上 monitor 的標記，讓 `git pull` 可以更新（§3.4） |

**檔案位置**：全部相對於 `--root`。`--root` 必填且必須是絕對路徑；不使用目前工作目錄（排程啟動時的工作目錄不是專案），也不把絕對路徑存回設定檔（LESSONS 2026-12-03）。

| 檔案（相對於 `--root`） | 內容 | 誰寫 |
|---|---|---|
| `docs/board.json` | 看板 | 只經 BoardWritePort |
| `tools/board/runtime/alert-monitor/config.json` | 設定，形狀見 `alert-monitor.example.json` | 使用者；`enable`／`disable` 只改 `alert_monitor.enabled` |
| `tools/board/runtime/alert-monitor/baseline.json` | 啟用基準時間 | 只有 `enable` |
| `tools/board/runtime/alert-monitor/state.json` | MonitorState（T07） | tick |
| `tools/board/runtime/alert-monitor/marks.json` | MonitorState 中不可遺失的事實（§3.4） | `enable` 建立；tick |
| `tools/board/runtime/alert-monitor/main-board.json`、`main-observed.json` | 看板過期時從 `origin/main` 取出的看板，與唯讀判讀的結果（§3.4） | tick |
| `tools/board/runtime/alert-monitor/branches.json` | 停住的工單分支與未對應的分支（§3.5）；損壞時重寫 | tick |
| `tools/board/runtime/alert-monitor/backups/` | 還原前的看板備份 | 只有 `board restore` |
| `tools/board/runtime/alert-monitor/last-run.json` | 排程與手動各一格：時間、exit code、固定文字原因、判讀對象（本地／`main` 唯讀／沒有判讀）、是否降級、token 變數當時有沒有設定；各自覆寫，不累積 | 持有鎖的 tick（關閉時與 exit 4 不寫） |
| `tools/board/runtime/alert-monitor/monitor.lock` | 單一執行的鎖 | tick |

- `tools/board/runtime/` 已在 `.gitignore`，不會進版控。不用 `.sgenaxis/`：產品的「建立專案」會自己建立那個資料夾。
- 基準不放進 `state.json`：T07 的 `StateFile` 遇到損壞內容會從空白重寫，基準會跟著不見。
- 換一個專案根目錄就是另一組設定、基準與狀態，不會互相讀到。`git clean -fdX` 會刪掉整組，下一次執行會以 exit 1 停下，不會當成重新啟用。

**一次 `tick` 的順序**：檢查參數 → 讀總開關（明確關閉就結束，exit 0，不驗其他設定、不碰看板、不連外）→ 取得鎖（拿不到就 exit 4）→ 驗設定 → 讀基準與 `marks.json` → 檢查工作目錄（§3.4）→ 跑 tick → 寫 `last-run.json` → 放開鎖。只有持有鎖的行程能寫 `last-run.json`，所以設定錯誤的那次（exit 1）不會蓋掉正在執行的那次。

**設定鍵**：只接受已實作的鍵。任何一層出現不認得的鍵都 exit 1 並指出鍵名，不可忽略；例如 T19 合併前寫了 `alert_monitor.mode: "observe"`，忽略它就會變成真的寫看板。新增鍵的工單（T10、T13、T19）同時把鍵加進允許清單。

| exit code | 意思 |
|---|---|
| 0 | tick 完成；或總開關關閉，什麼都沒做 |
| 1 | 參數、設定或基準不可用，要使用者處理；看板未讀寫 |
| 2 | tick 失敗（例如看板讀不到、寫不進去），下次再試 |
| 3 | tick 完成但降級：有卡或工單分支需要查 GitHub，但讀不到（含沒有設定 token）。沒有卡需要查時，沒有 token 仍是 0 |
| 4 | 已有另一個 monitor 在執行，這次直接退出 |
| 5 | 工作目錄不適合判讀：不在 `main`、有未推送的 commit、或 merge／rebase 未完成（§3.4）；要使用者處理，沒有判讀、看板未寫入 |
| 6 | 本地看板過期：未寫本地看板，已改用 `origin/main` 的看板唯讀判讀（T24；T24 合併前是「沒有判讀」）。要使用者更新工作目錄 |

同時符合 2 與 3 時回 2。被略過的單張卡（`skipped`）不改變 exit code，只記張數。

**啟用基準**：`enable` 先寫 `baseline.json` 再打開開關，中途中斷時開關仍是關的。以包在 BoardReadPort 外的一層過濾實作，`updatedAt` 早於基準的卡不交給 run-tick，所以 T08、T10、T13 之後加的判讀也一樣看不到舊卡，`run_tick` 不必改。比較的是 BoardReadPort 回報的進展時間（monitor 自己寫燈造成的 `updatedAt` 不算更新）；剛好等於基準的要處理。`updatedAt` 讀不懂的卡照舊由 run-tick 列入 `skipped`。基準遺失、讀不懂、或晚於現在，一律停止並回 exit 1，絕不視為「沒有基準＝全部處理」。

**單一執行**：以作業系統持有的獨占檔案鎖實作（檔案存在不代表被鎖住），行程結束或被強制中止時由系統放開，不靠 PID 或逾時猜測。非 Windows 平台本批不支援，回 exit 2。

**排程**：Windows 工作排程器，工作名稱固定 `\EluSlot\AlertMonitor`，以目前使用者執行（`InteractiveToken`、一般權限、不存密碼），所以**登出或關機時不跑，鎖定畫面時會跑**。錯過的時間點開機後補跑一次；同一工作不重疊啟動；執行時限＝`github_tick_budget_seconds` 加 5 分鐘；定時執行不跳出視窗。工作定義明寫 `DisallowStartIfOnBatteries` 與 `StopIfGoingOnBatteries` 為 `false`（Windows 的預設值會讓筆電用電池時不跑）。調高 `github_tick_budget_seconds` 後要重新執行 `schedule install`，否則仍用舊時限；`schedule status` 會提醒。

與工作排程器溝通用 `powershell.exe` 執行固定的指令稿，透過 `Schedule.Service` COM 介面，回傳固定格式的 JSON；值由 stdin 傳入，不拼進指令。不用 `schtasks.exe`：它的文字輸出會跟著 Windows 語言改變，而且「不存在」與「拒絕存取」的 exit code 相同。判斷只看錯誤代碼：`0x80070002`／`0x80070003`＝不存在，`0x80070005`＝拒絕存取，其他＝失敗；後兩者都不可說成「未安裝」。（2026-12-24 在本機以唯讀查詢確認過「不存在」回 `0x80070002`；拒絕存取未實測。）

**token**：只從專用環境變數 `ALERT_MONITOR_GH_TOKEN` 讀，不退回 `GH_TOKEN`／`GITHUB_TOKEN`；由 `runner.rs` 用既有的 `GhCliGitHub::new(runner, token)` 傳入，再由它放進 `gh` 子行程的環境，`github.rs` 不改。用專用變數是因為使用者層級的 `GH_TOKEN` 會讓同一帳號所有終端機的 `gh` 都改用這個只讀 token。排程以使用者身分執行，會拿到該使用者的「使用者環境變數」，所以由使用者自己在 Windows「編輯您的帳戶的環境變數」設定。`schedule status` 顯示的是**最近一次由排程啟動的執行**記下的結果，不看目前終端機的環境（兩者可能不同）；還沒由排程跑過就顯示「未知」。設好後下一次排程執行仍顯示未設定時，登出再登入。工作定義裡沒有欄位放 token，程式也不提供用參數傳 token 的方式。建議用只讀、只限這個 repo 的 fine-grained token。

**觀察模式**（T19）：`alert_monitor.mode` 只接受 `observe`（預設）與 `write`。`observe` 照常讀與判，但把 BoardWritePort 換成只記錄的版本：不寫燈、記事、歷史，不開 FIX 卡、不推 Telegram；通知只有分支停滯會推，由 `telegram_escalate.enabled` 決定、預設關閉（§3.5）；看板卡片的結果寫到 `observed.json`，以「卡＋進展時間＋燈」為鍵，每筆記第一次與最近一次看到的時間。切到 `write` 後，觀察期已停住的卡會在下一次執行一起被標記。

**Telegram 傳輸**（T20）：實作 T12 的 `TelegramChannel`，直接呼叫 Bot API。token 與收件對象只從 `ALERT_MONITOR_TELEGRAM_TOKEN`、`ALERT_MONITOR_TELEGRAM_CHAT_ID` 讀。

### 3.4 在主要工作目錄執行（S-ALERT-07，Owner 2026-12-24 拍板）

`--root` 指向使用者的主要工作目錄，直接讀寫那裡的 `docs/board.json`。monitor 的燈是**未提交的本地變更**，不會自己進 `main`。

**執行前檢查**（T21；在讀基準之後、判讀之前，`observe` 也要做）：

1. `--root` 是 git 工作目錄的最上層，目前分支是 `main`，沒有進行中的 merge／rebase／cherry-pick／revert。
2. 更新遠端追蹤 ref（見下）。
3. `HEAD` 是 `origin/main` 或它的祖先。`main` 上有還沒推送的 commit 就停，因為之後無法快轉更新。
4. `HEAD` 與 `origin/main` 的 `docs/board.json` 是同一個 blob。不同＝看板過期，改走唯讀判讀（見下）。只有其他檔案落後時照常判讀。

第 1、3 項不成立回 exit 5，第 2 項失敗回 exit 2，都不判讀；第 4 項不成立回 exit 6。三種都不寫本地看板、不推看板卡片的通知，原因記入 `last-run.json`，也不更新「最近成功」時間。分支監看（§3.5）在 exit 6 時照常判讀與通知，在 exit 5 與第 2 項失敗時不執行。每次寫看板之前再確認一次分支與 `HEAD` 沒變；變了就停止寫入，回 exit 5。這只能縮短、不能完全消除切換分支與寫入之間的空窗。

**看板過期時的唯讀判讀**（T24）：夜間只要有一次合併，本地看板就過期到早上；若只是停下，等於沒監控。所以把 `origin/main` 那個 commit 的看板取到 `main-board.json`，用同一套基準與規則判讀，結果寫到 `main-observed.json`（格式與 `observed.json` 相同、分開存）。不寫本地看板、不開 FIX 卡、**看板卡片的**停滯不推 Telegram（是否推送見 07 §8.2 OQ-R11）；分支的停滯照推（§3.5）。

- `last-run.json` 記「判讀對象＝`main` 唯讀」與 commit；有卡查不到 GitHub 時另記降級，exit 仍是 6。`main` 的看板不可用時回 exit 2。
- `write` 模式下，Red 起始時間照樣記進 `marks.json`，更新後沿用，不會從早上重新起算。`observe` 模式不記。
- 不更新「最近成功」時間：本地看板沒有被監看。第 1、3 項不成立時不做唯讀判讀，那是設定錯誤，要處理。

**fetch 由 monitor 執行：可以，採用。** 更新 `main` 只做這一種（分支另見 §3.5）：`git fetch --no-tags --no-write-fetch-head --no-recurse-submodules --no-auto-maintenance origin +refs/heads/main:refs/remotes/origin/main`。

- 會變的只有 `refs/remotes/origin/main`（含它的 reflog）與新增的 git 物件；工作檔案、暫存區、本地分支、`FETCH_HEAD` 都不動。所有 worktree 共用這個 ref，它們看到的 `origin/main` 也會前進，與任何人執行 fetch 的效果相同。
- 不用 GitHub API 比對：那會讓每次執行都需要 token，與「沒有卡需要查時不需要 token」衝突。
- 時限 30 秒，不可跳出登入視窗（`GIT_TERMINAL_PROMPT=0`、`GCM_INTERACTIVE=never`）；所有 git 呼叫都設 `GIT_OPTIONAL_LOCKS=0`，只讀的指令就不會去鎖或改寫暫存區；不把 monitor 的 token 交給 git。失敗、逾時、ref 被別的行程鎖住，都算「無法確認」：不沿用上次的 `origin/main` 判讀，下次再試。離線期間因此不會有新的燈。

**monitor 可以執行的 git 指令**：上面的 fetch，以及只讀的 `rev-parse`、`symbolic-ref`、`merge-base`、`cat-file`、`diff --cached --quiet`。不執行 commit、push、pull、reset、checkout、switch、restore、stash、add、merge、rebase、clean、gc。只在程式的一處啟動 git，以允許清單檢查，測試斷言清單以外一律拒絕。

**避免卡死**（T23）：看板有未提交的燈時，`git pull` 遇到新版看板會拒絕；不更新，看板就過期，monitor 也停。解法是由**使用者手動執行** `alert-monitor board restore --root … [--dry-run]`，再自己執行 `git pull --ff-only`。指令不代做 pull。

1. 取得 monitor 的鎖（正在執行就回 exit 4）。
2. 逐張比對看板與 `HEAD` 的看板。符合 `marks.json` 記錄的燈、原因、`updatedAt`、記事、歷史、FIX 卡與監控欄位＝monitor 的；其他一律當成人的，包含無法判斷的。
3. 有人的改動，或看板已暫存：列出卡片與欄位，exit 1，什麼都不改。
4. 備份到 `tools/board/runtime/alert-monitor/backups/`（不自動刪除），再把 `HEAD` 的內容（依 git 的換行設定轉換）寫到同資料夾的暫存檔。
5. **換檔前再比對一次**：重讀看板，必須與第 2 步比對、第 4 步備份的內容**逐 byte 相同**，且 `HEAD` 沒變；不同就刪掉暫存檔、看板不動，回 exit 2 並請使用者重來。相同才改名換掉。做法與 `boardjson.rs` 的 `replace_atomically` 相同。不動暫存區、commit 與其他檔案。

第 5 步的比對與改名之間仍有極小的空窗：那一瞬間存檔的人工修改會被蓋掉，備份裡也沒有。Windows 沒有「內容相同才換檔」的操作，無法完全消除；指令會提醒先關閉正在編輯看板的程式。

不要求在 `main` 上，所以切換分支之前也能用。還原後、pull 之前若剛好觸發：看板已過期就只做唯讀判讀，不會再擋住；看板沒過期而寫了燈，之後 `main` 又更新，就再做一次。比對看內容、不看排版；原檔在備份裡。

**燈丟掉後怎麼恢復**：下一次執行依新看板重新判讀、重新設燈。看板上的 `progress-at` 會一起消失，但那時 `updatedAt` 就是 `main` 的值，進展時間仍正確。重算不回來的事實放 MonitorState：

| 事實 | 放哪裡 | 為什麼不能只放看板 |
|---|---|---|
| Red 起始時間（T11、T13） | `marks.json` | 重算會變成「現在」，60 分鐘重新起算，事件鍵也變了，會重複通報 |
| 已通報的事件鍵（T13） | `marks.json`，推送成功後立刻存 | 「已 escalate」記事會被丟掉 |
| FIX 卡（T10） | `marks.json`，鍵為 PR 編號＋合併 commit | 卡只在本地，丟掉後會重開 |
| monitor 寫過的內容 | `marks.json` | `board restore` 靠它分辨是誰改的 |
| 最近成功／降級（T14） | `state.json` | T07 已經這樣做 |
| 燈、原因、記事 | 只在看板 | 可以重算 |

- **同一次停滯**＝卡片 ID＋真正的進展時間＋`status` 相同。相同且仍判為 Red，就沿用起始時間；GitHub 查不到而無法判斷時保留；有進展、離開 Red 或卡片消失就刪除。`main` 上本來就是 Red 的卡，用 monitor 第一次看到的時間。
- `marks.json` 屬於 MonitorState，但與 `state.json` 分開：`StateFile` 遇到損壞會從空白重寫，那會造成整批重複通報。由 `enable` 在檔案不存在時建立；之後遺失、讀不懂或格式版本不認得，就 exit 1。
- **先記再寫**：每次寫看板前，先把整批「準備寫入的內容」（卡片、進展時間、`status`、燈、原因、記事、歷史、寫入時間）存進 `marks.json` 並標為「準備中」；存不進去就不寫看板，回 exit 2。看板換檔成功後改標「已寫入」。寫入時間在存檔前就定好，看板與 `marks.json` 用同一個值。
- **中斷後補回**：tick 取得鎖、讀完 `marks.json` 就先處理「準備中」的內容，在檢查工作目錄**之前**，所以看板過期時也會補；`board restore` 在比對之前做同樣的事（dry run 只在記憶體中算，不存檔）。逐筆對照看板：看板上有就改標「已寫入」，Red 起始用當時的寫入時間；沒有就丟掉。因此不論在哪一步被中止，monitor 的標記都不會被當成人的改動，也就不會卡在「還原被拒、看板過期、無法 pull」。

**看板伺服器會自動 commit（2026-12-24 讀程式確認）**：`serve-board.ps1`（GuGuBoard，不在本 repo）監看每個登記的專案，`board.json` 變更約 2 秒後就在**目前分支**執行 `git add` 與 `git commit`（`Save-Commit`，參數 `-AutoCommit` 預設 `on`）；專案設了 `remoteSync` 時還會 push。

- 本專案已登記在該伺服器的設定裡，`remoteSync` 為關。本 repo 的歷史有它的 commit（`853e439b`、`5b709343`，作者 `file-watch`）。
- 所以伺服器開著時，monitor 的燈會變成本地 `main` 的 commit：`git pull --ff-only` 失敗，從這個 `main` 開的分支會把燈帶進別人的 PR，`board restore` 也救不了（已經在 `HEAD` 裡）。
- `-AutoCommit off` 對該伺服器的**所有**專案生效，沒有單一專案的設定。網頁上「設定情境狀態」與「清除範例」的 commit 不受這個參數控制。
- 啟用要求見 09 §4.1。萬一發生，第 3 項檢查會在下一次執行停住，不會一直累積；怎麼處理那個 commit 由使用者決定，工具不代做。本批不改該程式。

**限制**：本專案的卡片狀態隨 PR 一起合併，所以 `main` 上看不到開發中的進度。monitor 抓得到「合併後沒人驗收、沒結案」，抓不到「正在別的分支開發、還沒合併的卡停住」。

這直接影響 01 的情境 1：卡片改成 In Progress 的 commit 通常在功能分支上，合併時已經是 In Review 之後的狀態。2026-12-24 查 `main` 最近 60 版看板：已離開 Backlog 的 9 張 PD-ALERT 工單，沒有一張在 `main` 上出現過 In Progress。`main` 上另有 296 張 In Progress 的 Task，是早期留下的舊卡，啟用後沒有更新就由基準排除。所以**「session 死了、卡停在 In Progress」這個最主要的情境大半抓不到**。唯讀判讀 `origin/main` 也有同樣的限制。Rust 核心的判讀規則沒有錯，缺的是資料來源。補法見 §3.5（使用者 2026-12-24 同意）。

### 3.5 開發中途停住：看工單分支與開著的 PR（S-ALERT-08，2026-12-24 補）

**看什麼**（T25、T26）：同一個 repo 的所有 worktree 共用 ref，所以在主要工作目錄就看得到每個 worktree 已 commit、還沒推送的工作。

| 來源 | 怎麼讀 | 說明 |
|---|---|---|
| 本機分支 | `for-each-ref refs/heads`（`--no-merged=origin/main`，取尖端的 committer 時間） | 只看有自己 commit 的分支 |
| 遠端分支 | 先 fetch 到專用命名空間（見下），再 `for-each-ref refs/alert-monitor/heads` | 與本機同名時取較新的；GitHub 上已刪的不會出現 |
| 還沒有 commit 的本機分支 | `reflog show -n 1`，取分支最後一次移動的時間 | 只在這張工單沒有 PR、也沒有其他有 commit 的分支時採用，才看得到「派工後還沒 commit 就停了」 |
| PR | `gh api …/pulls?state=all&sort=updated`，讀到早於基準為止；沒對到 PR 的候選分支再以 `head=` 各查一次 | 經既有的 `GhRunner`；共用 `github_tick_budget_seconds` |

**fetch 到專用命名空間**：`git fetch --refmap= --prune --no-tags --no-write-fetch-head --no-recurse-submodules --no-auto-maintenance origin +refs/heads/*:refs/alert-monitor/heads/*`。`--refmap=` 讓它不順便更新 `refs/remotes/origin/*`；`--prune` 只刪 `refs/alert-monitor/heads/` 裡的，所以能反映 GitHub 上已刪的分支，又不動使用者的 ref（2026-12-24 在暫存 repo 確認）。先更新 `main`（§3.4），成功後才做這一步。

**這一步失敗或逾時**（`main` 已更新成功）：與讀不到 GitHub 相同，**全部分支都不下結論**（包括只在本機的），保留上次結果並註明「未更新」、不推送、記降級。看板判讀不受影響。不沿用命名空間裡的舊資料。

允許清單增加上面這一個完整的 fetch、`for-each-ref`、`reflog show`；其他形式的 `--prune` 與 `reflog` 的 `expire`／`delete` 仍拒絕。Task 清單、狀態與 `updatedAt` 由 T25 以 `cat-file` 從 `origin/main` 的看板讀出，不看本地看板，也不需要 T24。不 checkout、不需要心跳、不改開發代理的流程。

**分支對應工單**：

1. 用分支名。不分大小寫找出 `main` 看板上的 Task ID，前後必須是開頭、結尾或非英數字元；一個 ID 包在另一個較長的 ID 裡時取較長的。
2. 分支名找不到時，用它**開著的 PR 標題**，規則相同。
3. 剛好一個才算對到。兩個來源各自唯一但不同，或任一來源有兩個以上，都算對不到。
4. 對不到就只記進結果檔的「未對應」清單，不判燈、不推送。

2026-12-24 用本 repo 的 494 個分支名、458 張 Task 與 327 個 PR 實際跑過：

- 分支名唯一對到 116 個，對到兩個以上 0 個。`feature/pd-alert-…`、`claude/pd-alert-…-<hash>`、`claude/accept-pd-…`、`docs/PD-…`、`review/PD-…` 都能對到；`worktree-agent-<hash>`、`claude/<隨機名>`、`cursor/…`、`pr-<n>-verify` 對不到。
- PR 標題能多補一些（PR #150 之後的 177 個，分支名對到 32 個、加上標題 79 個），兩者矛盾 0 個。
- **不用 commit 標題**：最近 5 天沒有 PR 的分支中，只靠它才對到的全是驗證用的複本，工單早已合併，只會增加誤報。
- 工單還沒進 `main` 看板的分支對不到。例如目前開著的 `feature/PD-GIT-SPARSE-*`，它們的卡片只在分支上。先合併規劃 PR 再開工就沒有這個問題。

**以工單為單位判讀**：同一張工單的所有分支與開著的 PR 合在一起，活動時間取最近的一個。CI 在跑算「現在」；`branches.json` 會記住最後一次看到 CI 在跑的時間，CI 結束後不會退回很久以前的 commit 時間。

**不判的情況**：

- 分支的 PR 已合併或關閉，而且分支尖端就是該 PR 的 head SHA，或是它的祖先（本機落後）。本 repo 用 squash merge，合併後的分支在 git 看來仍是「未合併」，所以以 GitHub 的 PR 狀態為準。
  - 尖端有 head SHA 之後的新 commit：**重新納入**，當成沒有 PR 的分支。以下兩項「已有合併的 PR」與「`main` 上的狀態」不適用於它，Done 除外。
  - 本機沒有 head SHA 的物件而無法比較：只記錄，不判。
- PR 只收 head repo 就是本 repo 的；別的 repo（fork）的同名分支不可配對。
- 同一張工單已有合併的 PR，且沒有開著的 PR：之後由看板判讀，驗收用的分支不會誤報。
- `main` 看板上的狀態不是 Backlog、Todo、In Progress；或是 In Progress 且 `updatedAt` 不早於基準（看板判讀已涵蓋，不重複）。
- 最後活動早於啟用基準；時間讀不懂或晚於現在（列入記錄）。
- 讀不到 GitHub、沒有 token、分支 fetch 失敗、或時間預算用完：無法分辨有沒有 PR，**全部分支都不下結論**，保留上次結果並註明「未更新」、不推送，這次算降級（exit 3；看板過期時仍是 6，另記降級）。

**試算**（2026-12-24，用臨時腳本對本 repo 套用以上規則，不含 CI 狀態）：基準設在 5 天前時，對到工單且需要判的有 3 張。T08（有 PR）與 `PD-DA-SHELL-01`（剛派工、還沒 commit）正常；`PD-ALERT-GUARD-CHECK-01`（T04）是 Red：commit 只在本機、沒有 PR、三天多沒有動作。已合併工單留下的分支與驗收用分支都沒有誤報。另有 29 個未對應的分支。

**門檻**：沒有 PR 用 `in_progress`（120／240），有開著的 PR 用 `review_qa`（240／720），含邊界，都來自既有設定，沒有新的設定鍵。沿用 `classify_stall`。

**呈現：不在看板亮燈**，寫進 `tools/board/runtime/alert-monitor/branches.json`，`last-run.json` 與 `schedule status` 顯示停住的張數，Red 由 Telegram 通知。理由：

1. 這些卡在 `main` 上多半是 Backlog／Todo。monitor 不可改狀態，「還沒開始」的卡亮紅燈會誤導人，也看不出是哪個分支。
2. 亮燈會在工作目錄留下未提交的變更，每次更新都要先還原；這類停滯正好最常發生在 `main` 一直前進的時候。
3. 看板過期時（夜間）本來就不能寫本地看板，結果檔與 Telegram 仍然有效。

**通知**（T28）：Red 持續達到 T13 的 `escalate_after_red_minutes`（60）後推一則。Red 起始＝最後活動＋severe，可以重算，不必另存；事件鍵＝工單＋最後活動時間，推送成功後記進 `marks.json`。不套用 T11 的「無可重試位置」：那個規則把還能 rebase 的 PR 視為可重試，開著的 PR 停住就永遠不會通知。訊息只放工單 ID、分支名、PR 編號與分鐘數，不放 PR 標題或卡片文字；結尾二選一：

- 「CI 綠，等你合併」：PR 開著、不是草稿、最新 commit 的檢查全部通過。
- 「沒有動靜」：其他情況。

**分支通知與看板通知分開**：分支通知不寫看板，所以只看 `telegram_escalate.enabled`，`observe` 與 `write` 都會推，本地看板過期時也推。看板卡片的通知（T13）看的是看板上的 Red，只有 `write` 模式、看板沒過期時才會發生。

**仍看不到**：還沒 commit 的修改（所以長時間不 commit 的工作會被當成停住）；detached HEAD 的 worktree；別台機器上沒推送的 commit。等使用者自己合併的 PR 超過 12 小時也會是 Red，通知會寫明是在等合併。

## 4. 依賴圖（由外往內，內層不引用外層）

```
 driving adapter                       driven adapters (唯一碰外部的地方)
 ┌─────────────────┐                   ┌──────────────────────────────────────┐
 │ ScheduledTick   │                   │ BoardJsonFile  GitHub   ConfigFile     │
 │  (本批唯一)      │                   │ SystemClock    Telegram MonitorState   │
 └───────┬─────────┘                   │ (SessionLiveness removed 2026-12-19)   │
         │ (TickTrigger 輸入埠)         └───────▲──────────────────────────────┘
         ▼                                     │ (實作輸出埠)
   ┌───────────────────────────────────────────┴───────┐
   │ 應用層  run-tick（流程編排：收集→判讀→落地→收斂/降級）│
   └───────────────────────┬───────────────────────────┘
                           │ 只呼叫輸出埠介面 + monitor-core
                           ▼
                 ┌───────────────────────┐
                 │ 領域層 monitor-core    │  ← 純函式，零 I/O，零平台，零外部依賴
                 │ SignalSnapshot→Verdicts│
                 └───────────────────────┘
```

必要耦合（每一處都要有理由）：

| 耦合 | 為什麼必要 |
|---|---|
| run-tick → monitor-core | 應用層要呼叫判讀引擎，這是由外往內的合法方向 |
| run-tick → 各輸出埠（介面） | 應用層要收集訊號與落地，依賴反轉：依賴 Port 介面而非 adapter 實作 |
| driving adapter → TickTrigger | 外部驅動要有入口，合法的「輸入 adapter → 應用層」方向 |

沒有其他耦合：adapter 之間不互相引用；monitor-core 不 import 任何 adapter 或 Port 實作；UI/host 不直接碰 monitor-core。

## 5. 跨層資料流（每個主要 Use Case 一條）

**UC-1 停滯偵測（對 02 的 S2/S3；2026-12-19 改兩訊號）**
1. ScheduledTick 呼叫 TickTrigger。
2. run-tick 經 BoardReadPort 讀卡、ThresholdConfigPort 讀門檻、ClockPort 取現在、GitHubStatusPort 取 PR/CI、MonitorStatePort 取上次狀態 → 組 `SignalSnapshot`。（**不再問 session 活性**）
3. monitor-core 判讀：某卡 `updatedAt` 超門檻、且 PR/CI 無進展 → 產出 verdict「設 🟡/🔴 + reason」（**兩訊號**：updatedAt + PR/CI）。
4. run-tick 收斂檢查（同狀態不重複）→ 經 BoardWritePort 設燈＋追加 notes/history。

**UC-2 gate-red → FIX 卡（S4）**
1–2 同上。3. monitor-core 偵測 GATE 後漏網（如 main CI 紅）→ verdict「開一張 🔴 FIX 卡，owner=擁有分支的人」。4. run-tick 經 BoardWritePort 建 FIX 卡（若尚未存在；冪等：同一漏網不重複開）。

**UC-3 escalate → Telegram（S5）**
3. monitor-core 判某 🔴 為「無可重試位置」（Q3 準則）→ verdict「escalate」。4. run-tick 查 MonitorStatePort：此卡未 escalate 過 → 經 NotifierPort 推 Telegram → 經 BoardWritePort 追加一則「已 escalate」notes、經 MonitorStatePort 記錄去抖動。

**UC-4 降級（S6）**
2. GitHubStatusPort 回「不可用」。3. monitor-core 收到「GitHub 訊號缺」的快照 → 對需要 GitHub 的判讀一律產出「本 tick 不判、不改燈」verdict。4. run-tick 不動任何燈，經 MonitorStatePort/log 記一則「本 tick 未取得 GitHub：<原因>」。下個 tick 自動恢復。

## 6. 目錄結構（骨架，Rust）

```
<新 Rust crate 或模組根>/
  core/        monitor-core 判讀引擎（純領域；零 I/O）
    snapshot   SignalSnapshot 型別
    verdict    TickVerdicts 型別
    rules/     停滯、gate-red、escalate、收斂 規則（門檻由外帶入）
  app/         run-tick 流程編排（只依賴 ports + core）
  ports/       BoardRead/Write, GitHubStatus, Clock, Notifier, MonitorState, ThresholdConfig, TickTrigger
  adapters/    boardjson/ github/ clock/ telegram/ config/ state/ tick-scheduled/   (本批不含 session/ 與 tick-ui/)
  tests/       core 純單元測試 + app 用假 Port 的整合測試 + 分層依賴檢查
```

目錄分層能一眼看出依賴方向；`core/` 不得 import `adapters/`（實作期加分層依賴檢查測試，對應 skill 的「內層不得引用外層」）。

## 7. 治理與安全（架構層面，**含敏感路徑標注**）

- **BoardWritePort 的窄契約**是 monitor「絕不設 Blue/Done」的**結構性**保證（§0.3），不是靠紀律。落地寫入一律產生 `validate-board.ps1` 能通過的形狀。
- **Q4（monitor 的 `by`/`role`）的兩條路**：
  - **路 1（建議，盡量走這條）**：monitor 寫回時用一個 `by` 字串（例 `monitor`），但在 guard 眼中**沿用既有允許設 🔴/🟡＋加 notes 的角色**，不新增 guard 角色 → **不動 guard，不需要 `guard-change` 標籤**。前提是 guard 現有規則允許「非 dev-agent 來源設 🟡/🔴＋append notes」。這點**要在實作前對 guard 現行規則核對**（§8 OQ-3；已圈進 S-ALERT-01）。
  - **路 2（盡量避免）**：若 guard 必須新增一個 monitor 角色才能放行，那會修改 `.github/ai-dev-guard/`／`.githooks/` 的保護檔 → **保護檔變更，必須：先加 `guard-change`（或對應）標籤再推送（LESSONS 2026-11-25），且經 CODEOWNERS 審核**。此時 monitor 絕不可借 verifier/high-tier 身分（會違反「驗證者≠開發者」與「只有高階/Owner 設 Blue」治理硬規則）。
  - 兩條路都**嚴禁** monitor 碰 `approvedBy`、`.feature`、測試、CI、`status`（搬卡）。
- **祕密**：`GITHUB_TOKEN`、Telegram token 只從環境變數讀，不進 `board.json`、不進 notes 內文、不進 log（需求 §5）。
- **路徑比對**（gate-red 指回「擁有分支的人」時若要比對分支/路徑）：沿用 LESSONS 2026-12-03/12-05 的邊界清單（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫），不要只用字串前綴。
- **驗證者≠開發者**：monitor 是觀測角色，不是 verifier、也不是 dev；它的輸出（燈/notes/FIX 卡）是「提示有人要處理」，不取代獨立驗收。

## 8. 架構層面的未決問題（需 Owner／後續確認）

- ~~OQ-main（技術棧）~~ **已結案 2026-12-19＝Rust**（§2、§0.5）。
- ~~Q1（tick host 脫鉤？）~~ **已結案 2026-12-19＝ScheduledTick 脫鉤**；M1 driving adapter 即 ScheduledTick，UiHostTick 不在這批（§0.5、§3.2）。
- ~~OQ-1（session 活性訊號來源）~~ **已結案 2026-12-19＝只用 `updatedAt`+PR/CI、不另判 session 活性**；`SessionLivenessPort` 移除，三訊號→兩訊號（§3.1、§5、§0.5）。
- **OQ-2 / D-1（MonitorStatePort 存放與 monitor 自身可見性）**：去抖動與 last-tick 狀態放哪？預設從 `board.json` notes 推（不加欄位）。**D-1 已升為 `04-stories.md` 的正式 Story**（tick 脫鉤後 Owner 需看出 monitor 是否活著/降級）；其「呈現在看板 top-level 欄位 vs 只寫 log」仍是 Story 內的子決策（可能牽涉 `board.schema.json`＋`validate-board.ps1`）。
- **OQ-3（guard 現行規則核對）**：確認 guard 是否已允許「非 dev-agent 來源設 🟡/🔴＋append notes」。若已允許 → 走 §7 路 1，不動 guard；若不允許 → 走路 2（保護檔變更，guard-change＋CODEOWNERS）。**實作前必須核對；已圈進 `04-stories.md` 的 S-ALERT-01 範圍**，優先路 1。
- **看板 viewer 對齊**（承 02 §6）：repo 內目前是 `board_watch.py`(:28789)，skill 描述的 `serve-board.ps1`(:8765)＋`board.html` 尚未入庫。monitor 寫 `board.json`（與 viewer 無關），但「Owner 從哪個畫面看燈」實作前要確認實際 host。
- **Q2（門檻值）、Q3（無可重試位置準則）**：monitor-core 的規則已把它們設計成「由外帶入／規則不內嵌數字」，數值與準則留到 BDD/TDD 步定。

## 9. 空殼（技術棧已定，現在可建）

skill 步驟 3 要求「建出可在每個目標平台編譯、啟動的空殼」。技術棧已定（§2＝Rust），**空殼現在可建**：依 §6 建新 Rust crate/模組的空目錄與可 `cargo build`／啟動的最小骨架，並加「`core/` 不 import `adapters/`」的分層依賴檢查。**排程**：把它當作實作期 **S-ALERT-01 的第一張 Task**（`04-stories.md` §5 ①），本預製期不先寫 code。

## 10. 本步驟交付與下一步

- **交付**：本架構文件（`docs/product-plan/alert-monitor/03-architecture.md`）。
- **狀態更新（2026-12-19）**：本架構已 Owner 核准；OQ-main（Rust）、Q1（ScheduledTick 脫鉤）、OQ-1（只用 updatedAt+PR/CI）皆已拍板並折入本文件，後續 04/05 已依此對齊。
- **未做（刻意留給後續步驟）**：TDD 封包（6）、工單（7）、看板卡（8）、發布規劃（9）、以及 §9 的空殼（排為 S-ALERT-01 第一張 Task）。
- **剩餘待決**：Q2 門檻、Q3 escalate 準則、OQ-3 guard 核對（已圈進 S-ALERT-01）、OQ-Epic、D-1 的呈現子決策。
