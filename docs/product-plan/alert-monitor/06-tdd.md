# ALERT / Pipeline Monitor — TDD 封包（預製期步驟 6）

> 層級標註：**[L2 行為 → L3 測試定義]**。本文件**定義**每條 BDD 情境要對到的測試（名稱、層級、fixture、斷言、預期值）與有效 RED 策略，並填追溯表。**不寫**產品程式碼，也**不先產 `.rs` patch**——理由見 §1。
>
> 依據：[03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)、`docs/bdd/S-ALERT-01..05.feature`（Owner 皆核准）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-19 拍板已折入**：Rust 核心；ScheduledTick 脫鉤；**兩訊號（updatedAt + PR/CI）**，無 SessionLivenessPort；新增 S-ALERT-05。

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

**待決的隔離（同 BDD §5）**
- **Q2 門檻值**：測試用一組具名常數 `THRESH{warn, severe}`（fixture），**具體數字在 Q2 填**；Scenario Outline 對應的表格列先放 `(TBD)`。
- **Q3 escalate 準則**：S-ALERT-04 的分類測試先放候選條件列，**最終條件集合在 Q3 填**。
- **D-1-form**：S-ALERT-05 斷言「last-tick/降級**可被查到**」（經 MonitorStatePort 查詢），不綁「log vs 看板欄位」的 surface。

**fixtures（假 Port，實作期放 `tests/` 共用）**
| fixture | 用途 |
|---|---|
| `board_with(cards)` | 建一份看板快照；卡片欄位 `id/level/status/light/updatedAt/owner/notes/history` |
| `FakeClock(now)` | 固定「現在」 |
| `FakeGitHub` | 可設每個 PR 的狀態：`running` / `none` / `main_red_after_merge` / `unavailable` |
| `FakeThreshold(THRESH)` | 回傳 warn/severe（數字＝Q2） |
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
| 01-6 | `s_alert_01_6_threshold_boundary` | age＝just-under / exactly-warn / just-over（exactly＝Q2 決定含不含） | just-under→空；just-over→Yellow；exactly→`(TBD Q2)` |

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
| 02-4 | `s_alert_02_4_thresholds_configurable` | Outline：warn/severe＝`(TBD Q2)`、age 三段 | below→unchanged、mid→Yellow、above→Red |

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
| 04-3 | `s_alert_04_3_retryable_vs_no_retry` | Outline：候選條件（CI 重跑/可 rebase→不推；退回≥2/殭屍無接手/RESLICE_REQUIRED→推）**最終集合＝Q3** | 每列 `pushed`／`not pushed`＝表列值 |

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

## 6.1 S-ALERT-06（執行檔與排程，2026-12-24 新增）

本節的測試都不需要真的 Windows 排程，也不連 GitHub。時間、GitHub、工作排程器都由 fake 注入：

| fixture | 用途 |
|---|---|
| `temp_root()` | 暫存專案根目錄，含 `docs/board.json` 與 `tools/board/runtime/alert-monitor/`；測試前後逐 byte 比對看板 |
| `CountingBoard` | 包住 BoardRead／BoardWrite，記錄讀寫次數 |
| `FakeGitHub`（T05） | 用 `queries()` 斷言問了幾次 |
| `FakeTaskScheduler` | 記憶體內的工作清單，實作與真的排程 adapter 相同的介面（建立、刪除、查詢，結果為成功／不存在／拒絕存取／其他），並記錄每次呼叫。**它測不到真的 Windows 行為**：工作定義是否被接受、錯誤代碼、排程環境裡有沒有 token，只能靠 §8 的 S 步驟 |
| `TOKEN` | 固定的假 token 字串，在所有輸出與檔案中搜尋 |

「執行檔」表示以 `CARGO_BIN_EXE_alert-monitor` 啟動真的行程並檢查 exit code；「行程內」表示呼叫同一個進入函式並注入 fake。

