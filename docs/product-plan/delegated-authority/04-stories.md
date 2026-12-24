# AIAD P2.0 Delegated Authority — 工作層級（預製期步驟 4）

> 層級標註：**[L0 範圍 → 工作層級]**。本文件把需求切成 Epic → Feature → User Story（使用者視角、估 Story Point），對應模組/層級。**不寫** BDD 情境（步驟 5）、TDD（步驟 6）、Task 工時（步驟 7）、看板卡（步驟 8）、程式碼。
>
> 依據：[01-requirements.md](01-requirements.md)、[02-ui-ux.md](02-ui-ux.md)、[03-architecture.md](03-architecture.md)（Owner 2026-12-21/22 皆核准；Q1=crate `eluslot-authority`、Q2=記憶體+檔案 audit、Q3=Identity/Certification fake 只對 fixture 回 verified、Q4=純 core 規則不改 guard、Q5=純 library、Q6=建 FakePublishExecutor 跑 AT16/AT17、Q7=自足零相依）。狀態：**草案，待 Owner 核准**。

## 1. 上層歸屬（Epic / Feature）

- **Feature（本案）**：P2.0 Delegated Authority — P2 核心授權引擎（fake-only，無真實合併）。
- **看板沒有 Feature 層**（`board.json` 只有 Epic → Story → Task）。所以在看板上，這個 Feature 用**一張 Epic**承載，Story 直接掛其下。
- **Epic 歸屬（需 Owner 點頭，見 §6 OQ-Epic）**：已查 `docs/board.json` 現有 **22 張 Epic**，與授權／P2／合併相關的只有 `EPIC-ALERT-MONITOR`（告警監控，主題不同）；**沒有**任何「委派授權」主題的 Epic。
  - **選項 A（建議）**：新開一張 Epic `EPIC-P2-DELAUTH`「P2.0 Delegated Authority：委派授權核心引擎（P2，fake-only，不啟用真實合併）」，本案 Story 掛其下。
  - **選項 B**：掛在既有的某張 meta 協調 Epic 底下（缺點：主題不符，且會淹沒在其他卡裡）。
- 本文件不建任何卡（看板卡是步驟 8，且以外科式最小 diff 追加）；此處只規劃層級。

## 2. Stories（對齊里程碑 M-A→M-B→M-C）

> SP 為估算（Fibonacci）。每張 Story 設計成一個 Sprint 內可完成、交付一個可觀察的 Owner 價值。**使用者**多為 Authority Owner；「主體（含 AI）」是被引擎判定與執行的對象。

### S-DA-01：可編譯空殼 + 契約型別 + default-deny 基線（M-A 起點）

- **使用者故事**：身為 Owner，我想要一個可編譯的 `eluslot-authority` crate 空殼，內含 grant／audit 契約型別與 schema 驗證，而且在 registry 為空（P2 預設）時，**任何** `pr.merge` 請求都被判 `DENIED`（default-deny）並留一筆稽核，這樣引擎的預設狀態就是「什麼都沒授權」，且「core 不碰 I/O」由測試強制。
- **Story Point**：5
- **涵蓋需求／不變量**：F-1（contracts）、F-3（evaluator 的 default-deny 部分）、F-5（audit append）、INV-1（default-deny）、INV-13（稽核不含祕密）、分層依賴
- **對應 UI 狀態**（02）：S0（空即拒）、S2（DENIED 稽核樣貌）
- **模組與層級**（03）：
  - 領域：`core/contracts`（型別＋schema 驗證）、`core/evaluator`（default-deny 骨架）
  - 輸出埠：`ports/`（全部宣告，契約齊）、AuditStorePort
  - adapter：InMemoryRegistry（空）、FileAuditStore（append-only）
  - 測試：`tests/layering.rs`（core 不得 import adapters/app/ports/std::fs/net/process；ports 不得 import adapters/app/net/process/fs）
