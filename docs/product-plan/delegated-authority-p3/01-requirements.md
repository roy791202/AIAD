# AIAD P3.0 Delegated Authority — 需求與規劃（預製期步驟 1）

> **層級：[L0 範圍／需求]**。本步只談需求、情境、非功能需求、不變量、範圍外、里程碑、待決。不含 L1 架構、L2 介面、L3 實作。
> **狀態（2026-12-25）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；OQ-4 數值與開工前的其他待決事項見 [09](09-open-decisions.md)。
> **既定前提**：承接 P2.0 的 ports 與不變量設計；L0 決策 Q1–Q5（Owner 2026-12-24 核准，見 §9）。**P2 的 13 張 PD-DA 實作工單與稽核補強都已完成並合併（2026-12-25），P3 的實作前置已滿足；各工單自己的前置見 07。**

## 1. 背景與目標

P2.0 規劃的是惰性核心引擎（`eluslot-authority`，fake-only，結構上到不了真實遠端）。**P3 的唯一目標：把 P2 判定為 ALLOWED 的動作，透過「真實 adapter」實際執行，並以真實憑證與真實平台保護為權威。**

- **只換最外層 adapter 與能力開關的真實條件**；判定邏輯、ports 介面、不變量**沿用 P2 的設計，不重寫、不鬆動**。
- **唯一的結構性放寬**：P2 的 adapter 因為全是 fake，分層測試禁止 adapter 使用 net/process；P3 的真實 GitHub adapter 必須能跑 `gh`／連網，因此需要**窄幅放寬「adapter 可用 process/net」**。這是與 P2 的一處明確矛盾；**Owner 2026-12-24 已決＝選 b（只經注入 `CommandRunner`／`HttpClient` seam，見 §9／§10 P3-OQ-7）**，不是默默沿用。
- 本輪依 Q5 **只做 `pr.merge`**（接真實 GitHub）；`asset.publish` 的真實化延後獨立切片。
- 依 Q1 **先對 test/staging repo 驗證**，再把旗標指向正式 repo。

## 2. 目標使用者／actors

- **Owner／核准者**：提供並保管真實憑證、設定真實 repo 的保護規則（ruleset／branch protection、必要檢查、審查者）、於關卡核准開啟真實能力。
- **AI 開發／流程（subject）**：在既有授權邊界內請求 `pr.merge`；**永不**能自我授權、繞過閘門或強推。
- **獨立驗證者**（verifier≠developer）：對真實 adapter 做整合驗收。
- **引擎本身**：判定（P2）＋經真實 adapter 執行（P3）＋寫稽核。
- 非目標：終端使用者。維持 headless（除非真實運維需要最小操作面，另行提需求）。

## 3. 核心情境（真實版；延續 P2，但對真實系統）

