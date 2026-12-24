# AIAD P3.0 Delegated Authority — 架構骨架（預製期步驟 3）

> **層級：[L1 架構]**（模組邊界、分層、Ports↔Adapters、依賴圖、跨層資料流、目錄；不含 L2 完整方法簽名與 L3 實作）。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。P3-OQ-1~6 為待決問題，見各文件。
> 承接 [P3 步驟 1 需求]／[步驟 2 UI/UX]，並**沿用 P2 已凍結的 ports 與不變量**（詳見合併後的 `docs/product-plan/delegated-authority/03-architecture.md`）。

## 1. 架構選型：沿用 P2 的六角（Ports & Adapters）＋洋蔥，P3 只加 adapter

- **不改架構**：P2 已是六角＋洋蔥、ports 零基礎設施、core 零依賴。P3 的本質就是「fake adapter → real adapter」的替換——**這正是 Ports & Adapters 存在的理由**。
- **決策**：`core`／`app`／`ports` **凍結不動**；P3 只在 `adapters/` 新增真實實作，外加一個橫切的「祕密載入」關注點。
- **替代方案（捨棄，理由見 §8/§11）**：① 為真實能力另開新 crate（否決：會分裂同一套 ports 與不變量）；② 在 core 直接呼叫 GitHub（否決：違反洋蔥內層零基礎設施）；③ 改 ports 介面以塞真實參數如 force（**嚴禁**：會開繞過面，違反 INV-P3-6）。

## 2. 模組與分層（哪些凍結、哪些新增）

```
crates/authority/
  core/        ← 凍結（contracts / evaluator / diff_scope；純邏輯、零 I/O）
  app/         ← 凍結介面；僅在「注入真實 adapter」處換線（evaluate / execute / reconcile 編排不變）
  ports/       ← 凍結（driven ports 契約；零基礎設施 import）
  adapters/    ← P3 新增真實實作（唯一能 import gh/http/process/fs 的層）
    github/    ← 真實 GitHub：合併執行器 + 平台狀態讀取
    registry/  ← 真實授權登錄 + 撤銷
    identity/  ← 真實簽發者/核准驗證
    certification/ ← 真實憑證/指紋/摘要驗證
    secrets/   ← 橫切：執行時從安全來源載入憑證（env / 祕密管理）；不落地明文
    （publish/ ← 延後，P3-D 不在本輪）
```

- **分層依賴方向**（延續 P2，`layering.rs` 釘死）：`core` 不依賴任何外層；`ports` 不 import adapters/app/net/process/fs；`app` 不 import adapters（只經 ports）；`adapters` 可 import gh/http/process，但**不得互相 import**、不得 import app。
- **祕密載入（secrets）**：屬基礎設施，注入到 github/registry 等 adapter 的建構；`core/ports/app` **看不到**憑證型別。

## 3. Ports ↔ 真實 Adapter 對應（本輪 pr.merge 子集，依 Q5）

| P2 凍結 Port（driven） | P2（本輪前） | P3 真實 adapter | 里程碑 |
|---|---|---|---|
| `MergeExecutorPort` | FakeMergeExecutor | **真實 GitHub 合併**（窄：只合併、驗 expected head、無 force/bypass 參數） | P3-B |
| `PlatformStatusPort`／GitHubStatus | fake | **真實 GitHub 讀取**（PR 狀態/CI/review/branch protection/CODEOWNERS，只讀） | P3-A |
| `RegistryPort` | InMemory 空 | **真實 registry**（登錄/撤銷/查詢） | P3-C |
| `IdentityPort` | Mock | **真實簽發者/核准驗證** | P3-C |
| `CertificationPort` | Fake | **真實憑證/指紋/摘要驗證** | P3-C |
| `AuditStorePort` | File JSONL | 沿用（append-only；可續用 P2 檔案實作） | — |
| `IdempotencyStorePort` | InMemory/File | 沿用或升級（持久化待 P3-OQ） | — |
| `ClockPort` | Fixed/System | SystemClock | — |
| `PublishExecutorPort` | FakePublish | **延後（P3-D，不在本輪）** | — |

> 關鍵：所有對應都是「**換實作、不換契約**」。Port 介面一個字不改（INV-P3-6）。

## 4. 真實世界關注點 → 只落在 adapter/app，不滲入 core

- **逾時/重試/退避**：在 github adapter；對 `PortError::Unavailable` 的降級由 app 既有邏輯處理（永不 ALLOWED）。
- **祕密**：secrets adapter 執行時載入；只在 adapter 記憶體內使用；稽核/log/錯誤訊息一律不含（INV-P3-7）。
- **平台權威**：真實 branch protection/CODEOWNERS 由 github 讀取 adapter 回報；拒絕→BLOCKED；**adapter 無 force/bypass 參數**。
- **RECONCILE**：送出後不明時，app 經 PlatformStatus 查真實 PR 權威狀態；不盲目重試。
- **post-merge**：app 在真實合併後做 post-merge 驗證；失敗→BLOCK_DOWNSTREAM_AND_ESCALATE。
- **operation key／冪等／preflight**：沿用 P2 app 邏輯，只是底層換真實 adapter。

## 5. 依賴圖（層級、方向、必要耦合理由）

```
        （driver）                         （driven ports，凍結）
   ┌───────────────┐   calls    ┌─────────────────────────────────────┐
   │   app         │──────────▶ │ MergeExecutor / PlatformStatus /    │
   │ evaluate      │            │ Registry / Identity / Certification/│
   │ execute       │            │ Audit / Idempotency / Clock         │
   │ reconcile     │            └───────────────▲─────────────────────┘
   └──────▲────────┘                            │ implements（DI 注入）
          │ uses                                │
   ┌──────┴────────┐                 ┌──────────┴───────────┐
   │   core        │                 │   adapters/*（真實）  │─ import gh/http/process/fs
   │ evaluator     │                 │ github/registry/...   │   secrets 注入憑證
   │ diff_scope    │                 └───────────────────────┘
   │ contracts     │
   └───────────────┘   （core 零依賴、被 app 使用）
```

