# AIAD P3.0 Delegated Authority — 工單（預製期步驟 7）

> **層級：[work 切分]**。把 Story 拆成一輪可做完、可獨立合併的 Task（估工時、列涵蓋情境、測試路徑、允許改檔、相依、DoD）。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，唯 OQ-4 誤報率數值 Prod 前待補。
> Task ID：`PD-P3-DA-*`；所屬 Epic `EPIC-P3-DELAUTH`。
> **派工前置（重要）**：P3 工單可先建 Backlog，但**開工前置＝P2 的 13 張 PD-DA 工單實作完成並獨立驗證**（P3 的真實 adapter 要替換 P2 實作後的 fake；#315 合併只讓 P3 預製產物可落地）。
> **派工前還要補的工單（2026-12-24，目前沒有卡）**：① **撤銷要有 Owner 證明並留稽核**（03 §12；若要改 port，須先由 Owner 核准修訂凍結）；② **卡住操作的定期檢查與通知**（查 `in_flight()`，P2 的 03 §3.4）。①② 都是開旗標的必要條件，沒有完成就不可開 `pr_merge_policy.enabled`。③ **P2 稽核補強的前置工單**（2026-12-25）：PD-DA-NOTSENT-AUDIT-01、PD-DA-RECORD-AUDITID-01、PD-DA-RECORD-TIME-01，內容與順序見 [P2 的 07 §4.1](../delegated-authority/07-tasks.md)。三張都要在接真實合併執行端之前完成，後兩張也要在 T07（PD-P3-DA-RECON-01）之前完成，因為會改冪等紀錄的欄位；② 要用其中的 `reserved_at`。

## 切片規則（本輪遵守）

- 一張工單一個可觀察行為，TDD 一輪（一個代理）內轉 GREEN；盡量只動一層。
- BDD 情境 1–3、改檔約 ≤5、至多跨 2 層；超過就再切（本版已把先前超限的 T12/T13 拆開）。
- 可獨立合併，不留半成品；不開「第 1/N 部分」。**骨架工單（T01）當輪即交付 GREEN，不留 RED 骨架**。
- **結構切片**：純源碼掃描/型別斷言集中在一個測試檔者仍以 ≤3 情境為度（本版 T12 系列各 ≤3）。

## 共用完成定義（DoD）＋ P3 治理硬約束（每張工單都適用）

- RED→GREEN：對應情境測試先紅後綠；`cargo build`／`layering`／`structural`／clippy -D warnings／fmt 綠。
- **不改 `ports`／`core` 介面**；`app` 對外契約不變（但可補 reconcile/post-merge/冪等內部邏輯並改注入真實 adapter）。
- **不新增任何繞過面**：force/bypass/self_grant/self_modify/auto-merge-guard-change、`gh --admin`、`gh api` 寫入一律不可表達（型別＋源碼掃描驗）。
- **祕密不落地**：token/approval_ref 不進 repo、board、audit free-text、log、測試；U 測用**假來源**；token 最小權限、測試/正式分開。
- **標的白名單**：真實合併標的受白名單限制，預設只含 test/staging repo。
- **不碰強制機制**：不改 guard/validate-board/hooks/`.github/workflows`/ruleset；整合測試走 `#[ignore]`，**不改 CI workflow 檔**。若本輪確需改 CI 跑整合，該工單標為 **Owner guard-change**（獨立、需 guard-change 標籤＋Owner 審查；repo 現無 CODEOWNERS 檔）。
- **autonomous 維持 off**；`pr_merge_policy.enabled` 預設 off。
- **防護先於真實合併**：在 **T12c（gh 指令白名單）、T15（旗標關卡）、T15b（標的白名單）** 合併前，**任何 Task 不得對真實 repo 發出寫入**；所有真實寫入集中在整合工單 T13/T13b/T14/T14b，特徵工單 U 測一律用假 CommandRunner／錄製回應。
- **分層放寬**：adapter 的 net/process＝**OQ-7 已決＝b（只經注入 CommandRunner/HttpClient seam）**；分層測試只允許 seam 類型使用 process/net，保持可離線測與繞過面不可表達。
- 更新看板卡（status/light/tdd/ci/updatedAt/history），不自設 Done/藍燈（Owner/高階）。

## 工單清單（24 張；估計 ~77h）

