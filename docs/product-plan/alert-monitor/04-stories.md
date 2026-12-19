# ALERT / Pipeline Monitor — 工作層級（預製期步驟 4）

> 層級標註：**[L0 範圍 → 工作層級]**。本文件把需求切成 Epic → Feature → User Story（使用者視角、估 Story Point），對應模組/層級/畫面。**不寫** BDD 情境（步驟 5）、TDD（步驟 6）、Task 工時（步驟 7）、看板卡（步驟 8）、程式碼。
>
> 依據：[01-requirements.md](01-requirements.md)、[02-ui-ux.md](02-ui-ux.md)、[03-architecture.md](03-architecture.md)（Owner 2026-12-19 皆核准）。狀態：**草案，待 Owner 核准**。

## 1. 上層歸屬（Epic / Feature）

- **Feature（本案）**：ALERT / Pipeline Monitor（產線監控告警）。
- **看板沒有 Feature 層**（`board.json` 只有 Epic → Story → Task；沿用 04-stories 既有慣例的觀察）。所以在看板上，這個 Feature 用**一張 Epic**承載，Story 直接掛在它底下。
- **Epic 歸屬（需 Owner 點頭，見 §6 OQ-Epic）**：現有 21 張 Epic 沒有一張是「產線自我監控」的主題（多半是 v0.1 發行、硬化、架構圖、M2/M4 等已 Green 的歷史 Epic）。兩個選項：
  - **選項 A（建議）**：新開一張 Epic `EPIC-ALERT-MONITOR`「ALERT／Pipeline Monitor：產線自我監控告警（開發側）」，本案 Story 掛其下。理由：這是一條全新的能力線（工廠監控工廠），獨立 Epic 最清楚，未來擴充（部署健康另案）也掛得上。
  - **選項 B**：掛在既有 `PD-RUST-CONTINUOUS-01`「持續協調｜派工／獨立驗證與看板回報」底下。理由：ALERT 正是在強化「持續協調」。缺點：那是一張 meta 協調卡，不是產品 Epic，掛產品 Story 會混。
- 本文件不建任何卡（看板卡是步驟 8，且本輪不碰 `docs/board.json`）；此處只規劃層級。

## 2. Stories（對齊里程碑 M1→M2→M3）

> SP 為估算（Fibonacci）。每張 Story 設計成一個 Sprint 內可完成、交付一個可觀察的 Owner 價值。

### S-ALERT-01：monitor 定期跑，把逾時停滯的卡標燈（M1）

- **使用者故事**：身為 Owner，我想要有一個會定期跑的 monitor，讀 `board.json`，把 In Progress／In Review 裡 `updatedAt` 超過門檻的卡標成 🟡/🔴 並附一則 `by:monitor` 的 `lightReason`＋`notes`，這樣我打開看板就看得到哪些卡停住了，不用自己一張張巡。
- **Story Point**：5（含新模組/crate 的可編譯空殼、monitor-core 基本停滯規則、BoardRead/Write＋Clock＋Threshold＋TickTrigger 四個埠、一個 driving adapter）
- **涵蓋需求**：F-1（基本逾時版）、F-5（monitor 寫回身分與「絕不設 🔵/Done」約束）
- **對應 UI 狀態**：02 §3 的 S2/S3（逾時基礎版）、S1（正常就安靜）
- **模組與層級**（對 03）：
  - 領域：`core/rules`（stall-basic）、`core/snapshot`、`core/verdict`
  - 應用：`app/run-tick`（最小版：讀→判→寫）
  - 輸出埠：BoardRead、BoardWrite（窄契約）、Clock、ThresholdConfig
  - 輸入埠＋adapter：TickTrigger ＋ 一個 driving adapter（哪個由 Q1 定）
  - 測試：core 純單元＋`core/` 不 import `adapters/` 的分層依賴檢查
- **畫面**：既有看板卡片的 `light`/`lightReason`/`notes`（不新增畫面）
- **相依**：無（這是起點；架構 §9 的「可編譯/啟動空殼」作為本 Story 的第一張 Task）
- **待決掛鉤**：§2 技術棧＋Q1（決定語言與哪個 driving adapter）、OQ-3（guard 要能放行 monitor 設 🟡/🔴＋append notes）
- **範圍外**：三訊號 session 活性判讀（S-02）、gate-red（S-03）、escalate（S-04）、降級細節（S-02）

### S-ALERT-02：用三訊號準確判停滯/殭屍，門檻可設，降級不誤判（M2）

- **使用者故事**：身為 Owner，我想要 monitor 用「session 活性＋`updatedAt`＋PR/CI 狀態」三個訊號更準地分辨「卡只是慢」還是「session 已死、沒人接手」，門檻我能設定，而且同一個停滯不重複灌記事、GitHub 讀不到時不亂改燈，這樣告警既準又不吵。
- **Story Point**：5
- **涵蓋需求**：F-1（完整）、F-2（三訊號推斷）、F-6（降級）、非功能：冪等/收斂、高可用
- **對應 UI 狀態**：02 §3 S2/S3（完整版）、S6（降級）、§3 收斂規則
- **模組與層級**：
  - 領域：`core/rules`（stall-full、convergence/去抖動）
  - 輸出埠＋adapter：SessionLiveness、GitHubStatus、MonitorState（＋各自 adapter）
  - 測試：降級（GitHub 不可用）、冪等（連續 tick 不重複）、三訊號組合
