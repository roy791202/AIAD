# ALERT / Pipeline Monitor — 架構骨架（預製期步驟 3）

> 層級標註：**[L1 架構]**。本文件只到「選哪種架構、切哪些模組與層、定哪些 Port、資料怎麼流、目錄長怎樣、依賴往哪個方向」這一層。各函式的實作、演算法、具體程式碼（L3）留給實作期；本文件不寫 code。
>
> 依據：[01-requirements.md](01-requirements.md)（Owner 2026-12-19 核准）、[02-ui-ux.md](02-ui-ux.md)（Owner 2026-12-19 核准）。狀態：**草案，待 Owner 核准**。

## 0. 本步驟最關鍵的設計主張（先講結論）

1. **「誰觸發 tick」是一個 driving adapter（輸入埠的實作），不是核心結構。** 所以 **Q1（tick host 要不要與看板 UI 脫鉤）本輪仍未定，也不阻擋本架構**——它只決定「哪一個 driving adapter 在哪個里程碑出貨」，核心（判讀引擎）完全不受影響。
2. **判讀是純領域邏輯**：給它一份「訊號快照」（看板卡 + GitHub 狀態 + 門檻 + 現在時間 + 上次 monitor 狀態），它產出一組「裁決」（哪張卡→什麼燈＋原因、哪個 gate-red→開 FIX 卡、哪個→escalate）。它不碰檔案、不連網、不綁平台、可純單元測試。
3. **治理安全靠「窄的輸出埠」在結構上保證**：寫回看板的 Port 在型別上就**只能**設 🔴/🟡、追加 notes/history、開 FIX 卡；**結構上無法**設 🔵/Done、改 `approvedBy`、搬 `status`、碰 `.feature`/測試/CI。這比「靠紀律不要那樣做」強。
4. **此架構有一處治理敏感相依**：Q4（monitor 的 `by`/`role` 身分）若最後需要讓 guard 認得一個新角色，那會動到 `.github/ai-dev-guard/`／`.githooks/`——**保護檔變更，需 `guard-change` 標籤＋CODEOWNERS 審核**。見 §7，本架構先設計成「盡量不需要改 guard」的方向。

## 1. 架構選型

**採用專案既有的六角形（Ports & Adapters）＋ 洋蔥，不換、不加 CQRS。**

為什麼六角形特別適合這個 Feature（對照選型規則）：

- **多種入口（driving）**：tick 可能由「看板 UI host（`serve-board`）」驅動，也可能由「獨立 Windows 排程」驅動，甚至兩者（Q1 的三個選項）。六角形把「誰驅動」放在最外層 adapter，核心不因此改變——正好解決 Q1 未定的問題。
- **多種外部輸出（driven）**：要讀/寫 `board.json`（檔案）、讀 GitHub（PR/CI）、推 Telegram、取現在時間。每個都是一個輸出埠，各自一個 adapter，任一失效可降級（需求 §5 高可用）。
- **可測試性**：判讀規則（門檻、停滯、無可重試位置）是這個 Feature 的風險核心，必須能在不碰檔案/網路下跑純單元測試，並涵蓋降級情境——洋蔥式的純領域層正是為此。

考慮過但不採用：

| 替代方案 | 不採用的理由 |
|---|---|
| 把判讀邏輯直接寫在 `serve-board.ps1`（或 `board_watch.py`）的 tick 迴圈裡 | 判讀規則與「檔案 I/O＋GitHub＋排程」綁死，無法純單元測試，且被 Q1 的 host 選擇綁架。違反分層與「非必要不耦合」。 |
| 三層式（表現→業務→資料） | 沒有單一「資料庫」核心；外部依賴是三個異質來源（檔案、GitHub、Telegram）＋多種驅動，三層撐不住替換與降級需求。 |
| CQRS 讀寫分離 | tick 是「讀訊號→判讀→寫回」的單一流程，沒有讀寫效能懸殊或複雜查詢；拆兩套資料模型是過度設計。 |
| 把 monitor 的燈直接存成新的資料庫／狀態機服務 | 看板狀態的 canonical 就是 `board.json`＋git 版本史；再引入一個狀態儲存會造成雙真相來源。monitor 的「去抖動狀態」用最小的 MonitorStatePort 承載即可（§3）。 |

**未來升級條件**：若之後要同時監控多專案、多 Owner，或要對接第二種告警通道（Slack/email）且需要複雜路由，再在 NotifierPort 之上加路由層；若判讀需要歷史趨勢查詢（不只當下快照），再考慮把「訊號歷史」讀端拆出（往 CQRS 的讀端靠），目前不做。

