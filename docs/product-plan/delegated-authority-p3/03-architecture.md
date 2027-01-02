# AIAD P3.0 Delegated Authority — 架構骨架（預製期步驟 3）

> **層級：[L1 架構]**（模組邊界、分層、Ports↔Adapters、依賴圖、跨層資料流、目錄；不含 L2 完整方法簽名與 L3 實作）。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；後續各題的決定見 [09](09-open-decisions.md)，只剩 OQ-4 的誤擋上限數值待填。
> 承接 [01-requirements.md](01-requirements.md)／[02-ui-ux.md](02-ui-ux.md)，並**沿用 P2 的 ports 與不變量設計**（詳見 `docs/product-plan/delegated-authority/03-architecture.md`）。**前置**：P2 已實作並合併（2026-12-25），P3 的真實 adapter 替換 P2 的 fake adapter。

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
    seam.rs    ← 共用介面（CommandRunner、HttpClient、SecretSource），只有介面，由 T01 建立
    secrets/   ← 橫切：執行時從安全來源載入憑證（env / 祕密管理）；不落地明文
    （publish/ ← 延後，P3-D 不在本輪）
```

- **分層依賴方向**（延續 P2，`layering.rs` 釘死）：`core` 不依賴任何外層；`ports` 不 import adapters/app/net/process/fs；`app` 不 import adapters（只經 ports）；`adapters` 可 import ports/core 型別，但**不得互相 import**（共用的 `seam` 除外）、不得 import app。互相 import 的檢查已由 T01 補上。
- **分層規則的窄幅放寬（與 P2 的明確矛盾——P3-OQ-7，Owner 2026-12-24 已決＝選 b）**：P2 的 `layering.rs`（如 `s_da_layering_adapters_no_net_or_process`）**禁止任何 adapter 使用 net/process**（P2 adapter 全 fake）；P3 的真實 GitHub adapter 必須跑 `gh`／連網。
  - **決議（b）**：全 adapter 仍**禁直接 net/process**，一律經注入的 `CommandRunner`／`HttpClient` seam（實際 I/O 收斂在少數受審查的 seam 實作）；分層測試改為「只允許 seam 類型使用 process/net，其餘 adapter 與 core/ports/app 一律禁」。
  - **OQ-7 沒有處理的部分**：S-DA-04-2 與 `tests/executor_structural.rs` 也禁止第二個合併執行端。**Owner 已決（2026-12-25），D-P3-6＝D、D-P3-14＝A**：引擎保留全部 net／process 禁令，只放行指名的一個執行端；真正啟動 `gh` 的程式放在新的組裝 crate `crates/authority-runner/`，實作 `CommandRunner` 再注入（[09 §3](09-open-decisions.md)）。
  - **政策檔（D-P3-7＝A，Owner 已決（2026-12-25））**：`crates/authority/settings/` 單一 JSON，每個 repo 各自的 `mode`；讀不到或格式錯一律拒絕。由組裝 crate 讀取，經 `PolicyPort` 交給引擎（[09 §4](09-open-decisions.md)）。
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
| `AuditStorePort` | File JSONL | 沿用 P2 檔案實作；跨程序寫入由 T26 補強，疑似憑證的請求文字由 T27 處理；整檔讀取由 T31 處理 | — |
| `IdempotencyStorePort` | InMemory（只有記憶體版） | **檔案式、過 port**（OQ-8 已決；跨重啟成立，DB 後換）；只以 operation key 去重，須支援 `in_flight`，並保存 `reserved_at` 與 `decision_id`（P2 的 03 §3.5）；同時只能有一個程序保留成功 | P3-B（T07） |
| `ClockPort` | Fixed（只有固定時鐘） | SystemClock | P3-E（T18） |
| `PolicyPort` | FakePolicy（預設全關） | **真實政策讀取**（只讀）：`dispatch_enabled`＝能力旗標（預設 off）**且**標的在白名單內；預算；執行中的 policy digest／loop fingerprint；受保護路徑清單。旗標與清單一律從可信 base 讀，不用 PR 自帶版本 | P3-E（讀檔 T17、數值 T18，都在組裝 crate、清單 T06b、旗標與白名單 T15） |
| `PublishExecutorPort` | FakePublish | **延後（P3-D，不在本輪）** | — |

> 關鍵：所有對應都是「**換實作、不換契約**」。Port 介面一個字不改（INV-P3-6）。

**P2 契約在 P3 的用法**（簽名與結果見 P2 的 03 §3.1.1、§3.1.2、§3.4）
- **政策讀不到、旗標 off、標的不在白名單、清單讀不到** → 都得到 DENIED。旗標 off 時，即使手上有先前的 ALLOWED，`execute` 重跑判定也會擋下（S-P3-08-1）。旗標關閉時要量誤報率，用另外的觀察入口（D-P3-1，Owner 已決（2026-12-26）；T19）。
- **合併 adapter 的錯誤**：只有確定請求沒有送出或被平台明確拒絕時才回 `Rejected`（→ BLOCKED）；逾時、斷線、不確定時一律回 `Unavailable`（→ RECONCILE），不重試。不認得的錯誤也算不確定。
- **合併 adapter 只收 `AuthorizedMerge` 憑證**，它由 core 判定後簽發，只從 `execute` 傳入；repository、PR number、head、target 都用唯讀方法取得，不可從 operation key 反解。測試也要經 `authorize` 取得憑證。
- **PR 實際的目標分支**：`gh pr merge` 沒有 target 參數，會合進 PR 當時的 base。所以狀態讀取 adapter 必須回報 base（`PlatformStatus.target`），合併 adapter 在送出前要再讀一次 base 與 head，任一不符 → `Rejected`、不送出。
- **殘餘風險**：從最後一次讀取到平台合併之間，base 仍可能被改；match-head 只保護 head，擋不住這個空窗。合併後核對 target 只能發現、不能阻止。
- **變更檔案清單**：分頁讀取前後都要核對 head，不同 → 回報清單不完整。引號與跳脫字元要先還原，還原不了 → 清單不完整。
- **連結、子模組、執行權限（Owner 2026-12-26 決定；T32）**：PR 只要新增、修改或刪除符號連結或子模組，或改變檔案的執行權限，**整個 PR 都不自動合併，由 Owner 處理**。檔案清單沒有模式欄位，所以狀態讀取 adapter 另外比對 merge base 與 head 兩棵樹（規格見 [09 §7](09-open-decisions.md)）。樹讀不完整、或算出的路徑與檔案清單不一致，也不放行。結果是 `diff_paths` 為 `None`，由現有 core 判定 DENIED，**不改 `ports`、`core`**。
- **repo 名稱**：設定的名稱必須等於 GitHub 回傳的 `full_name`；大小寫不同或已改名都會被擋。
- **證據來源**：`ci`、`acceptance`、`review`、`security`、`post_merge` 都要有指定來源並核對身分，沒有來源 → `Unknown`（[09 §2](09-open-decisions.md)；來源已由 Owner 2026-12-26 決定）。
- **`ci`、`security` 的確認（D-P3-18，Owner 已決（2026-12-26）；T33）**：檢查通過之外，還要有驗證專用 GitHub App 在該 head 上寫的確認記錄，指明 PR、目標分支與哪幾次執行，引擎逐項核對相符才算 `Passed`。確認只能維持或降低檢查的結果，不能提高。只改 `adapters/github/`，**不改 `ports`、`core`**（規格見 [09 §2](09-open-decisions.md)）。
- **只限產品資料夾**：改動不是全部在 `apps/`、`docs/` 的 PR，core 一律 DENIED（P2 的 03 §3.1.1）。

## 4. 真實世界關注點 → 只落在 adapter/app，不滲入 core

- **逾時/退避/不重試**：在 github adapter；對 `PortError::Unavailable` 的降級由 app 處理（永不 ALLOWED）；**合併寫入不自動重試**，回應遺失→RECONCILE（INV-P3-13）。
- **祕密／token 權限**：secrets adapter 執行時載入；只在 adapter 記憶體內使用；稽核/log/錯誤訊息一律不含（INV-P3-7）；token 最小權限、測試/正式分開、權限過大即拒絕（INV-P3-12）。
- **真實 CLI 窄指令**：github adapter 只組白名單指令（合併／只讀）；禁 `--admin`、`gh api` 寫入動詞、force（INV-P3-12，型別＋源碼掃描）。
- **平台權威**：真實保護規則由 github 讀取 adapter 回報；拒絕→BLOCKED；**adapter 無 force/bypass 參數**。
- **標的白名單**：每次判定檢查合併標的 repo 在允許清單（預設 test-only）；不在即拒絕（INV-P3-11）。由 `PolicyPort` 併入 `dispatch_enabled`（§3），`execute` 重新判定時就會擋下，不必在 app 另加檢查。
- **證據綁 head**：PlatformStatus 回報的 review/CI/保護狀態綁定 head；app 在 preflight 與 merge 皆核對 expected head（INV-P3-14）。
- **RECONCILE**：送出後不明/遺失時，app 經 PlatformStatus 查真實 PR 權威狀態；**不重試合併寫入**。
- **post-merge**：app 在真實合併後讀 post-merge 結果；失敗→BLOCK_DOWNSTREAM_AND_ESCALATE。檢查還在跑時是 RECONCILE，由定期檢查結案（T22）；結果的來源是目標分支上的合併後檢查（D-P3-4，Owner 已決（2026-12-26））。失敗之後，同一個 repo 停止送出新的合併，直到 Owner 結案（D-P3-20，Owner 已決（2026-12-27）；[09 §9.3](09-open-decisions.md)）。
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

- **UC-1 真實合併（happy）**：app.execute 取 ALLOWED 決策 → 重讀政策（旗標與白名單）→ 經 PlatformStatus 真讀 head 做 preflight（證據綁 head）→ 組 operation key → 冪等檢查 → MergeExecutor(真實 GitHub) 以 expected head 合併（白名單指令、無 force）→ post-merge 通過 → COMPLETE_AND_TRIGGER → Audit 記（無祕密）。post-merge 還在跑 → 先 RECONCILE，之後由定期檢查結案。
- **UC-2 AT-G1 拒絕**：app.evaluate → core.diff_scope（吃外部傳入的受保護路徑清單，含政策/登錄設定與引擎原始碼 repo 根 `apps/sgenaxis-desktop/crates/authority/`，比對含改名/搬移舊路徑；清單缺漏/讀不到→DENIED）→ 命中即 DENIED（不論 grant）→ MergeExecutor **不被呼叫** → Audit 記原因。
- **UC-3 真實降級（合併尚未送出）**：preflight 讀 PlatformStatus 失敗／逾時 → app **不送出合併**，BLOCKED → Audit 記降級。執行端**確定**沒送出時回 `Rejected` → BLOCKED。這兩種**未發生寫入**，無需對帳。執行端回 `Unavailable` 一律走 UC-4。
- **UC-4 送出後不明/遺失 → RECONCILE**：合併請求**已送出**後回應不明/遺失 → app 經 PlatformStatus 查真實 PR 權威狀態 → RECONCILE（不承諾撤回）→ Audit 記對帳。
- **兩者皆不重試合併寫入**：未送出→BLOCKED、已送出或不確定→RECONCILE，一律不自動重發合併（INV-P3-13）。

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
      seam.rs                                         ← 共用介面（T01）
      idempotency_file.rs                             ← 檔案式冪等紀錄（T07）
      secrets/  mod.rs                                ← 憑證載入（env/祕密管理）
  tests/
    layering.rs（擴充：adapters/secrets 仍不得被內層 import；net/process 只經注入 seam，OQ-7 已決＝b）
    structural.rs（擴充：adapter 無 force/bypass/self_grant 識別字；github 無 --admin/gh-api 寫入；merge 埠窄；憑證型別不外漏）
    github_integration.rs（對 test/staging repo；預設 ignore，由獨立驗證者在本機執行，D-P3-13）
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
- **標的白名單**在 execute 前把關（預設 test-only），正式 repo 須 Owner 明確加入。由 `PolicyPort` 提供（§3）。
- **正式組裝**：接上真實執行端時不可含任何 fake 或記憶體版（S-P3-06-8，T25）；憑證先檢查、各身分分開、同時只跑一個（S-P3-06-10、-11）。
- **紀錄互相一致才送出**：請求、冪等、稽核、登錄、撤銷五份紀錄在啟動時、每次送出前與定期檢查前逐筆核對（S-P3-04-15，T34、T35；[09 §9.1](09-open-decisions.md)）。放在組裝 crate，不改 `ports`、`core`。另有一份紀錄總表，記下六份紀錄檔的長度與摘要，寫好才可送出或回報成功（D-P3-27；S-P3-04-18、-19，T37）。
- **登記授權與撤銷只有一個入口**，在組裝 crate，要明確執行，而且只接受 Owner 在平台上核准的內容（S-P3-05-11，T38）。
- **執行引擎的程式只有一支**，在組裝 crate（`src/main.rs`），一次做一個明確的動作，以結束碼說明結果；測試期只能手動執行，只接受測試用憑證（S-P3-06-12，T40；D-P3-35～39；[09 §9.9](09-open-decisions.md)）。
- **確認工具**是獨立的 crate `crates/confirm-tool/`，有自己的執行器與指令清單，不修改引擎的，預設只檢查（D-P3-25、D-P3-28～31、D-P3-34，T36、T39；[09 §9.8](09-open-decisions.md)）。

## 10. 空殼策略（本張工單即交付 GREEN，非留 RED）

- 骨架工單（步驟 7 T01）**當輪即交付 GREEN**：建**可編譯空殼**（實作 port trait，內部回 `Unavailable`；`MergeExecutorPort` 例外，T05 才加實作，否則違反 S-DA-04-2），且 `cargo build`／`layering`／`structural` 當輪**綠**（結構/分層測試從一開始就綠）。不留「紅骨架」給下一張。**實際交付（#387）**：只有 `adapters/seam.rs`、三個 fake 與檢查，沒有建 port 空殼；各真實 adapter 由自己的工單建立。
- 真實整合測試 `#[ignore]`，只有明確啟用才對 test repo 跑（D-P3-13）。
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

