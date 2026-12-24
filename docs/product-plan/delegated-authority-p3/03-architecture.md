# AIAD P3.0 Delegated Authority — 架構骨架（預製期步驟 3）

> **層級：[L1 架構]**（模組邊界、分層、Ports↔Adapters、依賴圖、跨層資料流、目錄；不含 L2 完整方法簽名與 L3 實作）。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，唯 OQ-4 誤報率數值 Prod 前待補。
> 承接 [01-requirements.md](01-requirements.md)／[02-ui-ux.md](02-ui-ux.md)，並**沿用 P2 的 ports 與不變量設計**（詳見 `docs/product-plan/delegated-authority/03-architecture.md`）。**前置**：P2 本身尚未實作（13 張 PD-DA 卡在 Backlog），P3 的真實 adapter 要替換的是「P2 實作後的 fake adapter」；故 P3 開工前置＝P2 實作完成（見 01 §9）。

## 1. 架構選型：沿用 P2 的六角（Ports & Adapters）＋洋蔥，P3 只加 adapter

- **不改架構**：P2 已是六角＋洋蔥、ports 零基礎設施、core 零依賴。P3 的本質就是「fake adapter → real adapter」的替換——**這正是 Ports & Adapters 存在的理由**。
- **決策**：`core`／`ports` 的**介面凍結不動**；`app` 的**對外契約不變**，但其執行編排會「接真實 adapter」並補上 reconcile／post-merge／冪等的實際邏輯（見 §4、§8 的 app 說明與步驟 7 T05–T09）——**「app 介面不變」不等於「app 零改動」**。P3 在 `adapters/` 新增真實實作，外加一個橫切的「祕密載入」關注點。
- **替代方案（捨棄，理由見 §8/§11）**：① 為真實能力另開新 crate（否決：會分裂同一套 ports 與不變量）；② 在 core 直接呼叫 GitHub（否決：違反洋蔥內層零基礎設施）；③ 改 ports 介面以塞真實參數如 force（**嚴禁**：會開繞過面，違反 INV-P3-6）。

## 2. 模組與分層（哪些凍結、哪些新增）

```
crates/authority/
  core/        ← 凍結（contracts / evaluator / diff_scope；純邏輯、零 I/O）
  app/         ← 對外契約凍結；內部補 reconcile/post-merge/冪等邏輯、改注入真實 adapter
  ports/       ← 凍結（driven ports 契約；零基礎設施 import）
  adapters/    ← P3 新增真實實作（唯一能 import gh/http/process/fs 的層）
    github/    ← 真實 GitHub：合併執行器 + 平台狀態讀取（僅白名單指令）
    registry/  ← 真實授權登錄 + 撤銷
    identity/  ← 真實簽發者/核准驗證
    certification/ ← 真實憑證/指紋/摘要驗證
    policy/    ← 真實政策讀取（旗標、白名單、預算、受保護清單；只讀）
    secrets/   ← 橫切：執行時從安全來源載入憑證（env / 祕密管理）；不落地明文
    （publish/ ← 延後，P3-D 不在本輪）
```

- **分層依賴方向**（延續 P2，`layering.rs` 釘死）：`core` 不依賴任何外層；`ports` 不 import adapters/app/net/process/fs；`app` 不 import adapters（只經 ports）；`adapters` 可 import ports/core 型別，但**不得互相 import**、不得 import app。
- **分層規則的窄幅放寬（與 P2 的明確矛盾——P3-OQ-7，Owner 2026-12-24 已決＝選 b）**：P2 的 `layering.rs`（如 `s_da_layering_adapters_no_net_or_process`）**禁止任何 adapter 使用 net/process**（P2 adapter 全 fake）；P3 的真實 GitHub adapter 必須跑 `gh`／連網。
  - **決議（b）**：全 adapter 仍**禁直接 net/process**，一律經注入的 `CommandRunner`／`HttpClient` seam（實際 I/O 收斂在少數受審查的 seam 實作）；分層測試改為「只允許 seam 類型使用 process/net，其餘 adapter 與 core/ports/app 一律禁」。
  - （未採的 (a)＝「僅 `adapters/github` 整個模組放寬」，面積較大故不取。）b 維持「繞過面不可表達」與「可離線單元測試」，面積最小。
- **祕密載入（secrets）**：屬基礎設施，注入到 github/registry 等 adapter 的建構；`core/ports/app` **看不到**憑證型別。

## 3. Ports ↔ 真實 Adapter 對應（本輪 pr.merge 子集，依 Q5）

