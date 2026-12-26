# ALERT / Pipeline Monitor — 工作層級（預製期步驟 4）

> 層級標註：**[L0 範圍 → 工作層級]**。本文件把需求切成 Epic → Feature → User Story（使用者視角、估 Story Point），對應模組/層級/畫面。**不寫** BDD 情境（步驟 5）、TDD（步驟 6）、Task 工時（步驟 7）、看板卡（步驟 8）、程式碼。
>
> 依據：[01-requirements.md](01-requirements.md)、[02-ui-ux.md](02-ui-ux.md)、[03-architecture.md](03-architecture.md)（Owner 2026-12-19 皆核准）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-19 拍板已折入**（見 03 §0.5）：技術棧＝Rust；Q1＝ScheduledTick 脫鉤；OQ-1＝只用 `updatedAt`+PR/CI（移除 SessionLivenessPort，三訊號→兩訊號）。連帶：D-1 升為正式 Story（S-ALERT-05）；guard 核對（OQ-3）圈進 S-ALERT-01。

## 1. 上層歸屬（Epic / Feature）

- **Feature（本案）**：ALERT / Pipeline Monitor（產線監控告警）。
- **看板沒有 Feature 層**（`board.json` 只有 Epic → Story → Task）。所以在看板上，這個 Feature 用**一張 Epic**承載，Story 直接掛在它底下。
- **Epic 歸屬（需 Owner 點頭，見 §6 OQ-Epic）**：現有 21 張 Epic 沒有一張是「產線自我監控」主題。兩個選項：
  - **選項 A（建議）**：新開一張 Epic `EPIC-ALERT-MONITOR`「ALERT／Pipeline Monitor：產線自我監控告警（開發側）」，本案 Story 掛其下。
  - **選項 B**：掛在既有 `PD-RUST-CONTINUOUS-01`「持續協調…」底下（缺點：那是 meta 協調卡，不是產品 Epic）。
- 本文件不建任何卡（看板卡是步驟 8，且本輪不碰 `docs/board.json`）；此處只規劃層級。

## 2. Stories（對齊里程碑 M1→M2→M3）

> SP 為估算（Fibonacci）。每張 Story 設計成一個 Sprint 內可完成、交付一個可觀察的 Owner 價值。

### S-ALERT-01：monitor 定期（獨立排程）跑，把逾時停滯的卡標燈（M1）

- **使用者故事**：身為 Owner，我想要一個由**獨立 Windows 排程**定期跑的 monitor（不必開著看板也會跑），讀 `board.json`，把 In Progress／In Review 裡 `updatedAt` 超過門檻的卡標成 🟡/🔴 並附一則 `by:monitor` 的 `lightReason`＋`notes`，這樣我打開看板就看得到哪些卡停住了。
- **Story Point**：5（含新 **Rust** crate 的可編譯空殼、monitor-core 基本停滯規則、BoardRead/Write＋Clock＋Threshold＋TickTrigger 四個埠、**ScheduledTick** driving adapter）
- **涵蓋需求**：F-1（基本逾時版）、F-5（monitor 寫回身分與「絕不設 🔵/Done」約束）
- **對應 UI 狀態**：02 §3 的 S2/S3（逾時基礎版）、S1（正常就安靜）
- **模組與層級**（對 03，**Rust**）：
  - 領域：`core/rules`（stall-basic）、`core/snapshot`、`core/verdict`
  - 應用：`app/run-tick`（最小版：讀→判→寫）
  - 輸出埠：BoardRead、BoardWrite（窄契約）、Clock、ThresholdConfig
  - 輸入埠＋adapter：TickTrigger ＋ **ScheduledTickAdapter（獨立排程，本批唯一 driving adapter；UiHostTick 不在這批）**
  - 測試：core 純單元＋`core/` 不 import `adapters/` 的分層依賴檢查
- **畫面**：既有看板卡片的 `light`/`lightReason`/`notes`（不新增畫面）
- **本 Story 另含（2026-12-19 圈入）— OQ-3 guard 核對**：確認 guard 現行規則是否已允許「非 dev-agent 來源（`by:monitor`）設 🟡/🔴＋append notes」。**優先路 1（不動 guard）**；只有確認非走不可才走**路 2**（修改 `.github/ai-dev-guard/`／`.githooks/` 保護檔，需 `guard-change` 標籤＋CODEOWNERS 審核，先加標籤再推）。**monitor 絕不借 verifier/high-tier 身分**。（見 03 §7）
- **相依**：無（這是起點；架構 §9 的「可編譯/啟動 Rust 空殼」作為本 Story 的第一張 Task）
- **範圍外**：兩訊號完整判讀（S-02）、gate-red（S-03）、escalate（S-04）、降級細節（S-02）、monitor 自身可見性（S-05）