| 情境 | 測試 | 層級 | 設定 | 斷言 |
|---|---|---|---|---|
| 06-1 | `s_alert_06_1_enable_records_baseline_once` | 整合（檔案） | 關閉、無基準；T1 啟用，T2 再啟用一次 | 開關為 true、基準＝T1，第二次後仍＝T1；設定其他欄位的值不變；看板逐 byte 相同 |
| 06-1 | `s_alert_06_1_enable_interrupted_stays_off` | 整合（檔案） | 設定檔寫入失敗 | 回錯誤；開關仍關閉 |
| 06-1 | `s_alert_06_1_enable_refuses_unusable_config` | 整合（檔案） | 缺一個門檻 | 回錯誤並指出欄位；基準與設定都沒寫 |
| 06-1 | `s_alert_06_1_reenable_takes_new_baseline_and_says_so` | 整合（檔案） | T1 啟用、停用、T3 啟用 | 基準＝T3；回傳的訊息指出停用期間停住的卡不再追蹤；第一次啟用沒有這段訊息 |
| 06-2 | `s_alert_06_2_only_cards_since_baseline` | 整合（run_tick ╳ 過濾層） | feature 表的 5 列，各一張逾 severe 的卡 | 早於基準：該卡逐 byte 不變、`FakeGitHub.queries()` 不含它的 PR；等於或晚於：Red |
| 06-2 | `s_alert_06_2_monitor_own_write_is_not_an_update` | 整合 | 進展早於基準、monitor 自己的寫入晚於基準 | 該卡不變 |
| 06-2 | `s_alert_06_2_unreadable_updated_at_is_skipped` | 整合 | `updatedAt` 不是時間 | 列在 `skipped`；該卡不變 |
| 06-3 | `s_alert_06_3_unusable_baseline_stops` | 整合 | feature 表的 4 列；另加空檔、`null`、時間沒有時區 | 回錯誤並指出基準的問題；寫入 0 次；基準檔逐 byte 不變，原本沒有就仍沒有 |
| 06-4 | `s_alert_06_4_one_tick_then_exit_code` | 執行檔 | ①卡都是新的 ②有逾時且帶 PR 的卡、環境沒有 token ③看板不存在 | 自己結束；exit 0／3／2；`last-run.json` 有時間、同一個 code、非空原因 |
| 06-4 | `s_alert_06_4_failure_wins_over_degraded` | 行程內 | GitHub 不可用且寫入失敗 | exit 2 |
| 06-4 | `s_alert_06_4_last_run_is_overwritten` | 行程內 | 連跑兩次 | 只有一筆，內容是第二次 |
| 06-5 | `s_alert_06_5_off_touches_nothing` | 行程內 | 開關：缺、false、開後再 disable；看板有逾時卡 | 讀 0、寫 0、GitHub 0 次；exit 0；沒有新增或改動任何檔案 |
| 06-5 | `s_alert_06_5_off_ignores_other_settings` | 執行檔 | 關閉且門檻缺漏 | exit 0，輸出說明關閉 |
| 06-6 | `s_alert_06_6_unusable_settings_exit_1` | 執行檔 | feature 表的每一列；另加 `--root` 指向不存在的資料夾 | exit 1；錯誤文字含欄位或參數名；看板逐 byte 不變；token 欄位那列不印出值 |
| 06-6 | `s_alert_06_6_unsupported_key_at_any_level` | 整合（檔案） | 不認得的鍵分別放在最外層、`alert_monitor`、`thresholds`、`thresholds.in_progress`；另一列是 `alert_monitor.mode`（T19 合併時改列入 06-15） | 每列都拒絕並印出完整鍵名；`enable` 也拒絕，且沒寫任何檔案；範例設定檔可通過 |
| 06-6 | `s_alert_06_6_working_directory_is_not_used` | 執行檔 | 在另一個有看板與設定的資料夾啟動，`--root` 指向本專案 | 只用 `--root` 的那一組；另一個資料夾不變 |
| 06-7 | `s_alert_06_7_second_run_exits_4` | 執行檔 | 測試行程先持有鎖，再啟動執行檔 | 立即 exit 4；看板與 `last-run.json` 不變；放開後再啟動回 0 |
| 06-7 | `s_alert_06_7_other_root_is_independent` | 執行檔 | 另一個根目錄的鎖被持有 | exit 0 |
| 06-7 | `s_alert_06_7_bad_settings_keep_running_record` | 執行檔 | 持有鎖期間把設定改壞（缺門檻、不是 JSON），再啟動 | exit 4；`last-run.json` 逐 byte 不變；放開鎖後再啟動回 1 並寫入 |
| 06-8 | `s_alert_06_8_killed_run_does_not_block` | 整合（兩個行程） | 子行程取得鎖後被強制中止，鎖檔留在磁碟上，它啟動的孫行程仍活著 | 下一次啟動 exit 0，不需刪檔 |
| 06-9 | `s_alert_06_9_token_never_leaves_environment` | 行程內 | token＝`TOKEN`；GitHub 成功、回錯誤且錯誤文字含 token、不可用 | stdout、stderr、資料夾內所有檔案、看板都不含 `TOKEN` |
| 06-9 | `s_alert_06_9_missing_token_matters_only_when_needed` | 執行檔 | 沒有 token：①有逾時且帶 PR 的卡 ②沒有卡需要查；兩者都另外設了 `GH_TOKEN` | ①exit 3，輸出與 `last-run.json` 指出 `ALERT_MONITOR_GH_TOKEN` ②exit 0，`last-run.json` 記 token 未設定；都不使用 `GH_TOKEN` |
| 06-10 | `s_alert_06_10_install_registers_one_task` | 行程內 | FakeTaskScheduler；裝兩次、間隔不同 | 工作 1 個，間隔是新的；命令是絕對路徑的程式＋`tick --root <絕對路徑> --scheduled`；`InteractiveToken`、一般權限、`IgnoreNew`、時限＝預算＋5 分鐘；`DisallowStartIfOnBatteries` 與 `StopIfGoingOnBatteries` 都明寫 `false` |
| 06-10 | `s_alert_06_10_definition_escapes_and_has_no_token` | 單元 | 根目錄含空格、`&`、非 ASCII；環境有 `TOKEN` | 定義可被 XML 解析、還原後路徑相同、不含 `TOKEN` |
| 06-10 | `s_alert_06_10_other_root_or_bad_interval_refused` | 行程內 | 已為 A 安裝，改裝 B；間隔 0、4、61、非整數 | exit 1；原工作不變 |
| 06-10 | `s_alert_06_10_interval_bounds` | 行程內 | 間隔 5、6、59、60、沒給 | 接受；沒給＝15 |
| 06-10 | `s_alert_06_10_status_uses_scheduled_run` | 行程內 | 上次排程執行記「沒有 token」，目前環境有；再反過來；再加一次手動執行；最後是沒有排程執行過 | 依序顯示沒有、有、不受手動執行影響、未知 |
| 06-10 | `s_alert_06_10_status_asks_to_reinstall` | 行程內 | 安裝後把 `github_tick_budget_seconds` 調高 | 狀態提醒重新安裝；重裝後時限更新、提醒消失 |
| 06-11 | `s_alert_06_11_dry_run_changes_nothing` | 行程內 | feature 表的 3 列 | 建立與刪除呼叫 0 次；工作清單不變；輸出含將要做的事、不含 `TOKEN`；exit 0 |
| 06-12 | `s_alert_06_12_remove_only_own_task` | 行程內 | 另有一個別的工作；移除兩次 | 只刪自己的；狀態為未安裝；第二次 exit 0；設定、基準、看板逐 byte 不變 |
| 06-12 | `s_alert_06_12_absent_is_not_denied` | 行程內＋單元 | Fake 分別回不存在、拒絕存取、其他錯誤；代碼 `0x80070002`、`0x80070003`、`0x80070005`、其他 | 不存在＝未安裝，exit 0；拒絕存取與其他＝exit 2，不說「未安裝」也不說成功；不解析任何文字訊息 |
| 06-13 | `s_alert_06_13_observe_writes_nothing` | 行程內 | observe；逾 warn、逾 severe 各一張；Notifier 為 Recording | 看板逐 byte 不變；推送 0；`observed.json` 有兩筆（卡、燈、原因） |
| 06-14 | `s_alert_06_14_one_entry_per_stall` | 行程內 | 同訊號跑 3 次；再越過 severe；再更新卡片後又停住 | 1 筆、最近時間更新；加 1 筆 Red；新的停滯另計 1 筆 |
| 06-14 | `s_alert_06_14_damaged_record_is_reported` | 行程內 | `observed.json` 損壞 | exit 2，檔案不變，看板不變 |
| 06-15 | `s_alert_06_15_write_is_explicit` | 執行檔 | feature 表的 4 列；另加 `null`、`true` | 只有 `write` 會寫；不合法值 exit 1 |
| 06-16 | `s_alert_06_16_plain_text_once` | 整合（本機假伺服器） | 文字含 `*_<&"`、換行、中文、emoji；長度 4096 | 收到 1 個請求，chat 與文字相同，沒有格式與按鈕欄位 |
| 06-17 | `s_alert_06_17_failures_are_reported` | 整合（本機假伺服器） | 連不上、不回應、401、429、200 但 `ok:false`、200 但不是 JSON | 每種都在時限內回錯誤；請求最多 1 次；程式不崩 |
| 06-18 | `s_alert_06_18_secrets_stay_in_environment` | 整合（本機假伺服器） | 成功、401、逾時；另測缺任一變數 | 輸出、檔案、錯誤文字、子行程命令列都不含 token 與 chat；缺變數時請求 0 次並指出變數名 |