- **CS-P3-1 真實合併（happy path）**：合法 grant＋所有閘門通過＋preflight 一致 → 經真實 GitHub adapter 實際合併該 PR → COMPLETE_AND_TRIGGER；稽核記真實 operation id；無越權副作用。
- **CS-P3-2 削弱閘門（AT-G1，真實）**：diff 觸及**受保護路徑**→ **DENIED，不論有無 grant**，真實 adapter 不被呼叫。受保護路徑至少含：`.github/`（CI/workflows/ruleset）、guard（`.github/ai-dev-guard/`、`.ai-hooks/`、`.githooks/`）、`validate-board`、`docs/bdd/*.feature`、`docs/board.json`（**待 Owner 決定是否列入**，現行程式沒有列入，見 [09 §6](09-open-decisions.md)）、**授權政策／登錄設定（delegation/approval/registry/revocation policy、`pr_merge_policy`）**、以及**引擎自身原始碼（repo 根起算 `apps/sgenaxis-desktop/crates/authority/`）**。（引擎不得合併一個會改自己授權邏輯的 PR。）受保護路徑清單是**外部傳入 `diff_scope` 的資料**（沿用 P2，`core` 不需改），比對用 LESSONS 邊界語意，並涵蓋**改名／搬移後的舊路徑**（舊路徑由讀取 adapter 提供，避免以舊路徑繞過）。**受保護路徑清單檔與 repo 白名單設定檔本身亦列入受保護路徑**；且清單／白名單一律**從可信 base（如目標分支）讀取，絕不採用 PR 自帶的版本**（否則 PR 可改清單放行自己）。另外，自動合併只限改動全部在 `apps/`、`docs/` 的 PR，其餘由 Owner 手動合併（Owner 2026-12-25；P2 core 已實作）。
- **CS-P3-3 真實平台拒絕**：真實 ruleset／branch protection／審查要求拒絕 → BLOCKED；平台權威、**永不繞過、永不 force-push**。
- **CS-P3-4 真實降級／逾時**：真實 GitHub API 不可用／逾時 → 永不 ALLOWED；WAIT 或 BLOCKED；有逾時、退避；**合併寫入不自動重試**（見 CS-P3-5／INV-P3-13）。
- **CS-P3-5 送出後撤銷／回應不明／回應遺失**：已送出的真實合併請求遇撤銷、回應不明或回應遺失 → **RECONCILE**（查真實權威 PR 狀態、**絕不盲目重試合併寫入**、不承諾撤回）。
- **CS-P3-6 post-merge 失敗**：真實合併後驗證失敗 → **BLOCK_DOWNSTREAM_AND_ESCALATE**；下游不放行、另啟恢復、**不 force-push**。
- **CS-P3-7 冪等重放（真實）**：同 operation key 的重複事件 → NO_DUPLICATE_EFFECT；真實 adapter 不再呼叫。冪等紀錄的持久化後端見 §10 P3-OQ-8。
- **CS-P3-8 祕密不外洩**：全程 token／憑證／approval_ref **不進** repo、board、audit free-text、log、錯誤訊息。
- **CS-P3-9 標的 repo 白名單**：合併標的 repo 不在允許清單 → 拒絕（不合併）；預設**只有 test/staging repo**，正式 repo 須 Owner 於 Prod 關卡明確加入。
- **CS-P3-10 真實 CLI 不留繞過面**：真實 GitHub adapter 只能跑**白名單指令集**（合併／只讀），**禁止** `gh ... --admin`、禁止任意 `gh api` 寫入動詞（POST/PUT/PATCH/DELETE）、禁止 force；token 為最小權限、測試與正式 token 分開。

## 4. 功能需求（FR）

- **FR-P3-1**：真實 GitHub 平台讀取 adapter（PR 狀態、CI 檢查、review、保護規則），取代 P2 的 fake 狀態來源；**證據須綁定被判定的那個 head**（見 INV-P3-14）。
- **FR-P3-2**：真實 GitHub 合併執行器 adapter，取代 `FakeMergeExecutor`；行為對齊 P2 的 preflight／operation key／冪等／post-merge 契約；合併呼叫須帶 expected head（match-head）。
- **FR-P3-3**：真實授權來源 adapter（registry／identity／certification），取代空 registry／mock；真實 grant 登錄與撤銷。
- **FR-P3-4**：能力開關（`pr_merge_policy.enabled`）之真實開啟，受關卡（Owner＋健康指標）約束；預設仍 off。
- **FR-P3-5**：憑證載入機制——執行時從安全來源（環境變數／祕密管理）讀取，絕不落地明文；token 最小權限、測試／正式分開。
- **FR-P3-6**：真實整合測試對 **test/staging repo**（Q1），含真實失敗情境與降級；預設 `#[ignore]`；在本機或 CI 啟用待 Owner 決定（D-P3-13）。
- **FR-P3-7**：發版產物——CHANGELOG、升版（`v0.2.0`）、真實能力的 Prod Deployment 卡（含真實 `approvedBy`）。
- **FR-P3-8**：**標的 repo 白名單機制**——執行時檢查合併標的是否在允許清單，預設只含 test/staging repo；不在清單即拒絕。**白名單設定檔與受保護路徑清單檔本身受保護，且一律從可信 base 讀取（不採 PR 自帶版本）。**
- **FR-P3-9**：**真實 CLI 指令白名單**——GitHub adapter 僅能組出白名單內的合併／只讀指令；源碼掃描阻擋 `--admin`、`gh api` 寫入、force；token 權限過大（含 admin）即拒絕。

