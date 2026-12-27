# AIAD P3.0 Delegated Authority — 工單（預製期步驟 7）

> **層級：[work 切分]**。把 Story 拆成一輪可做完、可獨立合併的 Task（估工時、列涵蓋情境、測試路徑、允許改檔、相依、DoD）。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；OQ-4 數值與其他待決事項見 [09](09-open-decisions.md)。
> Task ID：`PD-P3-DA-*`；所屬 Epic `EPIC-P3-DELAUTH`。
> **派工前置**：P2 的 13 張 PD-DA 工單與稽核補強三張（NOTSENT-AUDIT、RECORD-AUDITID、RECORD-TIME）都已實作並合併（2026-12-25）。
> **待決事項**：T13 之前的題目都已由 Owner 決定（2026-12-27，[09 §0](09-open-decisions.md)）；還沒填的只有正式 repo 用的誤擋上限（D-P3-11）。**已合併（2026-12-27）：T01～T10（含 T04b、T05b、T06b）、T12c、T15、T17～T20、T24、T26、T27、T32、T33。T13 之前還要做：T11、T12、T21、T22、T23、T25、T28、T34、T35、T36，以及 T15 的補做**，見下面「T13 之前的補充要求」。
> **開旗標的必要條件**：撤銷證明（T21）與卡住操作的檢查、通知、人工結案（T22、T23）沒有完成，不可開啟真實合併。任何 repo 的 `mode` 離開 `off`（含觀察）之前，T11、T28、T32 與 T33 必須完成；`mode` 設為 `on` 之前，T34、T35 也必須完成，並有開啟紀錄。
> **合併方式**：P3 工單的 PR 在獨立驗證通過、必要檢查全綠、head 未變之後合併（Owner 2026-12-26 核准）。需要加標籤、改規格、改 guard、涉及帳號或 token、真實合併或尚未決定的事項，仍由 Owner 逐張核准。引擎本身一律不可合併這些 PR。

## 切片規則（本輪遵守）

- 一張工單一個可觀察行為，TDD 一輪（一個代理）內轉 GREEN；盡量只動一層。
- BDD 情境 1–3、改檔約 ≤5、至多跨 2 層；超過就再切（本版已把先前超限的 T12/T13 拆開）。
- **超過 3 情境的例外**（2026-12-25 合併三組卡；測試與情境都不減少）：
  - **T12（6，併入 T12b）**：全部是同一套源碼掃描與型別斷言，沒有產品程式，分開只會重複建立掃描工具。
  - **T13（4，併入 T13b）**：07-5、07-6 是安全守門，必須在第一次真實合併之前通過，不可留到後面的卡。
  - **T15（4，併入 T15b）**：旗標與白名單是政策檔同一筆 repo 設定，由同一個 `PolicyPort` 判定。
  - **T32（8，2026-12-26 新增）**：全部是同一個比對函式的輸入表，只改一個檔案；拆開會有一段時間只擋一部分。
  - **T33（8，2026-12-26 新增）**：全部是同一段核對的輸入表，只改證據讀取；拆開會有一段時間只核對一部分。
  - T12c（指令白名單）與 T24（啟動程序）維持獨立：前者限制後者，要分開審查。
- 可獨立合併，不留半成品；不開「第 1/N 部分」。**骨架工單（T01）當輪即交付 GREEN，不留 RED 骨架**。
- **結構切片**：純源碼掃描/型別斷言集中在一個測試檔者仍以 ≤3 情境為度（本版 T12 系列各 ≤3）。

## 共用完成定義（DoD）＋ P3 治理硬約束（每張工單都適用）

- RED→GREEN：對應情境測試先紅後綠；`cargo build`／`layering`／`structural`／clippy -D warnings／fmt 綠。
- **不改 `ports`／`core` 介面**；`app` 對外契約不變（但可補 reconcile/post-merge/冪等內部邏輯並改注入真實 adapter）。T19、T22、T23 只新增入口，不改既有函式的簽名與結果。
- **不新增任何繞過面**：force/bypass/self_grant/self_modify/auto-merge-guard-change、`gh --admin`、`gh api` 寫入一律不可表達（型別＋源碼掃描驗）。
- **祕密不落地**：token/approval_ref 不進 repo、board、audit free-text、log、測試；U 測用**假來源**；token 最小權限、測試/正式分開。
- **標的白名單**：真實合併標的受白名單限制，預設只含 test/staging repo。
- **不碰強制機制**：不改 guard/validate-board/hooks/`.github/workflows`/ruleset；整合測試走 `#[ignore]`，**不改 CI workflow 檔**；同一行要註明 `ci:allow-test-disable` 與理由（需要測試 repo 與 token），否則 guard 不通過。若本輪確需改 CI 跑整合，該工單標為 **Owner guard-change**（獨立、需 guard-change 標籤＋Owner 審查；repo 現無 CODEOWNERS 檔）。
- **autonomous 維持 off**；`pr_merge_policy.enabled` 預設 off。
- **防護先於真實合併**：在 **T12c（gh 指令白名單）、T15（旗標與標的白名單關卡）** 合併前，**任何 Task 不得對真實 repo 發出寫入**；所有真實寫入集中在整合工單 T13/T14/T14b，特徵工單 U 測一律用假 CommandRunner／錄製回應。
- **分層放寬**：adapter 的 net/process＝**OQ-7 已決＝b（只經注入 CommandRunner/HttpClient seam）**；分層測試只允許 seam 類型使用 process/net，保持可離線測與繞過面不可表達。引擎內完全不放行，真的實作放組裝 crate（D-P3-6，Owner 已決（2026-12-25））。
- 更新看板卡（status/light/tdd/ci/updatedAt/history），不自設 Done/藍燈（Owner/高階）。

## 工單清單（41 張；估計 158 h）