| P2 Port（driven） | P2（本輪前） | P3 真實 adapter | 里程碑 |
|---|---|---|---|
| `MergeExecutorPort` | FakeMergeExecutor | **真實 GitHub 合併**（窄：只合併、帶 expected head、無 force/bypass 參數、僅白名單指令） | P3-B |
| `PlatformStatusPort`／GitHubStatus | fake | **真實 GitHub 讀取**（PR 狀態/CI/review/保護規則，只讀；證據綁 head） | P3-A |
| `RegistryPort` | InMemory 空 | **真實 registry**（登錄/撤銷/查詢）；與 P2 同一規則：版本必須大於同一 `grant_id`，以及同一 action＋resource＋target（不論 subject、`grant_id`）已登記過的最大版本（含已撤銷），否則拒絕登記 | P3-C |
| `IdentityPort` | Mock | **真實簽發者/核准驗證** | P3-C |
| `CertificationPort` | Fake | **真實憑證/指紋/摘要驗證** | P3-C |
| `AuditStorePort` | File JSONL | 沿用（append-only；可續用 P2 檔案實作） | — |
| `IdempotencyStorePort` | InMemory/File | **檔案式、過 port**（OQ-8 已決；跨重啟成立，DB 後換）；只以 operation key 去重，須支援 `in_flight` | — |
| `ClockPort` | Fixed/System | SystemClock | — |
| `PolicyPort` | FakePolicy（預設全關） | **真實政策讀取**（只讀）：`dispatch_enabled`＝能力旗標（預設 off）**且**標的在白名單內；預算；執行中的 policy digest／loop fingerprint；受保護路徑清單。旗標與清單一律從可信 base 讀，不用 PR 自帶版本 | P3-B（清單，T06b）；P3-E（旗標 T15、白名單 T15b） |
| `PublishExecutorPort` | FakePublish | **延後（P3-D，不在本輪）** | — |

> 關鍵：所有對應都是「**換實作、不換契約**」。Port 介面一個字不改（INV-P3-6）。

**P2 契約在 P3 的用法**（簽名與結果見 P2 的 03 §3.1.1、§3.1.2、§3.4）
- **政策讀不到、旗標 off、標的不在白名單、清單讀不到** → 都得到 DENIED。旗標 off 時，即使手上有先前的 ALLOWED，`execute` 重跑判定也會擋下（S-P3-08-1）。
- **合併 adapter 的錯誤**：只有確定請求沒有送出或被平台明確拒絕時才回 `Rejected`（→ BLOCKED）；逾時、斷線、不確定時一律回 `Unavailable`（→ RECONCILE），不重試。§6 UC-3 的「送出前不可用」因此要用 `Rejected` 回報，或在 preflight 讀平台狀態時就擋下。
- **合併 adapter 只收 `AuthorizedMerge` 憑證**，它由 core 判定後簽發，只從 `execute` 傳入；repository、PR number、head、target 都用唯讀方法取得，不可從 operation key 反解。測試也要經 `authorize` 取得憑證。
- **PR 實際的目標分支**：`gh pr merge` 沒有 target 參數，會合進 PR 當時的 base。所以狀態讀取 adapter 必須回報 base（`PlatformStatus.target`），合併 adapter 在送出前要再讀一次 base 與 head，任一不符 → `Rejected`、不送出。
- **殘餘風險**：從最後一次讀取到平台合併之間，base 仍可能被改；match-head 只保護 head，擋不住這個空窗。合併後核對 target 只能發現、不能阻止。
- **變更檔案清單**：分頁讀取前後都要核對 head，不同 → 回報清單不完整。

## 4. 真實世界關注點 → 只落在 adapter/app，不滲入 core

- **逾時/退避/不重試**：在 github adapter；對 `PortError::Unavailable` 的降級由 app 處理（永不 ALLOWED）；**合併寫入不自動重試**，回應遺失→RECONCILE（INV-P3-13）。
- **祕密／token 權限**：secrets adapter 執行時載入；只在 adapter 記憶體內使用；稽核/log/錯誤訊息一律不含（INV-P3-7）；token 最小權限、測試/正式分開、權限過大即拒絕（INV-P3-12）。
- **真實 CLI 窄指令**：github adapter 只組白名單指令（合併／只讀）；禁 `--admin`、`gh api` 寫入動詞、force（INV-P3-12，型別＋源碼掃描）。
- **平台權威**：真實保護規則由 github 讀取 adapter 回報；拒絕→BLOCKED；**adapter 無 force/bypass 參數**。
- **標的白名單**：執行時檢查合併標的 repo 在允許清單（預設 test-only）；不在即拒絕（INV-P3-11）。由 app/設定層把關（在 execute 前）。
- **證據綁 head**：PlatformStatus 回報的 review/CI/保護狀態綁定 head；app 在 preflight 與 merge 皆核對 expected head（INV-P3-14）。
- **RECONCILE**：送出後不明/遺失時，app 經 PlatformStatus 查真實 PR 權威狀態；**不重試合併寫入**。
- **post-merge**：app 在真實合併後做 post-merge 驗證；失敗→BLOCK_DOWNSTREAM_AND_ESCALATE。
- **operation key／冪等／preflight**：沿用 P2 app 邏輯，底層換真實 adapter；冪等持久化後端＝**檔案式、過 port**（OQ-8 已決，test 期；跨重啟保證 S-P3-04-8）。

