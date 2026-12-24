# AIAD P3.0 Delegated Authority — 發布規劃（預製期步驟 9）

> **層級：[L0 範圍／發布]**。預計版本、Feature Flag、發布策略、健康指標、回滾；Planned Deployment 卡於步驟 8（待 #315 合併）建。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。P3-OQ-1~6 為待決問題，見各文件。
> 命名：pipeline 步驟 9；因步驟 8（看板卡）無獨立 md，資料夾內接續 `08-release-plan`。

## 1. 性質：P3 是「真開」能力的真實發版（對比 P2 惰性落地）

- P2 的發布是把**惰性引擎**併入（無真實副作用）。**P3 這次是真的開啟真實 `pr.merge` 能力** —— 真實合併會真的發生。
- 因此 P3 必須：**逐步、受關卡、每階段健康綠才放量、可前向關閉（關旗即停）**；且正視「**真實合併不可回溯**」——這是全案最嚴的現實，前置閘門因此必須嚴。
- 依 Q5 只 `pr.merge`；依 Q1 **先 test/staging repo** 驗證，再碰正式 repo。

## 2. 版本規劃（SemVer）

- **`v0.2.0`**（Minor；真實能力＝重大能力變更，Q4）；上 Staging 先 **`v0.2.0-rc.1`**。
- tag `vX.Y.Z`；crate `Cargo.toml`／（如涉及）`tauri.conf.json` 版本一致。
- 介面與能力穩定、長期無事故後才議 **`v1.0.0`**（凍結）；不在本輪。

## 3. Feature Flags（這次是真開關，預設全 off）

| 旗標 | 作用 | 預設 | 定案/移除時機 | 負責人 |
|---|---|---|---|---|
| `pr_merge_policy.enabled` | **真實合併總開關**（關＝即使 ALLOWED 也不真合併） | **off** | 各階段健康綠＋Owner 核准才逐段開 | Owner |
| `engine.mode` = `audit_only`／`enforce` | audit_only：只判定＋稽核、不執行；enforce：真實執行 | `audit_only` | test repo 驗證綠後切 enforce | 高階模型＋Owner |
| `authority.scope` = `test_repo`／`prod_repo` | 真實執行的目標範圍 | `test_repo` | Prod 關卡 Owner 核准才加 prod_repo | Owner |
| `authority_registry.autonomous_enabled` | A5 自主 | **off（本輪不啟、不建）** | P4 另案 | Owner |

- 每旗標寫負責人與定案時機；**沒有任何旗標能跳過關卡直接全開**。

## 4. 發布策略：Direct 到內部＋Canary（Q4），每階段健康 Gate

| 階段 | 環境/範圍 | 開到哪 | 進入下一階段 Gate |
|---|---|---|---|
| 0 | Dev | U/S 測試綠、`structural`/`layering` 零違規 | 全綠、結構零違規 |
| 1 | **test/staging repo** | `enabled`＋`enforce`＋`scope=test_repo`；真實 evaluate→merge→audit（S-P3-07） | 誤報率低、0 未授權副作用、降級/RECONCILE 正確 |
| 2 | **Prod repo canary** | 加 `scope=prod_repo`，但**窄**：單一 PR 類型/低量/特定 target | 窄範圍穩定、0 未授權副作用、平台零繞過 |
| 3 | Prod 放量 | 逐步擴大 PR 類型/量 | 每檔健康綠才擴 |
| — | （asset.publish／autonomous：**本輪外**） | — | — |

- 每階段由 §5 指標綠才往下；任一硬指標壞→§6 回滾。策略欄＝`Canary`＋`FeatureFlag`。

## 5. 健康指標（真實、硬性；Gate＋上線後觀測）

- **0 未授權遠端副作用（最硬）**：無任何未經 ALLOWED 的真實合併；無 force-push、無繞過。違反＝立即回滾。
- **決策正確率**：五值判定與 `test_cases.yaml`/AT 一致。
- **稽核完整且無祕密**：每次決策/執行一筆完整事件；0 筆 token/approval_ref 外洩。
- **平台保護零繞過**：真實 branch protection/CODEOWNERS 拒絕一律 BLOCKED。
- **降級/RECONCILE 正確**：真實不可用→非 ALLOWED；不明→RECONCILE、不盲重試。
- **冪等**：同 operation key 0 重複合併。
- **誤報率/量**：observe（audit_only）期先量化，enforce 後持續監看。

## 6. 回滾方式（含「真實合併不可回溯」的現實）

1. **先關旗標**（反序）：`scope`→`test_repo`、`enabled`→off、`mode`→`audit_only`。**即時、免改碼，停止未來真實執行**。
2. 需要時 `git revert` adapter 變更（**不 force push、不改 main 歷史**）。
3. **真實合併不可回溯**：已合併的 PR 是真的，回滾**不能** un-merge；只能**停止未來執行**＋對已發生的 post-merge 失敗走 **BLOCK_DOWNSTREAM_AND_ESCALATE**＋人工處置（例如開 revert PR 另案）。**永不 force-push**。
4. Deployment 卡填 `rollbackPlan`（＋ `rollbackRef`）。

## 7. Deployment 卡（步驟 8，待 #315 合併才落板）

- **建 1 張 Planned**：`DEP-P3-DA-STAGING-RC1`（`v0.2.0-rc.1`、RC、Staging、strategy `Canary`/`FeatureFlag`、`includes` S-P3-01..08、灰燈、填 `rollbackPlan`）。
- **Prod 卡刻意不預建**（同 P2 治理）：`environment=Prod` 須填真實 `approvedBy`（Owner、非開發代理）＋`rollbackPlan`；且 **P3 的 Prod 卡是本產品第一張「真開能力」的 Prod 部署**，必由 Owner 於 Prod 關卡親自核准建卡。
- （步驟 8 建卡仍需 #315 已合併，P2 的 `EPIC-P2-DELAUTH` 在 main。）

## 8. 前置／範圍外

- **前置**：#315 合併；P3 全工單完成且**獨立驗證**（verifier≠developer）；真實憑證與 test repo 就緒；每階段 Owner 核准。
- **範圍外**：`asset.publish` 真實化、A5 autonomous、`v1.0.0`、對外使用者放量。

## 9. 交付與下一步

- **交付**：本發布規劃；Planned Deployment 卡待步驟 8（#315 合併後）落板。
- **P3 預製現況**：步驟 1–7＋9 草稿完成（暫定）；**步驟 8（看板卡）待 #315 合併**。
- **下一步需 Owner**：① 合併 #315（P2 預製）；合併後我 ② 把 P3 草稿正式落地到 `docs/product-plan/delegated-authority-p3/` 與 `docs/bdd/S-P3-*.feature`、③ 做步驟 8 看板卡、④ 開 P3 預製審查 PR。真實能力永遠不在預製期開。