| # | ID | 標題 | Story | 層 | 涵蓋情境 | 相依 | h |
|---|---|---|---|---|---|---|---|
| T01 | **PD-P3-DA-SHELL-01** | P3 adapter 骨架＋seam（CommandRunner/HttpClient/SecretSource）＋layering/structural 基線（**本張交付即 GREEN**：seam 介面、三個 fake、分層/結構測試綠；各 adapter 的空殼由自己的工單建立） | S-P3-06 | adapters+tests | 06-2 | — | 3 |
| T02 | **PD-P3-DA-SECRETS-01** | 憑證安全載入／缺→Unavailable | S-P3-02 | adapters | 02-1,02-2 | T01 | 3 |
| T03 | **PD-P3-DA-STATUS-01** | 真實狀態映射（pass/保護拒絕/pending→證據） | S-P3-01 | adapters | 01-1,01-2,01-6 | T01,T02 | 5 |
| T04 | **PD-P3-DA-STATUS-02** | 狀態降級(Unavailable)／只讀(結構)／PR 文字為資料 | S-P3-01 | adapters | 01-3,01-4,01-5 | T03 | 3 |
| T04b | **PD-P3-DA-STATUS-03** | 證據綁 head＋變更檔案清單讀不完整→fail-safe 非 ALLOWED＋**改名/搬移時回報新舊兩路徑給 diff_scope（含專屬測試，01-9）** | S-P3-01 | adapters(+app) | 01-7,01-8,01-9,01-10 | T03 | 4 |
| T05 | **PD-P3-DA-MERGE-01** | 合併執行器＋expected head＋拒盲合（**U 測用假 CommandRunner，不含任何真實合併；真合併在 T13**） | S-P3-03 | adapters(+app接線) | 03-1,03-2,03-3,06-7 | T02,T03 | 6 |
| T05b | **PD-P3-DA-MERGE-03** | 送出當下：head 已前進→match-head 失敗→BLOCKED、不合併；送出前重讀 base；確定沒生效才算拒絕 | S-P3-03 | adapters(+app) | 03-8,03-10,03-11 | T05 | 4 |
| T06 | **PD-P3-DA-MERGE-02** | AT-G1 不呼叫＋真實平台拒絕→BLOCKED＋稽核無祕密 | S-P3-03 | adapters(+app) | 03-4,03-6,03-7 | T05 | 4 |
| T06b | **PD-P3-DA-PROTECTED-PATHS-01** | 受保護路徑清單（外部傳入 diff_scope；不改 core 介面）＋測試：政策/登錄/引擎原始碼 repo 根路徑、改名搬移舊路徑、**清單檔與白名單設定本身列入受保護且一律從可信 base 讀（不用 PR 自帶版本）**、清單讀不到→DENIED | S-P3-03 | 設定/清單資料+tests | 03-9 | T04b、T06、T17 | 2 |
| T07 | **PD-P3-DA-RECON-01** | 冪等（同 key no-op）＋不同 head 新 operation＋**跨程序重啟 in-flight**（**OQ-8 已決：test 期檔案式、過 port**） | S-P3-04 | app | 04-1,04-2,04-8,04-9 | T05 | 4 |
| T08 | **PD-P3-DA-RECON-02** | 送出後不明/撤銷→RECONCILE＋逾時降級（不重試） | S-P3-04 | app(+adapters) | 04-3,04-5,04-6 | T06,T07 | 4 |
| T09 | **PD-P3-DA-RECON-03** | post-merge 失敗→BLOCK_DOWNSTREAM＋**合併寫入不重試**（回應遺失→RECONCILE） | S-P3-04 | app | 04-4,04-7 | T08 | 3 |
| T10 | **PD-P3-DA-REGISTRY-01** | 真實 registry 登錄/撤銷/default-deny/拒未驗證登錄 | S-P3-05 | adapters | 05-4,05-5,05-6,05-10 | T01,T02 | 5 |
| T11 | **PD-P3-DA-IDENTITY-01** | 真實 identity＋certification（驗證通過/偽造拒/憑證失敗；**OQ-5：簽發者＝Owner，test 期重用平台身分**） | S-P3-05 | adapters | 05-1,05-2,05-3,05-9 | T10 | 6 |
| T12 | **PD-P3-DA-STRUCTURAL-01** | 結構治理與掃描：adapters 無繞過識別字、merge 埠窄型別且無 force/bypass 參數、憑證型別不外漏、audit/log/error 無祕密（**併入原 T12b**） | S-P3-06 | tests(結構) | 06-1,06-3,06-4,02-3,02-4,03-5 | T02,T05,T10,T11 | 4 |
| T12c | **PD-P3-DA-GHGUARD-01** | gh 指令白名單（禁 `--admin`/`gh api` 寫入/force，源碼掃描）＋token 權限過大即拒/測試正式分開 | S-P3-06 | adapters+tests | 06-5,02-5 | T02,T05 | 3 |
| T13 | **PD-P3-DA-INTEGRATION-01** | test repo 整合：**先過標的守門與預設 `#[ignore]`**，再做真合併成功／拒絕無合併（**併入原 T13b**） | S-P3-07 | tests(整合) | 07-5,07-6,07-1,07-2 | T04、T05b、T06、T06b、T09、T11、T12、T12c、T15、T18、T20、T21、T22、T23、T24、T25、T26、T27、T28、T32、T33、T34、T35、T36 | 4 |
| T14 | **PD-P3-DA-INTEGRATION-02** | test repo 整合：強制不可用→非 ALLOWED／強制不明→RECONCILE | S-P3-07 | tests(整合) | 07-3,07-4 | T08,T13 | 3 |
| T14b | **PD-P3-DA-INTEGRATION-04** | test repo 整合（**真實驗證**）：真實平台拒絕→BLOCKED／merge 當下 head 前進→match-head 失敗／**真合併後 post-merge 失敗→BLOCK_DOWNSTREAM** | S-P3-07 | tests(整合) | 07-7,07-8,07-9 | T05b,T06,T09,T13 | 3 |
| T15 | **PD-P3-DA-ENABLE-01** | 旗標與標的白名單關卡：flag off 不執行、開啟需綠+Owner、關旗即停；標的不在清單即拒（由 `PolicyPort` 併入 `dispatch_enabled`），**白名單一律從可信 base 讀取（非 PR 自帶、PR 改不可放寬）**（**併入原 T15b**） | S-P3-08 | 設定/app接線+doc | 08-1,08-2,08-3,08-6 | T05、T06、T17 | 5 |
| T16 | **PD-P3-DA-RELEASE-01** | 發版治理：Prod 卡真實 approvedBy/rollbackPlan＋未授權副作用→回滾＋v0.2.0 升版/CHANGELOG（發版 PR 才建 Deployment 卡）。**OQ-6 已決：本輪不派**，發版留 P2 實作與 Prod 關卡後的獨立 PR | S-P3-08 | 發版/doc | 08-4,08-5 | T15、全部 | 3 |
| T17 | **PD-P3-DA-POLICY-01** | 政策檔讀取與驗證（單一 JSON、每個 repo 各自的 mode、可信 commit、本機停止檔） | S-P3-08 | 組裝 crate | 08-9,08-10,08-12 | T01、T02 | 5 |
| T18 | **PD-P3-DA-POLICY-02** | 執行中的數值與請求紀錄：判定 ALLOWED 後先存原請求，並由紀錄算當日預算；政策 digest、流程指紋、系統時鐘 | S-P3-08 | 組裝 crate | 08-11,06-9 | T17 | 5 |
| T19 | **PD-P3-DA-OBSERVE-01** | 觀察入口：只判定與記錄，不保留、不送出 | S-P3-08 | app | 08-7,08-8 | T01 | 3 |
| T20 | **PD-P3-DA-STATUS-04** | 證據來源核對：未指定來源為 Unknown；身分、workflow、事件與 head 都要相符 | S-P3-01 | adapters | 01-11,01-12 | T03 | 4 |
| T21 | **PD-P3-DA-REVOKE-01** | 撤銷要有 Owner 證明並留稽核 | S-P3-05 | adapters | 05-7,05-8 | T10、T11 | 4 |
| T22 | **PD-P3-DA-STUCK-01** | 卡住操作的定期檢查與通知（含平台一直不回報） | S-P3-04 | app＋組裝 crate | 04-10,04-11 | T08、T25、T35 | 4 |
| T23 | **PD-P3-DA-STUCK-02** | 人工結案另存紀錄，不改冪等紀錄 | S-P3-04 | app＋組裝 crate | 04-12 | T21、T22、T35 | 3 |
| T24 | **PD-P3-DA-RUNNER-01** | 真正啟動 `gh` 的 CommandRunner，放在組裝 crate 再注入引擎 | S-P3-06 | 組裝 crate | 06-6 | T02、T12c、T17 | 4 |
| T25 | **PD-P3-DA-ASSEMBLY-01** | 正式組裝：禁用 fake 與記憶體版、同時只跑一個 | S-P3-06 | 組裝 crate | 06-8,06-10,06-11 | T05b、T06、T07、T11、T15、T18、T20、T24、T26、T33 | 5 |
| T26 | **PD-P3-DA-AUDIT-01** | 稽核檔：跨程序只有一個寫入者 | S-P3-04 | adapters | 04-13 | — | 3 |
| T27 | **PD-P3-DA-AUDIT-02** | 稽核不記錄疑似憑證的請求文字 | S-P3-02 | app | 02-6 | — | 2 |
| T28 | **PD-P3-DA-GUARDLIST-01** | Owner guard-change：`settings/` 與組裝 crate 納入 guard 的 `guard-change` 清單 | S-P3-06 | guard（Owner） | — | T17 | 1 |
| T29 | **PD-P3-DA-CI-EVIDENCE-01** | Owner guard-change：正式 repo 的安全掃描檢查與合併後檢查 | S-P3-01 | workflow（Owner） | — | — | 3 |
| T30 | **PD-P3-DA-OBSERVE-02** | 觀察的接線：沒有執行端的組裝與統計 | S-P3-08 | 組裝 crate | 08-13 | T11、T19、T25 | 3 |
| T31 | **PD-P3-DA-AUDIT-03** | 稽核檔：追加時不讀整檔 | S-P3-04 | adapters | 04-14 | T26 | 3 |
| T32 | **PD-P3-DA-FILEMODE-01** | PR 含連結、子模組或執行權限的改動 → 不自動合併；比對 merge base 與 head 兩棵樹，並與檔案清單互相核對 | S-P3-01 | adapters | 01-13,01-14,01-15,01-16,01-17,01-18,01-19,01-20 | T04b | 6 |
| T33 | **PD-P3-DA-STATUS-05** | `ci`、`security` 的確認記錄：驗證 App 在該 head 上指明 PR、目標分支與執行，相符才算通過 | S-P3-01 | adapters | 01-21,01-22,01-23,01-24,01-25,01-26,01-27,01-28 | T20 | 5 |
| T34 | **PD-P3-DA-ASSEMBLY-02** | 紀錄互相核對的函式：請求、冪等、稽核、登錄、撤銷五份逐筆比對；只讀不寫，不接組裝 | S-P3-04 | 組裝 crate | 04-15 | T07、T10、T18、T21、T26 | 5 |
| T35 | **PD-P3-DA-ASSEMBLY-03** | 把核對接進組裝（啟動時、每次送出前、定期檢查前）；首次建立紀錄檔；合併後檢查失敗時整個 repo 停下 | S-P3-04 | 組裝 crate | 04-15,04-16,04-17 | T25、T34 | 4 |
| T36 | **PD-P3-DA-CONFIRM-TOOL-01** | 驗證者寫確認記錄的工具：逐項查過 09 §2 的操作規則才寫 `success` | S-P3-01 | 驗證工具 | 01-29 | T33 | 5 |

