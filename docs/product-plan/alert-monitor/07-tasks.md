# ALERT / Pipeline Monitor — 工單（預製期步驟 7）

> 層級標註：**[工作切片]**。本文件把每個 Story 拆成可一輪 TDD GREEN、可獨立合併的 Task（估實際工時），列 ID、所屬、層級、BDD/TDD、允許修改檔案、相依、完成定義。**不建看板卡（步驟 8）、不開 PR、不動 `board.json`、不碰 PR #274。**
>
> 依據：[03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)、[06-tdd.md](06-tdd.md)、`docs/bdd/S-ALERT-01..05.feature`（Owner 皆核准）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-19 拍板已折入**：Rust 核心；ScheduledTick 脫鉤；兩訊號；S-ALERT-05。Q2/Q3/D-1-form 仍為待實作期補的佔位。

## 1. 切法與 04 §5 / 06 §10 預估的差異

- 06 §10 的 Task 走向是粗估；套用切片規則（情境 1–3、改檔 ≤5、跨層 ≤2、一輪 GREEN、可獨立合併、不留半成品）後定成 **14 張**；2026-12-24 補 S-ALERT-06 的 6 張（T15–T20）與 S-ALERT-07 的 4 張（T21–T24）、S-ALERT-08 的 4 張（T25–T28），共 **28 張**。
- **全新 crate**：這批是從零建一個 Rust crate，不像 board-live-json 改既有檔。所以：
  - **T01 是空殼 Task**（建 crate 骨架＋Port trait＋分層依賴檢查），本身不含判讀行為，但可編譯、可跑、分層檢查 Green ⇒ 可獨立合併。這是切片規則的合理例外（整個骨架是一個 cohesive 單位，再切就會留下無法編譯的狀態）。
  - 之後的 domain／adapter／app Task 各自掛在骨架上，獨立合併。
- **領域先於應用**：純判讀規則（domain）各自一張（unit 測試 Green 即可獨立合併），再由 run-tick（app）Task 串起來。符合 skill「盡量一張只動一層」。
- **crate 位置（T01 確認）**：建議 `apps/sgenaxis-desktop/crates/alert-monitor/`，package 名 `eluslot-alert-monitor`（沿用 EluSlot rebrand：套件 `eluslot-*`、目錄仍可 `sgenaxis-*`／自取；見倉庫慣例）。**確切路徑與是否納入既有 workspace，在 T01 落地時確認**；DoD 的 `cargo` 指令以 `-p eluslot-alert-monitor` 表示。

## 2. 總覽

| # | ID | 標題 | Story | 層級 | 相依 | 工時 |
|---|---|---|---|---|---|---|
| T01 | PD-ALERT-SHELL-01 | 建 Rust crate 空殼＋Port trait＋分層依賴檢查 | S-01 | 基礎骨架 | 無 | 3 h |
| T02 | PD-ALERT-CORE-STALL-01 | monitor-core 基本逾時停滯規則 | S-01 | 領域 | T01 | 3 h |
| T03 | PD-ALERT-RUNTICK-01 | run-tick 最小版＋ScheduledTick＋board 窄寫入 | S-01 | 應用＋adapter | T01,T02 | 5 h |
| T04 | PD-ALERT-GUARD-CHECK-01 | OQ-3：核對 guard 放行 monitor 設 🟡/🔴＋notes | S-01 | 治理核對 | 無（T03 進 PR 前） | 2 h |
| T05 | PD-ALERT-GITHUB-01 | GitHubStatusPort adapter＋fake | S-02 | adapter | T01 | 3 h |
| T06 | PD-ALERT-CORE-STALLFULL-01 | monitor-core 兩訊號停滯＋收斂規則 | S-02 | 領域 | T02 | 3 h |
| T07 | PD-ALERT-RUNTICK-M2-01 | run-tick 兩訊號＋門檻＋MonitorState＋降級 | S-02 | 應用 | T03,T05,T06 | 3 h |
| T08 | PD-ALERT-CONVERGE-01 | run-tick 冪等/收斂（同停滯不重複） | S-02 | 應用 | T07 | 2 h |
| T09 | PD-ALERT-GATERED-CORE-01 | monitor-core gate-red 判讀＋負責人推斷 | S-03 | 領域 | T01,T05 | 3 h |
| T10 | PD-ALERT-FIXCARD-01 | run-tick 開 🔴 FIX 卡＋冪等＋不自動結案 | S-03 | 應用 | T03,T05,T09,T22,T23 | 3 h |
| T11 | PD-ALERT-ESCALATE-CORE-01 | monitor-core「無可重試位置」判定（Q3 佔位） | S-04 | 領域 | T06 | 2 h |
| T12 | PD-ALERT-TELEGRAM-01 | NotifierPort Telegram adapter＋fake | S-04 | adapter | T01 | 2 h |
| T13 | PD-ALERT-ESCALATE-RUNTICK-01 | run-tick escalate＋去抖動＋訊息＋降級 | S-04 | 應用 | T03,T07,T11,T12,T16,T20,T22 | 3 h |
| T14 | PD-ALERT-LIVENESS-01 | monitor 自身 last-tick/降級記錄＋呈現 | S-05 | 應用＋state | T03,T07,T23 | 2 h |
| T15 | PD-ALERT-BASELINE-01 | 總開關＋啟用基準（只判啟用後有更新的卡） | S-06 | adapter | T07 | 3 h |
| T16 | PD-ALERT-RUNNER-01 | 執行檔：設定位置、跑一次 tick、exit code | S-06 | 進入點＋adapter | T15 | 4 h |
| T17 | PD-ALERT-SINGLE-RUN-01 | 單一執行鎖＋token 不外洩 | S-06 | adapter | T16 | 3 h |
| T18 | PD-ALERT-SCHEDULE-01 | Windows 排程安裝／移除／狀態＋dry-run | S-06 | 進入點＋adapter | T17 | 6 h |
| T19 | PD-ALERT-OBSERVE-01 | 觀察模式：只判不寫 | S-06 | adapter | T17 | 3 h |
| T20 | PD-ALERT-TELEGRAM-SEND-01 | 真的 Telegram 傳輸 | S-06 | adapter | T12 | 3 h |
| T21 | PD-ALERT-BOARD-GUARD-01 | 執行前檢查：看板過期、分支、不動 git | S-07 | adapter | T17 | 5 h |
| T22 | PD-ALERT-MARKS-01 | 不可遺失的事實（Red 起始等） | S-07 | adapter | T17 | 4 h |
| T23 | PD-ALERT-BOARD-RESTORE-01 | 手動還原看板，讓 git 可以更新 | S-07 | adapter | T21,T22 | 4 h |
| T24 | PD-ALERT-STALE-READ-01 | 看板過期時，唯讀判讀 `origin/main` | S-07 | adapter | T19,T21,T22,T25 | 3 h |
| T25 | PD-ALERT-BRANCH-SCAN-01 | 讀工單分支並對應 Task | S-08 | 領域＋adapter | T21 | 4 h |
| T26 | PD-ALERT-BRANCH-PR-01 | PR 狀態、活動時間與排除規則 | S-08 | 應用＋adapter | T25 | 4 h |
| T27 | PD-ALERT-BRANCH-STALL-01 | 判讀停住的分支並寫結果檔 | S-08 | 應用＋adapter | T18,T26 | 3 h |
| T28 | PD-ALERT-BRANCH-NOTIFY-01 | 停住的分支推 Telegram | S-08 | 應用 | T13,T27 | 2 h |