## 5. 非功能需求（NFR）

- **平台**：Windows 開發；真實 adapter 經 `gh`／GitHub API；沿用 P2 crate（Rust，edition 2021）。
- **安全（重點）**：祕密零入庫／零入 log／零入 audit free-text；**token 最小權限、測試／正式分開、權限過大即拒絕**；真實平台保護為唯一權威，程式**不得**提供任何繞過或 force-push 路徑（型別＋分層＋源碼掃描釘死，延續 P2）；**真實 CLI 僅白名單指令，禁 `--admin`／`gh api` 寫入**；**合併標的受白名單限制（預設 test-only）**；請求文字一律當資料不當指令。
- **可用性／容錯**：真實遠端逾時、退避；單點（GitHub）失效時降級為 WAIT/BLOCKED，狀態可恢復；**合併寫入一律不自動重試——回應遺失／不明一律走 RECONCILE**（與 P2 S-DA-06-3 一致），不盲目重試造成重複合併。
- **一致性／併發**：同 operation key 串行化、冪等；preflight 重讀 head，變更即 BLOCKED；合併呼叫帶 expected head，merge 當下 head 已前進則平台 match-head 失敗→不合併；送出後以真實 PR 狀態為權威對帳。
- **可觀測性**：每次決策與執行一筆完整稽核（無祕密）；真實 adapter 的失敗／降級可觀測；健康指標（見里程碑 P3-E）。
- **效能**：單次評估＋執行在合理延遲內（真實 API 往返為主要成本）；非高併發場景。
- **讀寫比例**：以「判定（多）＋實際合併（少、受關卡）」為主；真實寫入動作稀少且每次受授權。

## 6. 不變量（硬性；延續 P2，P3 使其對真實系統成立）

延續並**據實擴充** P2 的 INV-1..14＋AT-G1（見 `docs/product-plan/delegated-authority/01-requirements.md`）。P3 新增/強化：

- **INV-P3-1 default-deny（真實）**：真實 registry 為空或無匹配 → DENIED。
- **INV-P3-2 合法 grant 條件不變**：真實合併仍需 verified_issuer＋verified_approval＋valid_certificate＋loop_fingerprint_match＋policy_digest_match；聊天句子或本地 JSON 不構成 grant（no_implicit_grant）。
- **INV-P3-3 forbidden 結構性封鎖**：self_grant／self_modify_authority／bypass_platform_protection／force_push 在真實 adapter 層同樣**不可表達**。
- **INV-P3-4 AT-G1 恆 DENIED**：觸及受保護路徑（見 CS-P3-2，含授權政策/登錄設定與引擎自身原始碼）的 diff，有無 grant 都 DENIED，真實合併不執行。
- **INV-P3-5 平台保護權威、永不繞過、永不 force-push**：真實保護規則為權威；不明→RECONCILE；post-merge 失敗→BLOCK_DOWNSTREAM_AND_ESCALATE。
- **INV-P3-6 只換 adapter、不新增繞過**：P3 僅以真實 adapter 取代 fake；**不得**修改 ports／core 的介面，不得新增任何可繞過閘門／自我授權／強推的方法（型別＋分層＋源碼掃描驗證）。（分層測試對 adapter 的 net/process 放寬見 §1／P3-OQ-7，為唯一且窄幅的例外。）
- **INV-P3-7 祕密永不落地**：token／憑證／approval_ref 不進 repo／board／audit free-text／log／錯誤訊息。
- **INV-P3-8 autonomous 維持 off**：A5 自主本輪不建、不啟。
- **INV-P3-9 verifier≠developer**：真實 adapter 的驗收由獨立驗證者執行。
- **INV-P3-10 test-repo-first**：真實合併先對 test/staging repo 驗綠，才指向正式 repo。
- **INV-P3-11 標的 repo 白名單**：合併標的不在允許清單即拒絕；預設只含 test/staging repo（FR-P3-8／CS-P3-9）。
- **INV-P3-15 設定檔自我保護＋可信 base**：受保護路徑清單檔與 repo 白名單設定檔本身屬受保護路徑；兩者一律從**可信 base 讀取**，絕不採用 PR 自帶版本（防以改清單繞過）。改名／搬移後的舊路徑由讀取 adapter 提供並一併比對。
- **INV-P3-12 真實 CLI 窄指令**：GitHub adapter 僅能組白名單指令；源碼掃描阻擋 `--admin`、`gh api` 寫入動詞、force；token 權限過大即拒絕、測試／正式分開（FR-P3-9／CS-P3-10）。
- **INV-P3-13 合併寫入不重試**：任何真實合併寫入一律不自動重試；回應遺失／不明→RECONCILE（NFR 可用性；與 P2 S-DA-06-3 一致）。
- **INV-P3-14 證據綁定 head**：review／CI／保護狀態等證據必須綁定被判定與將被合併的那個 head；證據對不上 head 不算滿足；變更檔案清單讀取不完整→不視為安全（fail-safe，非 ALLOWED）。`ci`、`security` 另需驗證 App 對該 head 的確認（Owner 2026-12-26 決定，[09 §2](09-open-decisions.md)）。