> 另有一張**非程式的決策卡** `PD-P3-DA-OQ-DECIDE-01`（掛 Epic，role=high-tier）：**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，OQ-4 數值與新的待決事項另見 09；不含情境、不估程式工時。

## 新增工單的允許改檔與完成定義（2026-12-25）

除共用 DoD 外，每張另外要滿足下表。路徑以 `apps/sgenaxis-desktop/crates/authority/src/` 或同 crate 的 `tests/`、`settings/` 起算；`authority-runner/` 是新的組裝 crate（`apps/sgenaxis-desktop/crates/authority-runner/`；D-P3-14，Owner 已決（2026-12-25））。標「可延到 Prod」的，Owner 已同意（2026-12-27）。合併方式見本文件開頭。「開工前要決定」欄的日期是 Owner 決定的日期。

| # | 允許改檔 | 完成定義 | 開工前要決定 |
|---|---|---|---|
| T17 | 新建 `authority-runner/`（`Cargo.toml` 相依 `eluslot-authority`、`serde_json`、`sha2`）、workspace `Cargo.toml` 與 `Cargo.lock`、`settings/merge_policy.json`（沒有任何 repo）、對應測試 | 引擎 crate 的相依與 `tests/surface.rs` 不變；每一種格式錯誤各有測試並得到 DENIED；標的 repo、PR、工作目錄的版本都不採用；停止檔不能開啟任何東西 | 已決（D-P3-7、14，以及本機停止檔） |
| T18 | `authority-runner/`（請求紀錄、政策、時鐘）與對應測試 | 四項數值各有「缺少」與「正常」測試；判定得到 ALLOWED 才保存原請求，保存成功才送出；當日數量＝同一 repo 當天（UTC）保存的**其他**請求數，不含正在判定的這一筆（`execute` 重新判定時也一樣），最後沒送出的也算；讀不到或數不出來等於沒有預算；測試「上限 1：當天第一筆可過、第二筆不可過」 | 已決（D-P3-12，2026-12-26） |
| T19 | `app/observe.rs`、`app/mod.rs`、`tests/observe_app.rs`、`tests/surface.rs` | `evaluate`、`execute` 的簽名與結果不變；稽核沒有 ALLOWED，且留有原本的理由；接線由 T30 負責 | 已決（D-P3-1，2026-12-26） |
| T20 | `adapters/github/status.rs`（來源清單由建構時傳入）、錄製回應、對應測試 | 09 §2 每項證據都有「相符」與「逐項不符」測試；PR 內可寫的內容不影響結果；`post_merge` 有來源後，已合併的 PR 可由 `reconcile` 結案 | 已決（D-P3-2～5，2026-12-26） |
| T21 | `adapters/registry/`、`adapters/github/cmd.rs`（只加撤銷檔的唯讀位址）、對應測試；改 `ports/` 須另經 Owner 核准 | 沒有證明的撤銷不生效並留紀錄；直接呼叫 `revoke` 被拒；已送出的走 RECONCILE | 測試期已決（D-P3-8，2026-12-26）；核准與撤銷的形式見 D-P3-24（2026-12-27） |
| T22 | `app/in_flight.rs`、`app/mod.rs`、`tests/surface.rs`、`authority-runner/`、對應測試 | 合併執行端從未被呼叫；時間不可靠立刻通知；通知不含請求原文 | 已決（D-P3-10，2026-12-26：60 分鐘；測試期寫檔並以非 0 結束碼結束） |
| T23 | `app/in_flight.rs`、`authority-runner/`、對應測試；需要讀證明檔時 `adapters/github/cmd.rs`（只加一個固定路徑）；若需新 port 須另經 Owner 核准 | 結案後不再通知、不重送、不釋放下游；沒有證明不接受 | 已決（D-P3-8 測試期、D-P3-10，2026-12-26） |
| T24 | `authority-runner/`（一個啟動程序的檔案）與結構測試；引擎的 `tests/layering.rs`、`tests/executor_structural.rs` 不放寬 | 只收 T12c 白名單產生的指令；有逾時；token 只放進子程序的環境變數，錯誤訊息不含它；本張不連真實 repo | 已決（D-P3-6、14） |
| T25 | `authority-runner/` 與對應測試 | 逐一缺少或換成 fake 都不啟動；第二個同時執行的程序不啟動；引擎 crate 仍沒有執行檔；政策檔沒有開啟任何 repo | 已決（D-P3-14） |
| T26 | `adapters/audit_file.rs`、對應測試 | 損壞、截斷、重複編號仍然拒絕；拿不到鎖不可寫入；檔案格式不變 | — |
| T27 | `app/evaluate.rs`、對應測試；判定若需動 core 須另經 Owner 核准 | 判定 DENIED；所有欄位（含 operation key）都沒有原文；文件註明樣式比對有限制 | — |
| T28 | `.github/ai-dev-guard/guard.ps1` 與其測試；需 `guard-change`，由 Owner 核准並合併 | 改這兩處的 PR 沒有 `guard-change` 標籤就不通過；**任何 repo 的 `mode` 離開 `off` 之前必須完成** | 已決（D-P3-7、14） |
| T29 | `.github/workflows/`；需 `guard-change`，由 Owner 核准並合併 | 兩種檢查都能對應到指定的 workflow、事件與 commit。**可延到 Prod**：測試 repo 用自己的 workflow | 已決（D-P3-3、D-P3-4，2026-12-26） |
| T30 | `authority-runner/` 與對應測試 | 誤放與誤擋分開統計；執行前 T28、T32、T33 必須完成 | D-P3-1、14 已決；誤擋上限由 Owner 在進入正式 repo 前填（D-P3-11） |
| T31 | `adapters/audit_file.rs`、對應測試 | 讀取量不隨檔案成長；損壞或外部改動仍然拒絕。另寫一份紀錄檔損壞、互相矛盾或因此停下時的 Owner 人工處理步驟（09 §9.1）。**可延到 Prod**，正式 repo 之前完成 | — |
| T32 | `adapters/github/status.rs`、對應測試（錄製形式的樹回應）；不改 `ports/`、`core/` | 09 §7 表格每一列都有測試，連結與子模組各自涵蓋新增、修改、刪除與型別互換；兩棵樹各自測讀不完整；檔案清單與樹不一致得到 DENIED；一般 PR 不受影響；只送唯讀 GET、固定 SHA；**任何 repo 的 `mode` 離開 `off` 之前必須完成** | 已決（D-P3-16＝A、D-P3-17＝A，2026-12-27） |
| T33 | `adapters/github/` 的證據讀取（目前是 `status.rs`）、對應測試（`github_evidence.rs`、`github_status.rs` 與共用樣本）；不改 `ports/`、`core/` | 09 §2 結果表每一列都有測試；PR、目標分支、執行編號、第幾次逐項不符都得到 `Unknown`；重跑與新的執行會讓舊確認失效；確認不能改善檢查結果；`post_merge` 的結果不變；既有情境的斷言不變；只送唯讀 GET；外部文字不進錯誤與稽核；**任何 repo 的 `mode` 離開 `off` 之前必須完成** | 已決（D-P3-18、19，2026-12-26） |