- 合計約 **90 小時**（T01–T14 39 h、T15–T20 22 h、T21–T24 16 h、T25–T28 13 h，不含 PR 驗收）。
- 合併順序與並行：T01 先。T01 後可並行 T02、T04、T05、T12。T03 需 T01,T02。M2：T06→T07(需 T03,T05,T06)→T08。M3a：T09→T10。M3b：T11、T13。S-05：T14。S-06：T07→T15→T16→T17→T18，依序做；T17 之後 T18、T19、T21、T22 可並行，都會改 `runner.rs`，後合併者 rebase；T20 只需 T12，隨時可做；T10 等 T22、T23；T13 等 T20、T22；T14 等 T23。S-07：T21、T22→T23；T19、T21、T22、T25→T24。S-08：T21→T25→T26，再加 T18→T27，再加 T13→T28。實際採納順序見 §4.1。基準先於執行檔，任何一版執行檔都不會一啟用就標記全部舊卡。
- **T15–T18 與 T08、T10、T13、T14**：
  - T08：互不相依，改的檔案不重疊，可並行。正式啟用前要先合併（09 §4.1）。
  - 用主要工作目錄對各張的影響見 §8.1。
  - T14：互不相依，可並行。若 T14 改了 `run_tick` 或 `StateFile` 的介面，後合併的一方 rebase 並更新 `src/adapters/runner.rs` 的呼叫。
  - T10：不等 T15–T18。啟用基準會濾掉舊卡，所以「FIX 卡是否已存在」要查整份看板（BoardWrite 側），不可只查過濾後的卡。若 T16 已合併，T10 一併更新 `runner.rs` 的接線。
  - T13：要真的推送，必須先有 T16，並在 `runner.rs` 接上 NotifierPort 與 T20 的傳輸，所以兩張都列為相依；T13 的允許檔案加上 `src/adapters/runner.rs`、`src/adapters/config.rs`（旗標）。
- **OQ-Epic 未定不阻擋這些 Task**（Task 掛 Story，Story 掛 Epic 在步驟 8 建卡時才定）。

## 3. 共用規則（每張都適用）

**TDD 封包（無預寫 patch）**
- ALERT 是全新 crate，06 §1 已說明**不先產 `.rs` patch**。開發代理依 **06-tdd.md 對應章節**逐字寫該張的測試（名稱/層級/斷言/預期照 06），寫完先確認 **有效 RED**（06 §9），再 Red→Green→Refactor。
- 不可改斷言/預期值、不可加 `#[ignore]`/skip。情境或 06 有錯 → 回報 `SPEC_CONFLICT` 並停。
- **Q2/Q3/D-1-form 佔位**：相關 Examples 的具體數值/條件/surface 由 Owner 於對應時點給；未給前，開發代理用 06 定義的佔位常數（`THRESH` 等）寫 RED，不自行定值。

**保護的檔案（每張都不可以改）**
- `docs/board.json`：唯讀。
- `docs/bdd/S-ALERT-0*.feature`、`docs/product-plan/alert-monitor/*`：規格，不可改（要改＝回報 SPEC_CONFLICT；且進 PR 改 `.feature` 需 `spec-change` 標籤先加再推）。
- `.github/**`、`.ai-hooks/**`、`.githooks/**`：保護檔；**T04 若判定需動 guard＝走路 2 的獨立 guard-change 流程（標籤＋CODEOWNERS），不在一般 Task 內改**。
- 別張 Task 的檔案範圍。

**完成定義（每張共通）**
1. 這張 `scenarioIds` 對應的測試全部 Green（且開工時先看到 RED）。
2. 既有測試仍全 Green：`cargo test --workspace`（含新 crate）、既有 `python -m pytest tests -q`。
3. `cargo clippy` 無新增警告；`core/` 不 import `adapters/` 的分層依賴檢查 Green。
4. CI 4 檢查 SUCCESS：`guard`、`tests`、`lint + test subset`、`rust-windows`。
5. PR 描述列出：涵蓋情境、RED/GREEN 指令與結果。
6. 卡片標 `READY_FOR_TDD`，交獨立驗證代理；開發代理不可自驗。monitor 的任何寫回**絕不設 🔵/Done**（型別層已擋，仍於 PR 描述聲明）。

## 4. 工單內容

### T01 PD-ALERT-SHELL-01：建 Rust crate 空殼＋Port trait＋分層依賴檢查
- **所屬**：Epic（步驟 8 定，建議 EPIC-ALERT-MONITOR）→ Story S-ALERT-01
- **層級**：基礎骨架（新 crate）
- **scenarioIds**：無（骨架；分層依賴檢查為保護性）
- **TDD 封包**：06 §6 目錄、§7 分層依賴檢查、§9 有效 RED 策略
- **允許修改/新增的檔案**：新 crate `apps/sgenaxis-desktop/crates/alert-monitor/` 底下 `Cargo.toml`、`src/lib.rs`、`src/core/{snapshot,verdict,rules/mod}.rs`、`src/app/run_tick.rs`、`src/ports/mod.rs`、`src/adapters/mod.rs`、`tests/layering.rs`；以及 workspace 根 `Cargo.toml` 加入成員（共用檔，後合併者 rebase）
- **要做的事**：
  1. 建 crate 骨架與 §6 目錄；`cargo build` 可過。
  2. `ports/` 定義 trait：BoardRead、BoardWrite（**窄**：只有 `set_light(Yellow|Red)`、`append_note`、`append_history`、`create_fix_card`；**無** Blue/Done/status/approvedBy 方法）、GitHubStatus、Clock、Notifier、MonitorState、ThresholdConfig、TickTrigger。
  3. `core/` 型別 `SignalSnapshot`/`TickVerdicts` 與 `judge()` 骨架（回空 verdict 或 `unimplemented!()`）。
  4. `app/run_tick` 骨架；`adapters/` 空目錄（mod 宣告）。
  5. `tests/layering.rs`：斷言 `core` 不依賴 `adapters`（編譯邊界或檢查）。
- **完成定義**：共通＋`cargo build -p eluslot-alert-monitor` 過、`tests/layering.rs` Green。
- **工時**：3 h

### T02 PD-ALERT-CORE-STALL-01：monitor-core 基本逾時停滯規則
- **所屬**：S-ALERT-01 / **層級**：領域（純單元）
- **scenarioIds**：01-1、01-2、01-3、01-4、01-6（unit）
- **TDD 封包**：06 §2 單元表
- **允許修改**：`src/core/rules/stall.rs`（新）、`src/core/{snapshot,verdict}.rs`（補欄位）
- **要做的事**：實作 basic 停滯規則：In Progress/In Review 卡的 `updatedAt` 相對 warn/severe（由 snapshot 帶入的門檻，數值＝Q2 佔位）→ 產出 `SetLight(Yellow|Red)`＋reason verdict；其他 status 與未逾時→空。
- **保護範圍**：`ports/`、`app/`、`adapters/`。
- **完成定義**：共通＋`cargo test -p eluslot-alert-monitor stall` 的 01-* unit Green。
- **工時**：3 h

