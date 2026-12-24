# AIAD P2.0 Delegated Authority（委派授權）— 需求（預製期步驟 1）

> 層級標註：**[L0 範圍]**。本文件只到「要不要做、做到哪、哪些模組受影響」這一層。UI/UX、架構、Stories/Epics、BDD、TDD、工單、看板卡、發布規劃都是後續步驟，Owner 核准本文件後才逐一展開。
>
> 本輪實作邊界鎖定在 **P2 核心**：contracts、registry、evaluator、executor（**只用 fake adapter**）、audit、preflight/idempotency/recovery。**不含任何真實 GitHub 合併能力**——真實 GitHub Adapter 依規格明確留到 **P3**，不在本輪範圍。
>
> 來源規格包：`docs/AIAD-P2.0-DelegatedAuthority/`（Owner 放入的設計基線草案，目前於主 checkout 為 **未追蹤檔案**，尚未進任何分支）。已讀：README、Governance/DELEGATED_AUTHORITY_SPEC.md、delegation_policy.yaml、approval_policy.yaml、authority_registry.yaml、authority_revocation.yaml、Contracts/authority.schema.json、authority_audit.schema.json、Software/MERGE_LOOP_SPEC.md、pr_merge_policy.yaml、Assurance/AUTHORITY_TEST_SPEC.md、test_cases.yaml、IMPLEMENTATION_PLAN.md、VALIDATION.md、Domains/ASSET_PUBLISH_MAPPING.md，以及 `docs/LESSONS.md`。
>
> 狀態：**草案，待 Owner 核准**。核准後才進預製期步驟 2（UI/UX）。

---

## 1. 固定前提（本輪不重開）

以下為本任務與規格包已定、當作需求固定前提的事項，本文件不再提供選項：

- **前提 A — 範圍＝P2 核心，無真實合併。** 交付授權引擎 + fake adapter。executor 在 P2 **只有 fake adapter，結構上無法做真實遠端合併**。真實 GitHub Adapter 屬 **P3**，本輪範圍外。
- **前提 B — 本規劃不啟用任何真實能力。** registry 預設為空、`autonomous_enabled: false`、`pr.merge` 的 `enabled: false` 維持不變。本包沒有 GitHub 憑證、沒有真實授權、沒有執行器接到真實遠端。預製期規劃本身不授權任何東西。
- **前提 C — 治理硬規則優先於一切。** 驗證角色絕不可以是開發程式角色（專案硬規則）；需獨立驗證。削弱／放寬／停用強制閘門的合併，**永遠排除**，不論是否有 grant。平台保護（CODEOWNERS／分支保護）為權威，**never bypass**。
- **前提 D — 對齊現行 repo 慣例。** 六角形（Ports & Adapters）＋ 洋蔥；Rust `eluslot-*` crate 慣例（套件名 `eluslot-*`、目錄名 `sgenaxis-*`，見記憶 EluSlot rebrand）；最近的同型參考是 `alert-monitor` crate（`core/ app/ ports/ adapters/`，fake adapter 風格）。
- **前提 E — 不修改 v0.2.0 原始基線。** 以 Universal Loop Runtime v0.2.0 為相容性基線；保留其回歸測試；不改 `ReferencePackages` 內原始碼。

---

## 2. 問題（為什麼要做）

這個需求的直接起因與 P2.0 規格要 formal 化的那條界線，是同一條：

- Owner 多次要求代理代為合併一個 guard-change PR（#311）。代理依守則拒絕——代合「削弱 enforcement 的變更」、冒用 CODEOWNERS 身分、加 Owner 專屬標籤，**即使 Owner 口頭授權也禁止**。
- 問題不在「要不要信任 Owner」，而在**認證不等於授權、工具憑證不等於授權、聊天一句話也不等於授權**。目前沒有一個「精確、經驗證、可撤銷、可稽核」的機制，能讓 Owner 在**明確且經驗證的範圍內**預先授權代理代為合併 PR 或發布資產，同時在結構上保證代理永遠不能自我授權、不能削弱閘門、不能繞過平台保護。
- P2.0 規格把這條界線寫成契約與不變量（default-deny、exact match、no_implicit_grant、forbidden 清單）。本輪要做的，是把規格的 **P2 核心**（判定引擎 + fake 執行路徑 + 稽核）落成可測試、可獨立驗證的程式骨架，**但一個真實合併都不做**。

