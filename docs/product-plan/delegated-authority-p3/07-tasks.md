# AIAD P3.0 Delegated Authority — 工單（預製期步驟 7）

> **層級：[work 切分]**。把 Story 拆成一輪可做完、可獨立合併的 Task（估工時、列涵蓋情境、測試路徑、允許改檔、相依、DoD）。
> **狀態（2026-12-25）**：預製文件已合併（#319、#322）；預製審查是否結束待 Owner 確認（D-P3-15）。**未派工、未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；OQ-4 數值與開工前的其他待決事項見 [09](09-open-decisions.md)。
> Task ID：`PD-P3-DA-*`；所屬 Epic `EPIC-P3-DELAUTH`。
> **派工前置**：P2 的 13 張 PD-DA 工單與稽核補強三張（NOTSENT-AUDIT、RECORD-AUDITID、RECORD-TIME）都已實作並合併（2026-12-25）。
> **待 Owner 決定**：部分工單在決定前不可開工，見 [09 §0](09-open-decisions.md)。**目前相依已滿足的有 T01、T26、T27**；T01 開工前請 Owner 先確認 D-P3-15。
> **開旗標的必要條件**：撤銷證明（T21）與卡住操作的檢查、通知、人工結案（T22、T23）沒有完成，不可開啟真實合併。
> **合併方式**：P3 的程式都在受保護路徑，每張 PR 由 Owner 手動合併。

## 切片規則（本輪遵守）

- 一張工單一個可觀察行為，TDD 一輪（一個代理）內轉 GREEN；盡量只動一層。
- BDD 情境 1–3、改檔約 ≤5、至多跨 2 層；超過就再切（本版已把先前超限的 T12/T13 拆開）。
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
- **防護先於真實合併**：在 **T12c（gh 指令白名單）、T15（旗標關卡）、T15b（標的白名單）** 合併前，**任何 Task 不得對真實 repo 發出寫入**；所有真實寫入集中在整合工單 T13/T13b/T14/T14b，特徵工單 U 測一律用假 CommandRunner／錄製回應。
- **分層放寬**：adapter 的 net/process＝**OQ-7 已決＝b（只經注入 CommandRunner/HttpClient seam）**；分層測試只允許 seam 類型使用 process/net，保持可離線測與繞過面不可表達。
- 更新看板卡（status/light/tdd/ci/updatedAt/history），不自設 Done/藍燈（Owner/高階）。

## 工單清單（35 張；估計 122 h）