## 2. 技術棧：核心放哪個語言（**本步驟需 Owner 拍板的主決策，與 Q1 綁定**）

判讀核心要能純單元測試、跨平台、不綁 host。候選與取捨：

| 選項 | 判讀核心語言 | 優點 | 代價 | 與 Q1 的關係 |
|---|---|---|---|---|
| **A（建議）** | **Rust**（新 crate，沿用既有 `sgenaxis-*` 六角形慣例，`cargo test` + 分層依賴檢查已有基礎設施） | 與現有 host 架構一致、強型別讓「窄輸出埠」在編譯期就擋掉違規寫入、測試與 guard 基礎設施現成 | tick host 若是 PowerShell/排程，需要一個薄的 driving adapter 去呼叫這個 Rust 執行檔／函式 | tick host（Q1）用任何語言都能當 driving adapter 去驅動 Rust 核心 |
| B | Python（沿用 `board_watch.py` 生態） | 讀 JSON／打 GitHub／推 Telegram 的膠水快 | 純領域分層與「編譯期擋違規」較弱，要靠測試與約定；與現有 Rust 核心架構不一致，多一套語言 | 若 Q1 選「獨立排程跑 Python」較順 |
| C | PowerShell（沿用 `serve-board.ps1`） | 與既有 tick host 同語言，部署最省 | 純領域邏輯難寫測試、難做分層依賴檢查，風險核心最不該放這 | 僅在 Q1 選「只在 serve-board 內跑」且不介意弱測試時 |

**建議 A（Rust 核心）**，理由：判讀規則是本 Feature 的風險核心，Rust 的型別系統能把 §0.3 的「窄輸出埠」變成編譯期保證，且與現有六角形、測試與 guard 基礎設施一致。**但此決策與 Q1 綁定**（tick host 的語言／部署形態影響 driving adapter 怎麼寫），所以**列為本步驟待 Owner 拍板**；Owner 給 Q1 方向時一併定核心語言。下面 §3–§5 的結構在三種語言下都成立（Port/層次相同），只是 adapter 實作語言不同。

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
| **SessionLivenessPort** | 回答「某張卡對應的 session 是否還活著」——**用現有訊號推斷，不加心跳**（前提 B）。訊號來源**待確認**（見 §8 OQ-1） | 讀 | 不得要求 dev-agent 回報、不得改實作期 skill |
| **ClockPort** | 提供「現在時間」（判門檻用） | 讀 | 可注入假時鐘做測試 |
| **NotifierPort** | 推一則 escalate 告警（Telegram） | 寫 | 只推 escalate；訊息不含 token/祕密（需求 §5） |
| **MonitorStatePort** | 承載 monitor 的最小去抖動/last-tick 狀態（哪些卡已 escalate 過、上次成功 tick 時間），供收斂與 D-1 | 讀寫 | 存放形式待 D-1/§8 OQ-2 定；預設用既有 `notes` 推而不新增 board 欄位 |
| **ThresholdConfigPort** | 提供門檻設定（Q2 的數值） | 讀 | 設定值相對基準要寫明（LESSONS 2026-12-03） |

### 3.2 Adapter（最外層，Q1/Q2/Q4 的落點）

| Adapter（暫名） | 實作哪個 Port | 備註 / 待決關聯 |
|---|---|---|
| **UiHostTickAdapter** | TickTrigger | 在 `serve-board` host 迴圈內驅動 tick。**Q1 選項 B/C 會用** |
| **ScheduledTickAdapter** | TickTrigger | Windows scheduled task 驅動 tick，與看板 UI 脫鉤。**Q1 選項 A/C 會用**（`mcp__scheduled-tasks` 或原生 schtasks） |
| **BoardJsonFileAdapter** | BoardRead/WritePort | 讀寫 `docs/board.json`，寫回形狀相容 `board.schema.json` 與 `validate-board.ps1` |
| **GitHubAdapter** | GitHubStatusPort | 經 `gh` CLI 或 REST；token 從 `GITHUB_TOKEN` |
| **SessionLivenessAdapter** | SessionLivenessPort | 訊號來源待 OQ-1 定（例：dispatch 紀錄／執行中行程／linked-sessions 清單） |
| **SystemClockAdapter** | ClockPort | 包 OS 時鐘 |
| **TelegramAdapter** | NotifierPort | 經現有 `plugin_telegram` 通道 |
| **ConfigFileAdapter** | ThresholdConfigPort | 讀門檻設定檔（位置/格式待 Q2 連帶定） |
| **MonitorStateAdapter** | MonitorStatePort | 預設從 `board.json` 的 notes 推；若 D-1 選 (b) 才可能加 top-level 欄位 |