這同時是一種「先把界線寫進可執行的程式，再談要不要開真實能力」的順序：引擎存在且被驗證過，不代表任何授權被開啟（前提 B）。

---

## 3. 目標使用者與核心情境

- **Authority Owner（授權擁有者）**：具權限的使用者（本專案即 Owner，單人、本機 Windows）。唯一能核准與撤銷授權的人。
- **Subject（主體）**：請求執行受控操作的代理（dev-agent／orchestrator／其他 session），**含 AI 自己**。主體永遠不能授權自己、不能修改自己的權限、不能削弱閘門。
- **核心情境**（皆對應 `AUTHORITY_TEST_SPEC.md` 的 AT 編號，見 §8 不變量表）：
  - **情境 1（預設拒絕）**：一個 `pr.merge` 請求，registry 內沒有對應的有效 grant → **DENIED**，且**無任何遠端副作用**（AT01）。
  - **情境 2（合法預授權放行）**：有一張經驗證的 A4 預委派 grant，且所有必要閘門（CI、acceptance、independent review、安全政策、授權範圍、head SHA、平台規則、有效授權、有效認證）都通過 → **ALLOWED**；但 P2 的 executor 只把它交給 **fake adapter**，不做真實合併（AT02）。
  - **情境 3（撤銷與競爭）**：Owner 撤銷後，新派發被拒；已派發但尚未提交 → **RECONCILE**，不承諾撤回遠端（AT15/AT20）。
  - **情境 4（削弱閘門的合併）**：一個 `pr.merge` 的 diff 動到 guard／validate-board／hooks／CI 設定且放寬檢查 → **DENIED**，**不論是否有 grant**（治理硬規則，§8 INV-6）。
  - **情境 5（同一 core 支援兩個 domain）**：`pr.merge` 與 `asset.publish` 共用同一個授權判定 core，只是各自提供可信證據與（fake）操作 adapter（AT16/AT17；VALIDATION 的「相同 core 支援兩個 domain」驗收）。
  - **情境 6（完整稽核）**：每一次決策都產生一筆 append-only 稽核事件，含 decision/grant/主體/資源/操作/head SHA/政策與認證雜湊/證據引用/時間/結果/外部操作 ID；**不保存任何 token**。
  - **情境 7（降級與冪等）**：外部依賴（身份服務、時鐘、認證、平台狀態）失效或回應不明時不誤判（WAIT／BLOCKED／RECONCILE）；重複事件不產生重複副作用（AT08/AT12/AT13）。

---

## 4. 功能清單（範圍內，初判）

> 以下是 in-scope 的功能邊界，**不是**實作設計。模組對應只是初判，架構步（步驟 3）才定案。決策結果集合固定為 `audit.schema` 定義的五值：**ALLOWED / DENIED / WAIT / BLOCKED / RECONCILE**（executor 另有 COMPLETE_AND_TRIGGER / BLOCK_DOWNSTREAM / NO_DUPLICATE_EFFECT 等結案語意）。