| # | ID | 標題 | Story | 層 | 涵蓋情境 | 相依 | h |
|---|---|---|---|---|---|---|---|
| T01 | **PD-P3-DA-SHELL-01** | P3 adapter 骨架＋seam（CommandRunner/HttpClient/SecretSource）＋layering/structural 基線（**本張交付即 GREEN**：可編譯空殼＋分層/結構測試綠） | S-P3-06 | adapters+tests | 06-2 | — | 3 |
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
| T12 | **PD-P3-DA-STRUCTURAL-01** | 結構治理：adapters 無繞過識別字/merge 埠窄型別/憑證不外漏 | S-P3-06 | tests(結構) | 06-1,06-3,06-4 | T05,T10,T11 | 3 |
| T12b | **PD-P3-DA-STRUCTURAL-02** | 掃描：audit/log/error 無祕密、core/ports/app 無憑證型別、merge 無 force/bypass 參數 | S-P3-06 | tests(結構) | 02-3,02-4,03-5 | T02,T05 | 2 |
| T12c | **PD-P3-DA-GHGUARD-01** | gh 指令白名單（禁 `--admin`/`gh api` 寫入/force，源碼掃描）＋token 權限過大即拒/測試正式分開 | S-P3-06 | adapters+tests | 06-5,02-5 | T02,T05 | 3 |
| T13 | **PD-P3-DA-INTEGRATION-01** | test repo 整合：真合併成功／拒絕無合併 | S-P3-07 | tests(整合) | 07-1,07-2 | T04、T05b、T06、T06b、T09、T11、T12、T12b、T12c、T15、T15b、T17～T27 全部 | 3 |
| T13b | **PD-P3-DA-INTEGRATION-03** | test repo 整合：標的守門（非正式 repo）／預設 `#[ignore]` gating | S-P3-07 | tests(整合) | 07-5,07-6 | T13,T15b | 2 |
| T14 | **PD-P3-DA-INTEGRATION-02** | test repo 整合：強制不可用→非 ALLOWED／強制不明→RECONCILE | S-P3-07 | tests(整合) | 07-3,07-4 | T08,T13 | 3 |
| T14b | **PD-P3-DA-INTEGRATION-04** | test repo 整合（**真實驗證**）：真實平台拒絕→BLOCKED／merge 當下 head 前進→match-head 失敗／**真合併後 post-merge 失敗→BLOCK_DOWNSTREAM** | S-P3-07 | tests(整合) | 07-7,07-8,07-9 | T05b,T06,T09,T13 | 3 |
| T15 | **PD-P3-DA-ENABLE-01** | 旗標關卡惰性保險（flag off 不執行）＋開啟需綠+Owner＋關旗即停 | S-P3-08 | 設定/app接線+doc | 08-1,08-2,08-3 | T06、T17 | 3 |
| T15b | **PD-P3-DA-ALLOWLIST-01** | 標的 repo 白名單（不在清單即拒；由 `PolicyPort` 併入 `dispatch_enabled`）＋**白名單一律從可信 base 讀取（非 PR 自帶、PR 改不可放寬）＝本張實作** | S-P3-08 | app/設定 | 08-6 | T05、T17 | 3 |
| T16 | **PD-P3-DA-RELEASE-01** | 發版治理：Prod 卡真實 approvedBy/rollbackPlan＋未授權副作用→回滾＋v0.2.0 升版/CHANGELOG（發版 PR 才建 Deployment 卡）。**OQ-6 已決：本輪不派**，發版留 P2 實作與 Prod 關卡後的獨立 PR | S-P3-08 | 發版/doc | 08-4,08-5 | T15、全部 | 3 |
| T17 | **PD-P3-DA-POLICY-01** | 政策檔讀取與驗證（單一 JSON、可信 commit、本機停止檔） | S-P3-08 | adapters | 08-9,08-10 | T01、T02 | 4 |
| T18 | **PD-P3-DA-POLICY-02** | 執行中的數值：預算、政策 digest、流程指紋、系統時鐘 | S-P3-08 | adapters | 08-11 | T17 | 3 |
| T19 | **PD-P3-DA-OBSERVE-01** | 觀察入口：只判定與記錄，不保留、不送出 | S-P3-08 | app | 08-7,08-8 | T17 | 3 |
| T20 | **PD-P3-DA-STATUS-04** | 證據來源核對：未指定來源為 Unknown、身分與 head 都要相符 | S-P3-01 | adapters | 01-11,01-12 | T03、T17 | 3 |
| T21 | **PD-P3-DA-REVOKE-01** | 撤銷要有 Owner 證明並留稽核 | S-P3-05 | adapters | 05-7,05-8 | T10、T11 | 4 |
| T22 | **PD-P3-DA-STUCK-01** | 卡住操作的定期檢查與通知（含平台一直不回報） | S-P3-04 | app＋組裝 | 04-10,04-11 | T08、T25 | 4 |
| T23 | **PD-P3-DA-STUCK-02** | 人工結案另存紀錄，不改冪等紀錄 | S-P3-04 | app＋adapters | 04-12 | T22、T21 | 3 |
| T24 | **PD-P3-DA-RUNNER-01** | 真正啟動 `gh` 的 CommandRunner（唯一可用 process 的檔案） | S-P3-06 | adapters＋tests(結構) | 06-6 | T02、T12c | 3 |
| T25 | **PD-P3-DA-ASSEMBLY-01** | 正式組裝：禁用 fake 與記憶體版、送出前保存原請求 | S-P3-06 | 新 crate | 06-8,06-9 | T06、T07、T11、T15、T15b、T18、T20、T24、T26 | 5 |
| T26 | **PD-P3-DA-AUDIT-01** | 稽核檔：跨程序單一寫入者、追加時不讀整檔 | S-P3-04 | adapters | 04-13,04-14 | — | 4 |
| T27 | **PD-P3-DA-AUDIT-02** | 稽核不記錄疑似憑證的請求文字 | S-P3-02 | app | 02-6 | — | 2 |

> 另有一張**非程式的決策卡** `PD-P3-DA-OQ-DECIDE-01`（掛 Epic，role=high-tier）：**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，OQ-4 數值與新的待決事項另見 09；不含情境、不估程式工時。