## 既有工單的調整（2026-12-25）

| # | 調整 |
|---|---|
| T02 | 環境變數名稱建議：測試 `ELUSLOT_AUTHORITY_TEST_GITHUB_TOKEN`、正式 `ELUSLOT_AUTHORITY_PROD_GITHUB_TOKEN`。兩者不可互相替代，也不退回讀 `GH_TOKEN` 或 `gh` 既有的登入。 |
| T03 | 沒有指定來源的證據一律回 `Unknown`；來源核對由 T20 做（09 §2）。 |
| T04b | 加上引號與跳脫字元路徑的還原（09 §7）。4 個情境都在同一個讀取函式。 |
| T05 | 加上指名的執行端與結構測試；**修訂 S-DA-04-2 的「唯一執行端」一句由本張做**（D-P3-6，Owner 已決（2026-12-25）；文字見 09 §3），同時改 `docs/bdd/S-DA-04.feature`、看板摘要與 `tests/executor_structural.rs`，需要 `spec-change`。沒有在文件 PR 先改，是因為現有測試要求執行端清單恰好只有 `FakeMergeExecutor`，先改會讓情境與測試不符。引擎的 net／process 禁令不放寬。沒有任何真實合併。 |
| T05b | 送出當下的核對與錯誤分類：送出前重讀 base 與 head；只有確定沒生效才回 `Rejected`。 |
| T06b | 清單由 T17 的政策檔提供，檔案讀取在組裝 crate。`docs/board.json` 不列入（D-P3-9，Owner 已決（2026-12-26））。guard 對看板其他卡的核對需補強；需 `guard-change`，由 Owner 另行核准。**期限**：任何 repo 的 `mode` 設為 `on` 之前，列入 T13 前置與 08 §8；工單待 Owner 決定（09 §9.7）。 |
| T07 | 加上兩個程序同時保留。04-1、04-2 是回歸，所以 4 個情境仍可一輪完成。稽核前置三張已合併。 |
| T09 | `post_merge` 的來源已決（D-P3-4）：目標分支上的合併後檢查，由 T20 讀取。 |
| T10 | repo 名稱只收正式寫法。登記入口由組裝程式呼叫，引擎 `src/` 內仍不可呼叫 `register_verified`。撤銷的證明在 T21。 |
| T11 | 核准必須綁定 grant 全部欄位（逐欄比對，不需要雜湊）。測試期用 Owner 的 GitHub 帳號動作證明（D-P3-8，Owner 已決（2026-12-26））；進正式 repo 前重新評估。核准用 PR 審查（D-P3-24，Owner 已決（2026-12-27））。 |
| T12c | 白名單列入 T32 用的唯讀 GET（`git/trees`，固定 SHA）。 |
| T13 | 併入原 T13b：07-5、07-6 先通過，才可執行 07-1、07-2。補上 T04、T05b、T12 與新工單為前置。另需 Owner 備妥測試 repo、token、各個身分。整合測試由獨立驗證者在本機手動執行（D-P3-13，Owner 已決（2026-12-26））。T29、T30 延到第一次測試合併之後（Owner 已決（2026-12-27）），T31 只影響速度，也排在之後；T19 已合併。 |
| T15 | 旗標即政策檔中該 repo 的 `mode`；白名單即政策檔列出的 repo，由 `PolicyPort` 併入 `dispatch_enabled`，一開始是空的，測試 repo 建好後由 Owner 填入。併入原 T15b。 |
| T17 | 政策檔的 `evidence_sources` 加上 `ci_confirmation`、`security_confirmation`（09 §4）。 |
| T25 | 把兩個確認來源傳給狀態讀取 adapter；有 `ci` 或 `security` 而沒有對應的確認來源時不啟動。 |
| T24 | 要容得下兩棵樹的回應（AIAD 約 2.5 MB 一棵）；超過上限要回錯誤，不可只回一部分。 |
| T16 | S-P3-08-4 補上：引擎與 Prod 關卡不可只憑看板認定核准。仍是本輪不派。 |