## 4. 依賴圖（由外往內，內層不引用外層）

```
 driving adapters                      driven adapters (唯一碰外部的地方)
 ┌─────────────────┐                   ┌──────────────────────────────────────┐
 │ UiHostTick      │                   │ BoardJsonFile  GitHub  SessionLiveness │
 │ ScheduledTick   │                   │ SystemClock    Telegram ConfigFile     │
 └───────┬─────────┘                   │ MonitorState                           │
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

**UC-1 停滯偵測（對 02 的 S2/S3）**
1. driving adapter 呼叫 TickTrigger。
2. run-tick 經 BoardReadPort 讀卡、ThresholdConfigPort 讀門檻、ClockPort 取現在、SessionLivenessPort 問活性、GitHubStatusPort 取 PR/CI、MonitorStatePort 取上次狀態 → 組 `SignalSnapshot`。
3. monitor-core 判讀：某卡超門檻且 session 可疑 → 產出 verdict「設 🟡/🔴 + reason」。
4. run-tick 收斂檢查（同狀態不重複）→ 經 BoardWritePort 設燈＋追加 notes/history。

**UC-2 gate-red → FIX 卡（S4）**
1–2 同上。3. monitor-core 偵測 GATE 後漏網（如 main CI 紅）→ verdict「開一張 🔴 FIX 卡，owner=擁有分支的人」。4. run-tick 經 BoardWritePort 建 FIX 卡（若尚未存在；冪等：同一漏網不重複開）。

**UC-3 escalate → Telegram（S5）**
3. monitor-core 判某 🔴 為「無可重試位置」（Q3 準則）→ verdict「escalate」。4. run-tick 查 MonitorStatePort：此卡未 escalate 過 → 經 NotifierPort 推 Telegram → 經 BoardWritePort 追加一則「已 escalate」notes、經 MonitorStatePort 記錄去抖動。

**UC-4 降級（S6）**
2. GitHubStatusPort 回「不可用」。3. monitor-core 收到「GitHub 訊號缺」的快照 → 對需要 GitHub 的判讀一律產出「本 tick 不判、不改燈」verdict。4. run-tick 不動任何燈，經 MonitorStatePort/log 記一則「本 tick 未取得 GitHub：<原因>」。下個 tick 自動恢復。

## 6. 目錄結構（骨架，語言定案後落地）

以建議 A（Rust 新 crate）為例；B/C 的層次相同、只換語言與目錄慣例：

```
<新 crate 或模組根>/
  core/        monitor-core 判讀引擎（純領域；零 I/O）
    snapshot   SignalSnapshot 型別
    verdict    TickVerdicts 型別
    rules/     停滯、gate-red、escalate、收斂 規則（門檻由外帶入）
  app/         run-tick 流程編排（只依賴 ports + core）
  ports/       BoardRead/Write, GitHubStatus, SessionLiveness, Clock, Notifier, MonitorState, ThresholdConfig, TickTrigger
  adapters/    boardjson/ github/ session/ clock/ telegram/ config/ state/ tick-ui/ tick-scheduled/
  tests/       core 純單元測試 + app 用假 Port 的整合測試 + 分層依賴檢查