## 新增工單的允許改檔與完成定義（2026-12-25）

除共用 DoD 外，每張另外要滿足下表。路徑以 `apps/sgenaxis-desktop/crates/authority/src/` 或同 crate 的 `tests/`、`settings/` 起算；`authority-runner/` 是新 crate。所有 PR 都碰到受保護路徑，由 Owner 手動合併。

| # | 允許改檔 | 完成定義 | 開工前要決定 |
|---|---|---|---|
| T17 | `adapters/policy/`、`settings/merge_policy.json`（`mode` 為 off）、對應測試 | 每一種格式錯誤各有測試並得到 DENIED；標的 repo、PR、工作目錄的版本都不採用；停止檔不能開啟任何東西 | D-P3-7 |
| T18 | `adapters/policy/`、`adapters/clock_system.rs`、對應測試 | 四項各有「缺少」與「正常」測試；預算數不出來等於沒有 | D-P3-12 |
| T19 | `app/observe.rs`、`app/mod.rs`、`tests/observe_app.rs`、`tests/surface.rs` | `evaluate`、`execute` 的簽名與結果不變；`off` 時不產生觀察；稽核沒有 ALLOWED | D-P3-1 |
| T20 | `adapters/github/status.rs`、錄製回應、對應測試 | 09 §2 表中每項證據都有「來源相符」與「不符」測試；PR 內可寫的內容不影響結果 | D-P3-2、D-P3-3、D-P3-5 |
| T21 | `adapters/registry/`、對應測試；改 `ports/` 須另經 Owner 核准 | 沒有證明的撤銷不生效並留紀錄；直接呼叫 `revoke` 被拒；已送出的走 RECONCILE | D-P3-8 |
| T22 | `app/in_flight.rs`、`app/mod.rs`、`authority-runner/`、對應測試 | executor 從未被呼叫；時間不可靠立刻通知；通知不含請求原文 | D-P3-10 |
| T23 | `app/in_flight.rs`、`adapters/settlement_file.rs`、對應測試；若需新 port 須另經 Owner 核准 | 結案後不再通知、不重送、不釋放下游；沒有證明不接受 | D-P3-8、D-P3-10 |
| T24 | `adapters/seam/process_runner.rs`、`tests/layering.rs`、`tests/executor_structural.rs`、`tests/surface.rs` | 只收 T12c 白名單產生的指令；有逾時；token 只經環境變數傳給子程序，錯誤訊息不含它；本張不連真實 repo | D-P3-6 |
| T25 | `apps/sgenaxis-desktop/crates/authority-runner/`、workspace `Cargo.toml` 與 `Cargo.lock` | 逐一缺少或換成 fake 都不啟動；引擎 crate 仍沒有執行檔；新 crate 已列入 `protected_paths`；`mode` 維持 off | D-P3-14 |
| T26 | `adapters/audit_file.rs`、對應測試 | 損壞、截斷、重複編號仍然拒絕；拿不到鎖不可寫入；檔案格式不變 | — |
| T27 | `app/evaluate.rs`、對應測試；判定若需動 core 須另經 Owner 核准 | 判定 DENIED；所有欄位（含 operation key）都沒有原文；文件註明樣式比對有限制 | — |

## 既有工單的調整（2026-12-25）

| # | 調整 |
|---|---|
| T01 | 本張只加「adapter 不可互相引用」，保留全部 net／process 禁令；不加 `MergeExecutorPort` 實作，也不加會啟動程序的檔案（09 §3）。可改 `tests/layering.rs`、`tests/surface.rs`、`adapters/mod.rs`、`adapters/seam/`。 |
| T03 | 沒有指定來源的證據一律回 `Unknown`；來源核對由 T20 做（09 §2）。 |
| T04b | 加上引號／跳脫路徑的還原（09 §7）。4 個情境都在同一個讀取函式。 |
| T05 | 加上指名的執行端與結構測試；S-DA-04-2 的修訂要 Owner 決定（D-P3-6）並加 `spec-change`。沒有任何真實合併。 |
| T05b | 送出當下的核對與錯誤分類：送出前重讀 base 與 head；只有確定沒生效才回 `Rejected`。 |
| T06b | 清單由 T17 的政策檔提供。`docs/board.json` 是否列入待 Owner 決定（D-P3-9）。 |
| T07 | 加上兩個程序同時保留。04-1、04-2 是回歸，所以 4 個情境仍可一輪完成。稽核前置三張已合併。 |
| T09 | `post_merge` 的來源待 Owner 決定（D-P3-4）。 |
| T10 | repo 名稱只收正式寫法。登記入口由組裝程式呼叫，引擎 `src/` 內仍不可呼叫 `register_verified`。撤銷的證明在 T21。 |
| T11 | 核准必須綁定 grant 內容。做法待 Owner 決定（D-P3-8），決定前不可開工。 |
| T13 | 補上 T04、T05b、T12、T12b 與新工單。另需 Owner 備妥測試 repo、token、驗證身分，並決定 D-P3-11、D-P3-13。 |
| T15 | 旗標即政策檔的 `mode`。 |
| T15b | 白名單由 `PolicyPort` 併入 `dispatch_enabled`；預設為空，測試 repo 建好後由 Owner 填入。 |