## T13 之前的補充要求

這一節補上各工單完成後才看得清楚的銜接要求，規格見 [09 §9](09-open-decisions.md)。Owner 2026-12-27 決定的是標有 D-P3 編號的題目、下面的拆卡，以及 T19／T29／T30 的延後；**其餘是規格細節，隨 PR #440 請 Owner 核准**（清單見 09 §9.7）。

### 完成定義補充

| # | 必須做到 | 怎麼驗收 |
|---|---|---|
| T11 | 核准綁定 grant 的**全部欄位**，逐欄比對。核准的形式是 PR 審查（D-P3-24，09 §9.2）：內容固定放 `settings/merge_grant.json`，核准用的 PR 只改這一個檔；`approval_ref` 指出 PR、審查編號、commit，三者都核對。「有效憑證」＝引擎使用的憑證屬於 grant 的 `subject` 所對應的帳號編號，而且通過 T12c 的權限檢查；帳號編號由組裝程式從政策檔的 `identities` 傳入（09 §9.4）。白名單只加兩種固定形狀的唯讀位址：固定 commit 的授權檔、憑證所屬的帳號。**本張完成前，任何 repo 的 `mode` 維持 `off`** | 每個欄位各改一次（含版本、有效期間、`mode`、目標），登記與判定都得到「未核准」；原內容可過（S-P3-05-9）。PR 改了別的檔、審查的 commit 不是 PR 目前的 head 或不是讀取的 commit、不是 Owner 最新的有效審查，各有測試，都得到「未核准」。憑證的帳號或權限明確不符 → BLOCKED；讀不到 → DENIED（S-P3-05-3）。兩種位址各有接受與不接受的測試（別的檔、別的帳號、沒有固定 commit） |
| T21 | 撤銷紀錄另存一份，只能追加；含 `grant_id`、版本、原因、時間與 Owner 的證明。提供唯讀查詢，供 T34 核對。**撤銷紀錄讀不到、損壞或格式不明 → 不放行**。白名單只加撤銷檔一種唯讀位址：固定路徑、指定 commit（09 §9.2） | 撤銷之後立刻停止新派工，重新啟動後仍然有效；沒有證明的撤銷不生效並留紀錄；任何 grant 資料與撤銷紀錄不一致時，以撤銷為準；讀不到、損壞、格式不明各有測試，都不放行；新位址有接受與不接受的測試 |
| T24（已合併） | 子程序的環境**只放必要的變數**；不讀使用者既有的 `gh` 設定檔與登入。真正啟動程序之前，**在同一處再檢查一次 T12c 的白名單**。輸出上限容得下兩棵樹；有逾時；token 只在子程序的環境變數 | 測試固定子程序收到的變數清單與設定位置；**不在白名單的指令不會啟動程序**；超過上限或逾時回錯誤，不回部分內容；錯誤訊息不含 token |
| T25 | **啟動核對**見下表；`gh` 用固定的完整路徑，不由設定指定；啟動時清理引擎自己留下的暫存工作資料夾；登錄檔的 repo 清單與政策取自**同一次讀到的政策檔**；**同時只跑一個**：送出與定期檢查（T22）共用同一個限制，第二個不啟動 | 下表每一列各有「符合」與「不符合」測試；第二個程序不送出任何指令，並以非 0 結束碼結束；前一個結束後可以再啟動；清理只動引擎自己建立的資料夾，而且在確定只有一個執行之後才做；登錄檔不接受政策檔沒有列出的 repo |
| T22 | 定期檢查同樣要先通過 T34 的核對，才可呼叫 `reconcile` 或改變紀錄；已人工結案的操作不再 `reconcile`、不再通知；稽核已有失敗紀錄的操作不 `reconcile`，只通知（經過 T35 的檢查） | 核對不通過時只通知，不改任何紀錄 |
| T23 | 人工結案也用來解除「合併後檢查失敗」的停止（D-P3-20），以及 ALLOWED 之後中斷的停止。寫進第六份檔案，格式與四種類型照 09 §9.1；一個操作最多一筆，寫入後就是最終狀態；只能在操作已停下來時寫；`InFlight` 而沒有失敗紀錄時先嘗試 `reconcile` 一次，結果不限；先核對 Owner 的證明，並與送出共用「同時只跑一個」的限制（09 §9.1） | 沒有 Owner 證明就維持停止；解除之後不重送原操作；五份狀態紀錄的內容不變；09 §9.1 逐格對照表的每一格各有接受或不接受的測試；四類互斥，每個會讓 repo 停下來的操作狀態都恰好有一類可用（由 Owner 確認區分的兩類除外）；所選類型與明確的平台狀態相反時不接受；整個平台讀不到、Owner 的證明無法核對時不接受；只有該 repo 或 PR 讀不到時，嘗試 `reconcile` 後仍可結案，兩種各有一個測試；第二筆、操作還在執行時都不接受；檢查重跑變成通過不會解除停止 |
| T15（開關與白名單已合併；**以下要補做**，另一張 PR） | S-P3-08-2「開啟需健康綠＋Owner 核准」**由本張負責**：提供開啟檢查表、開啟紀錄的格式與檢查（D-P3-23＝A，09 §9.6）。受保護項目加進政策檔（D-P3-22）。政策檔加上 `identities`，`version` 改為 2（09 §9.4）。改寫 `policy.rs` 的 `s_p3_08_9_delivered_file_lists_no_repository`（09 §9.6） | 政策檔有任何 repo 的 `mode` 是 `on` 而沒有相符、欄位齊全的開啟紀錄時，測試不通過；程式沒有任何開啟的入口。交付的檔案仍不啟用任何 repo；受保護項目少任何一項就不通過；`version` 1、`version` 2 缺 `identities`、`version` 1 帶 `identities` 三例都得到 DENIED。實際的紀錄由 Owner 在執行 07-1、07-2 之前填好。補做完成並驗證之前，S-P3-08-2 不可標 Green，本張不可結案 |
| T28 | 新增的受保護項目（D-P3-22）在 guard 與引擎設定兩邊一致 | 兩邊各有測試，涵蓋新增、修改、改名；一般產品 PR 不受影響 |
| T13 | 開始前確認：T34、T35、T36 完成；**先用唯讀指令確認真的 `gh` 能在引擎給的精簡環境下運作**；Owner 建立 token 時已逐項確認權限並留紀錄（D-P3-21）；guard 對看板其他卡的核對已補強（T06b；工單待 Owner 決定，09 §9.7）。**執行 07-1、07-2 之前**，07-5、07-6 已通過，而且開啟紀錄已填好 | 驗證者逐項核對並留下結論；`gh` 的確認由驗證者對測試 repo 執行，只送唯讀讀取，不合併；缺一項就不執行 07-1、07-2 |
| T12 | 結構測試要涵蓋**有條件編譯的程式**：啟動程序之前的白名單檢查，在任何建置設定下都必須存在 | 加上條件屬性讓檢查不編譯時，測試不通過 |
| T30 | 只觀察 `mode` 是 `observe` 的 repo；統計以**請求**為單位，同一個請求有多個理由時不重複計數 | `off`、`on` 與沒有列出的 repo 各有測試，都不產生觀察紀錄；一個請求有多個理由，誤擋仍算一筆 |