- **方向**：一律由外往內／指向 ports；`core` 最內、零依賴。
- **必要耦合**：`app`→`ports`（編排需要契約）；`adapters`→`ports`+`core` 型別（實作契約需要型別）。**無** `adapters`↔`adapters`、**無** `app`→`adapters`、**無** `core`→任何外層。
- **secrets**：唯一橫切，只被 adapters 使用，憑證型別不外漏。

## 6. 跨層資料流（每個主要 use case 一條）

- **UC-1 真實合併（happy）**：app.execute 取 ALLOWED 決策 → 經 PlatformStatus 真讀 head 做 preflight → 組 operation key → 冪等檢查 → MergeExecutor(真實 GitHub) 合併（驗 expected head、無 force）→ post-merge 驗證 → COMPLETE_AND_TRIGGER → Audit 記（無祕密）。
- **UC-2 AT-G1 拒絕**：app.evaluate → core.diff_scope 命中受保護路徑 → DENIED（不論 grant）→ MergeExecutor **不被呼叫** → Audit 記原因。
- **UC-3 真實降級**：MergeExecutor/PlatformStatus 回 `Unavailable` → app 不放行（WAIT/BLOCKED）→ Audit 記降級。
- **UC-4 送出後不明 → RECONCILE**：MergeExecutor 回應不明 → app 經 PlatformStatus 查真實 PR 權威狀態 → RECONCILE（不重試、不承諾撤回）→ Audit 記對帳。

## 7. 目錄結構（新增檔案；core/ports/app 不動）

```
crates/authority/
  src/
    core/ …（不動）    ports/ …（不動）    app/ …（不動）
    adapters/
      github/   mod.rs  merge.rs  status.rs      ← 真實 GitHub
      registry/ mod.rs                            ← 真實登錄/撤銷
      identity/ mod.rs   certification/ mod.rs     ← 真實驗證
      secrets/  mod.rs                             ← 憑證載入（env/祕密管理）
  tests/
    layering.rs（擴充：adapters/secrets 仍不得被內層 import）
    structural.rs（擴充：真實 adapter 不得出現 force/bypass/self_grant 等識別字）
    github_integration.rs（對 test/staging repo；預設 ignore，CI gated）
```

## 8. 技術棧選型（待團隊/Owner 定，見 §12）

- **GitHub 存取**：① `gh` CLI adapter（與 ALERT 的 `GitHubStatusPort` gh adapter 一致、低相依）vs ② `octocrab`/`reqwest` 直連 API。**建議①`gh`**（與既有 ALERT 做法一致、較少相依、token 經 env），除非需要 gh 沒有的細節再評估②。
- **祕密來源**：env 變數（最小可行）vs 專用祕密管理（Q3）。**建議先 env＋.gitignore 本機設定（標暫時）**，正式再接祕密管理服務。
- **合併方式**：GitHub merge API（squash，與專案慣例一致）vs merge queue。**建議 squash merge**（對齊專案「Squash and Merge」慣例）。

## 9. 結構性治理保證（P3 架構層的硬性要求）

- 真實 adapter **不得**新增任何 `force`／`bypass`／`self_grant`／`self_modify`／auto-merge-guard-change 的方法或參數——**型別層窄埠＋`structural.rs` 源碼掃描＋`layering.rs`** 三重釘死（延續 P2，不靠執行期斷言）。
- 真實合併 adapter 的公開面**只有**「合併一個指定 PR 到指定 target、需 expected head」；到不了「強推/改保護/改 guard」。
- `secrets` 不得把憑證型別洩漏到 `ports`/`core`/`app` 或稽核。

## 10. 空殼策略（可編譯、旗標 off）

- 新 adapter 先建**可編譯空殼**（實作 port trait，內部 `unimplemented!("P3-xx")` 或回 `Unavailable`），`pr_merge_policy.enabled=off`。
- 整包 `cargo build`／`layering`／`structural` 綠；真實整合測試 `#[ignore]`，由 CI 對 test repo gated 跑。
- 逐工單把空殼換真實實作（步驟 7 切片）。

## 11. 替代方案與取捨（彙整）

| 決策點 | 選用 | 捨棄 | 理由 |
|---|---|---|---|
| 架構 | 沿用六角+洋蔥、只加 adapter | 新 crate／core 直呼 GitHub／改 ports 加 force | 不分裂 ports/不變量；不違反分層；不開繞過面 |
| GitHub 存取 | `gh` adapter（建議） | octocrab/reqwest | 與 ALERT 一致、低相依、token 經 env |
| 祕密 | env→祕密管理（建議先 env） | 入庫/寫 log | INV-P3-7：祕密永不落地 |
| 合併 | squash merge（建議） | merge queue | 對齊專案 Squash and Merge 慣例 |

## 12. 待決（給 Owner/團隊）＋下一步

- 對應步驟 1 的 **P3-OQ-1~6**（test repo、憑證來源/權限、branch protection/CODEOWNERS、健康閾值、真實 grant 簽發者、是否連 v0.2.0 發版）仍需定；其中 **GitHub 存取方式（gh vs API）** 與 **祕密來源** 直接影響 adapter 技術選型。
- **下一步**：核准後進**步驟 4（Epic→Feature→Story）**，把 P3-A/B/C/E 拆成 Story（使用者/流程視角、估 SP），對應本架構的模組與里程碑。
