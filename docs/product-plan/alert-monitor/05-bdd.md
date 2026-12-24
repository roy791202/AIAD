# ALERT / Pipeline Monitor — BDD（預製期步驟 5）

> 層級標註：**[L2 行為／介面]**。本文件是 BDD 情境的索引與規約；情境本體是 `docs/bdd/S-ALERT-0x.feature`。只寫**可觀察行為**，不寫 TDD 測試清單（步驟 6）、工單（7）、程式碼。
>
> 依據：[01](01-requirements.md)、[02](02-ui-ux.md)、[03](03-architecture.md)、[04-stories.md](04-stories.md)（Owner 皆核准）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-19 拍板已折入**（見 03 §0.5）：技術棧＝Rust；Q1＝ScheduledTick 脫鉤；**OQ-1＝只用 `updatedAt`+PR/CI（移除 SessionLivenessPort，三訊號→兩訊號）**。連帶：`S-ALERT-02.feature` 已改兩訊號；**新增 `S-ALERT-05.feature`**（monitor 自身可見性，D-1 升為正式 Story）。

## 1. 關鍵規約：情境綁在「輸出埠契約」上，而非 adapter 的具體訊號

這是情境在剩餘未決（Q2/Q3/D-1-form）下仍有效的原因：

- 所有情境都在**應用層 run-tick ╳ 用假 Port**的層級撰寫（對 03 的六角形）。情境的 Given/When/Then 只碰 Port 的**可觀察答案**，不碰 adapter 怎麼得到那個答案。
- 因此：
  - **OQ-1 已結案（只用 `updatedAt`+PR/CI）**：`S-ALERT-02` 的情境已改為兩訊號（`updatedAt` 經 BoardRead、PR/CI 經 GitHubStatus），不再有 session 活性；02-9 斷言「不需要心跳、不改實作期 skill、不查任何 session-liveness 來源」。
  - **Q2（門檻數值）** 隔離在 Scenario Outline 的 Examples 佔位（`<warn>`/`<severe>`、標 `(TBD)`），結構固定、數字待定。
  - **Q3（無可重試位置準則）** 隔離在 `S-ALERT-04` 的 04-3 候選 Examples，分類「結果」固定、條件集合待定。
  - **D-1-form（monitor 可見性呈現面）** 隔離在 `S-ALERT-05`：情境斷言「Owner 看得到 last-tick／降級」，不綁「log vs 看板欄位」的具體surface。
- 這讓步驟 6（TDD）可以先依這些情境列測試骨架；Q2/Q3/D-1-form 定了之後只填 Examples 與 adapter，不必重寫情境。

## 2. 情境清單（檔案 ↔ Story ↔ 類別）