```

目錄分層能一眼看出依賴方向；`core/` 不得 import `adapters/`（實作期加分層依賴檢查測試，對應 skill 的「內層不得引用外層」）。

## 7. 治理與安全（架構層面，**含敏感路徑標注**）

- **BoardWritePort 的窄契約**是 monitor「絕不設 Blue/Done」的**結構性**保證（§0.3），不是靠紀律。落地寫入一律產生 `validate-board.ps1` 能通過的形狀。
- **Q4（monitor 的 `by`/`role`）的兩條路**：
  - **路 1（建議，盡量走這條）**：monitor 寫回時用一個 `by` 字串（例 `monitor`），但在 guard 眼中**沿用既有允許設 🔴/🟡＋加 notes 的角色**，不新增 guard 角色 → **不動 guard，不需要 `guard-change` 標籤**。前提是 guard 現有規則允許「非 dev-agent 來源設 🟡/🔴＋append notes」。這點**要在實作前對 guard 現行規則核對**（§8 OQ-3）。
  - **路 2（盡量避免）**：若 guard 必須新增一個 monitor 角色才能放行，那會修改 `.github/ai-dev-guard/`／`.githooks/` 的保護檔 → **保護檔變更，必須：先加 `guard-change`（或對應）標籤再推送（LESSONS 2026-11-25），且經 CODEOWNERS 審核**。此時 monitor 絕不可借 verifier/high-tier 身分（會違反「驗證者≠開發者」與「只有高階/Owner 設 Blue」治理硬規則）。
  - 兩條路都**嚴禁** monitor 碰 `approvedBy`、`.feature`、測試、CI、`status`（搬卡）。
- **祕密**：`GITHUB_TOKEN`、Telegram token 只從環境變數讀，不進 `board.json`、不進 notes 內文、不進 log（需求 §5）。
- **路徑比對**（gate-red 指回「擁有分支的人」時若要比對分支/路徑）：沿用 LESSONS 2026-12-03/12-05 的邊界清單（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫），不要只用字串前綴。
- **驗證者≠開發者**：monitor 是觀測角色，不是 verifier、也不是 dev；它的輸出（燈/notes/FIX 卡）是「提示有人要處理」，不取代獨立驗收。

## 8. 架構層面的未決問題（需 Owner／後續確認）

> 這些是進步驟 4（Stories/Epics）前、或實作前要定的架構待決。本文件只列，不自己拍板。

- **OQ-main（技術棧）**：§2 的核心語言 A/B/C，**與 Q1 綁定**，請 Owner 一併定。
- **Q1（tick host 脫鉤？）**：決定出哪個 driving adapter（UiHostTick / ScheduledTick / 兩者）。核心不受影響，但決定 M1 起點與部署形態。**仍待 Owner。**
- **OQ-1（SessionLivenessPort 的訊號來源）**：「用現有訊號推斷 session 活著與否」具體讀什麼？候選：dispatch 紀錄、執行中行程、linked-sessions 清單、或「只靠 `updatedAt`+PR/CI 不另判 session 活性」。**必須在 BDD 前定**，否則 UC-1 的判讀無法寫情境。
- **OQ-2 / D-1（MonitorStatePort 的存放）**：去抖動與 last-tick 狀態放哪？預設從 `board.json` notes 推（不加欄位）；D-1 若要可見心跳才可能加 top-level 欄位（牽涉 `board.schema.json`＋`validate-board.ps1` 相容）。**與 Q1 綁定。**
- **OQ-3（guard 現行規則核對）**：確認 guard 是否已允許「非 dev-agent 來源設 🟡/🔴＋append notes」。若已允許 → 走 §7 路 1，不動 guard；若不允許 → 走路 2（保護檔變更，guard-change＋CODEOWNERS）。**實作前必須核對。**
- **看板 viewer 對齊**（承 02 §6）：repo 內目前是 `board_watch.py`(:28789)，skill 描述的 `serve-board.ps1`(:8765)＋`board.html` 尚未入庫。monitor 寫 `board.json`（與 viewer 無關），但「Owner 從哪個畫面看燈」與 Q1 的 UiHostTick 落點相關，實作前要確認實際 host。
- **Q2（門檻值）、Q3（無可重試位置準則）**：monitor-core 的規則已把它們設計成「由外帶入／規則不內嵌數字」，數值與準則留到 BDD/TDD 步定。

## 9. 空殼（本步驟不建，理由）

skill 步驟 3 要求「建出可在每個目標平台編譯、啟動的空殼」。**本步驟刻意不建空殼**，理由：空殼的語言與目錄（§2、§6）取決於 OQ-main／Q1，Owner 尚未拍板；在未定語言前先建 Rust 空殼會預設了尚待決定的主決策。**建議**：Owner 定了 §2 技術棧與 Q1 後，把「建可編譯/啟動的空殼」當作實作期的第一張工單（或步驟 3 的一次補強），屆時再落地 §6 的目錄並加「`core/` 不 import `adapters/`」的分層依賴檢查。

## 10. 本步驟交付與下一步

- **交付**：本架構文件（`docs/product-plan/alert-monitor/03-architecture.md`）。
- **未做（刻意留給後續步驟）**：Stories/Epics（4）、BDD（5）、TDD 封包（6）、工單（7）、看板卡（8）、發布規劃（9）、以及 §9 的空殼。
- **下一步需要 Owner**：核准本架構後才進步驟 4（Stories/Epics）。進步驟 4 前**最好先給**：OQ-main＋Q1（技術棧/tick host）、OQ-1（session 活性訊號來源）——這兩項會直接影響 Story 怎麼切；Q2/Q3/OQ-3/D-1 可在對應步驟再定。