### S-ALERT-02：用兩訊號準確判停滯，門檻可設，降級不誤判（M2）

- **使用者故事**：身為 Owner，我想要 monitor 用「卡片 `updatedAt` 停滯 ＋ GitHub PR/CI 狀態」兩個訊號更準地分辨「卡只是慢（CI 還在跑／PR 有進展）」還是「真的卡死了」，門檻我能設定，而且同一個停滯不重複灌記事、GitHub 讀不到時不亂改燈，這樣告警既準又不吵。
- **Story Point**：5
- **2026-12-19 修訂**：OQ-1 拍板＝**只用 `updatedAt`+PR/CI、不另判 session 活性**，原「三訊號（含 session 活性）」收斂為**兩訊號**；`SessionLivenessPort` 移除。
- **涵蓋需求**：F-1（完整）、F-2（停滯/殭屍以兩訊號推斷）、F-6（降級）、非功能：冪等/收斂、高可用
- **對應 UI 狀態**：02 §3 S2/S3（完整版）、S6（降級）、§3 收斂規則
- **模組與層級**：
  - 領域：`core/rules`（stall-full〔兩訊號〕、convergence/去抖動）
  - 輸出埠＋adapter：GitHubStatus、MonitorState（＋各自 adapter）
  - 測試：降級（GitHub 不可用）、冪等（連續 tick 不重複）、兩訊號組合
- **畫面**：同 S-01，不新增
- **相依**：S-ALERT-01
- **待決掛鉤**：Q2（門檻值）、OQ-2（MonitorState 存放，與 S-05 相關）
- **範圍外**：gate-red、escalate、monitor 自身可見性

### S-ALERT-03：GATE 後漏網自動開 🔴 FIX 卡指回負責人（M3a）

- **使用者故事**：身為 Owner，我想要當 GATE 之後還是漏網了（例如 PR 合進 main 後 main 的 CI 轉紅），monitor 自動亮燈並開一張 🔴 FIX 卡、`owner` 指回擁有那條分支的人，這樣漏網不會沉掉、有一張卡可以追到底。
- **Story Point**：3
- **涵蓋需求**：F-3（gate-red → FIX 卡）
- **對應 UI 狀態**：02 §3 S4
- **模組與層級**：
  - 領域：`core/rules`（gate-red 判讀＋冪等：同一漏網不重複開卡）
  - 輸出埠：BoardWrite（建 FIX 卡）、GitHubStatus（複用 S-02 的 adapter）
  - 負責人推斷：分支/路徑比對用 **LESSONS 2026-12-03/12-05 的邊界清單**（不只字串前綴）
- **畫面**：看板出現一張新的 🔴 FIX 卡（既有卡片機制）
- **相依**：S-ALERT-01（BoardWrite）、S-ALERT-02（GitHubStatus adapter）
- **範圍外**：escalate（S-04）、自動修復/回滾（需求範圍外）

### S-ALERT-04：無可重試的 🔴 推 Telegram，不重複轟炸（M3b）

- **使用者故事**：身為 Owner，我想要當某個 🔴 被判定為「無可重試位置」（走到失敗結束、要人介入）時收到一則 Telegram，而且同一事件不重複推，這樣真正需要我出手的事，我離開電腦也收得到、又不會被洗版。
- **Story Point**：3
- **涵蓋需求**：F-4（escalate → Telegram）
- **對應 UI 狀態**：02 §3 S5 ＋ §4 Telegram 訊息格式
- **模組與層級**：
  - 領域：`core/rules`（escalate「無可重試位置」判定）
  - 輸出埠：Notifier（Telegram）、MonitorState（去抖動：已 escalate 不重推）
  - adapter：TelegramAdapter（經現有 plugin 通道）
- **畫面**：看板燈維持 🔴 ＋ 一則 Telegram；看板端只追加一則「已 escalate」notes
- **相依**：S-ALERT-02（MonitorState、兩訊號判讀作為 🔴 來源）
- **待決掛鉤**：Q3（「無可重試位置」準則）
- **範圍外**：Telegram 互動指令（需求/UI 範圍外）

### S-ALERT-05：Owner 看得出 monitor 自身還活著 / 降級（M1–M2，2026-12-19 升為正式 Story）