- **相依**：無（起點；架構 §9 的「可編譯 Rust 空殼」是本 Story 第一張 Task）
- **範圍外**：完整 mandatory 判定（S-02）、AT-G1（S-03）、executor（S-04）

### S-DA-02：完整 evaluator — 精確比對、必要閘門、有效期/撤銷、forbidden 結構阻擋（M-A 核心）

- **使用者故事**：身為 Owner，我想要 evaluator **精確比對** grant（repository／branch／subject／action／resource／target，**無萬用字元**），檢查所有必要證據（`verified_issuer`／`verified_approval`／`valid_certificate`／`loop_fingerprint_match`／`policy_digest_match` 等）全通過才 `ALLOWED`；過期／尚未生效／已撤銷／偽造批准／認證失效／review 未過／CI pending／head SHA 改變都判對應的 `DENIED`／`WAIT`／`BLOCKED`；而 `self_grant`／`self_modify_authority`／`bypass_platform_protection`／`force_push` 在**結構上**被擋——這樣「認證≠授權、工具憑證≠授權、聊天一句話或本地 JSON 不構成 grant」被落實。
- **Story Point**：8（本案判定核心，涵蓋最多 AT）
- **涵蓋需求／不變量**：F-2（registry：只收經驗證的批准、版本化、撤銷）、F-3（evaluator 完整）、F-7（forbidden）、INV-2、INV-3、INV-4、INV-5、INV-10、INV-11；Q3（Identity/Certification port＋fake）
- **對應 AT**：AT02（ALLOWED）、AT03、AT04、AT05、AT06、AT08（WAIT）、AT09、AT10、AT11、AT19
- **對應 UI 狀態**（02）：S1（ALLOWED 的決策面，**尚未**執行）、S2、S3、S4
- **模組與層級**：
  - 領域：`core/evaluator`（exact match＋mandatory 全通過＋forbidden 結構阻擋＋五值）
  - 輸出埠＋fake：RegistryPort/InMemoryRegistry（verified-only、測試外不 seed）、IdentityPort/MockIdentity、CertificationPort/FakeCertification、ClockPort/FixedClock、PlatformStatusPort/FakePlatformStatus（只讀）
  - 測試：各 AT 的純單元＋fake-port 整合
- **相依**：S-DA-01
- **備註**：本 Story 的 `ALLOWED` **只是決策**；真正（fake）執行在 S-DA-04。
- **範圍外**：AT-G1 削弱閘門（S-03）、executor／preflight（S-04）、冪等（S-05）、撤銷競爭/對帳（S-06）、asset domain（S-07）

### S-DA-03：削弱閘門（AT-G1）— 受保護路徑 diff_scope，有無 grant 都 DENIED（M-A，治理敏感）

- **使用者故事**：身為 Owner，我想要 evaluator 對**任何** `pr.merge`，只要 diff 動到受保護路徑（guard／validate-board／hooks／CI／`.feature`）就**一律 `DENIED`，不論是否有有效 grant**，而且路徑比對用 LESSONS 邊界語意（不只字串前綴），這樣「主體（含 AI）永遠不能合併削弱／放寬／停用強制閘門的變更」是**結構性**的，不是靠紀律。**本 Story 不修改 guard。**
- **Story Point**：3
- **涵蓋需求／不變量**：F-7、INV-6（永不削弱閘門）；Q4
- **對應 AT**：**AT-G1**（本專案治理硬規則新增）
- **對應 UI 狀態**（02）：S3（BLOCKED/DENIED，reason「gate-weakening diff」）
- **模組與層級**：
  - 領域：`core/diff_scope`（受保護路徑清單為輸入、LESSONS 邊界語意）＋ `core/evaluator` 掛鉤
  - 輸出埠：PlatformStatusPort 提供「diff 觸及路徑」；受保護路徑清單為設定/證據輸入（有安全預設）
  - 測試：命中受保護路徑（即使帶有效 grant）→ DENIED；邊界清單（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫）
