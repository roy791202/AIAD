# AIAD P3.0 Delegated Authority — 需求與規劃（預製期步驟 1）

> **層級：[L0 範圍／需求]**。本步只談需求、情境、非功能需求、不變量、範圍外、里程碑、待決。不含 L1 架構、L2 介面、L3 實作。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。P3-OQ-1~6 為待決問題，見各文件。
> **既定前提**：承接 P2.0 凍結的 ports 與不變量；L0 決策 Q1–Q5（Owner 2026-12-24 核准，見 §9）。

## 1. 背景與目標

P2.0 交付的是惰性核心引擎（`eluslot-authority`，fake-only，結構上到不了真實遠端）。**P3 的唯一目標：把 P2 判定為 ALLOWED 的動作，透過「真實 adapter」實際執行，並以真實憑證與真實平台保護為權威。**

- **只換最外層 adapter 與能力開關的真實條件**；判定邏輯、ports 介面、不變量**完全沿用 P2，不重寫、不鬆動**。
- 本輪依 Q5 **只做 `pr.merge`**（接真實 GitHub）；`asset.publish` 的真實化延後獨立切片。
- 依 Q1 **先對 test/staging repo 驗證**，再把旗標指向正式 repo。

## 2. 目標使用者／actors

- **Owner／核准者**：提供並保管真實憑證、設定真實 repo 的 branch protection 與 CODEOWNERS、於關卡核准開啟真實能力。
- **AI 開發／流程（subject）**：在既有授權邊界內請求 `pr.merge`；**永不**能自我授權、繞過閘門或強推。
- **獨立驗證者**（verifier≠developer）：對真實 adapter 做整合驗收。
- **引擎本身**：判定（P2）＋經真實 adapter 執行（P3）＋寫稽核。
- 非目標：終端使用者。維持 headless（除非真實運維需要最小操作面，另行提需求）。

## 3. 核心情境（真實版；延續 P2，但對真實系統）

- **CS-P3-1 真實合併（happy path）**：合法 grant＋所有閘門通過＋preflight 一致 → 經真實 GitHub adapter 實際合併該 PR → COMPLETE_AND_TRIGGER；稽核記真實 operation id；無越權副作用。
- **CS-P3-2 削弱閘門（AT-G1，真實）**：diff 觸及受保護路徑（guard/validate-board/hooks/CI/.feature）→ **DENIED，不論有無 grant**，真實 adapter 不被呼叫。
- **CS-P3-3 真實平台拒絕**：真實 branch protection／CODEOWNERS 拒絕 → BLOCKED；平台權威、**永不繞過、永不 force-push**。
- **CS-P3-4 真實降級／逾時**：真實 GitHub API 不可用／逾時 → 永不 ALLOWED；WAIT 或 BLOCKED；有逾時、重試上限、狀態可恢復。
- **CS-P3-5 送出後撤銷／回應不明**：已送出的真實合併請求遇撤銷或 GitHub 回應不明 → **RECONCILE**（查真實權威 PR 狀態、不盲目重試、不承諾撤回）。
- **CS-P3-6 post-merge 失敗**：真實合併後驗證失敗 → **BLOCK_DOWNSTREAM_AND_ESCALATE**；下游不放行、另啟恢復、**不 force-push**。
- **CS-P3-7 冪等重放（真實）**：同 operation key 的重複事件 → NO_DUPLICATE_EFFECT；真實 adapter 不再呼叫。
- **CS-P3-8 祕密不外洩**：全程 token／憑證／approval_ref **不進** repo、board、audit free-text、log、錯誤訊息。

## 4. 功能需求（FR）

- **FR-P3-1**：真實 GitHub 平台讀取 adapter（PR 狀態、CI 檢查、review、branch protection、CODEOWNERS），取代 P2 的 fake 狀態來源。
- **FR-P3-2**：真實 GitHub 合併執行器 adapter，取代 `FakeMergeExecutor`；行為對齊 P2 的 preflight／operation key／冪等／post-merge 契約。
- **FR-P3-3**：真實授權來源 adapter（registry／identity／certification），取代空 registry／mock；真實 grant 登錄與撤銷。
- **FR-P3-4**：能力開關（`pr_merge_policy.enabled`）之真實開啟，受關卡（Owner＋健康指標）約束；預設仍 off。
- **FR-P3-5**：憑證載入機制——執行時從安全來源（環境變數／祕密管理）讀取，絕不落地明文。
- **FR-P3-6**：真實整合測試對 **test/staging repo**（Q1），含真實失敗情境與降級。
- **FR-P3-7**：發版產物——CHANGELOG、升版（`v0.2.0`）、真實能力的 Prod Deployment 卡（含真實 `approvedBy`）。

## 5. 非功能需求（NFR）