- **S-ALERT-06 不需要真的 Telegram**：假伺服器只聽 `127.0.0.1`；真的送出一則由使用者建立 bot 後在 §8 S-9 做。
- **非 RED 的保護性測試**：既有的分層檢查（§7）必須仍 Green；`core/`、`app/`、`ports/` 沒有改動。
- **有效 RED**：先放可編譯的函式簽章（回固定錯誤）與只回 exit 2 的 `main`，再寫測試，失敗要落在斷言上。

## 6.2 S-ALERT-07（在主要工作目錄執行）

fixture 沿用 §6.1，另加 `GitFixture`：在暫存資料夾建立真的 git repo 與一個本機 bare repo 當 `origin`，不連外；使用者設定與 hooks 都隔離。`snapshot` 記錄分支、`HEAD`、所有 ref、暫存區與所有檔案的雜湊。

| 情境 | 測試 | 層級 | 設定 | 斷言 |
|---|---|---|---|---|
| 07-1 | `s_alert_07_1_only_current_board_is_judged` | 執行檔＋git | feature 表的 4 列；另加落後但看板相同、看板改了又改回 | exit 與判讀如表；過期時 exit 6、看板逐 byte 不變、看板卡片的推送 0，`last-run.json` 的原因是「看板過期」，最近成功時間不變 |
| 07-1 | `s_alert_07_1_fetch_failure_is_not_current` | 整合（git） | `origin` 不存在、不回應超過時限、ref 被鎖住；本地的 `origin/main` 恰好與 `HEAD` 相同 | exit 2；不判讀；子行程已結束；沒有登入提示 |
| 07-1 | `s_alert_07_1_observe_checks_too` | 行程內 | observe、看板過期 | exit 6；`observed.json` 不變 |
| 07-2 | `s_alert_07_2_not_a_plain_main` | 整合（git） | feature 表的 5 列；另加 cherry-pick、revert 未完成，以及模擬看板伺服器自動 commit 一次 | exit 5，各有不同原因；看板不變；推送 0 |
| 07-3 | `s_alert_07_3_git_state_unchanged` | 整合（git） | 有未提交、已暫存、未追蹤的檔案與其他分支；跑一次設燈、一次降級、一次過期 | `snapshot` 只差看板、monitor 的檔案與 `refs/remotes/origin/main`；沒有 `FETCH_HEAD` |
| 07-3 | `s_alert_07_3_git_allow_list` | 單元 | 03 §3.4 允許與禁止的每一個子指令，加上不同參數的 fetch | 只有允許清單會啟動行程 |
| 07-3 | `s_alert_07_3_branch_change_stops_writes` | 行程內 | 判讀後、寫入前換分支；另一列換 `HEAD` | 不寫入；exit 5 |
| 07-3 | `s_alert_07_3_git_gets_no_token` | 執行檔 | 設好三個 `ALERT_MONITOR_*` 祕密 | git 子行程的環境與命令列都沒有；`GIT_OPTIONAL_LOCKS` 為 `0` |
| 07-4 | `s_alert_07_4_red_start_survives` | 行程內 | feature 表的 3 列 | 如表；歷史裡的進展時間等於 `main` 的 `updatedAt` |
| 07-4 | `s_alert_07_4_red_on_main_first_seen` | 行程內 | 卡在 `main` 上就是 Red，跑 3 次 | 起始＝第一次看到的時間 |
| 07-5 | `s_alert_07_5_new_stall_new_start` | 行程內 | 進展後再停；改 `status` 後再停；卡片消失後又出現 | 起始都是新的時間 |
| 07-6 | `s_alert_07_6_unusable_memory_stops` | 行程內 | feature 表的 3 列；另加空檔 | exit 1；看板與 `marks.json` 逐 byte 不變；推送 0 |
| 07-6 | `s_alert_07_6_enable_creates_once` | 整合（檔案） | 沒有檔案；已有檔案；已有但損壞 | 建立；保留；拒絕並指出檔名 |
| 07-4 | `s_alert_07_4_killed_at_each_step` | 執行檔 | 分別在「準備中」存檔前、存檔後寫看板前、寫看板後標記前、標記後中止行程，再跑一次 | 每種都恢復：看板與 `marks.json` 一致；Red 起始是第一次的寫入時間；記事一則；沒有殘留的「準備中」 |
| 07-4 | `s_alert_07_4_killed_and_board_out_of_date` | 執行檔＋git | 寫看板後標記前中止，接著 `origin/main` 換了看板，再跑一次 | exit 6；標記已補回且 Red 起始不變；本地看板逐 byte 不變；之後 07-7 的還原與 pull 都成功 |
| 07-6 | `s_alert_07_6_no_intent_no_write` | 行程內 | 「準備中」存不進去；另一列是看板已寫、標記存不進去 | 第一列看板逐 byte 不變、exit 2；第二列 exit 2，下一次補回 |
| 07-7 | `s_alert_07_7_restore_marks_only` | 整合（git） | Yellow、Red、先 Yellow 後 Red 各一張；`autocrlf` 開與關 | 看板等於 `HEAD` 簽出的內容；`git status` 沒有看板；備份與原檔逐 byte 相同；`marks.json` 的事實都在；其餘 `snapshot` 不變 |
| 07-7 | `s_alert_07_7_then_update_and_judge` | 整合（git） | 還原 → 測試自己執行 `git pull --ff-only` → 跑一次 | pull 成功；燈重新出現；Red 起始不變。對照組：不還原就 pull 會被拒絕 |
| 07-7 | `s_alert_07_7_edge_states` | 整合（git） | 沒有任何標記；在其他分支；正在執行；備份寫不進去；看板被占用 | 無事可做 exit 0；可還原；exit 4；exit 2 且看板不變；exit 2 且看板不變 |
| 07-7 | `s_alert_07_7_after_interrupted_write` | 整合（git） | 寫看板後標記前中止，不跑 tick，直接還原（看板過期與未過期各一次） | 還原成功，不列為人的改動；Red 起始已記下；pull 成功 |
| 07-8 | `s_alert_07_8_change_during_restore_stops` | 整合（git） | 備份之後、換檔之前改看板：改卡片、只改一個空白；另一列換 `HEAD` | exit 2；看板保留剛才的改動；沒有殘留暫存檔 |
| 07-8 | `s_alert_07_8_person_changes_stop` | 整合（git） | feature 表的 6 列；另加人寫的記事冒用 `by: "monitor"`、人改了最上層欄位 | exit 1；指出卡片或欄位；看板逐 byte 不變；沒有備份 |
| 07-9 | `s_alert_07_9_dry_run` | 整合（git） | 只有標記；標記加人的改動 | 清單完整；第二列 exit 1；所有檔案不變（含「準備中」的 `marks.json`） |
| 07-10 | `s_alert_07_10_judges_main_read_only` | 整合（git） | 過期；`main` 有逾 severe、基準之前、正常的卡各一張；`write` 與 `observe` 各一次；旗標全開 | 只記第一張；本地看板逐 byte 不變；FIX 卡 0、推送 0；exit 6；`last-run.json` 有 commit |
| 07-10 | `s_alert_07_10_records_once` | 整合（git） | 過期連跑 3 次；再越過另一個門檻 | 同一停滯一筆、最近時間更新；再加一筆；`observed.json` 不變 |
| 07-11 | `s_alert_07_11_result_names_what_was_judged` | 執行檔＋git | feature 表的 5 列；`main` 的看板另試空檔、沒有 `items` | exit、判讀對象、降級欄位如表；最近成功時間只有第一列前進 |
| 07-12 | `s_alert_07_12_red_start_carries_over` | 整合（git） | 如情境；另加 `observe` 模式、`main` 上該卡已更新 | 03:00；`observe` 不寫 `marks.json`；已更新時用新的時間 |

