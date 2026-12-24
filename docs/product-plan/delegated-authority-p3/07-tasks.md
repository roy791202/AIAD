# AIAD P3.0 Delegated Authority — 工單（預製期步驟 7）

> **層級：[work 切分]**。把 Story 拆成一輪可做完、可獨立合併的 Task（估工時、列涵蓋情境、測試路徑、允許改檔、相依、DoD）。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。P3-OQ-1~6 為待決問題，見各文件。
> Task ID：`PD-P3-DA-*`；所屬 Epic `EPIC-P3-DELAUTH`。

## 切片規則（本輪遵守）

- 一張工單一個可觀察行為，TDD 一輪（一個代理）內轉 GREEN；盡量只動一層。
- BDD 情境 1–3、改檔約 ≤5、至多跨 2 層；超過再切。
- 可獨立合併，不留半成品；不開「第 1/N 部分」。
- **結構切片例外**：純源碼掃描/型別斷言集中在一個測試檔者，可一張工單含多條（如 T12，比照 P2 慣例）。

## 共用完成定義（DoD）＋ P3 治理硬約束（每張工單都適用）

- RED→GREEN：對應情境測試先紅後綠；`cargo build`／`layering`／`structural`／clippy -D warnings／fmt 綠。
- **不改 `ports`／`core` 介面**；只加 `adapters/*`（＋必要的 app 接線，不改 app 對外契約）。
- **不新增任何繞過面**：force/bypass/self_grant/self_modify/auto-merge-guard-change 一律不可表達（型別＋源碼掃描驗）。
- **祕密不落地**：token/approval_ref 不進 repo、board、audit free-text、log、測試；U 測用**假來源**，不用真憑證。
- **不碰強制機制**：不改 guard/validate-board/hooks/`.github/workflows`/分支保護；整合測試走 `#[ignore]`，**不改 CI workflow 檔**。若本輪確需改 CI 跑整合，該工單標為 **Owner guard-change**（獨立、需 guard-change 標籤＋CODEOWNERS）。
- **autonomous 維持 off**；`pr_merge_policy.enabled` 預設 off。
- **test-repo-first**：整合測試只對 test/staging repo（Q1）。
- 更新看板卡（status/light/tdd/ci/updatedAt/history），不自設 Done/藍燈（Owner/高階）。

## 工單清單（16 張；估計 ~57h）