- 步驟 1 的 **P3-OQ-1~8 已決**（Owner 2026-12-24，見 01 §9）：net/process＝**只經注入 seam（b）**、冪等/登錄＝**檔案式過 port**、憑證＝**環境變數＋sandbox-only token**、test repo＝**免費組織下專用的拋棄式公開 repo**（2026-12-26 改定）。**OQ-4 誤報率數值** 待補（D-P3-11，進正式 repo 前由 Owner 填）。其他題目的決定見 [09](09-open-decisions.md)。GitHub 存取採 `gh`（經 CommandRunner seam）。
- **啟用任何真實能力前必備（未完成就不可開旗標）**：**撤銷要有 Owner 證明**。`RegistryPort::revoke` 只收 `grant_id`，不知道是誰撤銷；基線 `authority_revocation.yaml` 要求由已驗證的 Owner 授權並留稽核。P2 不實作。測試期用 Owner 的 GitHub 帳號以 PR 審查證明（D-P3-8、D-P3-24，見 [09 §5、§9.2](09-open-decisions.md)），進正式 repo 前重新評估；若要改 port，須先由 Owner 核准修訂 INV-P3-6 的凍結。由 T21 負責。
- **下一步**：進步驟 4（Epic→Feature→Story）→ 已完成；見 `04-stories.md`。