## 6.3 S-ALERT-08（開發中途停住）

沿用 §6.2 的 `GitFixture`（加第二個 worktree）與假的 `GhRunner`（可設定 PR 清單、分頁、錯誤、逾時，並記錄請求）。時鐘固定。

| 情境 | 測試 | 層級 | 設定 | 斷言 |
|---|---|---|---|---|
| 08-1 | `s_alert_08_1_seen_wherever_committed` | 整合（git） | feature 表的 4 列；另加本機較新 | 時間等於該 commit 的 committer 時間；同名分支只列一次 |
| 08-1 | `s_alert_08_1_branch_without_commits` | 整合（git） | 剛建立的本機分支；同工單另有有 commit 的分支；同工單有 PR | 第一種用 reflog 時間；後兩種不採用；只在遠端且沒有自己 commit 的不列 |
| 08-2 | `s_alert_08_2_task_of_branch` | 單元（core） | feature 表的 7 列；另加大小寫混用、ID 在結尾、短 ID 包在長 ID 裡、空看板、PR 標題有兩個 ID、關閉的 PR 標題 | 如表；包含時取較長的；關閉的 PR 標題不採用 |
| 08-2 | `s_alert_08_2_real_branch_names` | 單元（core） | 03 §3.5 列出的各種實際分支名（固定清單） | 與 03 §3.5 的結論相同 |
| 08-3 | `s_alert_08_3_nothing_changes` | 整合（git） | 兩個 worktree 都有未提交與已暫存的修改；遠端刪了一個分支、多了一個分支；使用者的 `refs/remotes/origin/*` 刻意落後 | `snapshot` 只差 `refs/alert-monitor/heads/*`；`refs/remotes/origin/*` 除 `main` 外不變；已刪的分支不再出現 |
| 08-3 | `s_alert_08_3_allow_list_additions` | 單元 | 新增的 3 個指令；`reflog expire`、`reflog delete`、目的地不是 `refs/alert-monitor/` 的 `--prune` fetch | 前者允許，後者拒絕 |
| 08-4 | `s_alert_08_4_finished_work` | 整合（假 GhRunner） | feature 表的 6 列；另加合併的 PR 早於基準、關閉後另開新分支、`main` 狀態 In Review／QA／Blocked | 前面都不報；另開的新分支照判 |
| 08-4 | `s_alert_08_4_head_sha_decides` | 整合（git＋假 GhRunner） | 合併與關閉各試：尖端＝head SHA、落後、之後有新 commit、沒有 head SHA 的物件；`main` 狀態 In Review 與 Done | 前兩種不判；有新 commit 的當成沒有 PR 判讀（Done 仍不判）；最後一種只記錄 |
| 08-4 | `s_alert_08_4_other_repo_pr_ignored` | 整合（假 GhRunner） | fork 有同名分支的 PR：開著、已合併各一；head repo 已被刪除（空值） | 都不採用；本 repo 的分支照自己的狀態判 |
| 08-5 | `s_alert_08_5_branch_fetch_fails` | 執行檔＋git | `main` 更新成功，分支 fetch 失敗、逾時各一；上次結果有一個 Red；Telegram 開 | 不下結論（含只在本機的分支）；結果檔保留並註明未更新；推送 0；exit 3，看板過期時 exit 6 並記降級；看板判讀照常 |
| 08-5 | `s_alert_08_5_github_unreadable` | 整合 | 整體失敗、第 2 頁失敗、逾時、沒有 token、預算用完、單一 `head=` 查詢失敗 | 前五種全部不下結論、結果檔保留並註明未更新；最後一種只有該工單不下結論；都 exit 3 |
| 08-5 | `s_alert_08_5_no_candidates_no_token` | 整合 | 沒有候選分支、沒有 token | 不查 GitHub，exit 0 |
| 08-6 | `s_alert_08_6_latest_activity` | 整合 | feature 表的 4 列；另加 CI 剛結束、commit 時間晚於現在 | 如表；CI 剛結束時從最後看到在跑的時間算；晚於現在的列入記錄、不判 |
| 08-7 | `s_alert_08_7_thresholds` | 行程內 | feature 表的 8 列；另用自訂門檻 | 如表；改設定就跟著變 |
| 08-8 | `s_alert_08_8_result_not_on_board` | 執行檔＋git | Yellow、Red、正常、未對應各一；PR 標題含指令文字與假 token | 看板逐 byte 不變；結果檔欄位如 03 §3.5，不含 PR 標題；`last-run.json` 與狀態的張數正確；exit 0 |
| 08-8 | `s_alert_08_8_result_is_bounded` | 行程內 | 正常後移除；工單消失；結果檔損壞；300 個未對應分支 | 只留目前的；損壞時重寫；未對應最多列 100 個並記總數 |
| 08-9 | `s_alert_08_9_out_of_date_board` | 執行檔＋git | 看板過期；只在 `main` 新看板上有的工單；另一列不在 `main` 分支 | exit 6 且照判；exit 5 時不判 |
| 08-10 | `s_alert_08_10_one_message_per_stall` | 行程內 | 跑 3 次；新活動後再停 | 1 則；共 2 則；內容欄位如 03 §3.5，不含 PR 標題 |
| 08-10 | `s_alert_08_10_sent_while_board_out_of_date` | 執行檔＋git | 看板過期、分支 Red 滿 60 分；`observe` 與 `write` 各一次 | 分支通知 1 則、看板卡片通知 0；本地看板逐 byte 不變；exit 6 |
| 08-10 | `s_alert_08_10_reason_wording` | 行程內 | PR 開著且 CI 綠；草稿；CI 紅；沒有檢查；沒有 PR | 第一種「CI 綠，等你合併」，其他「沒有動靜」 |
| 08-10 | `s_alert_08_10_pr_opened_later` | 行程內 | 沒有 PR 時已推送，之後開 PR 又停住 | 開 PR 是新活動，另推一則 |
| 08-11 | `s_alert_08_11_not_due` | 行程內 | feature 表的每一列 | 推送 0，`marks.json` 不變 |
| 08-12 | `s_alert_08_12_failure_is_retried` | 行程內 | 推送失敗一次；另一列推送成功但 `marks.json` 存不進去 | exit 3，下次再推；exit 2，停止這次其餘推送 |