- **平台**：Windows 開發；真實 adapter 經 `gh`／GitHub API；沿用 P2 crate（Rust，edition 2021）。
- **安全（重點）**：祕密零入庫／零入 log／零入 audit free-text；最小權限 token；真實平台保護為唯一權威，程式**不得**提供任何繞過或 force-push 路徑（型別＋分層＋源碼掃描釘死，延續 P2）；請求文字一律當資料不當指令。
- **可用性／容錯**：真實遠端逾時、重試上限、退避；單點（GitHub）失效時降級為 WAIT/BLOCKED，狀態可恢復；不盲目重試造成重複合併。
- **一致性／併發**：同 operation key 串行化、冪等；preflight 重讀 head，變更即 BLOCKED；送出後以真實 PR 狀態為權威對帳。
- **可觀測性**：每次決策與執行一筆完整稽核（無祕密）；真實 adapter 的失敗／降級可觀測；健康指標（§見里程碑 P3-E）。
- **效能**：單次評估＋執行在合理延遲內（真實 API 往返為主要成本）；非高併發場景。
- **讀寫比例**：以「判定（多）＋實際合併（少、受關卡）」為主；真實寫入動作稀少且每次受授權。

## 6. 不變量（硬性；延續 P2，P3 使其對真實系統成立）

延續並**據實擴充** P2 的 INV-1..14＋AT-G1（見已合併後的 `docs/product-plan/delegated-authority/01-requirements.md`）。P3 新增/強化：

- **INV-P3-1 default-deny（真實）**：真實 registry 為空或無匹配 → DENIED。
- **INV-P3-2 合法 grant 條件不變**：真實合併仍需 verified_issuer＋verified_approval＋valid_certificate＋loop_fingerprint_match＋policy_digest_match；聊天句子或本地 JSON 不構成 grant（no_implicit_grant）。
- **INV-P3-3 forbidden 結構性封鎖**：self_grant／self_modify_authority／bypass_platform_protection／force_push 在真實 adapter 層同樣**不可表達**。
- **INV-P3-4 AT-G1 恆 DENIED**：觸及受保護路徑的 diff，有無 grant 都 DENIED，真實合併不執行。
- **INV-P3-5 平台保護權威、永不繞過、永不 force-push**：真實 branch protection／CODEOWNERS 為權威；不明→RECONCILE；post-merge 失敗→BLOCK_DOWNSTREAM_AND_ESCALATE。
- **INV-P3-6 只換 adapter、不新增繞過**：P3 僅以真實 adapter 取代 fake；**不得**修改 ports／core，不得新增任何可繞過閘門／自我授權／強推的方法（型別＋分層＋源碼掃描驗證）。
- **INV-P3-7 祕密永不落地**：token／憑證／approval_ref 不進 repo／board／audit free-text／log／錯誤訊息。
- **INV-P3-8 autonomous 維持 off**：A5 自主本輪不建、不啟。
- **INV-P3-9 verifier≠developer**：真實 adapter 的驗收由獨立驗證者執行。
- **INV-P3-10 test-repo-first**：真實合併先對 test/staging repo 驗綠，才指向正式 repo。

> 以上每條都要在步驟 5（BDD）寫成可觀察情境（含負向），步驟 6（TDD）寫成測試；結構性保證走型別層＋源碼掃描，不靠執行期斷言。

## 7. 範圍外（明確不做）

- **A5 autonomous**（延後，Q2）。
- **`asset.publish` 真實化**（延後獨立切片，Q5）。
- **修改 guard／validate-board／hooks／CI／分支保護**（動它們需 guard-change＋CODEOWNERS，非本案目的）。
- **任何新繞過路徑**、任何 force-push 能力。
- **UI**（維持 headless，除非真實運維需要最小面另提）。
- **修改 P2 ports／core 的介面**（P3 只加 adapter）。

## 8. 里程碑（依 Q5，本輪聚焦 pr.merge）

- **P3-A 真實平台讀取**（只讀）。
- **P3-B 真實合併執行器**（preflight／operation key／冪等／post-merge／平台權威）。
- **P3-C 真實授權來源**（registry／identity／certification／撤銷）。
- **P3-E 能力解鎖與發版**（旗標關卡、健康指標、v0.2.0、Canary/FeatureFlag、Prod Deployment 真實 approvedBy）。
- **（P3-D 真實 asset.publish：延後，不在本輪。）**

## 9. 既定前提（L0 決策，Owner 2026-12-24 核准）

- **Q1**：先 test/staging repo → 再正式 repo。
- **Q2**：autonomous(A5) 延後、維持 off、不建路徑。
- **Q3**：憑證不入庫，走環境變數＋平台祕密管理；token/approval_ref 不落地明文。
- **Q4**：首版升 Minor `v0.2.0`；Canary/FeatureFlag；Prod Deployment 填真實 approvedBy；穩定後才凍 `v1.0.0`。
- **Q5**：先只做 `pr.merge`，`asset.publish` 延後。

## 10. 待決問題（給 Owner，步驟 1 階段）

- **P3-OQ-1**：test/staging repo 的具體位置／名稱？（決定 FR-P3-6 的驗證標的）
- **P3-OQ-2**：真實憑證的具體保管方式（哪個祕密管理服務／環境變數命名）與 token 權限範圍（最小權限）？
- **P3-OQ-3**：正式 repo 的 branch protection／CODEOWNERS 現況與誰是權威核准者？
- **P3-OQ-4**：真實能力開啟的健康指標**閾值**（誤報率、降級率、0 未授權副作用的判準、放量 % 階梯）？
- **P3-OQ-5**：「真實 grant」在正式環境的**簽發者／核准來源**是什麼（誰、用什麼憑證簽發、如何驗證）？
- **P3-OQ-6**：本輪是否要連 `v0.2.0` 的實際發版一起做，還是只到「能力就緒、旗標仍 off」為止？