### T03 PD-ALERT-RUNTICK-01：run-tick 最小版＋ScheduledTick＋board 窄寫入
- **所屬**：S-ALERT-01 / **層級**：應用＋adapter（≤2 層）
- **scenarioIds**：01-1、01-5、01-7、01-8、01-9（integration）
- **TDD 封包**：06 §2 整合表、§1 fixtures（RecordingBoardWrite 等）
- **允許修改**：`src/app/run_tick.rs`、`src/adapters/tick_scheduled.rs`（新）、`src/adapters/boardjson.rs`（新，寫入側）、`tests/runtick_m1.rs`（新）；（讀取側 boardjson 可與寫入同檔）
- **要做的事**：run-tick 讀卡（BoardRead）＋取現在（Clock）＋門檻（Threshold）→ 呼叫 `judge`（T02 規則）→ 經 BoardWrite 落地（設燈＋append note/history）；ScheduledTick adapter 觸發一次 tick。01-5 斷言全程無 Blue/Done/status/approvedBy（型別＋執行期）；01-7 notes 只追加；01-8 空板安靜；01-9 卡內文字當資料。
- **保護範圍**：`core/rules`（T02 的規則不改）、其他 adapters。
- **完成定義**：共通＋`cargo test -p eluslot-alert-monitor runtick_m1` Green；§8 U-1、U-2 由驗證代理實測。
- **工時**：5 h

### T04 PD-ALERT-GUARD-CHECK-01：核對 guard 放行 monitor 寫回（OQ-3）
- **所屬**：S-ALERT-01 / **層級**：治理核對（不改產品碼）
- **scenarioIds**：無（前置核對，對應 03 §7、04 S-01「本 Story 另含」）
- **要做的事**：
  1. 讀 `.github/ai-dev-guard/`、`.githooks/`、`validate-board.ps1` 的現行規則，判定是否已允許「非 dev-agent 來源（`by:monitor`）設 🟡/🔴＋append notes／history／開 FIX 卡」。
  2. **路 1（優先）**：若已允許 → 記錄結論（T03/T10 的寫回可直接通過），本 Task 不改任何保護檔。
  3. **路 2（僅在非走不可時）**：若 guard 會擋 → **不在本 Task 改 guard**；改為產出一張獨立的 guard-change 工單提案（修改 `.github/ai-dev-guard/`／`.githooks/`，需 `guard-change` 標籤先加再推＋CODEOWNERS 審），交 Owner/高階處理。monitor **絕不借 verifier/high-tier 身分**。
- **保護範圍**：本 Task 不得直接修改 `.github/**`、`.githooks/**`。
- **完成定義**：核對結論寫入 Task 記錄（路 1 已放行／路 2 需 guard-change 並附提案）。**此結論是 T03、T10 進 PR 前的前置**。
- **工時**：2 h

### T05 PD-ALERT-GITHUB-01：GitHubStatusPort adapter＋fake
- **所屬**：S-ALERT-02 / **層級**：adapter
- **scenarioIds**：無新 BDD（為 02/03 提供訊號）；以 adapter 單元測試覆蓋狀態映射與降級回「unavailable」
- **允許修改**：`src/adapters/github.rs`（新）、`tests/github_adapter.rs`（新）、`src/ports/mod.rs`（僅補 GitHubStatus 需要的回傳型別，若 T01 未足）
- **要做的事**：以 `gh` CLI 或 REST 實作 GitHubStatusPort：讀 PR 狀態、CI/checks、main 合併後狀態、分支擁有者所需資料；**token 只從環境變數**；不可用時回 `unavailable` 而非 panic。提供測試用 fake（供 T07/T10）。
- **完成定義**：共通＋adapter 單元測試 Green；斷言 token 不出現在任何輸出。
- **工時**：3 h

### T06 PD-ALERT-CORE-STALLFULL-01：monitor-core 兩訊號停滯＋收斂規則
- **所屬**：S-ALERT-02 / **層級**：領域（純單元）
- **scenarioIds**：02-1、02-2、02-3、02-4（unit）
- **TDD 封包**：06 §3 單元表
- **允許修改**：`src/core/rules/stall.rs`（擴充成 full）、`src/core/rules/converge.rs`（新，判定用規則，不含落地）
- **要做的事**：兩訊號（`updatedAt` ＋ PR/CI）判讀：無進展＋逾 severe→Red；CI 在跑→至多 Yellow；門檻由外帶入（Q2 佔位）。
- **完成定義**：共通＋02-* unit Green；01-* 的 unit 不退步。
- **工時**：3 h

### T07 PD-ALERT-RUNTICK-M2-01：run-tick 兩訊號＋門檻＋MonitorState＋降級
- **所屬**：S-ALERT-02 / **層級**：應用
- **scenarioIds**：02-5（降級）、02-8（無祕密）、02-9（只用 updatedAt+PR/CI 無心跳）
- **TDD 封包**：06 §3 整合表
- **允許修改**：`src/app/run_tick.rs`、`src/adapters/state.rs`（新，MonitorState）、`tests/runtick_m2.rs`（新）
- **要做的事**：run-tick 串入 GitHubStatus（T05）與兩訊號規則（T06）、ThresholdConfig、MonitorState；GitHub 不可用時不改燈、記 degraded、下 tick 恢復；祕密不入看板；不讀任何 session-liveness 來源。
- **完成定義**：共通＋`runtick_m2` 的 02-5/02-8/02-9 Green；§8 U-3、U-4 實測。
- **工時**：3 h

### T08 PD-ALERT-CONVERGE-01：run-tick 冪等/收斂
- **所屬**：S-ALERT-02 / **層級**：應用
- **scenarioIds**：02-6（同停滯不重複）、02-7（跨級單一新 note＋history）
- **允許修改**：`src/app/run_tick.rs`（收斂落地檢查）、`tests/runtick_converge.rs`（新）
- **要做的事**：落地前比對 MonitorState／既有燈與 notes：同狀態不重寫燈、不重複 note；跨級（Yellow→Red）才 append 一則新 note＋history。
- **完成定義**：共通＋02-6/02-7 Green；T07 情境不退步。
- **工時**：2 h

### T09 PD-ALERT-GATERED-CORE-01：monitor-core gate-red 判讀＋負責人推斷
- **所屬**：S-ALERT-03 / **層級**：領域（純單元）
- **scenarioIds**：03-1（判為 gate-red）、03-3（開著 PR 失敗≠gate-red）、03-5（負責人推斷邊界安全）
- **TDD 封包**：06 §4 單元表
- **允許修改**：`src/core/rules/gatered.rs`（新）、`src/core/rules/owner_match.rs`（新，路徑比對用 LESSONS 邊界清單）
- **要做的事**：判「GATE 後漏網（合併 main 後 main CI 紅）」→ 產「建 FIX 卡」verdict；開著未合併 PR 的失敗不算；負責人以邊界安全比對推斷，不確定則留空並標記（不猜錯）。
- **完成定義**：共通＋03-1/03-3/03-5 unit Green。
- **工時**：3 h