- **使用者故事**：身為 Owner，因為 monitor 現在由**獨立排程**跑、不綁看板 UI，我想要一眼看出「monitor 本身還在跑、上次成功 tick 是什麼時候、現在是不是處於降級（例如讀不到 GitHub）」，這樣排程若掛了或一直降級，我不會以為「沒有告警＝一切正常」。
- **Story Point**：2
- **為什麼從條件性升為正式 Story**：tick host 脫鉤（Q1）後，「沒在告警」可能代表「monitor 根本沒跑」。沒有這張 Story，監控本身就有一個看不見的單點故障。
- **涵蓋需求**：F-6（降級的可見面）、非功能：可觀測性（需求 §5）、對應 D-1
- **對應 UI 狀態**：02 §3 S6 的可見面、02 §6 D-1
- **模組與層級**：MonitorStatePort（last-tick / 降級狀態）＋其 adapter；呈現面見下方子決策
- **畫面／呈現（Story 內子決策，待 Owner，見 §6 D-1-form）**：(a) 只寫 log；(b) 看板上做可見呈現（可能需 `board.json` 一個 top-level 欄位，牽涉 `board.schema.json`＋`validate-board.ps1`）；(c) 兩者。
- **相依**：S-ALERT-01（MonitorState 寫入）、與 S-ALERT-02 的降級判讀相接
- **待決掛鉤**：D-1-form（上述 a/b/c）、OQ-2（MonitorState 存放形式）

### S-ALERT-06：可由 Windows 排程執行，預設關閉，不動舊卡（M1–M3 的上線前置，2026-12-24 新增）

- **使用者故事**：身為 Owner，我想要一個 Windows 排程能呼叫、跑一次就結束的 monitor 執行檔，預設關閉、由我決定何時安裝與啟用，不會同時跑兩個，也不會在啟用當下把一大批舊卡標紅，這樣監控真的會自己跑，而且啟用它不會弄亂看板。
- **Story Point**：8
- **為什麼新增**：T01–T14 只交付函式庫與 adapter，沒有一張把它們接成可執行的程式，也沒有設定檔位置、總開關、排程、觀察模式與真的 Telegram 傳輸。沒有這張 Story，前五張都無法上線。
- **涵蓋需求**：F-1（真的定期跑）、F-6（降級由 exit code 與最近執行記錄看得出來）、非功能：安全（token）、可用性
- **模組與層級**：全部在 adapter 與進入點；`core/`、`app/`、`ports/` 不改。位置、指令、exit code 見 03 §3.3
- **畫面**：無（命令列與 Windows 工作排程器）
- **相依**：S-ALERT-02 的 T07（設定檔、MonitorState、`run_tick` 現在的形狀）
- **相關**：在工作目錄執行的保護見 S-ALERT-07
- **範圍外**：UI、常駐服務、跨 repo、自動安裝、登出後執行、建立 Telegram bot

### S-ALERT-07：在主要工作目錄安全執行（2026-12-24 新增，Owner 拍板用主要工作目錄）

- **使用者故事**：身為 Owner，我想要 monitor 直接用我主要工作目錄的看板，但不判過期的資料、不動我的 git、不擋住更新，也不會因為更新而忘記已經通報過什麼。
- **Story Point**：8
- **模組與層級**：adapter；`core/`、`app/`、`boardjson.rs`、`github.rs` 不改。設計與限制見 03 §3.4
- **畫面**：不新增
- **相依**：S-ALERT-06 的 T17
- **範圍外**：把燈寫回 `main`、代替使用者 pull、修改看板伺服器、監看未合併的分支（S-ALERT-08）

### S-ALERT-08：開發中途停住會被發現（2026-12-24 新增，使用者同意）

- **使用者故事**：身為 Owner，我想要 monitor 也看工單分支與開著的 PR，這樣開發到一半停住的工作，不必等合併進 `main` 才發現。
- **Story Point**：8
- **模組與層級**：core（對應規則）、app（判讀）、ports、adapter（git、GitHub）。設計與限制見 03 §3.5
- **畫面**：不新增；結果在 `branches.json`、`schedule status` 與 Telegram
- **相依**：S-ALERT-06 的 T18、S-ALERT-07 的 T21；通知另需 T13
- **範圍外**：在看板亮燈、改卡片狀態、session 心跳、讀未 commit 的修改、自動重派

## 3. 需求 × Story 對照表

| 需求 | S-01 | S-02 | S-03 | S-04 | S-05 | S-06 |
|---|---|---|---|---|---|---|
| F-1 monitor tick 讀訊號→判讀→寫回 | ✓(基本) | ✓(完整) | | | | ✓(可執行、可排程) |
| F-2 兩訊號停滯/殭屍判讀 | | ✓ | | | | |
| F-3 gate-red → FIX 卡 | | | ✓ | | | |
| F-4 escalate → Telegram | | | | ✓ | | |
| F-5 monitor 身分與「絕不設 Blue」約束 | ✓ | ✓ | ✓ | ✓ | ✓ | |
| F-6 降級不誤判 / 降級可見 | | ✓(不誤判) | | | ✓(可見) | ✓(exit code) |
| 非功能：冪等/收斂 | | ✓ | ✓(開卡冪等) | ✓(去抖動) | | ✓(單一執行、啟用基準) |
| 非功能：窄寫入契約（治理） | ✓ | ✓ | ✓ | ✓ | ✓ | |
| 非功能：可觀測性（monitor 自身） | | | | | ✓ | ✓(最近執行記錄、排程狀態) |
| OQ-3 guard 放行核對 | ✓(圈入) | | | | | |