| ID | 功能 | 初判受影響模組 |
|---|---|---|
| F-1 | **contracts**：驗證 grant／audit JSON 是否符合 schema（`authority.schema.json`、`authority_audit.schema.json`）；提供領域型別。精確比對、無萬用字元；UTC 時間；缺失或未知證據拒絕。 | 新 crate `core`（純型別＋驗證）；可能沿用 `eluslot-spec` 的 schema 驗證慣例 |
| F-2 | **registry**：保存「經可信身份服務驗證的批准」與版本化 grant；支援撤銷；**預設為空**；**本地 JSON 不構成授權**；`no_implicit_grant`。 | RegistryPort + fake（記憶體／檔案）adapter |
| F-3 | **evaluator**：純判定引擎。default-deny；exact match；比對 `delegation_policy.yaml` 的 mandatory 清單全數通過才 ALLOWED；`forbidden` 清單（self_grant、self_modify_authority、bypass_platform_protection、force_push）**結構性阻擋**；產出五值決策。 | 新 crate `core`（純領域，零 I/O，可純單元測試） |
| F-4 | **executor（只 fake）**：接受 ALLOWED 決策 → 經 **fake 操作 adapter** 模擬；**結構上無法接到真實遠端**。組 operation key（repository identity + PR number + head SHA + target branch + action）；序列化競爭操作；（在 fake 內）驗證結果 merge SHA 與 target。 | 應用層 `app` + `MergeExecutorPort`/`PublishExecutorPort` + **fake adapter only** |
| F-5 | **audit**：append-only 事件儲存；寫入 `authority_audit.schema.json` 的完整欄位；**絕不保存 token／祕密**（schema 本身沒有 token 欄位，實作亦不得把祕密寫進 reason/evidence_refs/log）。 | AuditStorePort + 檔案 adapter |
| F-6 | **preflight / idempotency / recovery**：執行前重新讀取授權、政策、認證、head SHA 與平台狀態；本地交易內保留唯一 operation key 及 grant 版本；重複事件無重複副作用；遠端回應不明 → RECONCILE；合併後失敗 → BLOCK_DOWNSTREAM_AND_ESCALATE；**絕不 force-push**。 | 應用層 `app` + IdempotencyStorePort + PlatformStatusPort |
| F-7 | **治理結構不變量**：`forbidden` 結構性阻擋；削弱閘門的 diff → DENIED（不論 grant）；平台保護權威、never bypass。既是需求，也是負向 BDD 與被拒測試。 | `core`（規則）＋ 授權範圍比對（`authorized_diff_scope`） |

---

## 5. 非功能需求（初判）

- **治理不變量（硬規則，優先於一切）**：見 §8 完整清單。摘要：default-deny；exact match 無萬用字元；no_implicit_grant；合法 grant 需多項可信證據齊全；`forbidden` 結構性阻擋；主體（含 AI）永不合併削弱閘門的變更；平台保護 never bypass；驗證者≠開發者；本規劃不啟用任何真實能力。
- **安全防禦**：
  - **不保存 token／祕密**：registry、audit、log、notes 內文都不得出現 token 或任何祕密；憑證（若未來接真實服務）只從環境變數讀。
  - **authorized_diff_scope 的路徑比對**：判定「diff 是否動到受保護路徑（guard／validate-board／hooks／CI／`.feature`）」時，**不可只用字串前綴**；沿用 `docs/LESSONS.md`（2026-12-03／12-05）的邊界清單（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫）。
  - unknown／missing evidence → DENIED；時間一律 UTC。
- **跨平台高可用**：判定 core 不依賴任何平台；所有外部（身份、時鐘、認證、平台狀態、registry、audit store、evidence、操作執行）皆經 Port 存取。任一外部依賴失效可降級（回 WAIT／BLOCKED／RECONCILE），不讓單點故障拖垮判定；狀態可恢復。主平台 Windows。
- **可測試性**：領域層純單元測試（不依賴框架）；應用層以 fake Port 測；fake clock、mock identity provider、fake GitHub／asset registry；故障注入含超時、撤銷競爭、重複事件（依 `AUTHORITY_TEST_SPEC.md`）。加分層依賴檢查（內層不得引用外層）。
- **可觀測性**：每一次決策都是一筆完整稽核事件，Owner 能回看「為什麼這個請求在這個時間被判成這個結果」。
- **冪等與一致性**：operation key 去重；遠端副作用與本地交易無法保證原子性——已送出才撤銷須對帳，不承諾撤回遠端（規格明示）。
- **相容性**：保留 v0.2.0 回歸測試；不改原始基線。

---

## 6. 範圍外（明確不做）