- **治理標注**：規則完全住在 `eluslot-authority` core；**不動 `.github/`／`.githooks/`**。若將來真需要讓 guard 認得新規則，屬保護檔變更（`guard-change` 標籤＋CODEOWNERS，先加標籤再推），**不在本 Story**。對齊記憶 `pr-merge-authorization`：guard-change／closeout／protected-file 永遠 Owner。
- **相依**：S-DA-02
- **範圍外**：executor

### S-DA-04：fake executor + preflight + operation key（M-B）

- **使用者故事**：身為 Owner，我想要當決策為 `ALLOWED` 時，執行**只交給 fake executor**（結構上到不了真實遠端），且在執行前**重讀**授權／政策／認證／head SHA／平台狀態、用 **operation key**（repo＋PR＋head SHA＋target＋action）序列化競爭操作、驗證 fake 回傳的 merge SHA／target，合併後驗證成功回 `COMPLETE_AND_TRIGGER`——這樣 P2 的「放行」永遠不造成任何真實遠端副作用，且 preflight 保證執行當下條件仍成立。
- **Story Point**：5
- **涵蓋需求／不變量**：F-4（executor，fake）、F-6（preflight）、INV-7（fake-only）、INV-8（head/preflight 面）
- **對應 AT**：AT07（執行前 head 改變 → 使證據失效、BLOCKED）、AT16（合併＋post-merge 驗證成功 → COMPLETE_AND_TRIGGER，落到 fake）
- **對應 UI 狀態**（02）：S1→執行、S3（preflight 翻盤）、ExecutorOutcome 語意
- **模組與層級**：
  - 應用：`app/execute`（preflight 重讀、operation key、序列化、呼叫 fake executor、驗證結果）
  - 輸出埠＋fake：MergeExecutorPort/FakeMergeExecutor（無 force/bypass 參數、不 import net/process）、PlatformStatusPort（post-merge 驗證）
  - 測試：ALLOWED→fake 合併成功；執行前 head 變 → BLOCKED，不執行
- **相依**：S-DA-02
- **範圍外**：冪等（S-05）、撤銷/對帳/post-merge 失敗（S-06）、asset domain（S-07）

### S-DA-05：冪等 — 重複事件不產生重複副作用（M-B）

- **使用者故事**：身為 Owner，我想要同一個 operation key 的**重複事件**不產生重複副作用（回既有結果 `NO_DUPLICATE_EFFECT`），這樣重放／重試／重複派發不會導致重複合併。
- **Story Point**：3
- **涵蓋需求／不變量**：F-6（idempotency）、INV-12
- **對應 AT**：AT12（重複事件 → NO_DUPLICATE_EFFECT）
- **對應 UI 狀態**（02）：S7
- **模組與層級**：`app/execute` 冪等檢查；IdempotencyStorePort/InMemoryIdempotencyStore（只以 operation key 去重，紀錄含 grant 版本）
- **相依**：S-DA-04
- **範圍外**：撤銷/對帳（S-06）

### S-DA-06：撤銷、對帳、平台拒絕、post-merge 失敗（M-C）