| Story | .feature | 情境 | 類別涵蓋 |
|---|---|---|---|
| S-ALERT-01（M1 逾時設燈，獨立排程） | `docs/bdd/S-ALERT-01.feature` | 01-1 Yellow、01-2 Red、01-3 安靜、01-4 只盯 In Progress/In Review、01-5 治理(絕不 Blue/Done/status/approvedBy)、01-6 門檻邊界、01-7 notes 只追加、01-8 空板安靜、01-9 文字當資料 | 正常/邊界/負向/安全/治理 |
| S-ALERT-02（M2 **兩訊號**+降級） | `docs/bdd/S-ALERT-02.feature` | 02-1 無進展 Red、02-2 慢(CI 在跑)≠卡死、02-3 兩訊號組合 Outline、02-4 門檻可設 Outline、02-5 降級不誤判、02-6 冪等不重複、02-7 跨級單一新 note、02-8 祕密不外洩、02-9 只用 updatedAt+PR/CI 無心跳 | 正常/邊界/負向(依賴失效)/安全/冪等 |
| S-ALERT-03（M3a gate-red） | `docs/bdd/S-ALERT-03.feature` | 03-1 開 FIX 卡、03-2 不重複開、03-3 開著的 PR 失敗≠gate-red、03-4 CI 復原不自動結案、03-5 負責人比對邊界安全、03-6 FIX 卡 Red 非 Blue | 正常/邊界/負向/安全/治理 |
| S-ALERT-04（M3b escalate） | `docs/bdd/S-ALERT-04.feature` | 04-1 推一則、04-2 不重推、04-3 可重試不推/無可重試才推 Outline、04-4 訊息無祕密、04-5 Telegram 掛了不崩不失狀態、04-6 復原後再進可再 escalate | 正常/邊界/負向(依賴失效)/安全/去抖動 |
| S-ALERT-05（monitor 自身可見性，2026-12-19 新增） | `docs/bdd/S-ALERT-05.feature` | 05-1 記 last-tick、05-2 降級不當成成功、05-3 治理(不 Blue/Done、不為自身 escalate)、05-4 祕密不外洩 | 正常/負向/安全/治理 |
| S-ALERT-06（執行檔與排程，2026-12-24 新增） | `docs/bdd/S-ALERT-06.feature` | 06-1 啟用時記下基準、06-2 只判基準後更新的卡 Outline、06-3 沒有可用基準就停、06-4 跑一次就結束＋exit code Outline、06-5 關閉時什麼都不做 Outline、06-6 設定不可用就停 Outline、06-7 第二個退出、06-8 被強制中止後不卡住、06-9 token 不外洩、06-10 安裝只有一個工作、06-11 dry-run 不改動 Outline、06-12 移除只動自己的工作、06-13 觀察只記錄不寫、06-14 同一停滯只記一筆、06-15 寫入要明確選擇 Outline、06-16 訊息送達一次、06-17 送出失敗不卡住 Outline、06-18 Telegram 祕密不外洩 | 正常/邊界/負向/安全 |
| S-ALERT-07（在主要工作目錄安全執行） | `docs/bdd/S-ALERT-07.feature` | 07-1 看板過期就不判 Outline、07-2 不是乾淨的 main 就不判 Outline、07-3 不動使用者的 git、07-4 燈丟掉後 Red 起始仍在 Outline、07-5 新的停滯是新事件、07-6 記憶檔不可用就停 Outline、07-7 還原只去掉 monitor 的標記、07-8 有人的改動就停 Outline、07-9 還原的 dry run、07-10 看板過期仍監看、07-11 結果說明判了什麼 Outline、07-12 唯讀看到的 Red 起始會保留 | 正常/邊界/負向/安全 |
| S-ALERT-08（開發中途停住） | `docs/bdd/S-ALERT-08.feature` | 08-1 在哪裡 commit 都看得到 Outline、08-2 確定才對應工單 Outline、08-3 讀分支不改任何東西、08-4 已結束的不報 Outline、08-5 讀不到 GitHub 不下結論、08-6 取最近的活動 Outline、08-7 門檻依階段 Outline、08-8 不在看板亮燈、08-9 看板過期也照看、08-10 一次停滯推一則、08-11 不該推就不推 Outline、08-12 推送失敗會再試 | 正常/邊界/負向/安全 |

每個 Story **至少一條**情境，每條情境在步驟 6 會對到一個以上測試（測試名帶情境 ID）。

## 3. 追溯表骨架（步驟 6 補 TDD 測試與 Task 欄）

| Story | 情境 | 測試（步驟 6 填） | Task（步驟 7 填） |
|---|---|---|---|
| S-ALERT-01 | 01-1 … 01-9 | （待 6） | （待 7） |
| S-ALERT-02 | 02-1 … 02-9 | （待 6） | （待 7） |
| S-ALERT-03 | 03-1 … 03-6 | （待 6） | （待 7） |
| S-ALERT-04 | 04-1 … 04-6 | （待 6） | （待 7） |
| S-ALERT-05 | 05-1 … 05-4 | （待 6） | （待 7） |
| S-ALERT-06 | 06-1 … 06-18 | 06 §6.1 | T15：06-1～3；T16：06-4～6；T17：06-7～9；T18：06-10～12；T19：06-13～15；T20：06-16～18 |
| S-ALERT-07 | 07-1 … 07-12 | 06 §6.2 | T21：07-1～3；T22：07-4～6；T23：07-7～9；T24：07-10～12 |
| S-ALERT-08 | 08-1 … 08-12 | 06 §6.3 | T25：08-1～3；T26：08-4～6；T27：08-7～9；T28：08-10～12 |