| # | ID | 標題 | 所屬 Story | 層 | 涵蓋情境 | 改檔範圍（約） | 相依 | h |
|---|---|---|---|---|---|---|---|---|
| T01 | **PD-P3-DA-SHELL-01** | P3 adapter 骨架＋seam 注入點（CommandRunner/HttpClient/SecretSource）＋layering/structural 測試骨架(RED) | 基礎/06 | adapters+tests | 06-2 | adapters/mod、seam、tests/layering、tests/structural | — | 3 |
| T02 | **PD-P3-DA-SECRETS-01** | 憑證安全載入／缺→Unavailable | S-P3-02 | adapters | 02-1,02-2 | adapters/secrets/* | T01 | 3 |
| T03 | **PD-P3-DA-STATUS-01** | 真實狀態映射（pass/保護拒絕/pending→證據） | S-P3-01 | adapters | 01-1,01-2,01-6 | adapters/github/status.rs | T01,T02 | 5 |
| T04 | **PD-P3-DA-STATUS-02** | 狀態降級(Unavailable)／只讀(結構)／PR 文字為資料 | S-P3-01 | adapters | 01-3,01-4,01-5 | adapters/github/status.rs | T03 | 3 |
| T05 | **PD-P3-DA-MERGE-01** | 真實合併 happy＋expected head＋拒盲合 | S-P3-03 | adapters(+app接線) | 03-1,03-2,03-3 | adapters/github/merge.rs、app/execute 接線 | T02,T03 | 5 |
| T06 | **PD-P3-DA-MERGE-02** | AT-G1 不呼叫＋真實平台拒絕→BLOCKED＋稽核無祕密 | S-P3-03 | adapters(+app) | 03-4,03-6,03-7 | adapters/github/merge.rs、app | T05 | 4 |
| T07 | **PD-P3-DA-RECON-01** | 冪等（同 key no-op）＋不同 head 新 operation | S-P3-04 | app | 04-1,04-2 | app/execute、idempotency 接線 | T05 | 3 |
| T08 | **PD-P3-DA-RECON-02** | 送出後不明/撤銷→RECONCILE＋逾時降級 | S-P3-04 | app(+adapters) | 04-3,04-5,04-6 | app/reconcile、github | T06,T07 | 4 |
| T09 | **PD-P3-DA-RECON-03** | post-merge 失敗→BLOCK_DOWNSTREAM_AND_ESCALATE | S-P3-04 | app | 04-4 | app | T08 | 2 |
| T10 | **PD-P3-DA-REGISTRY-01** | 真實 registry 登錄/撤銷/default-deny/拒未驗證登錄 | S-P3-05 | adapters | 05-4,05-5,05-6 | adapters/registry/* | T01,T02 | 4 |
| T11 | **PD-P3-DA-IDENTITY-01** | 真實 identity＋certification（驗證通過/偽造拒/憑證失敗） | S-P3-05 | adapters | 05-1,05-2,05-3 | adapters/identity/*、certification/* | T10 | 5 |
| T12 | **PD-P3-DA-STRUCTURAL-01** | 綜合結構治理（無繞過識別字/窄埠型別/祕密不外漏） | S-P3-06,02 | tests(結構) | 06-1,06-3,06-4,02-3,02-4,03-5 | tests/structural、tests/layering | T05,T10,T11 | 3 |
| T13 | **PD-P3-DA-INTEGRATION-01** | test repo 整合：真合併成功/拒絕無合併/標的守門/預設 ignore | S-P3-07 | tests(整合) | 07-1,07-2,07-5,07-6 | tests/github_integration.rs、TestRepoConfig | T06,T09,T11 | 4 |
| T14 | **PD-P3-DA-INTEGRATION-02** | test repo 整合：強制不可用→非 ALLOWED／強制不明→RECONCILE | S-P3-07 | tests(整合) | 07-3,07-4 | tests/github_integration.rs | T08,T13 | 3 |
| T15 | **PD-P3-DA-ENABLE-01** | 旗標關卡惰性保險（flag off 不執行）＋開啟需綠+Owner＋關旗即停 | S-P3-08 | 設定/app接線+doc | 08-1,08-2,08-3 | 旗標接線、runbook | T06 | 3 |
| T16 | **PD-P3-DA-RELEASE-01** | 發版治理：Prod 卡真實 approvedBy/rollbackPlan＋未授權副作用→回滾＋v0.2.0 升版/CHANGELOG | S-P3-08 | 發版/看板/doc | 08-4,08-5 | CHANGELOG、版本檔、board(步驟8)、runbook | T15、全部 | 3 |

## 相依順序（粗排）

```
T01 ─┬─ T02 ─┬─ T03 ─ T04
     │       ├─ T05 ─ T06 ─┬─ T07 ─ T08 ─ T09
     │       │             └─ T15 ─ T16
     └─ T10 ─ T11 ─────────── T12
                     T13 ─ T14（整合，需 merge/recon/identity 就緒）
```

## 待決／風險（給 Owner）

- **整合測試的 CI 執行**：若要在 CI 對 test repo 跑 `#[ignore]` 整合測試，可能需動 `.github/workflows`（屬強制機制）→ 需 **Owner guard-change**。建議本輪整合測試先以本機/手動對 test repo 跑，CI 僅跑 U/S；是否納 CI 由 Owner 定（關聯 P3-OQ-1/3）。
- **真實 grant 簽發者/憑證來源**（P3-OQ-2/5）直接決定 T02/T10/T11 的實作細節；未定前這些工單可先做「seam＋假來源」的 U 測，真實接線待 OQ 定。
- **v0.2.0 發版（T16）是否本輪就做**（或只到「能力就緒、旗標 off」）＝P3-OQ-6。

## 下一步

核准後進**步驟 8（看板卡）**：外科式最小 diff 追加 `EPIC-P3-DELAUTH`＋8 Story＋16 Task（＋Planned Deployment，比照 P2 做法：Prod 卡不預建）到合併後的 `docs/board.json`，本機 validate-board 後再提交。**此步需 #315 已合併（P2 的 Epic 在 main）才落地。**