### T25 的啟動核對

任何一列不成立就**不啟動、不送出任何指令**，並說明是哪一列；說明不含憑證與請求原文。

| 核對 | 條件 |
|---|---|
| 真實 adapter | 全部到齊，沒有 fake 或記憶體版（S-P3-06-8） |
| 憑證 | 只來自 T02 的憑證來源，格式不符就不啟動；對**每一個** `mode` 不是 `off` 的 repo 做 T12c 的憑證檢查，全部通過；測試與正式的憑證不可相同 |
| 證據來源 | 每個 `mode` 是 `on` 的 repo，各項證據都有來源；有 `ci`、`security` 就要有對應的確認來源 |
| 身分 | 只查設定內的身分（09 §9.4）：引擎、Owner、驗證機器人互不相同；審查者可以是 Owner，不可是引擎或驗證機器人；`acceptance` 與兩個確認來源是**同一個**機器人。開發者（PR 作者）不在設定內，由 `status.rs` 在每次判定時核對 |
| 停止檔、紀錄檔 | 位置是絕對路徑，資料夾存在，在 Owner 指定的本機磁碟；平時只開啟既有檔案，**缺少就不啟動** |
| 紀錄互相核對 | 由 T34、T35 完成（09 §9.1）；完成之前任何 repo 不可設為 `on` |