## 7. 分層依賴檢查、平台與降級覆蓋

- **分層依賴檢查**：`s_alert_layering_core_does_not_import_adapters`——以編譯邊界（crate/模組可見性）或一個檢查測試保證 `core/` 不引用 `adapters/`、`ports/` 只定義契約。對應 skill「內層不得引用外層」。
- **平台**：monitor-core 單元測試與 run-tick 整合測試不綁平台（純 Rust）；ScheduledTick 的真排程屬 Windows，列在 §8 介面實測。
- **降級覆蓋**：GitHub 不可用（02-5）、Telegram 不可用（04-5）各一條；兩者都「不崩、不誤判、下 tick 可恢復/重試」。

## 8. 介面實測步驟（PR 驗收時由驗證代理執行；需人操作）

> 先建好 ScheduledTick 排程與 seeded `board.json`。每步截圖。**部分步驟的門檻/準則待 Q2/Q3 定才有精確數值**，以 `(Q2)`/`(Q3)` 標示。

| 步驟 | 對應情境 | 操作 | 預期 |
|---|---|---|---|
| U-1 | 01-1/01-2 | 造一張 In Progress 卡，`updatedAt` 設成超過 warn(Q2)；等排程跑一次 tick | 該卡在看板變 🟡（超 severe(Q2) 則 🔴）＋ by:monitor 的 lightReason/notes |
| U-2 | 01-3/01-8 | 造一張剛更新的 In Progress 卡；跑一次 tick | 該卡燈不變、無新 note |
| U-3 | 02-2 | 一張逾時卡但其 PR CI 仍在跑；跑 tick | 至多 🟡（不因逾時直接 🔴） |
| U-4 | 02-5 | 讓 GitHub 不可用（拔 token/斷網）；跑 tick | 燈不被亂改；monitor 狀態顯示 degraded（依 D-1-form）；恢復後下 tick 正常 |
| U-5 | 03-1 | 製造一個「合併 main 後 main CI 紅」的情形；跑 tick | 看板出現一張 🔴 FIX 卡，owner 指回分支擁有者，note 連 PR/CI |
| U-6 | 04-1/04-4 | 讓一張 🔴 滿足無可重試準則(Q3)；跑 tick | 收到 1 則 Telegram，內容含 id/title/原因/owner/時間、無祕密；看板 append「已 escalate」 |
| U-7 | 04-2 | 同一張已 escalate，再跑一次 tick | 不再收到 Telegram |
| U-8 | 05-1/05-2 | 連跑數次 tick，其中一次讓 GitHub 不可用 | Owner 能看出 monitor 上次成功 tick 時間、以及該次為 degraded（依 D-1-form） |
| U-9 | 01-5/03-6/05-3 | 觀察整個過程 | monitor 從未把任何卡設 🔵/Done、未改 status、未寫 approvedBy |

