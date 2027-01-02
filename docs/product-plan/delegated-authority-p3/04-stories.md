# AIAD P3.0 Delegated Authority — Epic→Feature→Story（預製期步驟 4）

> **層級：[L0→work 切分]**。把需求/架構拆成 Epic→Feature→Story（流程/Owner 視角、1 Sprint 內完成、估 Story Point）。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；後續各題的決定見 [09](09-open-decisions.md)，只剩 OQ-4 的誤擋上限數值待填。
> 依 Q5 本輪只做 `pr.merge`（P3-A/B/C/E）；`asset.publish`（P3-D）延後。承接 [步驟 1–3 草稿]。

## 1. Epic（新開）

- **`EPIC-P3-DELAUTH`**：P3.0 Delegated Authority — 真實能力（pr.merge），fake→real adapter、能力受關卡逐步開。
  - 承載本輪 Feature「真實 pr.merge 授權執行」（依 P2 慣例，Feature 由 Epic 承載，Story 直接掛 Epic）。
  - **OQ-Epic-P3〔已決〕**：新開本 Epic（選項 A）。依據＝Owner 於預製期步驟 5（2026-12-24）回覆「核准，OQ-Epic-P3 選 A」。步驟 8 建板卡時已對合併後的 live board 查無同名 Epic（P2 的 `EPIC-P2-DELAUTH` 已在 main）。

## 2. Stories（S-P3-01..08；SP 合計 42）

| ID | Story（流程/Owner 視角） | 里程碑 | 模組/層 | SP |
|---|---|---|---|---|
| **S-P3-01** | 作為流程，我要引擎以**真實 GitHub 狀態**（PR/CI/review/branch protection/CODEOWNERS）為權威，判定建立在真實平台事實上 | P3-A | adapters/github(status)、PlatformStatusPort | 5 |
| **S-P3-02** | 作為 Owner，我要**憑證只在執行時從安全來源載入、永不入庫/log/稽核**，真實能力不洩漏祕密 | 橫切 | adapters/secrets | 3 |
| **S-P3-03** | 作為流程，我要 ALLOWED 的 `pr.merge` 透過**真實 GitHub 實際合併**，且**結構上到不了強推/繞過**（窄埠、preflight、expected head） | P3-B | adapters/github(merge)、MergeExecutorPort | 8 |
| **S-P3-04** | 作為流程，我要真實合併的 **post-merge 驗證、送出後不明→RECONCILE、重複事件冪等**，全對真實 PR 權威狀態 | P3-B | app(execute/reconcile)（不改介面）、github、Idempotency | 5 |
| **S-P3-05** | 作為 Owner，我要**真實授權來源**：grant 經真實簽發/核准驗證後登錄、可撤銷；mock/空 registry 退場 | P3-C | adapters/registry、identity、certification | 8 |
| **S-P3-06** | 作為治理，我要**真實 adapter 不新增任何繞過面**（force/bypass/self_grant），型別＋分層＋源碼掃描釘死 | 橫切 | tests/layering、structural | 3 |
| **S-P3-07** | 作為獨立驗證者，我要對 **test/staging repo** 跑真實 evaluate→merge→audit 整合驗證（由獨立驗證者在本機執行，D-P3-13），含拒絕/降級/不明情境 | P3-A/B/C | tests/github_integration | 5 |
| **S-P3-08** | 作為 Owner，我要以**旗標關卡＋健康指標逐步開**真實能力（**發版部分本輪不做：OQ-6＝止於旗標 off；v0.2.0／CHANGELOG／Prod Deployment 留獨立發版 PR**） | P3-E | 設定/旗標、runbook、發版 | 5 |

- **範圍切分說明**：S-P3-03（合併）與 S-P3-04（合併後/對帳/冪等）分開，確保各自一個 Sprint 內可做完並獨立驗收；S-P3-05 一張 Story 底下再切 registry／identity／certification 三個 Task（步驟 7）。
- **不變量的驗證歸屬**：default-deny、exact match、no_implicit_grant、forbidden 不可表達、AT-G1——其**判定邏輯已由 P2 core 實作**；P3 不重寫純邏輯，而是驗證「這些不變量在**接上真實 adapter 後仍端到端成立**」（S-P3-03 拒絕時真實 adapter 不被呼叫、S-P3-06 結構無繞過、S-P3-07 整合情境）。

## 3. 需求 × Story 追溯（摘要）

| 需求/情境（步驟 1） | Story |
|---|---|
| CS-P3-1 真實合併 happy | S-P3-03、S-P3-07 |
| CS-P3-2 AT-G1 恆 DENIED | S-P3-03（不呼叫）、S-P3-06、S-P3-07 |
| CS-P3-3 真實平台拒絕 | S-P3-01、S-P3-03、S-P3-07 |
| CS-P3-4 真實降級/逾時 | S-P3-01、S-P3-04、S-P3-07 |
| CS-P3-5 送出後撤銷/不明→RECONCILE | S-P3-04、S-P3-07 |
| CS-P3-6 post-merge 失敗→BLOCK_DOWNSTREAM | S-P3-04、S-P3-07 |
| CS-P3-7 冪等重放 | S-P3-04 |
| CS-P3-8 祕密不外洩 | S-P3-02、S-P3-06、S-P3-07 |
| FR-P3-4/7 能力解鎖＋發版 | S-P3-08 |
| INV-P3-6 只換 adapter、不新增繞過 | S-P3-06（＋每個 adapter Story 的結構斷言） |
| INV-P3-10 test-repo-first | S-P3-07、S-P3-08 |

## 4. 相依順序（粗排，細節於步驟 7）

```
S-P3-02 secrets ─┐
S-P3-01 讀取 ────┼─▶ S-P3-03 合併 ─▶ S-P3-04 合併後/對帳/冪等 ─┐
S-P3-05 授權來源 ┘                                           ├─▶ S-P3-07 整合驗證 ─▶ S-P3-08 解鎖/發版
S-P3-06 結構治理（貫穿，隨各 adapter Story 一起）────────────┘
```

## 5. 待決／下一步

- **OQ-Epic-P3〔已決＝A〕**：新開 `EPIC-P3-DELAUTH`（Owner 2026-12-24 步驟 5 核准）。
- Story 的真實標的（test repo）、憑證、簽發者等依 **P3-OQ-1~8 決議（Owner 2026-12-24，見 01 §9）**；不阻擋 Story 切分本身。
- 獨立審查（2026-12-24）新增的需求（標的白名單、gh 指令白名單、合併不重試、證據綁 head、受保護路徑含政策/引擎原始碼）已反映到步驟 5 情境與步驟 7 工單。
- 2026-12-25 盤點後新增 27 條情境與 15 張工單，Story 不變；見 [09](09-open-decisions.md) 與 07。SP 未重估。2026-12-27 再加 6 條情境與 3 張工單（T34～T36）。2027-01-02 再加 5 條情境與 2 張工單（T37、T38）；同日把 T36 拆成 T36、T39，情境不變；再加 1 條情境與 1 張工單（T40）。
- **下一步**：步驟 5（BDD）→ 已完成；見 `05-bdd.md` 與 `docs/bdd/S-P3-0*.feature`。