| # | ID | 標題 | Story | 層 | 涵蓋情境 | 相依 | h |
|---|---|---|---|---|---|---|---|
| T01 | **PD-P3-DA-SHELL-01** | P3 adapter 骨架＋seam（CommandRunner/HttpClient/SecretSource）＋layering/structural 基線（**本張交付即 GREEN**：可編譯空殼＋分層/結構測試綠） | S-P3-06 | adapters+tests | 06-2 | — | 3 |
| T02 | **PD-P3-DA-SECRETS-01** | 憑證安全載入／缺→Unavailable | S-P3-02 | adapters | 02-1,02-2 | T01 | 3 |
| T03 | **PD-P3-DA-STATUS-01** | 真實狀態映射（pass/保護拒絕/pending→證據） | S-P3-01 | adapters | 01-1,01-2,01-6 | T01,T02 | 5 |
| T04 | **PD-P3-DA-STATUS-02** | 狀態降級(Unavailable)／只讀(結構)／PR 文字為資料 | S-P3-01 | adapters | 01-3,01-4,01-5 | T03 | 3 |
| T04b | **PD-P3-DA-STATUS-03** | 證據綁 head＋變更檔案清單讀不完整→fail-safe 非 ALLOWED＋**改名/搬移時回報新舊兩路徑給 diff_scope（含專屬測試，01-9）** | S-P3-01 | adapters(+app) | 01-7,01-8,01-9 | T03 | 3 |
| T05 | **PD-P3-DA-MERGE-01** | 合併執行器＋expected head＋拒盲合（**U 測用假 CommandRunner，不含任何真實合併；真合併在 T13**） | S-P3-03 | adapters(+app接線) | 03-1,03-2,03-3 | T02,T03 | 5 |
| T05b | **PD-P3-DA-MERGE-03** | merge 當下 head 已前進→match-head 失敗→BLOCKED、不合併 | S-P3-03 | adapters(+app) | 03-8 | T05 | 2 |
| T06 | **PD-P3-DA-MERGE-02** | AT-G1 不呼叫＋真實平台拒絕→BLOCKED＋稽核無祕密 | S-P3-03 | adapters(+app) | 03-4,03-6,03-7 | T05 | 4 |
| T06b | **PD-P3-DA-PROTECTED-PATHS-01** | 受保護路徑清單（外部傳入 diff_scope；不改 core 介面）＋測試：政策/登錄/引擎原始碼 repo 根路徑、改名搬移舊路徑、**清單檔與白名單設定本身列入受保護且一律從可信 base 讀（不用 PR 自帶版本）**、清單讀不到→DENIED | S-P3-03 | 設定/清單資料+tests | 03-9 | T04b,T06 | 2 |
| T07 | **PD-P3-DA-RECON-01** | 冪等（同 key no-op）＋不同 head 新 operation＋**跨程序重啟 in-flight**（**OQ-8 已決：test 期檔案式、過 port**） | S-P3-04 | app | 04-1,04-2,04-8 | T05 | 3 |
| T08 | **PD-P3-DA-RECON-02** | 送出後不明/撤銷→RECONCILE＋逾時降級（不重試） | S-P3-04 | app(+adapters) | 04-3,04-5,04-6 | T06,T07 | 4 |
| T09 | **PD-P3-DA-RECON-03** | post-merge 失敗→BLOCK_DOWNSTREAM＋**合併寫入不重試**（回應遺失→RECONCILE） | S-P3-04 | app | 04-4,04-7 | T08 | 3 |
| T10 | **PD-P3-DA-REGISTRY-01** | 真實 registry 登錄/撤銷/default-deny/拒未驗證登錄 | S-P3-05 | adapters | 05-4,05-5,05-6 | T01,T02 | 4 |
| T11 | **PD-P3-DA-IDENTITY-01** | 真實 identity＋certification（驗證通過/偽造拒/憑證失敗；**OQ-5：簽發者＝Owner，test 期重用平台身分**） | S-P3-05 | adapters | 05-1,05-2,05-3 | T10 | 5 |
| T12 | **PD-P3-DA-STRUCTURAL-01** | 結構治理：adapters 無繞過識別字/merge 埠窄型別/憑證不外漏 | S-P3-06 | tests(結構) | 06-1,06-3,06-4 | T05,T10,T11 | 3 |
| T12b | **PD-P3-DA-STRUCTURAL-02** | 掃描：audit/log/error 無祕密、core/ports/app 無憑證型別、merge 無 force/bypass 參數 | S-P3-06 | tests(結構) | 02-3,02-4,03-5 | T02,T05 | 2 |
| T12c | **PD-P3-DA-GHGUARD-01** | gh 指令白名單（禁 `--admin`/`gh api` 寫入/force，源碼掃描）＋token 權限過大即拒/測試正式分開 | S-P3-06 | adapters+tests | 06-5,02-5 | T02,T05 | 3 |
| T13 | **PD-P3-DA-INTEGRATION-01** | test repo 整合：真合併成功／拒絕無合併 | S-P3-07 | tests(整合) | 07-1,07-2 | T06,T06b,T09,T11,**T12c,T15,T15b** | 3 |
| T13b | **PD-P3-DA-INTEGRATION-03** | test repo 整合：標的守門（非正式 repo）／預設 `#[ignore]` gating | S-P3-07 | tests(整合) | 07-5,07-6 | T13,T15b | 2 |
| T14 | **PD-P3-DA-INTEGRATION-02** | test repo 整合：強制不可用→非 ALLOWED／強制不明→RECONCILE | S-P3-07 | tests(整合) | 07-3,07-4 | T08,T13 | 3 |
| T14b | **PD-P3-DA-INTEGRATION-04** | test repo 整合（**真實驗證**）：真實平台拒絕→BLOCKED／merge 當下 head 前進→match-head 失敗／**真合併後 post-merge 失敗→BLOCK_DOWNSTREAM** | S-P3-07 | tests(整合) | 07-7,07-8,07-9 | T05b,T06,T09,T13 | 3 |
| T15 | **PD-P3-DA-ENABLE-01** | 旗標關卡惰性保險（flag off 不執行）＋開啟需綠+Owner＋關旗即停 | S-P3-08 | 設定/app接線+doc | 08-1,08-2,08-3 | T06 | 3 |
| T15b | **PD-P3-DA-ALLOWLIST-01** | 標的 repo 白名單（預設 test-only、不在清單即拒；execute 前把關）＋**白名單一律從可信 base 讀取（非 PR 自帶、PR 改不可放寬）＝本張實作** | S-P3-08 | app/設定 | 08-6 | T05 | 3 |
| T16 | **PD-P3-DA-RELEASE-01** | 發版治理：Prod 卡真實 approvedBy/rollbackPlan＋未授權副作用→回滾＋v0.2.0 升版/CHANGELOG（發版 PR 才建 Deployment 卡）。**OQ-6 已決：本輪不派**，發版留 P2 實作與 Prod 關卡後的獨立 PR | S-P3-08 | 發版/doc | 08-4,08-5 | T15、全部 | 3 |

