# AIAD P3.0 Delegated Authority — 發布規劃（預製期步驟 9）

> **層級：[L0 範圍／發布]**。預計版本、Feature Flag、發布策略、健康指標、回滾。**本輪不建 Deployment 卡**（見 §7，避免觸發 CHANGELOG 關卡），待發版 PR 再建。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；後續各題的決定見 [09](09-open-decisions.md)，只剩 OQ-4 的誤擋上限數值待填。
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
| `pr_merge_policy.enabled` | **真實合併總開關**。off＝判定一律 DENIED；on＝真實執行。觀察（只記錄「如果開著會怎樣」）是第三個狀態 `observe`（D-P3-1，Owner 已決（2026-12-26））。旗標就是政策檔中每個 repo 各自的 `mode`（D-P3-7，Owner 已決（2026-12-25）） | **off** | 各階段健康綠＋Owner 核准才逐段開 | Owner |
| 標的 repo 白名單（T15/INV-P3-11） | **真實執行的目標範圍**（不在清單即拒） | 空；測試 repo 建好後由 Owner 加入 | Prod 關卡 Owner 核准才把 prod repo 加入清單 | Owner |
| `authority_registry.autonomous_enabled` | A5 自主 | **off（本輪不啟、不建）** | P4 另案 | Owner |

- 每旗標寫負責人與定案時機；**沒有任何旗標能跳過關卡直接全開**。
- **不另設重疊的開關**：狀態只有一個欄位（每個 repo 各自為 `off`／`on`，另有 `observe`，見 [09 §4](09-open-decisions.md)），目標範圍由**標的白名單**單一控制。原寫「旗標關閉時照常判定」與程式不符，已更正。

## 4. 發布策略：Direct 到內部＋Canary（Q4），每階段健康 Gate

| 階段 | 環境/範圍 | 開到哪 | 進入下一階段 Gate |
|---|---|---|---|
| 0 | Dev | U/S 測試綠、`structural`/`layering` 零違規 | 全綠、結構零違規 |
| 1 | **test/staging repo** | `enabled=on`，白名單只含 test repo；真實 evaluate→merge→audit（S-P3-07） | 誤放 0、0 未授權副作用、降級/RECONCILE 正確 |
| 1.5（原 0.5） | 觀察，在正式 repo | `observe`：記錄「如果開著會怎樣」，不合併，量化誤放與誤擋（T30）。Owner 2026-12-27 同意排在階段 1 之後、2 之前 | 誤放 0；誤擋不超過 Owner 訂的數值（D-P3-11） |
| 2 | **Prod repo canary** | **前置（OQ-3）：先收緊 main ruleset＋加 CODEOWNERS、Owner 核准**；再把單一 prod repo 加入白名單，但**窄**：單一 PR 類型/低量/特定 target | 窄範圍穩定、0 未授權副作用、平台零繞過 |
| 3 | Prod 放量 | **放量 5%→50%→100%**，逐步擴大 PR 類型/量，每階段 Owner 確認 | 每階段健康綠才擴 |
| — | （asset.publish／autonomous：**本輪外**） | — | — |

- **開啟紀錄**：每次把一個 repo 的 `mode` 改成 `on`，同一張 PR 要有開啟紀錄（D-P3-23，[09 §9.6](09-open-decisions.md)）。
- 每階段由 §5 指標綠才往下；任一硬指標壞→§6 回滾。策略欄＝`Canary`＋`FeatureFlag`。

## 5. 健康指標（真實、硬性；Gate＋上線後觀測）

- **0 未授權遠端副作用（最硬）**：無任何未經 ALLOWED 的真實合併；無 force-push、無繞過。違反＝立即回滾。
- **決策正確率**：五值判定與 `test_cases.yaml`/AT 一致。
- **稽核完整且無祕密**：每次決策/執行一筆完整事件；0 筆 token/approval_ref 外洩。
- **平台保護零繞過**：真實 branch protection/CODEOWNERS 拒絕一律 BLOCKED。
- **降級/RECONCILE 正確**：真實不可用→非 ALLOWED；不明→RECONCILE、不盲重試。
- **冪等**：同 operation key 0 重複合併。
- **誤報率/量**：觀察期先量化（誤放與誤擋分開計，見 [09 §1](09-open-decisions.md)），開啟（`enabled=on`）後持續監看。**具體上限數值（OQ-4）待 Owner 填，本輪不自填**；期限是進入階段 2 前（D-P3-11，Owner 已決（2026-12-26））。階段 1 看「誤放 0」。第一次開啟之前還沒有這些數字，改由 Owner 確認開啟前就查得到的項目並留開啟紀錄（[09 §9.6](09-open-decisions.md)）。

## 6. 回滾方式（含「真實合併不可回溯」的現實）

1. **先關旗標**（反序）：把標的白名單收回只剩 test repo、`enabled`→off（之後一律 DENIED）。改設定要經過 PR；**要立刻停止就用本機停止檔**（只能關閉、免改碼；規格見 [09 §4](09-open-decisions.md)）。
2. 需要時 `git revert` adapter 變更（**不 force push、不改 main 歷史**）。
3. **真實合併不可回溯**：已合併的 PR 是真的，回滾**不能** un-merge；只能**停止未來執行**＋對已發生的 post-merge 失敗走 **BLOCK_DOWNSTREAM_AND_ESCALATE**，同一個 repo 停止新的合併直到 Owner 結案（D-P3-20）＋人工處置（例如開 revert PR 另案）。**永不 force-push**。
4. Deployment 卡填 `rollbackPlan`（＋ `rollbackRef`）。

