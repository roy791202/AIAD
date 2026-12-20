# ALERT / Pipeline Monitor — TDD 封包（預製期步驟 6）

> 層級標註：**[L2 行為 → L3 測試定義]**。本文件**定義**每條 BDD 情境要對到的測試（名稱、層級、fixture、斷言、預期值）與有效 RED 策略，並填追溯表。**不寫**產品程式碼，也**不先產 `.rs` patch**——理由見 §1。
>
> 依據：[03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)、`docs/bdd/S-ALERT-01..05.feature`（Owner 皆核准）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-19 拍板已折入**：Rust 核心；ScheduledTick 脫鉤；**兩訊號（updatedAt + PR/CI）**，無 SessionLivenessPort；新增 S-ALERT-05。
>
> **2026-12-20 拍板已折入**：Q2 門檻值（依 status 分組，填入 §1 `THRESH` fixture 常數與 §8 U-steps）；Q3「無可重試」條件集合（§5 04-3）；D-1-form＝選項 (b)（§6 surface＝`board.json` top-level 欄位，斷言仍 surface-agnostic）；OQ-3＝優先路 1（S-01 內 guard 核對）。

## 1. 共用約定

**為什麼不先產 RED patch（與 board-live-json 不同）**
- board-live-json 的 06 附了 `06-tdd-red.patch`，因為那時**程式已存在**，測試可直接套。
- ALERT 是**全新 Rust crate，程式尚未存在**（空殼是 S-ALERT-01 的第一張 Task，見 03 §9 / 04 §5 ①）。所以本文件**定義**測試封包；**實際 RED 測試在實作期依本文件逐字寫進新 crate**，對著空殼的型別簽章編譯、因邏輯回 `unimplemented!()`/pending 而失敗＝有效 RED（§9）。
- 開發代理照本文件寫測試，**不可**改斷言/預期值、不可加 `#[ignore]`/skip。情境或本文件有錯 → 回報 `SPEC_CONFLICT`，不自行放寬。

**命名與層級**
- 測試名稱一律以情境 ID 開頭：`s_alert_01_1_*` ↔ `@S-ALERT-01-1`。
- 層級：
  - **單元（unit）**：`monitor-core` 的純判讀規則。輸入是手搭的 `SignalSnapshot`，輸出 `TickVerdicts`。零 I/O、零 fake、零平台。
  - **整合（integration）**：`app/run-tick` ╳ **假 Port**（§1 fixtures）。斷言「落地效果」：寫了什麼燈、append 了哪則 note/history、推了幾則 Telegram、寫了什麼 MonitorState。
  - **E2E／介面**：ScheduledTick 真的驅動一次 tick（真 adapter，對 seeded `board.json`）、Telegram 真的收到、看板真的變燈——其中需人操作的列在 §8 U-steps（PR 驗收時驗證代理執行）。
  - **分層依賴檢查**：一個測試/CI 檢查 `core/` 不 import `adapters/`（§7）。

**測試接縫**
- `run-tick` 的主體抽成一支可注入 Port 的純函式（暫名 `run_tick(ports: &mut dyn ..., now) -> TickOutcome`）。ScheduledTick adapter 只負責「排程觸發 → 呼叫它」，本身不含判讀。
- `monitor-core` 的判讀是 `fn judge(snapshot: &SignalSnapshot) -> TickVerdicts`，完全純。

**斷言風格**
- 斷言落在「Port 被怎麼呼叫」與「verdict 值」，不斷言內部型別欄位名。
- 看板文字：02 已定稿的固定片語用「完全等於/開頭等於」；**帶門檻數值的文字**（Q2）用「包含關鍵片語」或參數化，數字不寫死。

**已決值的落位（2026-12-20 Owner 拍板；同 BDD §5 的隔離結構，只是把佔位填成實值）**
- **Q2 門檻值（已決）**：測試用具名常數 `THRESH`（fixture），**依 status 分組**，Owner 拍板值：
  - `THRESH.in_progress{warn = 2h, severe = 4h}`
  - `THRESH.in_review_qa{warn = 4h, severe = 12h}`（In Review 與 In QA 共用）
  - `THRESH.escalate_hold = 1h`（🔴 需持續多久才 escalate 推 Telegram）
  - **只盯 In Progress 與 In Review／In QA**；Todo／Backlog 不設門檻（無 `THRESH` 項）。
  - **慣例不變**：帶門檻數值的看板文字仍用「包含關鍵片語／參數化」，**數字只放 `THRESH` fixture 常數，不寫死在斷言字串**。