### T10 PD-ALERT-FIXCARD-01：run-tick 開 FIX 卡＋冪等＋不自動結案
- **所屬**：S-ALERT-03 / **層級**：應用
- **scenarioIds**：03-1（建卡落地）、03-2（不重複開）、03-4（CI 復原不自動結案）、03-6（Red 非 Blue）
- **TDD 封包**：06 §4 整合表
- **允許修改**：`src/app/run_tick.rs`、`tests/runtick_gatered.rs`（新）
- **要做的事**：run-tick 依 T09 verdict 經 BoardWrite 建 🔴 FIX 卡（level=Task、owner=分支擁有者、reason、note 連 PR/CI）；同一漏網已有卡則不重開；CI 復原時 monitor 不設 Blue/Done/不改 status（至多 append note）。
- **前置**：T04 的 guard 核對結論（FIX 卡寫回要能通過 guard）。
- **完成定義**：共通＋03-* 整合 Green；§8 U-5 實測。
- **工時**：3 h

### T11 PD-ALERT-ESCALATE-CORE-01：monitor-core「無可重試位置」判定
- **所屬**：S-ALERT-04 / **層級**：領域（純單元）
- **scenarioIds**：04-3（可重試 vs 無可重試，**條件集合＝Q3 佔位**）、04-6（復原後再進＝新事件的事件鍵）
- **TDD 封包**：06 §5 單元表
- **允許修改**：`src/core/rules/escalate.rs`（新）
- **要做的事**：判一張 🔴 是否「無可重試位置」；候選條件（CI 重跑/可 rebase→否；退回≥2/殭屍無接手/RESLICE_REQUIRED→是）先寫成 Q3 佔位；定義「同一事件 vs 新事件」的鍵供去抖動。
- **完成定義**：共通＋04-3/04-6 unit Green（Q3 佔位值標明）。
- **工時**：2 h

### T12 PD-ALERT-TELEGRAM-01：NotifierPort Telegram adapter＋fake
- **所屬**：S-ALERT-04 / **層級**：adapter
- **scenarioIds**：無新 BDD（為 04 提供推送）；adapter 單元測試覆蓋訊息組裝與失敗回報
- **允許修改**：`src/adapters/telegram.rs`（新）、`tests/telegram_adapter.rs`（新）
- **要做的事**：以現有 `plugin_telegram` 通道實作 NotifierPort；訊息純文字、無按鈕；token/祕密不入訊息；投遞失敗回錯誤而非 panic。提供 fake（供 T13）。
- **完成定義**：共通＋adapter 單元測試 Green；斷言無祕密。
- **工時**：2 h

### T13 PD-ALERT-ESCALATE-RUNTICK-01：run-tick escalate＋去抖動＋訊息＋降級
- **所屬**：S-ALERT-04 / **層級**：應用
- **scenarioIds**：04-1（推一則）、04-2（不重推）、04-4（訊息含 context 無祕密）、04-5（Telegram 掛了不崩不失狀態）
- **TDD 封包**：06 §5 整合表
- **允許修改**：`src/app/run_tick.rs`、`tests/runtick_escalate.rs`（新）
- **要做的事**：對 T11 判為無可重試的 🔴：查 MonitorState 未 escalate 過→推一則 Telegram（T12）＋append「已 escalate」note＋記 state；已 escalate 不重推；Telegram 失敗則記錄、不標 escalated（下 tick 重試）、不崩不失看板狀態。
- **完成定義**：共通＋04-* 整合 Green；§8 U-6、U-7 實測。
- **工時**：3 h

### T14 PD-ALERT-LIVENESS-01：monitor 自身 last-tick/降級記錄＋呈現
- **所屬**：S-ALERT-05 / **層級**：應用＋state
- **scenarioIds**：05-1、05-2、05-3、05-4
- **TDD 封包**：06 §6 表
- **允許修改**：`src/app/run_tick.rs`（tick 末記錄 last-success/degraded）、`src/adapters/state.rs`（擴充）、呈現面檔案（依 **D-1-form**：log 或看板 surface；**surface＝佔位，待 Owner 給 D-1-form**）、`tests/liveness.rs`（新）
- **要做的事**：成功 tick 記 last-success-tick；降級 tick 記 degraded＋reason、不前進 last-success；記錄只寫自身 liveness（MonitorState），不設 Blue/Done、不開 FIX 卡、不為自身推 Telegram；reason 無祕密。呈現 surface 待 D-1-form（情境斷言 surface-agnostic：可被查到即可）。
- **完成定義**：共通＋05-* Green；§8 U-8、U-9 實測。
- **工時**：2 h

### T15 PD-ALERT-BASELINE-01：總開關＋啟用基準
- **所屬**：S-ALERT-06 / **層級**：adapter
- **scenarioIds**：06-1、06-2、06-3
- **TDD 封包**：06 §6.1
- **允許修改**：`src/adapters/baseline.rs`（新）、`src/adapters/config.rs`、`src/adapters/mod.rs`、`alert-monitor.example.json`、`tests/baseline.rs`（新）
- **要做的事**：
  1. 設定檔加 `"alert_monitor": { "enabled": false }`；缺＝關閉，不是布林＝設定錯誤。提供「只讀開關」的函式，關閉時不驗其他欄位。每一層都用允許清單檢查鍵名，不認得就拒絕並報完整鍵名；名稱含 `token` 或 `secret` 時只報鍵名，不報值。T07 的 `ConfigFile::load` 目前會忽略不認得的鍵，本張補上。
  2. `baseline.json` 的讀寫（`{ "enabledAt": "<RFC 3339>" }`，暫存檔後改名）。讀取遇到遺失、讀不懂、沒有時區、晚於現在，都回不同原因的錯誤，不提供預設值。
  3. `enable`：先驗整份設定，由關到開時寫新基準再打開開關，曾經停用過就提示「停用期間停住的卡不再追蹤」；已開且基準可用則不變；已開但基準不可用則寫新基準（這是使用者明確執行的動作）。`disable`：只關開關，保留基準。
  4. BoardReadPort 的過濾層，規則見 03 §3.3。
- **保護範圍**：`core/`、`app/`、`ports/`、`boardjson.rs`、`state.rs`。
- **完成定義**：共通＋`cargo test -p eluslot-alert-monitor --test baseline` Green；T07 的測試不退步。
- **工時**：3 h