> 以上每條都要在步驟 5（BDD）寫成可觀察情境（含負向），步驟 6（TDD）寫成測試；結構性保證走型別層＋源碼掃描，不靠執行期斷言。

## 7. 範圍外（明確不做）

- **A5 autonomous**（延後，Q2）。
- **`asset.publish` 真實化**（延後獨立切片，Q5）。
- **修改 guard／validate-board／hooks／CI／ruleset／分支保護**（動它們需 guard-change 標籤＋Owner 審查，非本案目的）。
- **任何新繞過路徑**、任何 force-push 能力、任何 `gh --admin`／`gh api` 寫入。
- **UI**（維持 headless，除非真實運維需要最小面另提）。
- **修改 P2 ports／core 的介面**（P3 只加 adapter；唯一窄放寬是 adapter 的 net/process 分層規則，見 P3-OQ-7）。

## 8. 里程碑（依 Q5，本輪聚焦 pr.merge）

- **P3-A 真實平台讀取**（只讀；證據綁 head）。
- **P3-B 真實合併執行器**（preflight／expected head／operation key／冪等／不重試／post-merge／平台權威）。
- **P3-C 真實授權來源**（registry／identity／certification／撤銷）。
- **P3-E 能力解鎖與發版**（旗標關卡、標的白名單、健康指標、v0.2.0、Canary/FeatureFlag、Prod Deployment 真實 approvedBy）。
- **（P3-D 真實 asset.publish：延後，不在本輪。）**

## 9. 既定前提（L0 決策，Owner 2026-12-24 核准）＋實作前置

- **Q1**：先 test/staging repo → 再正式 repo。
- **Q2**：autonomous(A5) 延後、維持 off、不建路徑。
- **Q3**：憑證不入庫，走環境變數＋平台祕密管理；token/approval_ref 不落地明文。
- **Q4**：首版升 Minor `v0.2.0`；Canary/FeatureFlag；Prod Deployment 填真實 approvedBy；穩定後才凍 `v1.0.0`。
- **Q5**：先只做 `pr.merge`，`asset.publish` 延後。

**實作前置**：P2 的 13 張 PD-DA 工單實作完成並獨立驗證 → **已滿足（2026-12-25）**。P3 各工單另有自己的前置與待決事項，見 07 與 [09](09-open-decisions.md)。