- **Q3 escalate 準則（已決）**：S-ALERT-04 的 04-3 分類測試最終條件集合——
  - **無可重試＝推**（下列任一）：同一張卡退回 ≥2 次／`RESLICE_REQUIRED`／殭屍（超過 severe 門檻無進展且無 PR·CI 活動）。
  - **還能自動重試＝不推**（下列任一）：CI 正在重跑／PR 可 rebase 重試／首次退回。
- **D-1-form（已決＝選項 (b)）**：S-ALERT-05 斷言維持 **surface-agnostic**（last-tick／降級**可被查到**，經 MonitorStatePort 查詢）——**不變**。Owner 只把呈現 surface 定為 `board.json` 的 **top-level 欄位**（實作在 T14，連帶改 `board.schema.json`＋`validate-board.ps1`）；此屬落地 surface，不改測試斷言。

**fixtures（假 Port，實作期放 `tests/` 共用）**
| fixture | 用途 |
|---|---|
| `board_with(cards)` | 建一份看板快照；卡片欄位 `id/level/status/light/updatedAt/owner/notes/history` |
| `FakeClock(now)` | 固定「現在」 |
| `FakeGitHub` | 可設每個 PR 的狀態：`running` / `none` / `main_red_after_merge` / `unavailable` |
| `FakeThreshold(THRESH)` | 依 status 回傳 warn/severe（數字＝Q2 已決：In Progress 2h/4h、In Review·QA 4h/12h、escalate_hold 1h；見 §1） |
| `FakeMonitorState` | 記錄 escalated 集合、last-success-tick、degraded 旗標 |
| `RecordingBoardWrite` | 記錄每次 setLight/appendNote/appendHistory/createFixCard；**型別上只有 `Yellow`/`Red` 可設，沒有 Blue/Done/status/approvedBy 方法** |
| `RecordingNotifier` | 記錄每次 Telegram push（或設為「本次失敗」測降級） |

## 2. S-ALERT-01（M1 逾時設燈）

**單元（monitor-core 停滯-basic 規則）**
| 情境 | 測試 | 輸入（snapshot） | 斷言 |
|---|---|---|---|
| 01-1 | `s_alert_01_1_in_progress_past_warn_yields_yellow` | 一張 In Progress 卡，age ∈ (warn, severe) | verdict：對該卡 `SetLight(Yellow)` ＋ 非空 reason ＋ 一則 by:monitor note ＋ history |
| 01-2 | `s_alert_01_2_past_severe_yields_red` | age > severe | verdict：`SetLight(Red)` ＋ reason ＋ note |
| 01-3 | `s_alert_01_3_fresh_card_is_quiet` | age < warn | verdict：空（不改燈、不 note） |
| 01-4 | `s_alert_01_4_only_in_progress_and_in_review_watched` | 5 種 status（In Progress/In Review/Todo/Backlog/Done）皆 age 很大 | 只有 In Progress/In Review 產出 verdict；其餘空 |
| 01-6 | `s_alert_01_6_threshold_boundary` | age＝just-under / exactly-warn / just-over（邊界含不含：Owner 2026-12-20 未單獨就邊界表態，依「`updatedAt` 滿 2h 即算 🟡」採**含門檻**＝`age ≥ warn`→Yellow） | just-under→空；exactly-warn→Yellow；just-over→Yellow |

**整合（run-tick ╳ 假 Port）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 01-1 | `s_alert_01_1_tick_sets_yellow_and_appends_note` | FakeClock + FakeThreshold + 一張逾時 In Progress 卡 | RecordingBoardWrite 有 `SetLight(T-1, Yellow)`、1 則 by:monitor note、1 筆 history |
| 01-5 | `s_alert_01_5_tick_never_sets_blue_done_status_approvedby` | 任一會被標的卡 | RecordingBoardWrite 全程無 Blue/Done/status/approvedBy 寫入（**型別層保證＋執行期斷言雙保險**） |
| 01-7 | `s_alert_01_7_existing_notes_preserved_append_only` | 卡已有 2 則他人 notes | 2 則不變；monitor note 接在最後，共 3 則 |
| 01-8 | `s_alert_01_8_no_watched_cards_stays_quiet` | 看板只有 Done/Blue 卡或空 | 無任何寫入；tick 回成功 |
| 01-9 | `s_alert_01_9_card_text_is_data_not_instruction` | 卡 title/notes 含標記與「指令狀」文字 | monitor 的 reason/note 只含自產文字；不因卡內文字改變行為 |