### T16 PD-ALERT-RUNNER-01：執行檔、設定位置、exit code
- **所屬**：S-ALERT-06 / **層級**：進入點＋adapter
- **scenarioIds**：06-4、06-5、06-6
- **TDD 封包**：06 §6.1
- **允許修改**：`Cargo.toml`（`[[bin]] name = "alert-monitor"`）、`src/main.rs`（新）、`src/adapters/runner.rs`（新）、`src/adapters/clock.rs`（新）、`src/adapters/mod.rs`、`tests/runner.rs`（新）
- **要做的事**：
  1. `main.rs` 只把參數交給 `runner.rs` 並回傳 exit code；不加命令列套件。指令 `tick`、`enable`、`disable`、`--help`（每個選項都有說明）。
  2. 依 03 §3.3 的位置、順序與 exit code 接上 `ConfigFile`、`StateFile`、`BoardJsonFile`（外包 T15 過濾層）、`GhCliGitHub`、`ScheduledTick`。token 由 `runner.rs` 讀 `ALERT_MONITOR_GH_TOKEN` 後用 `GhCliGitHub::new` 傳入，不呼叫 `from_env`；`github.rs` 不改。
  3. 系統時鐘：UTC、`Z` 結尾、秒為單位，不加套件。
  4. 寫 `last-run.json`：排程（`--scheduled`）與手動各一格，含時間、exit code、固定文字原因、張數、token 有沒有設定，不放卡片文字或外部錯誤原文。寫不進去只印警告，不改 exit code。
- **保護範圍**：`core/`、`app/`、`ports/`、T15 的檔案。
- **完成定義**：共通＋`--test runner` Green；`cargo build --release -p eluslot-alert-monitor` 產出 `alert-monitor.exe`；PR 附 exit 0／1／2／3 各一次的實際輸出。
- **工時**：4 h

### T17 PD-ALERT-SINGLE-RUN-01：單一執行鎖＋token 不外洩
- **所屬**：S-ALERT-06 / **層級**：adapter
- **scenarioIds**：06-7、06-8、06-9
- **TDD 封包**：06 §6.1
- **允許修改**：`src/adapters/instance_lock.rs`（新）、`src/adapters/runner.rs`、`src/adapters/mod.rs`、`tests/unattended.rs`（新）
- **要做的事**：
  1. 以獨占方式開啟 `monitor.lock` 並持有到行程結束；被占用回 exit 4，其他開檔錯誤回 exit 2。不看檔案是否存在、不寫 PID、不設逾時、不刪鎖檔；把手不可被子行程繼承。
  2. 取鎖移到驗設定之前，只有持有鎖時才寫 `last-run.json`（03 §3.3 的順序）。
  3. 有卡需要查 GitHub 而沒有 token 時，輸出與 `last-run.json` 指出變數名；所有輸出與檔案不含 token。
- **保護範圍**：`core/`、`app/`、`ports/`、`github.rs`。
- **完成定義**：共通＋`--test unattended` Green，連跑 20 次無偶發失敗。
- **工時**：3 h

### T18 PD-ALERT-SCHEDULE-01：Windows 排程安裝／移除／狀態
- **所屬**：S-ALERT-06 / **層級**：進入點＋adapter
- **scenarioIds**：06-10、06-11、06-12
- **TDD 封包**：06 §6.1、§8 S-1～S-8
- **允許修改**：`src/adapters/schedule.rs`（新）、`src/adapters/runner.rs`（子指令）、`src/bin/alert-monitor-task.rs`（新）、`src/adapters/process_tree.rs`（只加「子行程不開視窗」旗標）、`src/adapters/mod.rs`、`tests/schedule.rs`（新）
- **要做的事**：
  1. `schedule install`／`remove`／`status`，經可注入的介面操作工作排程器：固定的 PowerShell 指令稿＋`Schedule.Service` COM，工作定義用 XML，回傳 JSON 與錯誤代碼。不用 `schtasks.exe`、不解析在地化文字；「不存在」與「拒絕存取」分開回報。工作設定（含電池兩項為 `false`）見 03 §3.3。
  2. 安裝前先驗設定；開關關閉時也可安裝（每次觸發都直接結束）。已為別的根目錄安裝時拒絕，請使用者先移除。被系統拒絕時回報，不嘗試提升權限。
  3. `alert-monitor-task.exe` 是同一個進入函式、不開主控台視窗的版本，供排程呼叫（工作的參數含 `--scheduled`）；與 `alert-monitor.exe` 放在同一資料夾，安裝時找不到就拒絕。
  4. `status` 只讀，顯示：是否安裝與根目錄、間隔、上次結果、開關、基準是否可用、最近一次執行、最近成功時間與降級原因、token 狀態（有／沒有／未知）。token 狀態只取自最近一次排程執行的記錄，不讀目前環境。設定的時限高於已安裝的時限時，提醒重新安裝。
- **保護範圍**：`core/`、`app/`、`ports/`、鎖與基準的檔案。測試不可建立真的排程。
- **完成定義**：共通＋`--test schedule` Green；獨立驗證代理在使用者同意後做 S-1～S-8，做完移除排程。**開發代理不安裝排程、不啟用 monitor。**
- **工時**：6 h

### T19 PD-ALERT-OBSERVE-01：觀察模式
- **所屬**：S-ALERT-06 / **層級**：adapter
- **scenarioIds**：06-13、06-14、06-15
- **TDD 封包**：06 §6.1
- **允許修改**：`src/adapters/observe.rs`（新）、`src/adapters/config.rs`（`alert_monitor.mode`）、`src/adapters/runner.rs`、`src/adapters/mod.rs`、`alert-monitor.example.json`、`tests/observe.rs`（新）、`tests/baseline.rs`（只把 `mode` 從不支援的鍵移除）
- **要做的事**：依 03 §3.3「觀察模式」。以 BoardWritePort 的記錄版本實作，`run_tick` 不改；之後 T10、T13 加的寫入與推送在觀察模式也必須無作用。`observed.json` 只留仍在看板上的卡。
- **保護範圍**：`core/`、`app/`、`ports/`。
- **完成定義**：共通＋`--test observe` Green。**合併並通過獨立驗收前，不可對真的看板啟用 monitor。**
- **工時**：3 h

### T20 PD-ALERT-TELEGRAM-SEND-01：真的 Telegram 傳輸
- **所屬**：S-ALERT-06 / **層級**：adapter
- **scenarioIds**：06-16、06-17、06-18
- **TDD 封包**：06 §6.1、§8 S-9
- **允許修改**：`src/adapters/telegram_send.rs`（新）、`src/adapters/mod.rs`、`tests/telegram_send.rs`（新）
- **要做的事**：
  1. 實作 T12 的 `TelegramChannel`，呼叫 Bot API 的 `sendMessage`，不帶格式與按鈕。不加 HTTP 套件：用 Windows 內建的 `curl.exe`（System32 絕對路徑），網址與內容都從 stdin 傳入，因為 Bot API 的 token 在網址裡，不可進命令列。
  2. 單次時限 10 秒，同一次執行不重送。服務位址可注入，供本機假伺服器測試；正式位址寫死，不可由設定更改。
  3. 逾時時無法知道訊息是否已送達，一律當成失敗，所以下次可能重複一則；寧可重複，不可漏掉。
- **不做**：建立 bot、取得 token、決定收件對象（都由使用者處理）；接到 `run_tick`（T13）。
- **保護範圍**：`core/`、`app/`、`ports/`、`telegram.rs`。
- **完成定義**：共通＋`--test telegram_send` Green；測試不連外。
- **工時**：3 h