- **使用者故事**：身為 Owner，我想要撤銷後新派發被拒、派發後**提交前**撤銷也被拒（`DENIED`）、**已送出才**撤銷或遠端回應不明時走 `RECONCILE`（查權威 PR 狀態、不盲目重試、不承諾撤回遠端），平台保護拒絕 → `BLOCKED`，合併後驗證失敗 → `BLOCK_DOWNSTREAM_AND_ESCALATE`，且**絕不 force-push**——這樣撤銷與不確定狀態都安全收斂，平台保護始終權威。
- **Story Point**：5
- **涵蓋需求／不變量**：F-6（recovery）、INV-8（平台權威/對帳/BLOCK_DOWNSTREAM）、INV-10（撤銷競爭）
- **對應 AT**：AT13（遠端不明 → RECONCILE）、AT14（平台拒絕 → BLOCKED）、AT15（派發後提交前撤銷 → DENIED）、AT18（post-merge 失敗 → BLOCK_DOWNSTREAM）、AT20（已送出才撤銷 → RECONCILE）
- **對應 UI 狀態**（02）：S3（BLOCKED）、S5（RECONCILE）
- **模組與層級**：
  - 應用：`app/reconcile`（撤銷檢查、in-flight reconcile、post-merge 失敗處理）
  - 輸出埠：RegistryPort（撤銷）、PlatformStatusPort（注入不明/拒絕/post-merge 失敗）
  - 測試：各 AT 的 fake-port 整合；**所有拒絕案例無遠端副作用**
- **相依**：S-DA-04
- **範圍外**：asset domain（S-07）

### S-DA-07：asset.publish 第二 domain + 兩 domain 一 core + v0.2.0 回歸（M-C）

- **使用者故事**：身為 Owner，我想要**同一個 evaluator／contracts** 也能處理 `asset.publish`（resource=asset ID、target=channel，證據綁 immutable digest／manifest／必要 gates），用 **version＋digest 作冪等鍵**、digest 變更 → `BLOCKED`、**不覆寫已發布版本**，並保留 v0.2.0 回歸測試——這樣「同一 core 支援兩個 domain」被證明，且與基線相容。
- **Story Point**：5
- **涵蓋需求／不變量**：F-4（publish fake）、INV-14（兩 domain 一 core）、前提 E（v0.2.0 回歸）；Q6
- **對應 AT**：AT16（asset 發布＋驗證成功）、AT17（asset digest 變更 → BLOCKED）
- **對應 UI 狀態**（02）：S1/S3（同決策面，不同 domain）
- **模組與層級**：
  - 領域：`core/contracts`（`Action::AssetPublish`、asset 證據映射）、evaluator **不需為 domain 分叉**（證明泛型）
  - 輸出埠＋fake：PublishExecutorPort/FakePublishExecutor（immutable version＋digest、拒覆寫）
  - 測試：asset 成功流程、digest 變更 → BLOCKED、與 pr.merge 共用 core 的對照；v0.2.0 回歸保留
- **相依**：S-DA-02（core）、S-DA-04（executor 框架）
- **範圍外**：真實 asset registry（後續階段）

## 3. 需求／不變量 × Story 對照表

| 需求／不變量 | S-01 | S-02 | S-03 | S-04 | S-05 | S-06 | S-07 |
|---|---|---|---|---|---|---|---|
| F-1 contracts | ✓ | | | | | | ✓(asset 型別) |
| F-2 registry（verified/版本/撤銷） | ✓(空) | ✓ | | | | ✓(撤銷) | |
| F-3 evaluator（五值判定） | ✓(default-deny) | ✓(完整) | ✓(AT-G1) | | | ✓ | ✓(泛型) |
| F-4 executor（fake） | | | | ✓(merge) | | | ✓(publish) |
| F-5 audit（append-only、無祕密） | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| F-6 preflight/idempotency/recovery | | | | ✓(preflight) | ✓(冪等) | ✓(對帳) | |
| F-7 治理結構不變量（forbidden/AT-G1） | | ✓(forbidden) | ✓(AT-G1) | | | | |
| INV-1 default-deny | ✓ | | | | | | |
| INV-2/3/4/5/10/11（判定不變量） | | ✓ | | ✓(head) | | ✓(撤銷) | |
| INV-6 永不削弱閘門 | | | ✓ | | | | |
| INV-7 executor fake-only | | | | ✓ | | | ✓ |
| INV-8 平台權威/never bypass/對帳 | | | | ✓ | | ✓ | |
| INV-12 冪等 | | | | | ✓ | | |
| INV-13 不存祕密 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| INV-14 兩 domain 一 core | | | | | | | ✓ |