## 5. 依賴圖（層級、方向、必要耦合理由）

```
        （driver）                         （driven ports，凍結）
   ┌───────────────┐   calls    ┌─────────────────────────────────────┐
   │   app         │──────────▶ │ MergeExecutor / PlatformStatus /    │
   │ evaluate      │            │ Registry/Identity/Certification/    │
   │ execute       │            │ Policy / Audit / Idempotency / Clock│
   │ reconcile     │            └───────────────▲─────────────────────┘
   └──────▲────────┘                            │ implements（DI 注入）
          │ uses                                │
   ┌──────┴────────┐                 ┌──────────┴───────────┐
   │   core        │                 │   adapters/*（真實）  │─ 經 seam → gh/http/process/fs
   │ evaluator     │                 │ github/registry/...   │   secrets 注入憑證
   │ diff_scope    │                 └───────────────────────┘
   │ contracts     │
   └───────────────┘   （core 零依賴、被 app 使用）
```

- **方向**：一律由外往內／指向 ports；`core` 最內、零依賴。
- **必要耦合**：`app`→`ports`（編排需要契約）；`adapters`→`ports`+`core` 型別（實作契約需要型別）。**無** `adapters`↔`adapters`、**無** `app`→`adapters`、**無** `core`→任何外層。
- **secrets**：唯一橫切，只被 adapters 使用，憑證型別不外漏。

## 6. 跨層資料流（每個主要 use case 一條）

- **UC-1 真實合併（happy）**：app.execute 取 ALLOWED 決策 → 檢查標的 repo 在白名單 → 經 PlatformStatus 真讀 head 做 preflight（證據綁 head）→ 組 operation key → 冪等檢查 → MergeExecutor(真實 GitHub) 以 expected head 合併（白名單指令、無 force）→ post-merge 驗證 → COMPLETE_AND_TRIGGER → Audit 記（無祕密）。
- **UC-2 AT-G1 拒絕**：app.evaluate → core.diff_scope（吃外部傳入的受保護路徑清單，含政策/登錄設定與引擎原始碼 repo 根 `apps/sgenaxis-desktop/crates/authority/`，比對含改名/搬移舊路徑；清單缺漏/讀不到→DENIED）→ 命中即 DENIED（不論 grant）→ MergeExecutor **不被呼叫** → Audit 記原因。
- **UC-3 真實降級（合併尚未送出）**：MergeExecutor/PlatformStatus 在送出前回 `Unavailable`／逾時 → app **不送出合併**、不放行（WAIT 或 BLOCKED）→ Audit 記降級。此路徑**未發生寫入**，故無需對帳。
- **UC-4 送出後不明/遺失 → RECONCILE**：合併請求**已送出**後回應不明/遺失 → app 經 PlatformStatus 查真實 PR 權威狀態 → RECONCILE（不承諾撤回）→ Audit 記對帳。
- **兩者皆不重試合併寫入**：未送出→WAIT/BLOCKED、已送出或不確定→RECONCILE，一律不自動重發合併（INV-P3-13）。

## 7. 目錄結構（新增檔案；core/ports 介面不動，app 內部補邏輯）

```
crates/authority/
  src/
    core/ …（介面不動）   ports/ …（不動）   app/ …（對外契約不變、內部補 reconcile/post-merge/冪等）
    adapters/
      github/   mod.rs  merge.rs  status.rs  cmd.rs  ← 真實 GitHub（cmd 白名單）
      registry/ mod.rs                               ← 真實登錄/撤銷
      identity/ mod.rs   certification/ mod.rs        ← 真實驗證
      policy/   mod.rs                               ← 真實政策讀取（只讀）
      secrets/  mod.rs                                ← 憑證載入（env/祕密管理）
  tests/
    layering.rs（擴充：adapters/secrets 仍不得被內層 import；net/process 只經注入 seam，OQ-7 已決＝b）
    structural.rs（擴充：adapter 無 force/bypass/self_grant 識別字；github 無 --admin/gh-api 寫入；merge 埠窄；憑證型別不外漏）
    github_integration.rs（對 test/staging repo；預設 ignore，CI gated）
```

## 8. 技術棧選型（待團隊/Owner 定，見 §12）