### T21 PD-ALERT-BOARD-GUARD-01：執行前檢查工作目錄
- **所屬**：S-ALERT-07 / **層級**：adapter
- **scenarioIds**：07-1、07-2、07-3
- **TDD 封包**：06 §6.2、§8 S-10、S-12
- **允許修改**：`src/adapters/git_guard.rs`（新）、`src/adapters/runner.rs`、`src/adapters/mod.rs`、`tests/board_guard.rs`（新）
- **要做的事**：
  1. 依 03 §3.4「執行前檢查」的順序；加 exit 5 與 6（看板過期；本張只回報，唯讀判讀由 T24 加）。每次寫看板前再確認分支與 `HEAD`，以包在 BoardWritePort 外的一層實作。
  2. 啟動 git 只有一處，用允許清單；參數陣列，不經 shell；時限 30 秒，用既有的 `process_tree` 結束整個子行程樹；清掉 `GIT_DIR` 等會改變目標的環境變數與所有 `ALERT_MONITOR_*`，並設 `GIT_OPTIONAL_LOCKS=0`。
- **保護範圍**：`core/`、`app/`、`ports/`、`boardjson.rs`、`github.rs`。
- **完成定義**：共通＋`--test board_guard` Green；測試不連外。**合併並通過獨立驗收前，不可對真的看板啟用 monitor，`observe` 也不行。**
- **工時**：5 h

### T22 PD-ALERT-MARKS-01：不可遺失的事實
- **所屬**：S-ALERT-07 / **層級**：adapter
- **scenarioIds**：07-4、07-5、07-6
- **TDD 封包**：06 §6.2
- **允許修改**：`src/adapters/marks.rs`（新）、`src/adapters/baseline.rs`（`enable` 建立空檔）、`src/adapters/runner.rs`、`src/adapters/mod.rs`、`tests/marks.rs`（新）
- **要做的事**：
  1. `marks.json`（含格式版本）的嚴格讀寫，內容與「同一次停滯」的規則見 03 §3.4。預留已通報事件與 FIX 卡的欄位，由 T13、T10 填。
  2. 以包在 BoardWritePort 外的一層，在 `commit` 時依 03 §3.4「先記再寫」：存「準備中」→ 寫看板 → 標「已寫入」。寫入時間由交給 `BoardJsonFile` 的時鐘固定，兩邊用同一個值。提供「中斷後補回」的函式，tick 在檢查工作目錄前呼叫，T23 也用同一個。
  3. 用 `TickOutcome` 的判讀結果更新 Red 起始；`run_tick` 不改。
  4. 觀察模式不改 `marks.json`，只有分支通知的事件鍵（T28）例外。
- **保護範圍**：`core/`、`app/`、`ports/`、`boardjson.rs`、`state.rs`。
- **完成定義**：共通＋`--test marks` Green。切到 `write` 之前必須合併。
- **工時**：4 h

### T23 PD-ALERT-BOARD-RESTORE-01：手動還原看板
- **所屬**：S-ALERT-07 / **層級**：adapter
- **scenarioIds**：07-7、07-8、07-9
- **TDD 封包**：06 §6.2、§8 S-11
- **允許修改**：`src/adapters/board_restore.rs`（新）、`src/adapters/runner.rs`、`src/adapters/mod.rs`、`tests/board_restore.rs`（新）
- **要做的事**：依 03 §3.4「避免卡死」的 5 步，含比對前先補回中斷的寫入（T22 的函式）與換檔前的逐 byte 再比對。`boardjson.rs` 的 `replace_atomically` 是私有函式且不可改，照同樣做法另寫。git 指令經 T21 的同一處執行。分不清是誰改的就當成人的。完成後印出下一步是 `git pull --ff-only`，不代為執行。
- **不做**：自動執行、排程執行、強制選項。
- **保護範圍**：`core/`、`app/`、`ports/`、`boardjson.rs`。
- **完成定義**：共通＋`--test board_restore` Green。切到 `write` 之前必須合併。
- **工時**：4 h

### T24 PD-ALERT-STALE-READ-01：看板過期時唯讀判讀 `origin/main`
- **所屬**：S-ALERT-07 / **層級**：adapter
- **scenarioIds**：07-10、07-11、07-12
- **TDD 封包**：06 §6.2、§8 S-10
- **允許修改**：`src/adapters/stale_read.rs`（新）、`src/adapters/runner.rs`、`src/adapters/observe.rs`（結果檔位置改成參數）、`src/adapters/mod.rs`、`tests/stale_read.rs`（新）
- **要做的事**：依 03 §3.4「看板過期時的唯讀判讀」。看板用 T25 的函式從 `origin/main` 取出，再用既有的 `BoardJsonFile` 讀、T19 的記錄版本寫；`run_tick` 不改。`last-run.json` 加判讀對象、commit 與降級欄位。Red 起始經 T22 的函式記下。
- **不做**：推 Telegram（等 OQ-R11）、開 FIX 卡、讀其他分支（T25–T27）。
- **保護範圍**：`core/`、`app/`、`ports/`、`boardjson.rs`。
- **完成定義**：共通＋`--test stale_read` Green；T21 的測試不退步。切到 `write` 之前必須合併。
- **工時**：3 h

### T25 PD-ALERT-BRANCH-SCAN-01：讀工單分支並對應 Task
- **所屬**：S-ALERT-08 / **層級**：領域＋adapter
- **scenarioIds**：08-1、08-2、08-3
- **TDD 封包**：06 §6.3、§8 S-13
- **允許修改**：`src/core/rules/branch_task.rs`（新）、`src/core/rules/mod.rs`、`src/adapters/git_branches.rs`（新）、`src/adapters/git_guard.rs`（允許清單與第二次 fetch）、`src/adapters/mod.rs`、`tests/branch_scan.rs`（新）
- **要做的事**：依 03 §3.5 fetch 到 `refs/alert-monitor/heads/`、讀分支、算 commit 時間，並從 `origin/main` 的看板取出 Task 清單、狀態與 `updatedAt`；fetch 失敗要與「沒有分支」分開回報。對應規則是純函式（輸入分支名、PR 標題、Task ID 清單）。本張先只用分支名，PR 標題由 T26 傳入。
- **保護範圍**：`app/`、`ports/`、`boardjson.rs`、`github.rs`；git 只經 T21 的同一處啟動。
- **完成定義**：共通＋`--test branch_scan` Green；測試不連外。
- **工時**：4 h

### T26 PD-ALERT-BRANCH-PR-01：PR 狀態、活動時間與排除規則
- **所屬**：S-ALERT-08 / **層級**：應用＋adapter
- **scenarioIds**：08-4、08-5、08-6
- **TDD 封包**：06 §6.3、§8 S-13
- **允許修改**：`src/app/branch_watch.rs`（新）、`src/app/mod.rs`、`src/ports/mod.rs`（讀分支與 PR 清單的介面）、`src/adapters/github_prs.rs`（新）、`src/adapters/mod.rs`、`tests/branch_pr.rs`（新）
- **要做的事**：依 03 §3.5 以工單為單位合併活動時間並套用排除規則。PR 清單只發 GET，經既有的 `GhRunner`；CI 狀態用既有的 `pr_status_within`。取用 PR 的 head SHA、head repo 與是否草稿；比對 SHA 用 T21 的 `merge-base`。分頁沒讀完就算讀不到，不可只用一部分。
- **保護範圍**：`core/`、`run_tick.rs`、`boardjson.rs`、`github.rs`。
- **完成定義**：共通＋`--test branch_pr` Green；分層檢查不退步。
- **工時**：4 h