- **畫面**：同 S-01，不新增
- **相依**：S-ALERT-01
- **待決掛鉤**：**OQ-1（SessionLivenessPort 的訊號來源，BDD 前必定）**、Q2（門檻值）、OQ-2/D-1（MonitorState 存放）
- **範圍外**：gate-red、escalate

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
- **待決掛鉤**：「擁有分支的人」怎麼對到 `owner`（實作期細節；用既有 owner 欄位）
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
- **相依**：S-ALERT-02（MonitorState、三訊號判讀作為 🔴 來源）
- **待決掛鉤**：**Q3（「無可重試位置」準則）**
- **範圍外**：Telegram 互動指令（需求/UI 範圍外）

### S-ALERT-05（條件性，預設不做）：monitor 自身存活/last-tick 可見呈現

- **使用者故事**：身為 Owner，我想要一眼看出 monitor 本身還活著、上次成功 tick 是什麼時候（尤其降級時）。
- **狀態**：**僅在 Owner 對 D-1 選「(b) 看板上做可見呈現」時才開這張 Story**；若選 (a)/(c) 則不開。**本文件不估 SP**，列為條件性，待 D-1 定。
- **待決掛鉤**：D-1、OQ-2（可能動 `board.schema.json`＋`validate-board.ps1`）、Q1（脫鉤後更需要）

## 3. 需求 × Story 對照表

| 需求 | S-01 | S-02 | S-03 | S-04 | S-05(條件) |
|---|---|---|---|---|---|
| F-1 monitor tick 讀訊號→判讀→寫回 | ✓(基本) | ✓(完整) | | | |
| F-2 三訊號停滯/殭屍判讀 | | ✓ | | | |
| F-3 gate-red → FIX 卡 | | | ✓ | | |
| F-4 escalate → Telegram | | | | ✓ | |
| F-5 monitor 身分與「絕不設 Blue」約束 | ✓ | ✓ | ✓ | ✓ | ✓ |
| F-6 降級不誤判 | | ✓ | | | |
| 非功能：冪等/收斂 | | ✓ | ✓(開卡冪等) | ✓(去抖動) | |
| 非功能：窄寫入契約（治理） | ✓ | ✓ | ✓ | ✓ | ✓ |
| D-1 monitor 自身可見性 | | | | | ✓(條件) |

## 4. 里程碑 ↔ Story

| 里程碑 | Story | 交付的 Owner 價值 |
|---|---|---|
| M1 讀訊號＋設燈 | S-ALERT-01 | 停滯卡會自己亮燈，看板就看得到 |
| M2 停滯判讀＋門檻＋降級 | S-ALERT-02 | 判得準、門檻可調、不吵、GitHub 掛了不亂標 |
| M3 gate-red＋escalate | S-ALERT-03、S-ALERT-04 | 漏網變 FIX 卡、嚴重的推 Telegram |
| （條件）monitor 可見性 | S-ALERT-05 | 看得出 monitor 活著（D-1 選 b 才做） |

## 5. 預估 Task（步驟 7 再細切並估工時）

> 只是粗估走向，步驟 7 套用切片上限（BDD 1–3、改檔 ≤5、跨層 ≤2、一輪 TDD GREEN）後定案。

| Story | 預估 Task 走向 |
|---|---|
| S-01 | ① 可編譯/啟動空殼＋目錄分層（架構 §9）＋分層依賴檢查。② monitor-core 基本停滯規則＋BoardRead/Write/Clock/Threshold 埠與 adapter。③ run-tick 最小版＋driving adapter（Q1 定）。 |
| S-02 | ④ SessionLiveness＋GitHubStatus 埠/adapter（OQ-1）。⑤ 三訊號 stall-full 規則＋門檻（Q2）。⑥ 冪等/收斂＋降級＋MonitorState。 |
| S-03 | ⑦ gate-red 規則＋FIX 卡建立（BoardWrite）＋負責人推斷（路徑比對邊界清單）。 |
| S-04 | ⑧ escalate 判定（Q3）＋Notifier/Telegram adapter＋去抖動。 |

## 6. 本步驟交付、待決與下一步

- **交付**：本工作層級文件（`docs/product-plan/alert-monitor/04-stories.md`）。
- **本步驟新增待決**：
  - **OQ-Epic**：§1 的 Epic 歸屬選 A（新開 `EPIC-ALERT-MONITOR`，建議）還是 B（掛 `PD-RUST-CONTINUOUS-01`）。看板卡（步驟 8）前要定。
- **承接前面、仍待 Owner**：§2 技術棧＋Q1（影響 S-01 的語言與 driving adapter）、**OQ-1 session 活性訊號來源（S-02 的 BDD 前必定）**、Q2 門檻、Q3 escalate 準則、OQ-3 guard 放行核對、OQ-2/D-1（是否開 S-05）。
- **未做（留給後續步驟）**：BDD（5）、TDD 封包（6）、工單（7）、看板卡（8）、發布規劃（9）。
- **下一步需要 Owner**：核准本工作層級後才進步驟 5（BDD）。**進 BDD 前務必先給 OQ-1**（否則 S-02 的 UC-1 情境無法寫可觀察行為），並建議一併給 OQ-Epic、Q2；Q3 可在寫 S-04 情境時定。
