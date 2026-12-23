# P2.0 Delegated Authority — 發布規劃（預製期步驟 9）

> 層級標註：**[L0 範圍／發布]**。預製期最後一步：為本 Epic 寫預計版本、Feature Flag、發布策略、健康指標與回滾方式，並在看板建 Planned 的 Deployment 卡。
>
> 依據：[01](01-requirements.md)–[07](07-tasks.md)、看板新卡（步驟 8，直接追加進 `docs/board.json`，本套無獨立 `08-*` 檔）、`ai-dev-pipeline`（佈署與版本管理）。狀態：**草案，待 Owner 核准**。
>
> 命名：本檔是 pipeline 的**步驟 9（發布規劃）**；因步驟 8（看板卡）直接寫進 `docs/board.json`、無獨立 markdown，故資料夾內檔名接續為 `08-release-plan.md`。

## 1. 性質與原則：P2 是惰性核心引擎，沒有真實能力可「發布」

- P2.0 交付的是**核心判定引擎 crate**（`eluslot-authority`），服務對象是**流程治理本身**，不是終端使用者，也**不含任何真實合併/發布能力**。
- 執行器在 P2 **只有 fake**，且由型別層＋分層（`layering.rs`）＋源碼掃描（`structural.rs`）**結構性釘死**：沒有任何 port 方法能到達真實遠端。這**不是旗標**，是結構保證——P2 翻不動、也沒得翻。
- 因此 P2 的「發布」＝把引擎以**惰性（inert）狀態**併進 workspace：`pr.merge enabled:false`、registry 空、`autonomous_enabled:false`、executor 全 fake。**沒有對使用者放量，也沒有真實能力可開**。
- **開真實能力＝P3**（真實 GitHub / registry Adapter、真實憑證與平台整合、registry 放真 grant），**完全在本輪範圍外**，且屬另案、另一張 Deployment 卡、須 Owner 於該關卡親自核准。

## 2. 版本規劃（SemVer）

- 新 crate 首版 **`v0.1.0`**（Epic 第一個可用成果；`0.x` 表示介面未凍結、真實能力仍 gated 於 P3）。
- tag 一律 `vX.Y.Z`；新 crate `eluslot-authority` 的 `Cargo.toml` 版本與 tag 一致。
- 里程碑對應（參考，實際隨 Story 合併進度；見 [07](07-tasks.md)）：**M-A**（contracts＋evaluator＋AT-G1）、**M-B**（fake executor＋preflight＋冪等）、**M-C**（撤銷/對帳/失敗＋asset.publish＋回歸）——都在 `v0.1.x` 逐一 land。
- 全部 Story ship、引擎穩定後，再議是否升 **`v1.0.0`**（凍結 port 介面）；**不在本輪**。升 `v1.0.0` 也**不等於**開真實能力——那仍是 P3。

## 3. Feature Flags（關鍵：P2 沒有「開真實能力」的旗標）

> 真實能力＝P3。以下旗標只用來**維持惰性**與**觀察**，不是用來開真實合併/發布。

| 旗標／開關 | 作用 | 預設 | 定案／移除時機 | 負責人 |
|---|---|---|---|---|
| `pr_merge_policy.enabled` | 是否允許 `pr.merge` 動作被評估為可執行 | **off（P2 全程 off）** | 真正開 merge 需 **P3 真實 adapter**，本輪不存在；P3 規劃時定案 | Owner |
| `authority_registry.autonomous_enabled` | A5 自主範圍模式 | **off** | P3＋Owner 核准後才議 | Owner |
| `executor = fake-only` | 執行器型別 | **fake（結構性，非旗標）** | 不可翻動；換真實 adapter＝P3 改架構，非改旗標 | — |
| `engine.mode = audit_only`（可選） | 引擎只算決策＋寫稽核，不呼叫任何 executor | 預設可用於回歸/觀察 | 常駐觀察開關 | 高階模型 |

- 每個旗標都寫了負責人與定案時機（符合「旗標要寫負責人與移除日期」）。
- **重點治理聲明**：本輪**沒有**任何旗標能把引擎從「fake-only / 惰性」切成「真實能力」。要切就得引入 P3 的真實 adapter 並改架構，那是獨立一輪、需 Owner 於 Prod 關卡核准。

## 4. 發布策略：Direct 到內部環境，策略欄 FeatureFlag（惰性落地）

| 階段 | 環境 | 開到哪 | 進入下一階段的 Gate |
|---|---|---|---|
| 0 | Dev | crate 編譯；`engine.mode=audit_only`／對 fake 夾具跑 evaluate→execute；全 TDD＋`layering`＋`structural` | 06 測試全綠、結構掃描 0 違規、clippy/fmt 綠 |
| 1 | Staging（RC） | 對 **fake 證據夾具**跑完整 evaluate→execute→audit；`pr.merge` 仍 off、registry 空、executor fake | §5 健康指標全綠（下方硬性不變量 0 違反） |
| 2 | Prod（併進 main／app） | 以**惰性**狀態 land：flags off、registry 空、fake-only；只是把「結構上無害」的引擎併入 | 這一步**不開任何能力**；僅確認惰性引擎不影響既有流程 |
| — | （P3，另案） | 接真實 GitHub/registry、registry 放真 grant、autonomous | **本輪範圍外**；另 Deployment、另關卡、Owner 核准 |