另外：確定被拒而釋放的操作，由組裝程式限制**最多再試 2 次**；次數由稽核紀錄算出，重新啟動不歸零，達到上限就停下通知 Owner（09 §9.4）。

### T25 拆卡（Owner 已決（2026-12-27））

原估 5 h 只含組裝與「同時只跑一個」。加上核對之後約 14 h，超過一輪，所以拆成三張；另補一張驗證者的工具。

| # | ID | 內容 | 相依 | h |
|---|---|---|---|---|
| T25 | `PD-P3-DA-ASSEMBLY-01`（沿用） | 組裝、上表的啟動核對、同時只跑一個、限制再試次數 | 不變 | 5 |
| T34 | `PD-P3-DA-ASSEMBLY-02` | 紀錄核對的函式：請求、冪等、稽核、登錄、撤銷五份紀錄逐筆比對（09 §9.1）；**先排除標為觀察（`mode:observe`）的稽核紀錄**；同時定義人工結案紀錄的格式與檢查，以及「冪等狀態 × 稽核內容」的判斷（09 §9.1）。只讀不寫，不接組裝 | T07、T10、T18、T21、T26 | 5 |
| T35 | `PD-P3-DA-ASSEMBLY-03` | 把核對接進組裝：啟動時、每次送出前、定期檢查前；首次啟用由 Owner 明確執行一次，建立六份檔案；合併後檢查失敗（D-P3-20）或還沒有結果時，同一個 repo 不送出；已人工結案的操作不再送出；**每次 `reconcile` 之前先查稽核**，已有失敗紀錄就不呼叫、維持停止。測試：寫完稽核、還沒寫冪等時中斷，之後檢查重跑變成通過 → 仍停止；結構測試固定產品程式只有一處能呼叫 `reconcile` | T25、T34 | 4 |
| T36 | `PD-P3-DA-CONFIRM-TOOL-01` | 驗證者寫確認記錄的工具：逐項執行 09 §2 的操作規則，含「目標分支從未變更過」；任一項不成立就不寫 `success`（D-P3-25＝A）。只由驗證者執行，開發代理用不到 App 的金鑰 | T33 | 5 |

- 相依的改變：T22 加上 T35，T23 加上 T35，T13 加上 T34、T35、T36。
- T24 因環境隔離與再次檢查，由 3 h 改為 4 h。
- 共 **41 張、158 h**；到 T13 為止 **34 張、137 h**（原 38 張、143 h；31 張、122 h）。
- T34、T35 只改 `authority-runner/` 與測試，不改 `ports`、`core`。T36 放在引擎與組裝 crate 之外；資料夾在開工時提出，碰到 guard 保護的位置就要 `guard-change`。
- T35 有 3 個情境，其中 04-15 與 T34 共用：T34 測比對的結果，T35 測接線後不啟動、不送出。

**剩下的順序**（同一批可平行）
1. T11、T15 補做、T28、T36
2. T12、T21
3. T25、T34
4. T35
5. T22
6. T23
7. T13

## 相依順序（粗排）