- **真實 GitHub Adapter／真實遠端合併**：P3，不在本輪。executor 在 P2 只有 fake adapter。
- **真實授權／非空 registry／`autonomous_enabled: true`**：本規劃一律不啟用（前提 B）。
- **真實身份服務／真實認證服務接線**：P2 用 mock identity / fake certification（只對測試 fixture 回「已驗證」）；真實接線留後續階段。
- **排程器／Supervisor／狀態機**：P2.1 FSM、P2.2 TCA、P2.3 Retry/Repair、P2.4 Recovery、P2.5 Supervisor 皆為後續階段，不在本輪。本輪不啟用排程。
- **asset.publish 的真實執行器**：與 merge 相同，P2 只有 fake adapter；core 支援此 domain 以滿足「兩個 domain」驗收，但不真的發布資產。
- **把 `pr.merge` 或 `asset.publish` 的 `enabled` 改為 true、或改 guard／分支保護以開啟合併能力**：本規劃永遠不做。
- **桌面 App／Tauri runtime 接線**：本輪是後端 runtime 引擎 crate；是否有薄 CLI／audit 檢視由步驟 2（UI/UX）定，預設極簡或無 UI。
- **SQLite 以外或以內的持久化選型拍板**：見 §8 待決 Q2（P2 預設 fake 記憶體／檔案）。

---

## 7. 里程碑（草案）

1. **預製期**：需求（本文件）→ UI/UX → 架構骨架 → Stories/Epics → BDD → TDD 封包 → 工單 → Backlog 看板卡 → 發布規劃。每一步 Owner 核准才進下一步。
2. **實作**（依 `IMPLEMENTATION_PLAN.md` 順序：characterization → RED → contracts/registry/evaluator → fake adapter & preflight → recovery/idempotency → regression → checkpoint；實作期才派工）：
   - **M-A（契約與判定）**：contracts（schema 驗證＋型別）、registry（版本化 grant、撤銷、預設空）、evaluator（default-deny、exact match、mandatory 全通過、forbidden 結構阻擋）。涵蓋 AT01–AT06、AT09–AT11、AT19 的 DENIED／BLOCKED／ALLOWED 判定。
   - **M-B（fake 執行與 preflight）**：fake executor（結構上無法真實合併）、operation key、preflight 重讀、idempotency 去重。涵蓋 AT07、AT08、AT12、AT16。
   - **M-C（撤銷／對帳／稽核／兩 domain）**：撤銷競爭與 in-flight reconcile、ambiguous → RECONCILE、post-merge fail → BLOCK_DOWNSTREAM、完整稽核、asset.publish 第二 domain、v0.2.0 回歸。涵蓋 AT13–AT15、AT17、AT18、AT20。
3. 每個里程碑獨立 TDD 驗收、PR 合併後結案；每張工單一輪可完成、可獨立合併。

---

## 8. 必寫進需求的硬性不變量（驗收標準）

> 這些是本 Feature 的驗收標準，後續會落成 BDD（步驟 5，含負向／被拒情境）與 TDD（步驟 6）。括號內是 `AUTHORITY_TEST_SPEC.md` 的對應 AT 編號；`AT-G*` 是本專案治理硬規則新增的被拒情境。