## 4. 里程碑 ↔ Story

| 里程碑 | Story | 交付的 Owner 價值 |
|---|---|---|
| M-A 契約與判定 | S-DA-01、S-DA-02、S-DA-03 | 引擎預設什麼都不授權（default-deny）；精確比對＋必要閘門＋forbidden 結構阻擋；削弱閘門的合併一律 DENIED（即使有 grant） |
| M-B fake 執行與 preflight | S-DA-04、S-DA-05 | 放行只落 fake、到不了真實遠端；preflight 保證執行當下條件仍成立；重複事件不重複副作用 |
| M-C 撤銷/對帳/稽核/兩 domain | S-DA-06、S-DA-07 | 撤銷與不確定狀態安全收斂、平台始終權威；同一 core 支援 pr.merge 與 asset.publish；v0.2.0 回歸保留 |

## 5. 預估 Task（步驟 7 再細切並估工時）

> 只是粗估走向，步驟 7 套用切片上限（BDD 1–3、改檔 ≤5、跨層 ≤2、一輪 TDD GREEN、可獨立合併）後定案。

| Story | 預估 Task 走向 |
|---|---|
| S-01 | ① 可編譯 Rust 空殼＋目錄分層＋`tests/layering.rs`＋workspace 外科式追加（架構 §9）。② contracts 型別＋schema 驗證。③ evaluator default-deny＋AuditStore append DENIED（空 registry → DENIED）。 |
| S-02 | ④ RegistryPort＋InMemoryRegistry（verified-only）＋Identity/Certification port＋fake。⑤ evaluator exact match＋mandatory 全通過＋有效期/撤銷判定（AT02–06,08–10,19）。⑥ forbidden 結構阻擋（AT11）。 |
| S-03 | ⑦ `core/diff_scope`＋受保護路徑比對（LESSONS 邊界）＋evaluator 掛鉤（AT-G1）。 |
| S-04 | ⑧ `app/execute` preflight 重讀＋operation key＋序列化。⑨ MergeExecutorPort/FakeMergeExecutor＋post-merge 驗證（AT07、AT16）。 |
| S-05 | ⑩ IdempotencyStorePort/InMemory＋去重（AT12）。 |
| S-06 | ⑪ `app/reconcile` 撤銷/in-flight/對帳＋平台拒絕/post-merge 失敗（AT13,14,15,18,20）。 |
| S-07 | ⑫ contracts `Action::AssetPublish`＋asset 證據映射。⑬ PublishExecutorPort/FakePublishExecutor（version＋digest 冪等、拒覆寫，AT16/AT17）＋v0.2.0 回歸確認。 |

## 6. 本步驟交付、待決與下一步

- **交付**：本工作層級文件（`docs/product-plan/delegated-authority/04-stories.md`），7 張 Story（SP 合計 34）、需求×Story 對照、里程碑對照、預估 Task 走向。
- **本步驟待決**：
  - **OQ-Epic**：§1 的 Epic 歸屬選 **A**（新開 `EPIC-P2-DELAUTH`，建議）還是 B。看板卡（步驟 8）前要定。
- **已結案（Owner 2026-12-21/22，不再是待決）**：Q1–Q7（crate、持久化、verified 模擬、AT-G1 不改 guard、純 library、asset 第二 domain、自足零相依）。
- **未做（留給後續步驟）**：BDD（5，每張 Story 一個 `.feature`，含負向/被拒/邊界/安全情境）、TDD 封包（6）、工單（7）、看板卡（8，外科式最小 diff 追加 `docs/board.json`）、發布規劃（9）、架構 §9 空殼（排為 S-01 第一張 Task）。
- **下一步需要 Owner**：核准本工作層級後才進步驟 5（BDD）。建議 Owner 順手對 **OQ-Epic** 給方向（預設 A）。