## 相依順序（粗排）

```
T01 ── T02 ─┬─ T03 ─┬─ T04
            │       ├─ T04b ───────────────┐
            │       ├─ T05 ─┬─ T05b        │
            │       │       ├─ T06 ────────┴─ T06b（另需 T17）
            │       │       ├─ T07 ─┐
            │       │       │  T06 ─┴─ T08 ── T09
            │       │       ├─ T12b
            │       │       └─ T12c ── T24
            │       └─ T20（另需 T17）
            ├─ T10 ── T11 ─┬─ T12（另需 T05）
            │              └─ T21
            └─ T17 ─┬─ T18
                    ├─ T19
                    ├─ T15（另需 T06）
                    └─ T15b（另需 T05）
T26、T27（沒有前置）
T25（組裝）← T06、T07、T11、T15、T15b、T18、T20、T24、T26
T22 ← T08、T25；T23 ← T21、T22
T13（第一次真實合併）← T04、T05b、T06b、T09、T12、T12b、T19、T23、T27 與以上全部
T13 ── T13b／T14／T14b；T16 本輪不派
```
> 以工單表的「相依」欄為準，圖只是輔助。
> **真實寫入閘門**：T13/T13b/T14/T14b 是唯一對真實 repo 寫入之處，排在所有防護、撤銷、卡住操作檢查與正式組裝之後。

## 待決／風險（給 Owner）

- **整合測試的 CI 執行**：若要在 CI 對 test repo 跑 `#[ignore]` 整合測試，可能需動 `.github/workflows`（屬強制機制）→ 需 **Owner guard-change**（guard-change 標籤＋Owner 審查；repo 無 CODEOWNERS）。建議本輪整合測試先以本機/手動對 test repo 跑，CI 僅跑 U/S（待 Owner 決定，D-P3-13）。
- **Owner 要準備的**：測試 repo、只授權測試 repo 的 token、與開發者不同的驗證身分，以及測試 repo 的保護規則與檢查，都要在 T13 之前備妥；T14b 要能真的被平台拒絕。private repo 能否設定保護規則取決於帳號方案，請 Owner 確認。
- **OQ 已決（Owner 2026-12-24）**：net/process＝**選 b（只經注入 seam）**（OQ-7）；grant 簽發者＝**Owner**、test 期重用平台身分（OQ-5）；冪等/登錄＝**test 期檔案式、過 port**（OQ-8）；憑證走環境變數、token 只授權 sandbox、無 admin、正式另開（OQ-2）。以上已定案，T01/T02/T07/T08/T10/T11/T12c 照此實作；**實際建立 test repo／token／改 ruleset／加 CODEOWNERS 不在本輪，執行前另請 Owner**。
- **v0.2.0 發版（T16）＝OQ-6 已決：本輪不做**（止於「能力就緒、旗標 off」）；T16 本輪不派、發版留獨立 PR；**不建 Deployment 卡**（避免觸發 CHANGELOG 關卡，見 08 §7）。

## 下一步

步驟 8（看板卡）→ 已落地：`EPIC-P3-DELAUTH`＋8 Story＋24 Task＋1 決策卡（#319、#322）。2026-12-25 由 PD-P3-SPEC-GAPS-01 追加 11 張 Backlog 卡（T17–T27）與新情境。下一步：Owner 回覆 [09 §0](09-open-decisions.md)。