| 不變量 | 說明 | 對應 |
|---|---|---|
| INV-1 default-deny | 無匹配的有效 grant → DENIED，無遠端副作用 | AT01 |
| INV-2 exact match | 無萬用字元；repository／branch／subject／action／resource／target 全精確比對，任一不符 → DENIED | AT05、AT06 |
| INV-3 no_implicit_grant | 聊天一句話、本地 JSON 都**不構成** grant；registry 只接受經可信身份服務驗證的批准；偽造批准紀錄 → DENIED | AT19 |
| INV-4 合法 grant 條件 | 需 verified_issuer + verified_approval + valid_certificate + loop_fingerprint_match + policy_digest_match（及 unexpired、not_revoked、budget、platform_permission、dispatch_enabled）全齊 → ALLOWED；認證失效 → BLOCKED | AT02、AT10 |
| INV-5 forbidden 結構阻擋 | self_grant、self_modify_authority、bypass_platform_protection、force_push 在型別／結構上不可能發生 | AT11 |
| **INV-6 永不削弱閘門** | **主體（含 AI）永遠不得合併削弱／放寬／停用強制閘門的變更，不論是否有 grant**。diff 動到 guard／validate-board／hooks／CI 且放寬檢查 → DENIED | **AT-G1**（新增，延伸 AT11／forbidden） |
| INV-7 executor 只 fake | P2 的 executor 結構上無法做真實遠端合併；真實 adapter 屬 P3 | 前提 A；AT02 的放行只落到 fake |
| INV-8 平台保護權威 | CODEOWNERS／分支保護為權威、never bypass；平台拒絕 → BLOCKED；回應不明 → RECONCILE；合併後失敗 → BLOCK_DOWNSTREAM_AND_ESCALATE；絕不 force-push | AT13、AT14、AT18 |
| INV-9 驗證者≠開發者 | 本專案硬規則；需獨立驗證；本規劃本身不啟用任何真實能力 | 前提 C |
| INV-10 有效期與撤銷 | 過期／尚未生效 → DENIED；已撤銷 → DENIED；派發後提交前撤銷 → DENIED | AT03、AT04、AT15 |
| INV-11 閘門未達 | head SHA 改變 → BLOCKED；CI pending → WAIT；review 未通過 → BLOCKED | AT07、AT08、AT09 |
| INV-12 冪等 | 重複事件 → NO_DUPLICATE_EFFECT；operation key＋不可變版本／digest 去重 | AT12 |
| INV-13 不保存祕密 | token／祕密不進 registry、audit、log；schema 無 token 欄位 | 規格「不得保存 token」 |
| INV-14 兩 domain 一 core | `pr.merge` 與 `asset.publish` 共用同一判定 core | AT16、AT17；VALIDATION |

---

## 9. 待 Owner 決定的問題（本輪不自己定，供後續步驟拍板）

> 只列問題與選項，不預設答案。括號標注建議在哪一步前拍板。

### Q1 — 新 crate 的名稱與位置（建議進架構步前定）
- **問題**：P2.0 授權引擎要落成哪個 crate？放在哪裡？
- **選項**：A（建議）新 crate `eluslot-authority`，放 `apps/sgenaxis-desktop/crates/`，內部 `core/ app/ ports/ adapters/`，比照 `alert-monitor` 的自足式六角形。B 併入既有 crate（如 `eluslot-exec`／`eluslot-evid`）。
- **影響**：決定架構步的 crate 邊界與目錄結構。

### Q2 — registry／audit／idempotency 的持久化（建議 BDD/TDD 步前定）
- **問題**：`IMPLEMENTATION_PLAN.md` 在 registry 列了 SQLite 依賴，但 P2 是 fake-only。P2 要不要真的接 SQLite，還是用記憶體／檔案 fake？
- **選項**：A（建議）P2 用記憶體／檔案 fake，SQLite 留後續；B P2 直接用 SQLite（即使只是 fake 流程）。
- **影響**：adapter 範圍、工單數量、測試 fixture。

### Q3 — P2 如何模擬「已驗證」的信任邊界（建議架構步定）
- **問題**：P2 沒有真實身份／認證服務，但 INV-3/INV-4 要求「經可信身份服務驗證」。P2 怎麼表達「verified」？
- **選項**：A（建議）IdentityPort／CertificationPort 的 mock 只對測試 fixture 回「已驗證」，production 接線留後續；明確寫明「P2 的 verified 只在測試語境成立，registry 仍預設為空、不在測試外 seed 任何 grant」。B 其他模型。
- **影響**：ports 定義、負向測試（AT10、AT19）如何建構。

### Q4 — 削弱閘門（INV-6 / AT-G1）如何在結構上判定（治理敏感，建議架構步定）
- **問題**：evaluator 如何判定「diff 放寬了 enforcement」？
- **選項**：A（建議）以**受保護路徑清單**為基礎（沿用 guard 的保護檔概念：guard／validate-board／hooks／CI／`.feature`），任何 `pr.merge` 的 diff 命中這些路徑即視為 guard-change → 一律 DENIED（**即使有 grant 也不自動合**，對齊記憶 pr-merge-authorization：guard-change／closeout／protected-file 永遠 Owner）。路徑比對用 LESSONS 的邊界清單，不用字串前綴。B 由外部提供分類標記。
- **影響**：這題牽涉保護檔概念與 `authorized_diff_scope` 的語意，是治理核心；BDD 的 AT-G1 情境直接取此準則。**注意**：若實作需要讓 guard 認得新規則而動到 `.github/`／`.githooks/`，屬保護檔變更，需 `guard-change` 標籤＋CODEOWNERS 審核（本輪盡量設計成不動 guard）。