> 另有一張**非程式的決策卡** `PD-P3-DA-OQ-DECIDE-01`（掛 Epic，role=high-tier）：**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，唯 OQ-4 誤報率數值 Prod 前待補；不含情境、不估程式工時。

## 相依順序（粗排）

```
T01 ─┬─ T02 ─┬─ T03 ─┬─ T04
     │       │       └─ T04b
     │       ├─ T05 ─┬─ T05b
     │       │       ├─ T06 ─┬─ T06b
     │       │       │       ├─ T07 ─ T08 ─ T09
     │       │       │       └─ T15 ─ T15b ─ T16
     │       │       └─ T12b / T12c
     │       └─ T10 ─ T11 ─ T12
     └── 整合（真實寫入，須待 T06b/T12c/T15/T15b 先就緒）： T13 ─ T13b / T14 / T14b
     T04b ─(舊路徑)→ T06b（受保護路徑清單，從可信 base 讀）
```
> **真實寫入閘門**：T13/T13b/T14/T14b 是唯一對真實 repo 寫入之處，相依於 T06b（受保護路徑清單）、T12c（gh 白名單）、T15（旗標）、T15b（標的白名單）；排在所有真實合併之前。

## 待決／風險（給 Owner）

- **整合測試的 CI 執行**：若要在 CI 對 test repo 跑 `#[ignore]` 整合測試，可能需動 `.github/workflows`（屬強制機制）→ 需 **Owner guard-change**（guard-change 標籤＋Owner 審查；repo 無 CODEOWNERS）。建議本輪整合測試先以本機/手動對 test repo 跑，CI 僅跑 U/S。
- **OQ 已決（Owner 2026-12-24）**：net/process＝**選 b（只經注入 seam）**（OQ-7）；grant 簽發者＝**Owner**、test 期重用平台身分（OQ-5）；冪等/登錄＝**test 期檔案式、過 port**（OQ-8）；憑證走環境變數、token 只授權 sandbox、無 admin、正式另開（OQ-2）。以上已定案，T01/T02/T07/T08/T10/T11/T12c 照此實作；**實際建立 test repo／token／改 ruleset／加 CODEOWNERS 不在本輪，執行前另請 Owner**。
- **v0.2.0 發版（T16）＝OQ-6 已決：本輪不做**（止於「能力就緒、旗標 off」）；T16 本輪不派、發版留獨立 PR；本 PR **不建 Deployment 卡**（避免觸發 CHANGELOG 關卡，見 08 §7）。

## 下一步

步驟 8（看板卡）→ 已於本 PR 落地：外科式純追加 `EPIC-P3-DELAUTH`＋8 Story＋**24 Task**＋1 決策卡到 `docs/board.json`（已驗證）。待 Owner 審查合併；**開工前置＝P2 實作完成**。