**S-ALERT-06／07 的實測（S-1～S-13）**：在使用者指定的 Windows 機器上，對測試用資料夾做，不可用真的看板。**唯一例外是 S-13**：在主要工作目錄讀真的看板與分支，只限 `observe`、Telegram 關閉，不可切到 `write`。需要使用者先同意在這台機器建立排程；做完一定要執行 S-8。S-2 另外確認：以非系統管理員身分可安裝、`schedule status` 在非英文 Windows 上正確、用電池時會觸發；若環境允許，再查一個無權限的工作，確認回報「拒絕存取」而非「未安裝」。

| 步驟 | 對應情境 | 操作 | 預期 |
|---|---|---|---|
| S-1 | 06-11 | 準備含看板副本的測試資料夾，照範例建立設定；執行 `schedule install … --every-minutes 5 --dry-run` | 顯示將建立的工作；工作排程器裡沒有 `\EluSlot\AlertMonitor` |
| S-2 | 06-10、06-5 | 保持關閉，去掉 `--dry-run` 再執行；等一次觸發 | 有一個工作，上次結果 0x0；看板檔沒變；沒有視窗跳出；token 狀態為「未知」 |
| S-3 | 06-1、06-2 | 設 `mode` 為 `write`（T19 之後），`enable`，等一次觸發 | 看板副本的舊卡一張都沒變；`last-run.json` 時間更新 |
| S-4 | 06-4 | 把一張 In Progress 卡的 `updatedAt` 改成基準之後，測試設定的門檻調到 1／2 分鐘，等觸發 | 只有這張變燈 |
| S-5 | 06-9 | 不設 token，讓 S-4 的卡帶 `prUrl`，等觸發；再於使用者環境變數設只讀的 `ALERT_MONITOR_GH_TOKEN`，等觸發 | 先是 0x3，之後 0x0；`schedule status` 的 token 狀態由沒有變成有，即使目前終端機沒有這個變數；匯出工作定義並搜尋資料夾，找不到 token |
| S-6 | 06-7、06-8 | 執行中另開一個 `tick`；再於執行中從工作管理員結束行程，等下次觸發 | 第二個 exit 4；被中止後下次正常 |
| S-7 | 06-10 | 鎖定畫面等一次觸發 | 有執行 |
| S-8 | 06-12 | `schedule remove`，`schedule status`，並移除測試用 token | 顯示未安裝；工作排程器裡沒有該工作，其他工作不變 |
| S-9 | 06-16、06-18 | 使用者建立 bot 並設好兩個環境變數後，送出一則測試訊息；沒有 bot 就標「未測」 | 使用者收到一則純文字；資料夾與輸出找不到 token |
| S-10 | 07-1～07-3、07-10 | 在測試用的 clone 安裝排程：正常跑一次；推一個改了看板的 commit 到測試 `origin`；切到別的分支；斷網 | 依序 0、0x6（過期；第三批起另有唯讀判讀結果）、0x5（分支）、0x2；排程環境下沒有登入視窗；`git status` 只多了看板 |
| S-11 | 07-7～07-9 | 同一個 clone：有燈時先 `git pull --ff-only`，再 dry run、還原、pull，等觸發 | 第一次 pull 被拒絕；之後成功；燈重新出現 |
| S-12 | 07-2 | 測試用 clone 登記到看板伺服器：先用預設啟動，再依 09 §4.1 的設定啟動，各設一次燈 | 預設時產生一個 commit，下一次 exit 5；照設定時沒有 commit |
| S-13 | 08-1、08-4、08-8 | （上述例外）在主要工作目錄以 `observe` 跑一次，對照 `git branch -a` 與 GitHub 的 PR 頁 | 每個停住的工單都說得出原因；已合併的分支沒有出現；`git status` 與各 worktree 不變 |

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
| S-ALERT-06 | 06-1、06-2、06-3 | §6.1 `s_alert_06_1_*`～`06_3_*` | T15 PD-ALERT-BASELINE-01 |
| S-ALERT-06 | 06-4、06-5、06-6 | §6.1 `s_alert_06_4_*`～`06_6_*` | T16 PD-ALERT-RUNNER-01 |
| S-ALERT-06 | 06-7、06-8、06-9 | §6.1 `s_alert_06_7_*`～`06_9_*` | T17 PD-ALERT-SINGLE-RUN-01 |
| S-ALERT-06 | 06-10、06-11、06-12 | §6.1 `s_alert_06_10_*`～`06_12_*`；§8 S-1～S-8 | T18 PD-ALERT-SCHEDULE-01 |
| S-ALERT-06 | 06-13、06-14、06-15 | §6.1 `s_alert_06_13_*`～`06_15_*` | T19 PD-ALERT-OBSERVE-01 |
| S-ALERT-06 | 06-16、06-17、06-18 | §6.1 `s_alert_06_16_*`～`06_18_*`；§8 S-9 | T20 PD-ALERT-TELEGRAM-SEND-01 |
| S-ALERT-07 | 07-1、07-2、07-3 | §6.2 `s_alert_07_1_*`～`07_3_*`；§8 S-10、S-12 | T21 PD-ALERT-BOARD-GUARD-01 |
| S-ALERT-07 | 07-4、07-5、07-6 | §6.2 `s_alert_07_4_*`～`07_6_*` | T22 PD-ALERT-MARKS-01 |
| S-ALERT-07 | 07-7、07-8、07-9 | §6.2 `s_alert_07_7_*`～`07_9_*`；§8 S-11 | T23 PD-ALERT-BOARD-RESTORE-01 |
| S-ALERT-07 | 07-10、07-11、07-12 | §6.2 `s_alert_07_10_*`～`07_12_*`；§8 S-10 | T24 PD-ALERT-STALE-READ-01 |
| S-ALERT-08 | 08-1、08-2、08-3 | §6.3 `s_alert_08_1_*`～`08_3_*`；§8 S-13 | T25 PD-ALERT-BRANCH-SCAN-01 |
| S-ALERT-08 | 08-4、08-5、08-6 | §6.3 `s_alert_08_4_*`～`08_6_*`；§8 S-13 | T26 PD-ALERT-BRANCH-PR-01 |
| S-ALERT-08 | 08-7、08-8、08-9 | §6.3 `s_alert_08_7_*`～`08_9_*`；§8 S-13 | T27 PD-ALERT-BRANCH-STALL-01 |
| S-ALERT-08 | 08-10、08-11、08-12 | §6.3 `s_alert_08_10_*`～`08_12_*` | T28 PD-ALERT-BRANCH-NOTIFY-01 |

## 11. 本步驟交付與下一步

- **交付**：本 TDD 封包定義（`docs/product-plan/alert-monitor/06-tdd.md`）；已填 §10 追溯表的「情境↔測試」欄。
- **刻意不做**：不寫產品程式、不產 `.rs` RED patch（空殼尚未建，見 §1）；實作期依本文件寫 RED 測試。
- **仍待 Owner**：Q2（填 §2/§3 門檻 Examples 與 §8 U-steps 數值）、Q3（填 §5 04-3 條件集合）、D-1-form（§6 surface）、OQ-3（S-01 內 guard 核對）、OQ-Epic（建卡前）。
- **下一步需要 Owner**：核准本 TDD 封包後才進步驟 7（建工單）。步驟 7 會依 §10 的 Task 走向套用切片規則（BDD 1–3、改檔 ≤5、跨層 ≤2、一輪 GREEN、可獨立合併）定案每張工單。
