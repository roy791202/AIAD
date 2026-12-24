# ALERT / Pipeline Monitor — 發布規劃（預製期步驟 9）

> 層級標註：**[L0 範圍／發布]**。預製期最後一步：為本 Epic 寫預計版本、Feature Flag、發布策略、健康指標與回滾方式，並在看板建 Planned 的 Deployment 卡。
>
> 依據：[01](01-requirements.md)–[08 看板卡]、`ai-dev-pipeline`（佈署與版本管理）。狀態：**草案，待 Owner 核准**。

## 1. 性質與原則：這是開發側內部工具，不是對外使用者功能

- ALERT/Monitor 是**排程跑的 Rust crate**（ScheduledTick），服務對象是 **Owner／流程本身**，不是終端使用者。
- 因此「發布」≠對使用者放量。這裡的發布是：**把監控能力逐步、以旗標開到真的看板／Telegram**，每一階段用**健康指標**當關卡（Gate）才往下。
- 不硬套終端使用者的 Canary／百分比放量；策略欄用 **FeatureFlag（能力逐步開）** 表達。

## 2. 版本規劃（SemVer）

- 新工具首版 **`v0.1.0`**（Epic 的第一個可用成果＝Minor；0.x 表示能力仍在逐步開、介面未凍結）。
- tag 一律 `vX.Y.Z`；`Cargo.toml` 版本與 tag 一致（新 crate `eluslot-alert-monitor`，路徑 T01 確認）。
- 里程碑對應（參考，實際隨 Story 合併進度）：M1 設燈、M2 兩訊號、M3a FIX 卡、M3b Telegram——都在 `v0.1.x` 以旗標逐一開。
- 全部 Story ship、Q2/Q3/D-1-form 定案且觀察穩定後，再規劃是否升 **`v1.0.0`**（凍結介面）；**不在本輪**。

## 3. Feature Flags（關鍵：因能力逐步開，且 Q2/Q3/D-1-form 未定）

| 旗標 | 作用 | 預設 | 移除／定案時機 | 負責人 |
|---|---|---|---|---|
| `alert_monitor.enabled` | 總開關（排程是否實際跑判讀）。關閉時不讀寫看板、不連外；用 `alert-monitor enable` 打開，同時記下啟用基準（03 §3.3） | off | 常駐旗標（運維開關），不移除 | Owner |
| `alert_monitor.mode` = `observe` / `write`（T19 實作；沒寫＝`observe`） | observe：算 verdict、只寫 log/MonitorState，**不碰看板**；write：寫燈＋notes | `observe` | 觀察期由使用者確認判讀正確後切 `write`；穩定後此旗標可移除 | 高階模型 |
| `alert_monitor.fix_cards.enabled` | M3a 開 FIX 卡（S-ALERT-03） | off | T04 guard 核對（OQ-3）結論 OK＋M3a 驗收後開 | 高階模型 |
| `alert_monitor.telegram_escalate.enabled` | M3b Telegram escalate（S-ALERT-04） | off | **Q3 準則定案**、且觀察不洗頻後才開 | Owner |

- 每個旗標都寫了負責人與定案時機（符合「旗標要寫負責人與移除日期」）。
- `write`/`fix_cards`/`telegram_escalate` 的開啟都是**前置依賴 Q2／OQ-3／Q3** 的定案（見 §8）。

## 4. 發布策略：能力階段 × 健康 Gate（Direct 到內部環境，用旗標逐步開）

| 階段 | 環境 | 開到哪 | 進入下一階段的 Gate |
|---|---|---|---|
| 0 | Dev | `enabled`＋`observe`，對 seeded／測試看板跑 ScheduledTick；跑 06 §8 U-steps | U-steps 綠、判讀與預期一致 |
| 1 | Staging（RC） | 對真實看板的**副本**：先 `observe`，確認後切 `write` 設燈＋notes；**Telegram OFF、FIX 卡 OFF** | 誤報率低、tick 成功率高、無 Blue/Done 寫入 |
| 2a | Prod | **第一批**：`enabled`＋`observe`，看結果檔（07 §4.1） | 使用者確認沒有誤報、降級能自復 |
| 2b | Prod | **第二批**：開 `telegram_escalate`，仍是 `observe`，只推分支與 PR 的停滯 | 通知不洗頻、訊息無祕密 |
| 2c | Prod | **第三批**（使用者決定要做才有）：切 `write` 亮燈，穩定後再開 `fix_cards` | 設燈穩定；FIX 卡正確、不重複、owner 推斷安全 |

- 每個能力階段都由 §5 健康指標 Green 才往下；任一指標變壞就關對應旗標（§6）。
- 策略欄＝`FeatureFlag`。不是對使用者的 Canary 放量。

### 4.1 安裝與啟用（S-ALERT-06；都由使用者決定並執行）

合併、建置或測試都不會安裝排程或打開開關。分三批，工單與使用者看得到的東西見 07 §4.1：