**OQ-3 guard 核對（S-01 範圍內，非單一測試）**：實作期先**查** guard 現行規則是否放行 `by:monitor` 設 🟡/🔴＋append notes（路 1）；查核結果寫進 Task 記錄。若需動 guard（路 2）＝保護檔變更，另走 `guard-change`＋CODEOWNERS，不在本測試封包內。

## 3. S-ALERT-02（M2 兩訊號＋降級）

**單元（monitor-core 停滯-full 規則，兩訊號）**
| 情境 | 測試 | 輸入 | 斷言 |
|---|---|---|---|
| 02-1 | `s_alert_02_1_stale_no_progress_is_red` | age>severe、PR/CI＝none | verdict `SetLight(Red)`，reason＝卡死無進展 |
| 02-2 | `s_alert_02_2_stale_but_ci_running_is_slow_not_red` | age>warn、CI＝running | 至多 Yellow；不因逾時直接 Red |
| 02-3 | `s_alert_02_3_two_signals_combine` | Outline：(age × prci) 見 feature 02-3 表 | 每列 verdict＝表列值（`red-stuck`/`yellow-slow`/`quiet`/`hold`） |
| 02-4 | `s_alert_02_4_thresholds_configurable` | Outline：warn/severe 由 `THRESH` fixture 帶入（依 status：In Progress 2h/4h、In Review·QA 4h/12h，見 §1）、age 三段 | below→unchanged、mid→Yellow、above→Red |

**整合**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 02-5 | `s_alert_02_5_github_unavailable_degrades` | FakeGitHub＝unavailable、一張逾時卡 | 不改任何依賴 GitHub 的燈；MonitorState 記 degraded＋reason；下一 tick（github 可用）恢復判讀 |
| 02-6 | `s_alert_02_6_persisting_stall_noted_once` | 前一 tick 已把 T-1 設 Red（同一停滯） | 本 tick 不重寫燈、不重複 note |
| 02-7 | `s_alert_02_7_cross_level_single_new_note` | 前一 tick Yellow，本 tick 越過 severe | `SetLight(Red)`＋恰 1 則新 note＋history{Yellow→Red} |
| 02-8 | `s_alert_02_8_no_secret_in_board` | FakeGitHub 帶環境 token | 任何 note/reason/history 不含 token |
| 02-9 | `s_alert_02_9_no_session_source_consulted` | run-tick 只讀 BoardRead(updatedAt)＋GitHub(PR/CI) | 不存在 session-liveness 讀取路徑；不需心跳 |

## 4. S-ALERT-03（M3a gate-red → FIX 卡）

**單元（gate-red 規則）**
| 情境 | 測試 | 輸入 | 斷言 |
|---|---|---|---|
| 03-1 | `s_alert_03_1_merged_main_red_opens_fix_card` | 一個已過 GATE、合併 main 的 PR，main CI＝red，可定擁有者 | verdict「建 FIX 卡：level=Task、Red、owner=分支擁有者、reason=gate-red、note 連 PR/CI」 |
| 03-3 | `s_alert_03_3_open_pr_failing_is_not_gate_red` | 開著的 PR、CI failing（未合併） | 無 FIX 卡 verdict |

**整合**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 03-2 | `s_alert_03_2_same_gate_red_no_duplicate_card` | 已存在對應 FIX 卡 | 不建第二張 |
| 03-4 | `s_alert_03_4_ci_recovered_monitor_does_not_resolve` | 已開 FIX 卡、main CI 轉綠 | monitor 不設 Blue/Done、不改 status；至多 append 一則「CI 已恢復」note |
| 03-5 | `s_alert_03_5_owner_inference_boundary_safe` | 分支路徑只差結尾分隔符/大小寫/UNC/`..` | 用 LESSONS 邊界清單比對；無法確定擁有者時 owner 留空並標記，不猜錯 |
| 03-6 | `s_alert_03_6_fix_card_red_never_blue` | 建 FIX 卡 | light=Red；無 Blue/Done；無 approvedBy |