- 每個階段都由 §5 指標 Green 才往下；策略欄＝`FeatureFlag`（惰性落地），**不是**對使用者的 Canary/百分比放量。
- 階段 2 的 Prod「發布」是**把惰性引擎併入**，不是開能力——這點在 §7 的卡片與 §8 再次聲明。

## 5. 健康指標（Gate 條件，也是上線後觀測）

- **決策正確率**：五值判定（ALLOWED/DENIED/WAIT/BLOCKED/RECONCILE）與 `test_cases.yaml`／AT01–20 一致。
- **稽核完整且無祕密**：每次決策恰一筆完整稽核事件；**0** 筆 token／`approval_ref`／credential 外洩（INV 對應，見 [01](01-requirements.md)）。
- **0 真實遠端副作用（硬性，結構保證＋執行期觀測）**：無任何 port 可達真實遠端；fake executor 之外無外呼。
- **治理不變量恆成立（硬性，持續斷言）**：default-deny、exact match（無萬用字元）、`no_implicit_grant`、`forbidden` 不可表達（self_grant／self_modify_authority／bypass_platform_protection／force_push）、**AT-G1 恆 DENIED**（削弱閘門的 diff 不論有無 grant 都拒）、平台保護不繞過、**絕不 force-push**。
- **冪等**：同 operation key 的重複事件 **0** 重複副作用。
- **降級不放行**：任一依賴 `unavailable` 時決策**永不** ALLOWED。
- **分層／結構**：`layering.rs`＋`structural` 源碼掃描 **0** 違規（禁用方法/識別字不出現）。
- 任一**硬性不變量違反**＝嚴重不健康，立即回滾（§6）。

## 6. 回滾方式

1. **預設即惰性**：flags off、registry 空、fake-only，本就**無真實世界副作用**可回。
2. 需要時 `git revert` crate 變更（**不 force push、不改 main 歷史**）。
3. **副作用有限**：因 fake-only，回滾後至多清掉記憶體/檔案稽核紀錄，無殘留真實合併/發布。
4. Deployment 卡填 `rollbackPlan`（＋若未來真有部署動作再補 `rollbackRef`）。

## 7. Deployment 卡（看板）

- **本輪建 1 張 Planned 卡**：`DEP-DA-STAGING-RC1`（`v0.1.0-rc.1`、RC、Staging、strategy `FeatureFlag`、`includes` S-DA-01..07、灰燈、Planned、填 `rollbackPlan`）。
- **Prod 卡（`v0.1.0`/Minor/Prod）刻意先不建**：看板驗證器要求 `environment=Prod` 的 Deployment 卡**必填 `approvedBy`（高階模型或使用者，不可是開發代理）與 `rollbackPlan`**。Prod 核准此刻**尚不存在**，不應預先填一個 `approvedBy`。故 Prod 卡列為 **Prod 關卡交付物**：Owner 在 Prod 關卡核准時由高階模型／Owner 建卡並填真實 `approvedBy`。這是遵守治理「`approvedBy` 不可造假、不可由開發代理填」，不是遺漏。
- **真實能力（P3）的 Deployment**：完全另案，**不在本看板、本輪**。

## 8. 範圍外／前置未決

- **開真實能力（P3）**：前置＝P3 規劃＋真實 GitHub/registry adapter＋真實憑證/平台整合＋Owner 於 Prod 關卡核准。**不在本輪**；本輪任何產物都不得開啟真實能力。
- **`v1.0.0`（凍結介面）**：另議，不在本輪。
- **Q2–Q7 落地選擇**：已於 [03 架構](03-architecture.md)建議採納（in-memory registry/idempotency＋append-only file audit 等）；Owner 若要改，回頭調 03／06，不影響本發布規劃結構。

## 9. 本步驟交付與下一步

- **交付**：本發布規劃（`docs/product-plan/delegated-authority/08-release-plan.md`）＋看板 1 張 Planned Deployment 卡 `DEP-DA-STAGING-RC1`。
- **預製期到此為止**：01 需求、02 UI/UX、03 架構、04 Stories、05 BDD、06 TDD、07 工單、看板卡（Epic＋7 Story＋13 Task，步驟 8）、09 發布規劃皆完成。
- **下一步需要 Owner**：核准步驟 9 後，開**一張預製期 PR** 把整輪產物送審（`docs/product-plan/delegated-authority/01-07`＋`08-release-plan`、`docs/bdd/S-DA-*.feature`、`docs/board.json` 的新卡）。PR 說明標清楚：這是**預製期產物審查**、Task 全在 Backlog 未派工、新 `.feature` 進 PR 需 `spec-change` 標籤（由 Owner 加）、請 Owner 審並合（**不自己合、不 auto-merge**）。合併後預製期正式結束，Task 才可進實作期派工——而**真實能力永遠不在預製期開**。