- **第一批（只觀察）**：前置＝T15～T19、T21、T25～T27 驗收通過，06 §8 的 S-1～S-8、S-10、S-13 通過。做下面的第 0～5 步。
- **第二批（通知）**：前置＝使用者確認第一批的結果，T20、T22、T13、T28 驗收通過，S-9 通過。做第 6 步；`mode` 仍是 `observe`。
- **第三批（本地看板亮燈）**：由使用者在第一批完成後決定要不要做。前置＝T08、T23、T24、T10、T14 驗收通過，S-11、S-12 通過，OQ-R7、OQ-R11 已決定。做第 7、8 步。

0. **主要工作目錄的要求**（03 §3.4）：
   - 保持在 `main`，沒有未推送的 commit。開發都在其他 worktree 做。
   - 第一次啟用前先 `git pull --ff-only`，否則會一直回 exit 6，看板上的卡不會被判讀。
   - （第三批才需要）**看板伺服器**：正在執行的 `serve-board.ps1` 不可對本專案自動 commit。做法依 OQ-R7：移除本專案（建議），或以 `-AutoCommit off` 啟動。後者每次都要從命令列帶參數：雙擊 `start-board.cmd`／`start-board.ps1` 會用預設值啟動，**自動 commit 就恢復了**。兩種都要維持 `remoteSync` 關閉。改完後設一次燈，確認 `git log origin/main..main` 是空的。
   - 有 monitor 的燈時，不要在這個目錄 commit `docs/board.json`；切換分支前先執行 `board restore`。