- **GitHub 存取**：① `gh` CLI adapter（與 ALERT 的 `GitHubStatusPort` gh adapter 一致、低相依）vs ② `octocrab`/`reqwest` 直連 API。**建議①`gh`**（與既有 ALERT 做法一致、較少相依、token 經 env），但須配**指令白名單**（禁 `--admin`／`gh api` 寫入）。
- **祕密來源**：env 變數（最小可行）vs 專用祕密管理（Q3）。**建議先 env＋.gitignore 本機設定（標暫時）**，正式再接祕密管理服務；token 最小權限、測試/正式分開。
- **合併方式**：GitHub merge（squash，與專案慣例一致，帶 match-head）vs merge queue。**建議 squash merge**。

## 9. 結構性治理保證（P3 架構層的硬性要求）

- 真實 adapter **不得**新增任何 `force`／`bypass`／`self_grant`／`self_modify`／auto-merge-guard-change 的方法或參數——**型別層窄埠＋`structural.rs` 源碼掃描＋`layering.rs`** 三重釘死（延續 P2，不靠執行期斷言）。
- **真實 CLI 窄指令掃描**：`github` adapter 的指令組裝只允許白名單（`gh pr merge <PR> --squash --match-head-commit <sha>` 之類的只讀/合併指令）；源碼掃描阻擋 `--admin`、`gh api`（寫入動詞）、`--force`／force-push。這是對「源碼掃描抓不到 CLI 子指令」風險的直接防禦。
- **token 權限**：啟動時檢查 token 權限不含 admin/過大即拒絕；測試與正式 token 分開（不同環境變數）。
- 真實合併 adapter 的公開面**只有**「合併一個指定 PR 到指定 target、需 expected head」；到不了「強推/改保護/改 guard」。
- `secrets` 不得把憑證型別洩漏到 `ports`/`core`/`app` 或稽核。
- **標的白名單**在 execute 前把關（預設 test-only），正式 repo 須 Owner 明確加入。

## 10. 空殼策略（本張工單即交付 GREEN，非留 RED）

- 骨架工單（步驟 7 T01）**當輪即交付 GREEN**：建**可編譯空殼**（實作 port trait，內部回 `Unavailable` 或 `unimplemented!` 僅限尚未派工的真實路徑），且 `cargo build`／`layering`／`structural` 當輪**綠**（結構/分層測試從一開始就綠）。不留「紅骨架」給下一張。
- 真實整合測試 `#[ignore]`，由 CI 對 test repo gated 跑。
- 之後各工單把空殼換真實實作，其 U/I 測試各自 RED→GREEN（步驟 7 切片）。

## 11. 替代方案與取捨（彙整）

| 決策點 | 選用 | 捨棄 | 理由 |
|---|---|---|---|
| 架構 | 沿用六角+洋蔥、只加 adapter | 新 crate／core 直呼 GitHub／改 ports 加 force | 不分裂 ports/不變量；不違反分層；不開繞過面 |
| GitHub 存取 | `gh` adapter＋指令白名單（建議） | octocrab/reqwest；無白名單的 gh | 與 ALERT 一致、低相依；白名單擋 `--admin`/`gh api` 寫入 |
| 分層 net/process | **只經注入 seam（P3-OQ-7 已決＝b）** | 僅 github 整模組放寬／全面放寬／默默沿用「不鬆動」 | 面積最小、可離線測、繞過面仍不可表達 |
| 祕密 | env→祕密管理、最小權限、測試/正式分開 | 入庫/寫 log/過大 token | INV-P3-7/-12 |
| 合併 | squash merge＋match-head、不重試 | merge queue；回應遺失即重試 | 對齊慣例；不重複合併（INV-P3-13） |

## 12. 待決（給 Owner/團隊）＋下一步

- 步驟 1 的 **P3-OQ-1~8 已決**（Owner 2026-12-24，見 01 §9）：net/process＝**只經注入 seam（b）**、冪等/登錄＝**檔案式過 port**、憑證＝**環境變數＋sandbox-only token**、test repo＝**專用拋棄式 private repo**。唯 **OQ-4 誤報率數值** 仍為 Prod 前待補。GitHub 存取採 `gh`（經 CommandRunner seam）。
- **啟用任何真實能力前必備（未完成就不可開旗標）**：**撤銷要有 Owner 證明**。`RegistryPort::revoke` 只收 `grant_id`，不知道是誰撤銷；基線 `authority_revocation.yaml` 要求由已驗證的 Owner 授權並留稽核。P2 不實作。做法（由真實 registry 只接受已驗證的撤銷紀錄，或修訂 port）待定；若要改 port，須先由 Owner 核准修訂 INV-P3-6 的凍結。目前沒有工單負責，P3 派工前要補。
- **下一步**：進步驟 4（Epic→Feature→Story）→ 已完成；見 `04-stories.md`。