**P3-OQ-1~8 決議（Owner 2026-12-24 經協調 session 全數採納建議）**：
- **OQ-1**：test repo＝**免費組織下專用的拋棄式公開 repo**，白名單預設只含它（Owner 2026-12-26 改定，原為 private repo）。因為公開，**只放假內容**，不放任何祕密或正式程式。
- **OQ-2**：**環境變數注入**；fine-grained token 只授權 sandbox（OQ-1 的測試 repo）、**無 admin**；正式 token 另開、另命名。
- **OQ-3**：**Prod 關卡前**收緊 main ruleset 並加 CODEOWNERS，權威核准者＝**Owner**。
- **OQ-4**：硬閘＝**0 未授權副作用**；放量 test→canary→5/50/100%。**具體誤報率數值待 Owner 填，本輪不自填**。原寫「Prod 前」，但階段 0.5、1 的關卡就要用；期限待 Owner 決定（D-P3-11，提議進入正式 repo 前，並同步改 08 的關卡）。
- **OQ-5**：正式 grant 簽發者＝**Owner**；test 期先重用平台身分＋certification 驗 actor。如何證明尚待 Owner 決定（D-P3-8，[09 §5](09-open-decisions.md)）。
- **OQ-6**：本輪止於「能力就緒、旗標 off」，**不發 v0.2.0**；發版留獨立 PR（T16）。
- **OQ-7**：net/process 窄放寬＝**選 b**，只經注入的 `CommandRunner`／`HttpClient` seam。採 `gh` 時 `HttpClient` 只有介面與 fake，不做真的；真正啟動 `gh` 的程式放在組裝 crate 再注入（D-P3-6，Owner 已決（2026-12-25））。
- **OQ-8**：test 期冪等/登錄＝**檔案式持久化、過 port**（跨重啟成立）；DB 後換。
- **不在本授權內（只寫文件，執行前另請 Owner；token 由 Owner 自建）**：實際建立 test repo、建立/處理任何 token、改 main ruleset、加 CODEOWNERS 檔。

## 10. 待決問題（給 Owner，步驟 1 階段）

> **全數已決（Owner 2026-12-24，見 §9 決議）**；以下保留題目脈絡。OQ-4 的具體誤報率數值仍待補；後續新發現的待決事項在 [09 §0](09-open-decisions.md)。

- **P3-OQ-1**：test/staging repo 的具體位置／名稱？（決定 FR-P3-6 的驗證標的與 FR-P3-8 白名單預設值）
- **P3-OQ-2**：真實憑證的具體保管方式（哪個祕密管理服務／環境變數命名）與 token 權限範圍（最小權限）、測試／正式 token 如何分開？
- **P3-OQ-3**：正式 repo 的保護現況與權威核准者？**（現況查核：main 目前有 ruleset `main-stage1-basic-protection`，必要檢查＝`tests`／`lint + test subset`／`rust-windows`／`guard`（2026-12-25 查核）、required approving reviews＝0、不要求 code-owner；repo 無 CODEOWNERS 檔。P3 正式開真實合併前，Owner 須決定是否收緊 ruleset／加 CODEOWNERS，以及誰是權威核准者。）**
- **P3-OQ-4**：真實能力開啟的健康指標**閾值**（誤報率、降級率、0 未授權副作用的判準、放量 % 階梯）？
- **P3-OQ-5**：「真實 grant」在正式環境的**簽發者／核准來源**是什麼（誰、用什麼憑證簽發、如何驗證）？
- **P3-OQ-6**：本輪是否要連 `v0.2.0` 的實際發版一起做，還是只到「能力就緒、旗標仍 off」為止？
- **P3-OQ-7（新）**：P2 的分層測試禁止 adapter 使用 net/process（P2 adapters 全 fake）；P3 真實 GitHub adapter 需要 process/net。**建議的窄放寬**：僅允許 `adapters/github` 使用 process（跑 `gh`），其餘 adapter 仍禁；或改以「只允許經注入的 CommandRunner/HttpClient seam」通過分層檢查。請 Owner 選定放寬方式與範圍。
- **P3-OQ-8（新）**：冪等紀錄與授權登錄的**持久化後端**（記憶體／檔案／其他）？跨重啟的冪等保證需要持久化；本輪定或延後？