1. 建置 release，把 `alert-monitor.exe` 與 `alert-monitor-task.exe` 複製到固定資料夾，例如 `%LOCALAPPDATA%\EluSlot\alert-monitor\`。不要直接用建置輸出資料夾，清理後排程會找不到程式。
2. 照範例建立 `<根目錄>/tools/board/runtime/alert-monitor/config.json`，開關保持關閉、`mode` 為 `observe`。
3. 在 Windows「編輯您的帳戶的環境變數」設定 `ALERT_MONITOR_GH_TOKEN`（只讀、只限這個 repo）。不要用命令列設定，會留在指令歷史。這個值以明文存在使用者的登錄檔，同一帳號的程式都讀得到。
4. `schedule install … --dry-run` 看過內容，再正式安裝（預設每 15 分鐘）。此時開關還關著，確認有觸發且結果為 0。
5. 執行 `enable`，以 `observe` 跑一段時間（建議至少 3 個工作天）。看 `observed.json`：會被標的卡是否真的停住，且沒有基準之前的舊卡。再看 `branches.json`：停住的工單是否屬實，「未對應」清單裡有沒有該對到的分支。
   - 要讓分支對得到工單：分支名或 PR 標題含完整的 Task ID，而且卡片已在 `main` 的看板上。
6. （第二批）換上新的執行檔後，先再執行一次 `enable`：基準不變，只會建立第二批需要的 `marks.json`；沒做會以 exit 1 停住。設好 `ALERT_MONITOR_TELEGRAM_TOKEN` 與 `ALERT_MONITOR_TELEGRAM_CHAT_ID`，再打開 `telegram_escalate`。第一次可能把已經停住的分支各推一則。
7. （第三批）使用者確認 `observed.json` 後，才把 `mode` 改成 `write`。觀察期已停住的卡會在下一次執行一起被標記。
8. （第三批）設燈穩定後再打開 `fix_cards`。

之後調高 `github_tick_budget_seconds`，要再執行一次 `schedule install`。

**看板過期時（exit 6），由使用者執行**。第一、二批看板上沒有 monitor 的燈，只做第 3 步；第三批三步都做（在那之前仍會唯讀判讀 `main`，結果在 `main-observed.json`）：
1. 關閉正在編輯看板的程式，執行 `alert-monitor board restore --root … --dry-run`，看清單。
2. 去掉 `--dry-run` 再執行一次。若列出人的改動，先自行提交到別的分支或處理掉。
3. `git pull --ff-only`。下一次觸發會重新判讀；Red 起始與已通報的記錄不受影響。

**備份怎麼用**（`tools/board/runtime/alert-monitor/backups/`）：
- 還**沒有** pull：可以整份複製回 `docs/board.json`，回到還原前的樣子。
- 已經 pull：**不可整份蓋回**，那會把 `main` 上較新的卡片與狀態倒退。只能打開備份對照，把需要的那幾處手動改到新看板上。
- 備份不會自動刪除，確認不需要後由使用者自行清理。

若原因是「有未推送的 commit」，先看 `git log origin/main..main`。是看板伺服器的 commit 就代表上面第 0 項沒做到；怎麼處理由使用者決定，monitor 與 `board restore` 都不會改 commit。

更換執行檔：在兩次觸發之間直接覆蓋檔案（執行中會被 Windows 擋下，稍後再試），不必關開關，基準不受影響。

## 5. 健康指標（Gate 條件，也是上線後的觀測）

- **排程存活**：`last-success-tick` 新鮮度（S-ALERT-05）；超過預期 tick 間隔沒有成功 tick ＝不健康。
- **執行結果**（S-ALERT-06）：`schedule status` 或工作排程器的上次結果。1＝設定或基準要處理，2＝失敗，3＝降級，4＝上一次還沒結束，5＝工作目錄不適合，6＝看板過期、只做唯讀判讀；連續 3 次是 1～5 就視為不健康。6 不算停擺，但持續超過 1 個工作天就要更新工作目錄。
- **開發中途停住**（S-ALERT-08）：`schedule status` 的停住張數；「未對應」清單持續變多，表示分支命名沒有帶 Task ID，這些工作等於沒人看。
- **舊卡不變**：啟用後，`updatedAt` 早於基準的卡被 monitor 改動的張數必須是 0；不是 0 就立即關閉。
- **tick 成功率 / 降級率**：GitHub／Telegram `unavailable` 次數與比例（S-02-5、S-04-5）；持續降級＝不健康。
- **誤報率**：monitor 設燈後被人工翻回／證實非停滯的比例（observe 階段先量化）。
- **escalate 量**：Telegram 推送數／日；超過閾值視為洗頻＝不健康（直接影響 2c 是否續開）。
- **治理不變量（硬性，持續斷言）**：全程 **0** 筆 Blue/Done/status/approvedBy 寫入（01-5、03-6、05-3）；notes 只追加；無祕密外洩。違反即視為嚴重不健康，立即回滾。

## 6. 回滾方式

1. **先關旗標**（反序）：`telegram_escalate` → `fix_cards` → `write`(切回 `observe`) → `enabled`。不需改碼、即時生效。關 `enabled` 用 `alert-monitor disable`，下一次觸發起生效，執行中的那一次會跑完。要完全停止再執行 `schedule remove`，並刪除 `ALERT_MONITOR_*` 環境變數。看板上還有燈時，執行 `board restore` 去掉。monitor 自己的分支副本在 `refs/alert-monitor/`，不影響任何分支，不再使用時可由使用者刪除。
2. 需要時 `git revert` crate 變更（不 force push、不改 main 歷史）。
3. **副作用有限**：monitor 只 append notes／設 Yellow/Red，**從不**設 Blue/Done/改 status，所以回滾後殘留的只有幾盞燈與 notes，可人工或下一版重置；不會污染卡片的完成狀態。
4. Deployment 卡填 `rollbackPlan`（＋上線後補 `rollbackRef`）。

## 7. Deployment 卡（看板）

- **本輪建 1 張 Planned 卡**：`DEP-ALERT-STAGING-RC1`（`v0.1.0-rc.1`、RC、Staging、strategy FeatureFlag、includes S-ALERT-01..08、灰燈、Planned）。
- **Prod 卡（`DEP-ALERT-PROD-010`，`v0.1.0`/Minor/Prod）刻意先不建板卡**：看板驗證器要求 `environment=Prod` 的 Deployment 卡**必填 `approvedBy`（高階模型或使用者，且不可是開發代理）與 `rollbackPlan`**。Prod 核准此刻**尚不存在**，不應預先填一個 `approvedBy`。因此 Prod 卡列為 **Prod 關卡交付物**：Owner 在 Prod 關卡核准時，由高階模型／Owner 建卡並填入真實 `approvedBy` 與 `rollbackPlan`（內容見 §6）。這是對治理「approvedBy 不可造假、不可由開發代理填」的遵守，不是遺漏。

## 8. 範圍外／前置未決

- `write`／`fix_cards`／`telegram_escalate` 的開啟**前置**：Q2（門檻）、OQ-3（guard 核對，T04）、Q3（escalate 準則）定案；D-1-form 定 S-05 呈現面。這些是「發布能力解鎖」的條件，不阻擋本規劃本身。
- `v1.0.0` 與後續里程碑版本：另行規劃，不在本輪。
- 對外使用者層級的 Canary／放量：不適用（內部工具）。

## 9. 本步驟交付與下一步

- **交付**：本發布規劃（`docs/product-plan/alert-monitor/09-release-plan.md`）＋看板 1 張 Planned Deployment 卡 `DEP-ALERT-STAGING-RC1`。
- **預製期到此為止**：01 需求、02 UI/UX、03 架構、04 Stories、05 BDD、06 TDD、07 工單、08 看板卡（Epic＋5 Story＋14 Task）、09 發布規劃皆完成。
- **下一步需要 Owner**：核准步驟 9 後，開**一張預製期 PR** 把整輪產物送審（`docs/product-plan/alert-monitor/01..09`、`docs/bdd/S-ALERT-*.feature`、`docs/board.json` 的新卡）。PR 說明標清楚：這是**預製期產物審查**、Task 全在 Backlog 未派工、新 `.feature` 進 PR 需 `spec-change` 標籤（由 Owner 加）、請 Owner 審並合（不自己合、不 auto-merge、不碰 PR #274）。合併後預製期正式結束，Task 才可進實作期派工。