```
T01 ── T02 ─┬─ T03 ─┬─ T04
            │       ├─ T04b ─┬─ T06b（另需 T06、T17）
            │       │          └─ T32（連結、子模組、執行權限）
            │       ├─ T05 ─┬─ T05b
            │       │       ├─ T06 ── T08（另需 T07）── T09
            │       │       ├─ T07
            │       │       └─ T12c ── T24（另需 T17）
            │       └─ T20 ── T33（`ci`、`security` 的確認記錄）── T36（驗證者的確認工具）
            ├─ T10 ── T11 ─┬─ T12（另需 T05）
            │              └─ T21
            └─ T17 ─┬─ T18
                    ├─ T15（另需 T05、T06）
                    └─ T28（Owner guard-change）
T26、T27（沒有前置）
T25（組裝）← T05b、T06、T07、T11、T15、T18、T20、T24、T26、T33
T34（紀錄核對）← T07、T10、T18、T21、T26
T35（接線）← T25、T34
T22 ← T08、T25、T35；T23 ← T21、T22、T35
T13（第一次真實合併）← T04、T06b、T09、T12、T23、T27、T28、T32、T33、T36 與以上全部
T13 ── T14／T14b
可延後：T01 ── T19 ── T30（另需 T11、T25）；T26 ── T31；T29；T16 本輪不派
```
> 以工單表的「相依」欄為準，圖只是輔助。
> **真實寫入閘門**：T13/T14/T14b 是唯一對真實 repo 寫入之處，排在所有防護、撤銷、卡住操作檢查與正式組裝之後。

## 到第一次測試合併的最短路徑

終點是 T13：在測試 repo 完成第一次真實合併。

**必要（34 張，含 T13）**
1. T01、T26、T27
2. T02
3. T03、T10、T17
4. T04、T04b、T05、T11、T18、T20、T28
5. T05b、T06、T07、T12、T12c、T21、T32、T33
6. T06b、T08、T15、T24、T34、T36
7. T09、T25
8. T35
9. T22
10. T23
11. T13

共 34 張、137 h。

同一批內可以平行，但改同一個檔案的不要同時做（例如 T32 與 T33 都改 `status.rs`）。每一批都要先通過獨立驗證；合併方式見本文件開頭。目前的進度與剩下的順序，見上面「T13 之前的補充要求」。

**卡片以外的必要條件**
- 測試 repo 與它自己的 workflow、保護規則、只授權測試 repo 的 token 備妥。
- 開發、驗證、Owner 三個身分分開，並由獨立驗證者確認開發代理讀不到另外兩個身分的憑證（[08 §8](08-release-plan.md)）。
- 驗證者能以驗證專用 GitHub App 寫 `acceptance` 與兩筆確認記錄，並依 [09 §2](09-open-decisions.md) 的操作規則執行。
- T13 內先通過 07-5、07-6，Owner 才把測試 repo 的 `mode` 設為 `on`。

**可延後（7 張）**

| 卡 | 為什麼可以延後 | 最晚 | Owner 同意延後 |
|---|---|---|---|
| T14、T14b | 要先有第一次真實合併才能驗證各種失敗 | 正式 repo 之前 | 不需要 |
| T16 | 發版，本輪不派（OQ-6 已決） | 發版時 | 不需要 |
| T31 | 只影響速度，測試期稽核檔小。紀錄檔的檢查碼（D-P3-26）與紀錄檔損壞時的 Owner 人工處理步驟也在這時處理 | 正式 repo 之前 | 不需要 |
| T19、T30 | 觀察要在正式 repo 才有代表性；延後的關卡已寫進 08。T19 的入口已合併，剩 T30 接線 | 正式 repo 之前 | 已同意（2026-12-27） |
| T29 | 測試 repo 用自己的 workflow；正式 repo 會因此暫時沒有這兩項證據 | 正式 repo 之前 | 已同意（2026-12-27） |

## 待決／風險（給 Owner）

- **整合測試的 CI 執行**：若要在 CI 對 test repo 跑 `#[ignore]` 整合測試，可能需動 `.github/workflows`（屬強制機制）→ 需 **Owner guard-change**（guard-change 標籤＋Owner 審查；repo 無 CODEOWNERS）。本輪整合測試由獨立驗證者在本機手動對 test repo 跑，CI 僅跑 U/S，不改 workflow（D-P3-13，Owner 已決（2026-12-26））。
- **Owner 要準備的**：測試 repo、只授權測試 repo 的 token、開發／驗證／Owner 分開的身分（09 §2），以及測試 repo 的保護規則與檢查，都要在 T13 之前備妥；T14b 要能真的被平台拒絕。測試 repo 改為免費組織下的公開 repo（OQ-1，2026-12-26 改定），只放假內容。`acceptance` 與 `ci`、`security` 的確認記錄另需 Owner 建立驗證專用 GitHub App，並安裝到測試 repo。
- **OQ 已決（Owner 2026-12-24）**：net/process＝**選 b（只經注入 seam）**（OQ-7）；grant 簽發者＝**Owner**、test 期重用平台身分（OQ-5）；冪等/登錄＝**test 期檔案式、過 port**（OQ-8）；憑證走環境變數、token 只授權 sandbox、無 admin、正式另開（OQ-2）。以上已定案，T01/T02/T07/T08/T10/T11/T12c 照此實作；**實際建立 test repo／token／改 ruleset／加 CODEOWNERS 不在本輪，執行前另請 Owner**。
- **v0.2.0 發版（T16）＝OQ-6 已決：本輪不做**（止於「能力就緒、旗標 off」）；T16 本輪不派、發版留獨立 PR；**不建 Deployment 卡**（避免觸發 CHANGELOG 關卡，見 08 §7）。

## 下一步

步驟 8（看板卡）→ 已落地：`EPIC-P3-DELAUTH`＋8 Story＋24 Task＋1 決策卡（#319、#322）。2026-12-25 由 PD-P3-SPEC-GAPS-01 追加 15 張 Backlog 卡（T17–T31）與新情境，並把 T12b、T13b、T15b 併入 T12、T13、T15（舊卡保留紀錄，不派工；改掛 `EPIC-P3-DELAUTH`，以免擋住原 Story 的驗收）。2026-12-26 由 PD-P3-FILEMODE-SPEC-01 追加 T32，由 PD-P3-CONFIRM-SPEC-01 追加 T33。2026-12-27 由 PD-P3-PRE-T13-SPEC-01 追加 T34、T35、T36。下一步：依「剩下的順序」派工。