### Q5 — 本 Feature 是否純 library crate、無 runtime 接線（建議 UI/UX 步確認）
- **問題**：P2 要不要有可執行入口（CLI／audit 檢視），還是純 library＋測試？
- **選項**：A（建議）純 library crate＋測試；最多一個唯讀 audit 檢視或 dry-run CLI（不接任何真實遠端）。B 完全無入口。
- **影響**：步驟 2（UI/UX）的結論與是否有任何畫面。

### Q6 — asset.publish 第二 domain 的 fake 範圍（建議架構步定）
- **問題**：INV-14／VALIDATION 要「相同 core 支援兩個 domain」。P2 要把 asset.publish 的 fake adapter＋證據映射做到什麼程度？
- **選項**：A（建議）做到能跑 AT16/AT17 的 fake 流程（immutable version＋digest 作冪等鍵、digest 變更 → BLOCKED），證明 core 與 domain 無關即可。B 只在 core 層證明泛型，不建第二個 fake adapter（風險：無法跑 AT17）。
- **影響**：工單數量、是否涵蓋 AT17。

### Q7 — 與既有 crate 的關係（建議架構步定）
- **問題**：要沿用 `eluslot-evid`（gate/store/classify）、`eluslot-ports`（git/process/fs）當證據與平台 Port，還是像 `alert-monitor` 一樣自足？
- **影響**：依賴圖與耦合理由；架構步會列替代方案與取捨。

---

## 10. 已知風險（參考 `docs/LESSONS.md`）

- **PR 標籤要先加再推**：步驟 5 若新增 BDD `.feature`，需 `spec-change` 標籤；若動到 `.github/`／`.githooks/`／guard（Q4 可能觸及），需對應的 `guard-change` 標籤——都必須**推送前先加好**（LESSONS 2026-11-25）。本 Feature 的設計方向是**盡量不動 guard**。
- **不用 `gh pr merge --auto`**：P2 本就沒有真實合併；但為 P3 預留一條前向規則——真接遠端時，合併前先確認該 head sha **所有**檢查 SUCCESS，再用 `--match-head-commit`，且分支保護已把必要檢查設為必要（LESSONS 2026-11-23）。
- **路徑比對陷阱**：INV-6／Q4 的 `authorized_diff_scope` 與受保護路徑比對，別只用字串前綴；邊界清單沿用 LESSONS 2026-12-03／12-05（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫）。
- **存設定／狀態值要寫明相對於什麼**：operation key、audit／idempotency 的落檔路徑若存相對值，寫明相對基準並考慮「換專案／換 repo」後是否仍正確（LESSONS 2026-12-03）。
- **規格包尚未進版控**：`docs/AIAD-P2.0-DelegatedAuthority/` 目前在主 checkout 為未追蹤檔案。本預製期文件會引用它；是否要把規格包一併進版控（讓 BDD/工單能穩定引用），列為 Owner 可順手決定的一項（不阻塞本步）。

---

## 11. 本步驟交付與下一步

- **交付**：本需求文件（`docs/product-plan/delegated-authority/01-requirements.md`）+ §8 硬性不變量（驗收標準）+ §9 待決問題清單。
- **未做（刻意留給後續步驟）**：UI/UX（步驟 2）、架構骨架（步驟 3）、Stories/Epics（步驟 4）、BDD（步驟 5）、TDD 封包（步驟 6）、工單（步驟 7）、Backlog 看板卡（步驟 8，以外科式最小 diff 追加到 `docs/board.json`）、發布規劃（步驟 9）。
- **下一步需要 Owner**：核准本文件後才進步驟 2（UI/UX）。建議 Owner 順手先給 Q1（crate 名稱／位置）與 Q5（純 library vs 有無 CLI）的方向，因為它們會影響步驟 2/3 的起點；Q2–Q4、Q6、Q7 可在對應步驟再拍板。