## 4. 治理與安全情境（橫跨所有 Story，特別點名）

- **絕不 Blue/Done**：01-5、03-6、05-3 直接斷言 BoardWritePort 在契約上不提供設 Blue/Done/status/approvedBy/.feature/測試/CI 的方法（對 03 §0.3 的結構保證）。
- **notes 只追加**：01-7。
- **祕密不外洩**：02-8、04-4、05-4（token、祕密不得進 notes/lightReason/history/Telegram）；06-9、06-10、06-11、06-18（輸出、記錄檔、排程定義、命令列）；06-6（設定檔有 token 欄位就拒絕）。
- **預設安全**：06-5（沒開就不碰看板、不連外）、06-3（沒有基準不可當成全部處理）、06-6（不認得的設定不可忽略）、06-15（沒選寫入就只觀察）、07-1（無法確認是否過期時不可判讀）、07-6（記憶檔不可用不可當成沒通報過）、08-5（讀不到 GitHub 不可當成沒有 PR）。
- **文字當資料**：01-9（讀到的卡片文字不得被當成對 monitor 的指令）。
- **降級不誤判、不崩**：02-5（GitHub）、04-5（Telegram）；05-2（降級不當成成功 tick）。

## 5. 未決（本步驟不定，已在 .feature 內以 Examples/註解隔離）

- **Q2**（門檻值）：填 01-6、02-4 的 Examples。
- **Q3**（無可重試位置準則）：定 04-3 的條件集合。
- **D-1-form**（monitor 可見性呈現面 a/b/c）：定 S-ALERT-05 的 surface（log vs 看板欄位）。
- **OQ-3**（guard 放行）：情境用 `by:"monitor"`＋「guard 允許此角色設 Yellow/Red＋append notes」為前提（S-01 Background）；已圈進 S-ALERT-01 範圍，優先路 1，若需路 2＝保護檔變更（guard-change＋CODEOWNERS，見 03 §7）。
- **OQ-Epic**：Epic 歸屬（步驟 8 建卡前定）。
- **OQ-R2**（監看哪一份看板）：Owner 2026-12-24 拍板用主要工作目錄，情境見 S-ALERT-07。其他 OQ-R 的處理見 07 §8。
- **已結案（2026-12-19）**：技術棧＝Rust、Q1＝ScheduledTick 脫鉤、OQ-1＝只用 updatedAt+PR/CI。

## 6. 已知流程風險（提醒，供後續步驟）

- 這些 `.feature` 屬 BDD 規格；日後進 PR 若**新增/修改** `.feature` 需 `spec-change` 標籤，且**先加標籤再推**（LESSONS 2026-11-25）。本輪只新增/修訂、未開 PR（commit 時 guard 的 ⚠ 是預期提醒，未擋）。

## 7. 本步驟交付與下一步

- **交付**：5 份 `.feature`（`docs/bdd/S-ALERT-01..05.feature`）＋本索引（`docs/product-plan/alert-monitor/05-bdd.md`）。
- **未做（留給後續步驟）**：TDD 封包（6）、工單（7）、看板卡（8）、發布規劃（9）。
- **下一步需要 Owner**：核准本 BDD 後才進步驟 6（TDD 封包）。步驟 6 會把每條情境展成測試清單、填追溯表、定 fixtures 與有效 RED；**Q2/Q3/D-1-form 若此時給了，可一併填進 Examples**，否則步驟 6 先保留佔位、同樣可列出 RED。