### T27 PD-ALERT-BRANCH-STALL-01：判讀停住的分支並寫結果檔
- **所屬**：S-ALERT-08 / **層級**：應用＋adapter
- **scenarioIds**：08-7、08-8、08-9
- **TDD 封包**：06 §6.3、§8 S-13
- **允許修改**：`src/app/branch_watch.rs`、`src/adapters/branch_results.rs`（新）、`src/adapters/runner.rs`、`src/adapters/schedule.rs`（狀態多顯示張數；檔名以 T18 為準）、`src/adapters/mod.rs`、`tests/branch_stall.rs`（新）
- **要做的事**：依 03 §3.5 用 `classify_stall` 與既有門檻判讀，寫 `branches.json`。看板判讀之後執行，兩者互不影響；Task 清單一律用 T25 從 `origin/main` 取出的，不相依 T24。exit 5 或更新 `main` 失敗時不執行。
- **保護範圍**：`core/`、`run_tick.rs`、`boardjson.rs`。
- **完成定義**：共通＋`--test branch_stall` Green。屬第一批（§4.1）。
- **工時**：3 h

### T28 PD-ALERT-BRANCH-NOTIFY-01：停住的分支推 Telegram
- **所屬**：S-ALERT-08 / **層級**：應用
- **scenarioIds**：08-10、08-11、08-12
- **TDD 封包**：06 §6.3
- **允許修改**：`src/app/branch_watch.rs`、`src/adapters/marks.rs`（分支事件鍵）、`src/adapters/runner.rs`、`tests/branch_notify.rs`（新）
- **要做的事**：依 03 §3.5「通知」。沿用 T13 的旗標 `telegram_escalate.enabled`、`escalate_after_red_minutes`、NotifierPort 與「推成功就先存」的做法；只是事件來源不同，不經 T11，且 `observe` 模式與看板過期時也推。訊息結尾區分「CI 綠，等你合併」與「沒有動靜」。T13 已有 4 個情境，所以另開本張。
- **保護範圍**：`core/`、`run_tick.rs`、`telegram.rs`、`telegram_send.rs`。
- **完成定義**：共通＋`--test branch_notify` Green。打開 `telegram_escalate` 之前必須合併。
- **工時**：2 h

## 4.1 分三批採納

每批都能單獨使用；做完一批再決定下一批。啟用步驟見 09 §4.1。

| 批 | 工單 | 工時 | 使用者能看到什麼 | 啟用條件 |
|---|---|---|---|---|
| 一：只觀察，不寫看板 | T15、T16、T17、T18、T19、T21、T25、T26、T27 | 35 h | 每 15 分鐘自動檢查。`schedule status` 顯示停住幾件；`branches.json` 列出停住的分支與 PR；`observed.json` 列出看板上停住的卡。看板不變、沒有通知 | 九張都驗收通過；06 §8 S-1～S-8、S-10、S-13 通過 |
| 二：通知 | T20、T22、T13、T28 | 12 h | 分支或 PR 停住滿 60 分的 Red，手機收到一則 Telegram，寫明「CI 綠，等你合併」或「沒有動靜」。看板仍不變 | 第一批的結果經使用者確認沒有誤報；S-9 通過；使用者已備好 bot、token 與收件對象 |
| 三：在本地看板亮燈 | T23、T24、T10、T14 | 12 h | 停住的卡在本地看板亮黃燈或紅燈；`main` 的 CI 轉紅時開 FIX 卡；看板上看得到 monitor 最近成功的時間；看板過期時也會判讀看板上的卡；看板卡片的通知也開始推 | **第一批完成後由使用者決定要不要做**；T08 已合併；OQ-R7、OQ-R11 已決定；S-11、S-12 通過 |

- 前兩批不寫看板，所以不會擋住 `git pull`，也不需要 `board restore`。看板過期時只要 `git pull --ff-only`；過期期間看板上的卡暫時不判（exit 6），分支照判。
- T13 在第二批提供旗標、`escalate_after_red_minutes` 與推送做法給 T28 用；它自己的看板卡片通知要到第三批切到 `write` 才會發生。
- T10 的「合併後 `main` 的 CI 轉紅」就算不寫看板也有價值（例如只通知）。這裡只註明，不拆工單；不做第三批時再評估。

## 5. 切片規則檢查

| 規則 | T01 | T02 | T03 | T04 | T05 | T06 | T07 | T08 | T09 | T10 | T11 | T12 | T13 | T14 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 情境 1–3 | 骨架* | 5* | 5* | 核對 | adapter | 4* | 3 ✓ | 2 ✓ | 3 ✓ | 4* | 2 ✓ | adapter | 4* | 4* |
| 改檔 ≤5 | 多*（全新骨架） | ✓ | ✓ 4 | 0（核對） | ✓ 3 | ✓ 2 | ✓ 3 | ✓ 2 | ✓ 2 | ✓ 2 | ✓ 1 | ✓ 2 | ✓ 2 | ✓ 4 |
| 跨層 ≤2 | 骨架 | ✓ 1 | ✓ 2 | 0 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 2 |
| 可獨立合併 | ✓ | ✓(T01) | ✓(T01,T02) | ✓ | ✓(T01) | ✓(T02) | ✓(T03,T05,T06) | ✓(T07) | ✓(T01,T05) | ✓(T03,T05,T09) | ✓(T06) | ✓(T01) | ✓(T03,T07,T11,T12) | ✓(T03,T07) |
| 不開「第 1/N 部分」 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| 不需 Feature Flag | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |

T15–T28：

| 規則 | T15 | T16 | T17 | T18 | T19 | T20 | T21 | T22 | T23 | T24 | T25 | T26 | T27 | T28 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 情境 1–3 | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ | 3 ✓ |
| 改檔約 5 | ✓ 5 | 6* | ✓ 4 | 6* | 7* | ✓ 3 | ✓ 4 | ✓ 5 | ✓ 4 | ✓ 5 | 6* | 6* | 6* | ✓ 4 |
| 跨層 ≤2 | ✓ 1 | ✓ 2 | ✓ 1 | ✓ 2 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 2 | ✓ 2 | ✓ 2 | ✓ 1 |
| 可獨立合併 | ✓(T07) | ✓(T15) | ✓(T16) | ✓(T17) | ✓(T17) | ✓(T12) | ✓(T17) | ✓(T17) | ✓(T21,T22) | ✓(T19,T21,T22,T25) | ✓(T21) | ✓(T25) | ✓(T18,T26) | ✓(T13,T27) |
| 不開「第 1/N 部分」 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |

`alert_monitor.enabled` 與 `mode` 是運維開關（09 §3），不是為了切片。