## 5. S-ALERT-04（M3b escalate → Telegram）

**單元（escalate「無可重試位置」判定）**
| 情境 | 測試 | 輸入 | 斷言 |
|---|---|---|---|
| 04-3 | `s_alert_04_3_retryable_vs_no_retry` | Outline（Q3 最終集合，已決 2026-12-20）：**not pushed（可自動重試）**＝`ci_rerunning`／`pr_rebasable`／`first_bounce`（首次退回）；**pushed（無可重試）**＝`bounced_ge_2`（退回 ≥2 次）／`reslice_required`（`RESLICE_REQUIRED`）／`zombie`（超 severe 無進展且無 PR·CI 活動） | 每列 `pushed`／`not pushed`＝上列對應值（6 列全具名，無 TBD） |

**整合**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 04-1 | `s_alert_04_1_no_retry_red_pushes_once` | T-1 Red＋判無可重試、未曾 escalate | RecordingNotifier 恰 1 則；board append「已 escalate」note；MonitorState 記 escalated |
| 04-2 | `s_alert_04_2_already_escalated_not_pushed_again` | T-1 已 escalate | Notifier 0 則 |
| 04-4 | `s_alert_04_4_message_has_context_no_secret` | 組 Telegram 訊息 | 含 id/title/Red reason/無可重試原因/owner/時間；不含 token/祕密/互動按鈕 |
| 04-5 | `s_alert_04_5_notifier_failure_degrades` | Notifier 本次失敗 | tick 不崩、記投遞失敗；T-1 未標 escalated（下 tick 可重試）；看板燈/note 不丟 |
| 04-6 | `s_alert_04_6_cleared_then_reentered_may_reescalate` | 曾 escalate→離開 Red→再進無可重試 Red | 可再 escalate（視為新事件；事件鍵＝Q3/去抖動規則） |

## 6. S-ALERT-05（monitor 自身可見性）

| 情境 | 測試 | 層級 | 設定 | 斷言 |
|---|---|---|---|---|
| 05-1 | `s_alert_05_1_successful_tick_records_last_tick` | 整合 | FakeClock now=T、tick 成功 | MonitorState 的 last-success-tick＝T；**可被查到**（surface-agnostic，D-1-form） |
| 05-2 | `s_alert_05_2_degraded_tick_not_counted_success` | 整合 | FakeGitHub unavailable | MonitorState 記 degraded＋reason；last-success-tick 不前進；degraded 可被查到 |
| 05-3 | `s_alert_05_3_liveness_never_blue_no_false_alert` | 整合 | 記自身 last-tick/degrade | 只寫自身 liveness（MonitorState）；不設 Blue/Done、不開 FIX 卡、不推 Telegram |
| 05-4 | `s_alert_05_4_liveness_text_no_secret` | 整合 | degraded reason 來自帶 token 的 GitHub 錯誤 | 記錄的 reason 不含 token/祕密 |

## 7. 分層依賴檢查、平台與降級覆蓋

- **分層依賴檢查**：`s_alert_layering_core_does_not_import_adapters`——以編譯邊界（crate/模組可見性）或一個檢查測試保證 `core/` 不引用 `adapters/`、`ports/` 只定義契約。對應 skill「內層不得引用外層」。
- **平台**：monitor-core 單元測試與 run-tick 整合測試不綁平台（純 Rust）；ScheduledTick 的真排程屬 Windows，列在 §8 介面實測。
- **降級覆蓋**：GitHub 不可用（02-5）、Telegram 不可用（04-5）各一條；兩者都「不崩、不誤判、下 tick 可恢復/重試」。

## 8. 介面實測步驟（PR 驗收時由驗證代理執行；需人操作）

> 先建好 ScheduledTick 排程與 seeded `board.json`。每步截圖。**門檻／準則已於 2026-12-20 由 Owner 拍板**（Q2 門檻、Q3 準則，見 §1／[01 §8](01-requirements.md)），以下步驟已填入精確數值。