## 7. Deployment 卡（刻意不在本預製 PR 建）

- **Staging RC 卡也不在本 PR 預建**。原因＝治理關卡：guard 的 CHANGELOG 規則在偵測到 Deployment 卡變更（`$deployChanged`）時會要求本 PR 一併改 CHANGELOG／升版，這對一個「只落地預製產物、未發版」的 PR 不適當（P2 已踩過此坑，#315 最終移除了 Deployment 卡）。
- 因此本輪**不建任何 Deployment 卡**；待實作完成、真要發 `v0.2.0-rc.1` 時，於發版 PR（T16）再建：
  - `DEP-P3-DA-STAGING-RC1`（`v0.2.0-rc.1`、RC、Staging、strategy `Canary`/`FeatureFlag`、`includes` S-P3-01..08、填 `rollbackPlan`）。
  - **Prod 卡**：`environment=Prod` 須填真實 `approvedBy`（Owner、非開發代理）＋`rollbackPlan`；P3 的 Prod 卡是本產品第一張「真開能力」的 Prod 部署，必由 Owner 於 Prod 關卡親自核准建卡。

## 8. 前置／範圍外

- **前置**：P2 的 13 張 PD-DA 實作工單完成並獨立驗證（**已滿足**）；P3 全工單完成且**獨立驗證**（verifier≠developer）；真實憑證與 test repo 就緒；每階段 Owner 核准。
- **開 `pr_merge_policy.enabled` 之前必備（含階段 1 的 test repo；缺一就維持 off）**：
  - **撤銷要有 Owner 證明**，並留稽核（P3 的 03 §12；T21）。
  - **核准綁定 grant 的全部欄位**（T11；[09 §9.2](09-open-decisions.md)）。
  - **五份紀錄互相一致才送出，紀錄總表相符**（T34、T35、T37；[09 §9.1](09-open-decisions.md)）。
  - **登記授權與撤銷的入口已可使用**，而且已在測試 repo 確認核准撤回後授權不再有效（T38；[09 §9.2](09-open-decisions.md)）。
  - **驗證者以工具寫確認記錄**，逐項查過才寫（T36、T39）。
  - **執行引擎的程式已合併**（T40；[09 §9.9](09-open-decisions.md)），而且開啟所用的授權是在它合併**之後**才簽發。
  - **token 的權限在建立時由 Owner 逐項確認並留紀錄**（D-P3-21），寫明不給 workflow、secrets 與管理權限；真的 `gh` 已用唯讀指令確認能在精簡環境下運作。
  - **有相符且完整的開啟紀錄**（T15、S-P3-08-2），由 Owner 在執行 07-1、07-2 之前填好。
  - **guard 對看板其他卡的核對已補強**（07 的 T06b）。需 `guard-change`；工單待 Owner 決定（[09 §9.7](09-open-decisions.md)）。
  - **卡住的操作看得見**：定期查 `in_flight()`，超過期限通知 Owner，並有人工結案步驟（P2 的 03 §3.4；T22、T23）。期限 60 分鐘（D-P3-10，Owner 已決（2026-12-26））。
  - **正式組裝沒有 fake 或記憶體版**（T25），稽核檔可安全供多個程序使用（T26）。
  - **每項必要證據都有指定來源與獨立的驗證身分**（T20、T33；D-P3-2～5、D-P3-18）。
  - **guard 已保護政策檔與組裝 crate**（T28）。
  - **連結、子模組、執行權限的改動會被擋下**（T32；Owner 2026-12-26 決定），任何 repo 的 `mode` 離開 `off`（含觀察）之前必須完成。
  - **`ci`、`security` 有驗證 App 的確認記錄才算通過**（T33；Owner 2026-12-26 決定），任何 repo 的 `mode` 離開 `off`（含觀察）之前必須完成；驗證者依 [09 §2](09-open-decisions.md) 的操作規則寫確認。
  - **獨立驗證者已確認開發代理讀不到、也用不到另外兩個身分（驗證、Owner）的憑證**（09 §2 共同前提），並留下結論；帳號、電腦或憑證放置方式有變動就要重新確認。
  - 已向 Owner 說明殘餘風險：送出前最後一次讀取之後，PR 的 base 仍可能被改（P3 的 03 §3）。
- **進正式 repo 之前另外必備**：紀錄檔損壞、互相矛盾或因此停下時的 Owner 人工處理步驟已寫好並由 Owner 確認（T31；[09 §9.1](09-open-decisions.md)）。
- **範圍外**：`asset.publish` 真實化、A5 autonomous、`v1.0.0`、對外使用者放量。

## 9. 交付與下一步

- **交付**：本發布規劃；本輪**不建 Deployment 卡**（見 §7，避免觸發 CHANGELOG 關卡），待發版 PR 再建。
- **P3 預製現況**：步驟 1–9 已合併（#319、#322）；2026-12-25 補上規格缺口與新工單（[09](09-open-decisions.md)）。
- **下一步需 Owner**：① 進正式 repo 前填 OQ-4 數值；② 執行前另行決定「建立 test repo／token／改 ruleset／加 CODEOWNERS」。真實能力永遠不在預製期開。