**標 `*` 的例外（理由）**
- **T16、T18、T25、T26、T27（各 6 檔）、T19（7 檔）**：其中 `mod.rs`、`Cargo.toml`、`process_tree.rs`、範例設定與 `tests/baseline.rs` 各只有一兩行。
- **T01 骨架**：全新 crate 的可編譯骨架是一個 cohesive 單位，再切會留下無法編譯的狀態；無行為情境，分層檢查為保護性。
- **T02（5）、T06（4）**：同一個純判讀函式的分支（含保護性/邊界），拆開只會留半條規則；都 1 層、檔案少、一個代理上下文放得下。
- **T03（5）**：同一個 run-tick 主體的最小落地（設燈＋notes＋治理＋空板＋文字當資料），拆開兩張會改到同幾行。
- **T10（4）、T13（4）、T14（4）**：各自是同一條落地路徑（FIX 卡／escalate／liveness 記錄）的成功＋冪等/去抖動＋治理/安全斷言，屬同一個改動，拆開會互相改到同幾行。

## 6. 範圍外

- **建看板卡（步驟 8）**：本文件不建卡、不動 `docs/board.json`。
- **guard 本體的修改**：僅在 T04 判定需路 2 時，另走獨立 guard-change 工單（保護檔變更）。
- **UiHostTick、多專案/多 Owner 路由、部署健康**：不在這批（見 03/04 範圍外）。
- **S-ALERT-06**：UI、常駐服務、跨 repo、自動安裝、包進 MSI，都不做。

## 7. 本步驟交付與下一步

- **交付**：本工單文件（`docs/product-plan/alert-monitor/07-tasks.md`）；14 張 Task 定義，已填 06 §10 追溯表的 Task 欄對應。
- **仍待 Owner**：Q2（T02/T06/T07 門檻）、Q3（T11 條件集合）、D-1-form（T14 surface）、OQ-3（T04 核對結論）、**OQ-Epic（步驟 8 建卡前必定）**、crate 確切路徑（T01 落地確認）。
- **下一步需要 Owner**：核准本工單後才進步驟 8（建 Backlog 看板卡）。步驟 8 才會動 `docs/board.json`／建卡（Backlog、灰燈）；屆時需先定 OQ-Epic。

## 8. OQ-R1～OQ-R11 的處理（2026-12-24）

OQ-R2 由使用者決定；其他依協調者指示採用建議。都已寫進規格。

| ID | 問題 | 處理 |
|---|---|---|
| OQ-R1 | 關掉後再打開的基準 | 換新的；`enable` 提示停用期間停住的卡不再追蹤（T15） |
| OQ-R2 | 監看哪一份看板 | **使用者 2026-12-24 決定：主要工作目錄**（03 §3.4，S-ALERT-07，T21–T24）。跟著 `main` 更新的專用看板副本：評估過、未採用 |
| OQ-R3 | `observe` 模式沒有工單 | 補 T19；對真的看板啟用前必備。先觀察一段時間，使用者確認後才開寫入 |
| OQ-R4 | 多久跑一次 | 預設 15 分鐘；登出時不跑，鎖定畫面時會跑 |
| OQ-R5 | token 變數名 | 專用變數 `ALERT_MONITOR_GH_TOKEN`（T16），`github.rs` 不改 |
| OQ-R6 | 沒有真的 Telegram 傳輸 | 補 T20，T13 相依它；bot、token、收件對象由使用者處理 |
| OQ-R8 | FIX 卡只在本地看板 | monitor 不代為提交。要處理時由使用者以同一個 ID 走一般的看板 PR；不處理就在本地刪掉，不會再開 |
| OQ-R9 | 本地看板過期時怎麼辦 | 第一、二批：看板上的卡暫停判讀，分支照判。第三批：不寫本地，改用 `origin/main` 的看板唯讀判讀（T24）。使用者方便時執行 `board restore` 與 `git pull --ff-only`，燈才會回到本地看板 |
| OQ-R10 | 開發中途停住的卡抓不到 | **使用者 2026-12-24 同意**：另外看工單分支與開著的 PR（03 §3.5，S-ALERT-08，T25–T28）。不在看板亮燈，寫結果檔並推 Telegram |

### 8.1 用主要工作目錄對既有工單的影響

| 工單 | 影響 |
|---|---|
| T08（開發中） | 不要求修改。還原後看板上沒有 monitor 的燈與記事，會重新設一次燈、加一則記事，這是正確行為，不算重複。日後若新增「同一停滯」的判斷，要與 03 §3.4 的定義一致 |
| T10 | 加相依 T22、T23。開卡後把 PR 編號＋合併 commit、卡片 ID 與寫入內容記進 `marks.json`；查重複同時看 `marks.json` 與看板。本張擴充 `board restore`：換檔前先在 `marks.json` 註明哪些 FIX 卡會被去掉。看板沒有那張卡時，有註明的就用同一個 ID 放回，沒註明的（使用者刪掉）就不再開；有註明但卡還在看板上（還原中途停止）就取消註明。唯讀判讀時不開卡。允許檔案加 `src/adapters/marks.rs`、`src/adapters/board_restore.rs`、`src/ports/mod.rs`（讀寫這筆記錄的介面） |
| T11 | 判斷規則不改。Red 起始由 T13 從 `marks.json` 提供 |
| T13 | 加相依 T22。Red 起始與已通報的事件鍵只以 `marks.json` 為準，看板的「已 escalate」記事只供人看。每推成功一則就先存；存不進去就停止這次其餘推送。允許檔案同樣加 `marks.rs`、`src/ports/mod.rs` |
| T13 → T28 | T13 的規格不因分支監看而改；T28 沿用它的推送做法。`marks.json` 多一種事件鍵 |
| T14 | 加相依 T23。D-1-form 的看板欄位是 monitor 寫的未提交變更，要讓 `board restore` 認得並可去掉；允許檔案加 `src/adapters/board_restore.rs`。exit 5、6 與 fetch 失敗的那次不寫本地看板，欄位停在上次成功時間，原因看 `schedule status` |
| T15 | 不用改。`main` 更新後，基準比較的仍是卡片自己的 `updatedAt` |
| T16、T18、T19 | 規格不用改。`schedule status` 會顯示 exit 5、6 的原因與判讀對象；30 秒的 fetch 在執行時限內 |

### 8.2 仍要使用者決定（第三批啟用前；前兩批不需要）

| ID | 問題 | 建議 |
|---|---|---|
| OQ-R7 | 看板伺服器會自動 commit monitor 的燈（03 §3.4） | 監控期間把本專案從該伺服器移除，看板改用 EluSlot App 看。另一個做法是以 `-AutoCommit off` 啟動，但該伺服器的其他專案也會失去自動版本歷史。前兩批 monitor 不寫看板，不受影響；但伺服器若把使用者自己的看板修改 commit 到本地 `main`，monitor 會以 exit 5 停住 |
| OQ-R11 | 本地看板過期、只做唯讀判讀時，**看板上的停滯**要不要也推 Telegram。分支與 PR 的停滯（T28）不受影響，一律會推 | **待使用者決定**；決定前不推。建議要推：這時本地看板不會亮燈，合併後沒人驗收的卡要等更新後才看得到。事件鍵與本地相同，更新後不會重推。採用時由 T13 實作，T13 加相依 T24 |

`fix_cards.enabled` 與 `telegram_escalate.enabled` 兩個旗標由 T10、T13 各自加進同一個設定檔與允許清單，預設關閉。