## 4. 里程碑 ↔ Story

| 里程碑 | Story | 交付的 Owner 價值 |
|---|---|---|
| M1 讀訊號＋設燈 | S-ALERT-01 | 停滯卡會自己亮燈（排程跑、不必開看板）；guard 放行已核對 |
| M1–M2 monitor 可見性 | S-ALERT-05 | 看得出 monitor 活著/降級，排程掛了不會被誤認為「一切正常」 |
| M2 停滯判讀＋門檻＋降級 | S-ALERT-02 | 兩訊號判得準、門檻可調、不吵、GitHub 掛了不亂標 |
| M3 gate-red＋escalate | S-ALERT-03、S-ALERT-04 | 漏網變 FIX 卡、嚴重的推 Telegram |
| 上線前置（M1 之後任一階段要真的跑，都需要） | S-ALERT-06 | 排程真的會跑；開關、舊卡與重複執行都有保護；先觀察再寫入 |
| 上線前置 | S-ALERT-07 | 不判過期看板、不動 git、更新後不重複通報 |
| 上線前置 | S-ALERT-08 | 開發到一半停住也會被發現（01 情境 1） |

## 5. 預估 Task（步驟 7 再細切並估工時）

> 只是粗估走向，步驟 7 套用切片上限（BDD 1–3、改檔 ≤5、跨層 ≤2、一輪 TDD GREEN）後定案。

| Story | 預估 Task 走向 |
|---|---|
| S-01 | ① 可編譯/啟動 **Rust** 空殼＋目錄分層（架構 §9）＋分層依賴檢查。② monitor-core 基本停滯規則＋BoardRead/Write/Clock/Threshold 埠與 adapter。③ run-tick 最小版＋**ScheduledTick** adapter。④ OQ-3 guard 核對（優先路 1；若需路 2 另走 guard-change 流程）。 |
| S-02 | ⑤ GitHubStatus 埠/adapter。⑥ 兩訊號 stall-full 規則＋門檻（Q2）。⑦ 冪等/收斂＋降級＋MonitorState。 |
| S-03 | ⑧ gate-red 規則＋FIX 卡建立（BoardWrite）＋負責人推斷（路徑比對邊界清單）。 |
| S-04 | ⑨ escalate 判定（Q3）＋Notifier/Telegram adapter＋去抖動。 |
| S-05 | ⑩ last-tick/降級狀態寫入 MonitorState＋呈現（依 D-1-form a/b/c）。 |
| S-06 | ⑪ 總開關＋啟用基準。⑫ 執行檔＋設定位置＋exit code。⑬ 單一執行＋token 不外洩。⑭ 排程安裝／移除／狀態。⑮ 觀察模式。⑯ Telegram 傳輸。 |
| S-07 | ⑰ 執行前檢查工作目錄。⑱ 不可遺失的事實。⑲ 手動還原看板。⑳ 看板過期時唯讀判讀 `main`。 |
| S-08 | ㉑ 讀分支並對應工單。㉒ PR 狀態與排除規則。㉓ 判讀與結果檔。㉔ 通知。 |

## 6. 本步驟交付、待決與下一步

- **交付**：本工作層級文件（`docs/product-plan/alert-monitor/04-stories.md`）。
- **本步驟待決**：
  - **OQ-Epic**：§1 的 Epic 歸屬選 A（新開 `EPIC-ALERT-MONITOR`，建議）還是 B（掛 `PD-RUST-CONTINUOUS-01`）。看板卡（步驟 8）前要定。
  - **D-1-form**：S-ALERT-05 的呈現面 (a) log / (b) 看板可見 / (c) 兩者。寫 S-05 的 BDD/實作前定。
- **已結案（2026-12-19，不再是待決）**：技術棧＝Rust、Q1＝ScheduledTick 脫鉤、OQ-1＝只用 updatedAt+PR/CI。
- **承接、仍待 Owner**：Q2（門檻，S-02）、Q3（escalate 準則，S-04）、OQ-3（guard 核對，已圈進 S-01、優先路 1）。
- **未做（留給後續步驟）**：BDD（5，已依兩訊號改 S-ALERT-02、新增 S-ALERT-05）、TDD 封包（6）、工單（7）、看板卡（8）、發布規劃（9）。
- **下一步需要 Owner**：核准本工作層級後才進步驟 6（TDD 封包）。（步驟 5 BDD 已就地對齊：`S-ALERT-02.feature` 改兩訊號、新增 `S-ALERT-05.feature`。）