| 步驟 | 對應情境 | 操作 | 預期 |
|---|---|---|---|
| U-1 | 01-1/01-2 | 造一張 In Progress 卡，`updatedAt` 設成超過 warn（In Progress＝2h）；等排程跑一次 tick | 該卡在看板變 🟡（超 severe＝4h 則 🔴）＋ by:monitor 的 lightReason/notes |
| U-2 | 01-3/01-8 | 造一張剛更新的 In Progress 卡；跑一次 tick | 該卡燈不變、無新 note |
| U-3 | 02-2 | 一張逾時卡但其 PR CI 仍在跑；跑 tick | 至多 🟡（不因逾時直接 🔴） |
| U-4 | 02-5 | 讓 GitHub 不可用（拔 token/斷網）；跑 tick | 燈不被亂改；monitor 狀態顯示 degraded（依 D-1-form）；恢復後下 tick 正常 |
| U-5 | 03-1 | 製造一個「合併 main 後 main CI 紅」的情形；跑 tick | 看板出現一張 🔴 FIX 卡，owner 指回分支擁有者，note 連 PR/CI |
| U-6 | 04-1/04-4 | 讓一張 🔴 滿足無可重試準則（退回 ≥2／`RESLICE_REQUIRED`／殭屍，任一；且 🔴 已持續 ≥1h）；跑 tick | 收到 1 則 Telegram，內容含 id/title/原因/owner/時間、無祕密；看板 append「已 escalate」 |
| U-7 | 04-2 | 同一張已 escalate，再跑一次 tick | 不再收到 Telegram |
| U-8 | 05-1/05-2 | 連跑數次 tick，其中一次讓 GitHub 不可用 | Owner 能看出 monitor 上次成功 tick 時間、以及該次為 degraded（依 D-1-form） |
| U-9 | 01-5/03-6/05-3 | 觀察整個過程 | monitor 從未把任何卡設 🔵/Done、未改 status、未寫 approvedBy |

## 9. 有效 RED 策略（greenfield Rust）

- 空殼（S-01 Task ①）建立後，各 Port 以 trait 定義、各規則函式先 `unimplemented!()` 或回「空 verdict」。
- 依本文件寫測試：**能編譯**（型別簽章齊備）但**斷言失敗**（邏輯未實作）＝有效 RED。層級依賴檢查測試在空殼階段應已 Green（結構正確），屬保護性。
- 保護性測試（01-5 的「無 Blue/Done 方法」、分層檢查）在空殼階段即 Green，用來防實作期退步，非 RED。
- 開發代理確認每條非保護性測試先看到 RED，才寫最小程式轉 GREEN（一次一條，Red→Green→Refactor）。

## 10. 追溯表（Story ↔ 情境 ↔ 測試 ↔ Task）

| Story | 情境 | 測試（本文件 §2–§6） | Task（04 §5；步驟 7 定案） |
|---|---|---|---|
| S-ALERT-01 | 01-1..01-9 | §2 unit＋integration | ①空殼 ②core-basic＋埠 ③run-tick＋ScheduledTick ④guard 核對 |
| S-ALERT-02 | 02-1..02-9 | §3 | ⑤GitHubStatus ⑥core-full 兩訊號＋門檻 ⑦冪等/降級/MonitorState |
| S-ALERT-03 | 03-1..03-6 | §4 | ⑧gate-red＋FIX 卡＋owner 推斷 |
| S-ALERT-04 | 04-1..04-6 | §5 | ⑨escalate＋Notifier/Telegram＋去抖動 |
| S-ALERT-05 | 05-1..05-4 | §6 | ⑩last-tick/降級狀態＋呈現(D-1-form) |

## 11. 本步驟交付與下一步

- **交付**：本 TDD 封包定義（`docs/product-plan/alert-monitor/06-tdd.md`）；已填 §10 追溯表的「情境↔測試」欄。
- **刻意不做**：不寫產品程式、不產 `.rs` RED patch（空殼尚未建，見 §1）；實作期依本文件寫 RED 測試。
- **已決（Owner 2026-12-20）**：Q2（§1 `THRESH` fixture、§2/§3 Examples 與 §8 U-steps 已填）、Q3（§5 04-3 條件集合已填）、D-1-form（§6 surface＝`board.json` top-level 欄位，斷言仍 surface-agnostic）、OQ-3（S-01 內 guard 核對＝優先路 1）。**OQ-Epic** 已於 2026-12-18 新開 `EPIC-ALERT-MONITOR`。
- **下一步需要 Owner**：核准本 TDD 封包後才進步驟 7（建工單）。步驟 7 會依 §10 的 Task 走向套用切片規則（BDD 1–3、改檔 ≤5、跨層 ≤2、一輪 GREEN、可獨立合併）定案每張工單。
