# AIAD P2.0 Delegated Authority — 工單（預製期步驟 7）

> 層級標註：**[工作切片]**。本文件把每個 Story 拆成可一輪 TDD GREEN、可獨立合併的 Task（估實際工時），列 ID、所屬、層級、BDD/TDD、允許修改檔案、相依、完成定義。**不建看板卡（步驟 8）、不開 PR、不動 `board.json`。**
>
> 依據：[03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)、[06-tdd.md](06-tdd.md)、`docs/bdd/S-DA-01..07.feature`（Owner 皆核准；Q1–Q7 已拍板、OQ-Epic=A）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-24 契約修訂**：ports、型別與回傳規則以 [03 §3.1.1、§3.1.2、§3.4](03-architecture.md) 為準；T01 合併後凍結。各工單的「補充」是必做項目。

## 1. 切法與 06 §10 預估的差異

- 06 §10 的 Task 走向是粗估；套用切片規則（情境 1–3、改檔 ≤5、跨層 ≤2、一輪 GREEN、可獨立合併、不留半成品）後定成 **13 張**。
- **全新 crate**：這批是從零建一個 Rust crate（`eluslot-authority`）。所以：
  - **T01 是空殼 Task**（建 crate 骨架＋Port trait＋分層依賴檢查＋**結構性禁用方法掃描**），本身不含判定行為，但可編譯、可跑、保護性測試 Green ⇒ 可獨立合併。這是切片規則的合理例外（整個骨架是一個 cohesive 單位，再切就會留下無法編譯的狀態）。
  - 之後的 domain／adapter／app Task 各自掛在骨架上，獨立合併。**領域先於應用**：純判定規則（domain）各自一張（unit 測試 Green 即可獨立合併），再由 app Task 串起來。
- **crate 位置（T01 確認）**：`apps/sgenaxis-desktop/crates/authority/`，package 名 `eluslot-authority`（沿用慣例：目錄短名、套件 `eluslot-*`，比照 `crates/alert-monitor`／`eluslot-alert-monitor`）。以**外科式最小 diff** 在 workspace `apps/sgenaxis-desktop/Cargo.toml` 的 `members`／`default-members` 各追加一行 `"crates/authority"`（不動其他行）。DoD 的 `cargo` 指令以 `-p eluslot-authority` 表示。

## 2. 總覽

| # | ID | 標題 | Story | 層級 | 相依 | 工時 |
|---|---|---|---|---|---|---|
| T01 | PD-DA-SHELL-01 | 建 Rust crate 空殼＋Port trait＋分層檢查＋禁用方法掃描（含授權憑證型別） | S-DA-01 | 基礎骨架 | 無 | 6 h |
| T02 | PD-DA-CONTRACTS-01 | core/contracts 型別＋grant/audit schema 驗證 | S-DA-01 | 領域 | T01 | 3 h |
| T03 | PD-DA-EVAL-CORE-01 | core/evaluator 純判定（default-deny/exact/mandatory/有效期/forbidden/五值） | S-DA-01,02 | 領域 | T02 | 6 h |
| T04 | PD-DA-REGISTRY-IDENTITY-01 | RegistryPort(verified-only)＋Identity/Certification/Clock fake | S-DA-02 | adapter | T01 | 3 h |
| T05 | PD-DA-EVALUATE-APP-01 | app/evaluate 串證據→判定→append 稽核＋FileAuditStore | S-DA-01,02 | 應用＋adapter | T01,T03,T04 | 4 h |
| T06 | PD-DA-DIFFSCOPE-01 | core/diff_scope（AT-G1 削弱閘門）＋evaluator 掛鉤 | S-DA-03 | 領域 | T03 | 3 h |
| T07 | PD-DA-EXECUTOR-FAKE-01 | MergeExecutorPort＋FakeMergeExecutor（fake-only 結構保證） | S-DA-04 | adapter | T01,T03 | 2 h |
| T08 | PD-DA-EXECUTE-APP-01 | app/execute preflight＋operation key＋序列化＋post-merge | S-DA-04 | 應用 | T05,T06,T07 | 4 h |
| T09 | PD-DA-IDEMPOTENCY-01 | IdempotencyStorePort＋去重（NO_DUPLICATE_EFFECT） | S-DA-05 | 應用＋adapter | T08 | 2 h |
| T10 | PD-DA-RECONCILE-01 | app/reconcile 撤銷/對帳/平台拒絕/post-merge 失敗 | S-DA-06 | 應用 | T08 | 4 h |
| T11 | PD-DA-ASSET-CONTRACTS-01 | contracts Action::AssetPublish＋asset 證據映射（同 core 泛型） | S-DA-07 | 領域 | T03 | 2 h |
| T12 | PD-DA-PUBLISH-FAKE-01 | PublishExecutorPort＋FakePublishExecutor＋app 發布路徑 | S-DA-07 | 應用＋adapter | T08,T11 | 3 h |
| T13 | PD-DA-REGRESSION-01 | v0.2.0 回歸保留＋全包分層/結構最終確認 | S-DA-07 | 回歸/保護 | T01(及全部) | 2 h |
| T14 | PD-DA-DIFFSCOPE-02 | core/diff_scope 產品資料夾判定（Owner 2026-12-25 追加） | S-DA-03 | 領域 | T06 | 2 h |

- 合計約 **46 小時**（含 2026-12-25 追加的 T14，共 14 張）（不含 PR 驗收；T01、T03 因 2026-12-24 修訂上調，為估計值）。
- **合併順序與並行**：T01 先。T01 後可並行 T02、T04。T03 需 T02；T06、T07、T11 需 T03（T07 的測試要經 `authorize` 取得憑證）。T05 需 T01,T03,T04。T08 需 T05,T06,T07（受保護路徑規則接上之前，不可有能執行的路徑）。T09、T10 需 T08。T12 需 T08,T11。T13 最後。T14 需 T06，P3 啟用前必須合併。
- **T01 不拆**：憑證型別、port 簽名與掃描互相依賴，掃描要釘住的正是這些簽名；6 h 與 T03 相同，仍是一輪。拆開還會多出一段「型別已合併、掃描還沒有」的空窗。萬一一輪內做不完，才拆出 `PD-DA-SHELL-GUARD-01`（只含 06 §9 的 `tests/surface.rs`，約 3 h），**T02–T13 必須等兩張都合併**。
- **看板待同步的欄位（本次不改看板）**：`PD-DA-SHELL-01` 的 `estimate.hours` 3→6；`PD-DA-EVAL-CORE-01` 的 `estimate.hours` 5→6；`PD-DA-IDEMPOTENCY-01` 的說明「operation key＋grant 版本去重」→「只以 operation key 去重」。看板沒有相依欄位，T07（加 T03）與 T08（加 T06）的新相依以本表為準，可在 `PD-DA-EXECUTOR-FAKE-01`、`PD-DA-EXECUTE-APP-01` 各追加一筆 note。
- **日後獨立的 `spec-change`**：S-DA-05 的 Background 寫「keyed by operation key and grant version」，宜改為「keyed by operation key, recording the grant version」。只改用字，不影響情境結果，本次不改 `.feature`。
- **OQ-Epic 未定不阻擋這些 Task**（Task 掛 Story，Story 掛 Epic 在步驟 8 建卡時才定）。

## 3. 共用規則（每張都適用）

**TDD 封包（無預寫 patch）**
- 全新 crate，06 §1 已說明**不先產 `.rs` patch**。開發代理依 **06-tdd.md 對應章節**逐字寫該張的測試（名稱/層級/斷言/預期照 06），寫完先確認 **有效 RED**（06 §9），再 Red→Green→Refactor。
- 不可改斷言/預期值、不可加 `#[ignore]`/skip。情境或 06 有錯 → 回報 `SPEC_CONFLICT` 並停。

**保護的檔案（每張都不可以改）**
- `docs/board.json`：唯讀（步驟 8 才動）。
- `docs/bdd/S-DA-0*.feature`、`docs/product-plan/delegated-authority/*`、`docs/AIAD-P2.0-DelegatedAuthority/*`：規格，不可改（要改＝回報 SPEC_CONFLICT；進 PR 改 `.feature` 需 `spec-change` 標籤先加再推）。
- `.github/**`、`.ai-hooks/**`、`.githooks/**`、`validate-board.ps1`：保護檔；**本批任何 Task 都不動 guard**（AT-G1 規則住 authority core）。若將來需動 guard＝獨立 guard-change 流程（標籤＋CODEOWNERS），不在這批。
- v0.2.0 基線原始碼（`ReferencePackages/`）：不改。
- 別張 Task 的檔案範圍。

**治理硬約束（每張都不可以違反）**
- **本批不啟用任何真實能力**：registry 維持空、`autonomous_enabled: false`、`pr.merge`/`asset.publish` 的 `enabled: false` 不改；**測試外絕不 seed 任何 grant**；**不新增任何真實遠端 adapter**（真實 GitHub/asset registry 屬 P3）。每張 PR 描述須聲明「未啟用任何真實能力」。
- **executor 只 fake**：adapters 不得 import `std::net`／`std::process`／HTTP／`gh`（layering 擋）。
- **無繞過方法**：不得新增任何 bypass/force-push/self-grant/self-modify/auto-merge-guard-change 的 port 方法或旗標（結構掃描擋）。

**接線與稽核（適用到的工單都要遵守）**
- **`src/adapters/mod.rs`**：新增 adapter 的工單（T04、T05、T07、T09、T12）可以改這個檔，但**只准加 `pub mod x;`**，不放邏輯、不 re-export、不動別人的行。
- **凍結**：T01 之後不改 `ports/`，也不改既有型別的欄位。不夠用 → 回報並停，不自行加。
- **憑證**：`authorize`、`for_allowed_request`、`RequestSnapshot { … }`、`apply_merge`／`publish_asset` 只能出現在 06 §9 規定的位置。測試用 `tests/support/` 的合格快照經 `authorize` 取得憑證，不得加任何測試專用建構子。
- **`Action` 的 `match`** 在 `contracts.rs` 以外一律保留 `_` 分支，並讓它走拒絕，避免 T11 加變體時別的檔案編譯失敗或誤放行。
- **reason 只用固定字句**；不可抄入 `approval_ref`、`PortError` 的內文，或 schema 驗證失敗的欄位內容。

**完成定義（每張共通）**
1. 這張 `scenarioIds` 對應的測試全部 Green（且開工時先看到 RED）。
2. 既有測試仍全 Green：`cargo test -p eluslot-authority`＋`cargo test --workspace`；v0.2.0 回歸不退步。
3. `cargo clippy` 無新增警告；`tests/layering.rs` 與結構禁用方法掃描 Green。
4. CI 檢查 SUCCESS（`guard`、`tests`、`lint + test subset`、`rust-windows`）。
5. PR 描述列出：涵蓋情境、RED/GREEN 指令與結果、「未啟用任何真實能力」聲明。
6. 卡片標 `READY_FOR_TDD`，交**獨立驗證代理**；開發代理不可自驗（驗證者≠開發者）。

## 4. 工單內容

### T01 PD-DA-SHELL-01：建 crate 空殼＋Port trait＋分層檢查＋禁用方法掃描
- **所屬**：Epic（步驟 8 建議 `EPIC-P2-DELAUTH`）→ S-DA-01 / **層級**：基礎骨架
- **scenarioIds**：無行為情境；01-4（結構性禁用方法）、分層檢查為保護性
- **TDD 封包**：06 §6 目錄、§9 分層＋`s_da_structural_no_forbidden_surface`＋有效 RED
- **允許修改/新增**：新 crate `apps/sgenaxis-desktop/crates/authority/` 下 `Cargo.toml`、`src/lib.rs`、`src/core/{mod,contracts,evaluator,diff_scope}.rs`（型別/函式骨架）、`src/app/{mod,evaluate,execute,reconcile}.rs`（骨架）、`src/ports/mod.rs`、`src/adapters/mod.rs`、`tests/layering.rs`、`tests/structural.rs`、`tests/surface.rs`、`tests/support/mod.rs`；workspace 根 `Cargo.toml`（外科式加成員，後合併者 rebase）
- **要做的事**：
  1. 建 crate 骨架與 03 §6 目錄；`cargo build -p eluslot-authority` 可過；`#![forbid(unsafe_code)]`。
  2. `ports/`、`core/contracts.rs`、`app/` 的簽名**逐字依 03 §3.1.1**：trait 有 Registry、Identity、Certification、Clock、Policy（**只讀**）、PlatformStatus（**只讀**）、MergeExecutor（**無 force/bypass 參數**）、PublishExecutor、AuditStore、Idempotency；`PortError{Unavailable,Rejected}`。**不得**出現 bypass/force/self-grant/set-autonomous 方法。
  3. `core/` 型別（Grant/AuditEvent/Decision 五值/ExecutorOutcome/OperationKey/Action，以及 03 §3.1.1 的其他型別）與純函式骨架（`unimplemented!()`）。
  4. `tests/layering.rs`：core 不 import adapters/app/ports/fs/net/process；ports 只契約；app 不 import adapters；adapters 不 import net/process。
  5. `tests/structural.rs`：`s_da_structural_no_forbidden_surface` 掃 ports/adapters 原始碼，斷言不出現 `bypass`/`force_push`/`self_grant`/`self_modify`/`auto_merge`/`automerge`/設 `autonomous_enabled=true` 的 setter。port 方法清單與簽名依 03 §3.1.1。
  6. **授權憑證**：依 03 §3.1.1 寫好憑證型別、getter、`Refusal`、`for_allowed_request` 的 pr.merge 部分與 `authorize`（它呼叫的 `evaluate_core` 與 `OperationKey::for_request` 仍是 `unimplemented!()`），加上 06 §9 的 doctest 正反例。
  7. **掃描補強**：`tests/surface.rs` 實作 06 §9 表中的六項，每項都有「抓得到」與「不誤報」樣本。
  8. `tests/support/mod.rs` 提供一份合格的 pr.merge `RequestSnapshot`，供後續工單改單一欄位使用。
  9. PR 與卡片不可宣稱 03 §7「做不到的事」列出的保證。
- **完成定義**：共通＋`cargo build -p eluslot-authority` 過、layering、structural、surface 與 doctest Green；反例的錯誤碼核對結果貼在 PR。
- **工時**：6 h

### T02 PD-DA-CONTRACTS-01：core/contracts 型別＋schema 驗證
- **所屬**：S-DA-01 / **層級**：領域（純）
- **scenarioIds**：01-3（畸形 grant/audit 被拒）
- **TDD 封包**：06 §2 單元表（01-3、01-2 的佔位值），06 §6 的 `s_da_05_2_operation_key_is_unambiguous`
- **允許修改**：`src/core/contracts.rs`、`tests/contracts.rs`（新）
- **要做的事**：Grant/AuditEvent 型別與對 `authority.schema.json`／`authority_audit.schema.json` 的驗證（`additionalProperties:false`、fingerprint/digest 的 `^[a-f0-9]{64}$`、必填欄位）；畸形（缺欄/格式錯/多屬性/帶 token）→ 驗證失敗。
- **補充**：
  - core 不得相依 serde／serde_json。依 03 §3.1.1 定義 `FieldValue`、`ContractError`，所有規則（未知欄位、缺欄、重複、格式）都在 `from_fields` 判定；JSON 文字轉 `FieldValue` 只在 adapter 或測試裡做。
  - 錯誤只帶欄位名稱，不帶內容。時間只接受 RFC 3339 且為 UTC（`Z`）。
  - 實作 `to_fields`、`validate`、`OperationKey::for_request` 與兩個佔位常數。`validate` 拒絕「含佔位值但 decision 不是 DENIED／BLOCKED，或 `evidence_refs` 沒有對應 `missing:*`」的事件，以及「ALLOWED 但含任何 `missing:*`」的事件。
  - 基線的兩份 schema 不在版控，CI 讀不到；測試直接寫出規則與範例，不讀外部檔案。
- **保護範圍**：`ports/`、`app/`、`adapters/`。
- **完成定義**：共通＋01-3 unit Green。
- **工時**：3 h

### T03 PD-DA-EVAL-CORE-01：core/evaluator 純判定
- **所屬**：S-DA-01,02 / **層級**：領域（純單元）
- **scenarioIds**：01-1(core)、02-1、02-2、02-3、02-4、02-5、02-7、02-8、02-9、02-10、02-11
- **TDD 封包**：06 §2（01-1 unit）、§3 單元表
- **允許修改**：`src/core/evaluator.rs`、`src/core/{contracts}.rs`（補判定所需欄位，不改驗證）、`tests/evaluator.rs`（新）
- **要做的事**：純函式 `evaluate_core(snapshot) -> Decision`：default-deny；exact match（無萬用字元）；`delegation_policy` mandatory 全通過→ALLOWED；過期/未生效/撤銷→DENIED；cert/fingerprint/digest 失效→BLOCKED；CI pending→WAIT；review 未過/head 改變→BLOCKED；`forbidden`（self_grant/self_modify_authority/bypass/force_push）結構性 DENIED。證據由 snapshot 帶入（不碰 I/O）。
- **補充**：
  - 每一種缺證據與失敗的結果照 03 §3.1.2 的表；多個問題同時存在時 DENIED 先於 BLOCKED，BLOCKED 先於 WAIT。
  - `Action::Forbidden(_)` 最先判，任何 grant 都不能改變結果。grant 的 issuer 與 subject 相同也視為 self_grant → DENIED。
  - 只有 A4 可能 ALLOWED；**A3、A5 一律 DENIED**，draft 狀態也是 DENIED。
  - `dispatch_enabled` 為 false、預算用盡、Policy 缺少或等於佔位值 → DENIED。grant 的 `policy_digest`／`loop_fingerprint` 與 `PolicyStatus` 不同 → BLOCKED。
  - 實作 `required_evidence` 的 pr.merge 部分（含 `acceptance`），其他 action 回空清單；evaluator 逐項檢查，**空清單 → BLOCKED**，不依 domain 分支（T11 才能不改 evaluator）。
  - pr.merge 要比對平台回報的實際目標分支 `PlatformStatus.target`：`None` → BLOCKED，與 `request.target` 不同 → DENIED。
  - 為 `authorize` 補單元測試（06 §3 補列）；它的程式在 T01 已寫好，發現不對就在本張修正。本張先不呼叫 `classify_diff`（T06 才實作）。
  - `trusted_evidence` 用推導的，不加旗標。缺少的證據以 `missing:<名稱>` 列入 `evidence_refs`。
  - 沒有 grant 的 reason 固定同時寫「no active grant (default-deny)」與「本地 JSON 不構成 grant」（01-1、01-5）。
- **保護範圍**：`app/`、`adapters/`、`ports/`。
- **完成定義**：共通＋上列 unit Green（ALLOWED 僅決策，不執行）。
- **工時**：6 h（* 同一 cohesive 純判定函式，見 §5）

### T04 PD-DA-REGISTRY-IDENTITY-01：Registry/Identity/Certification/Clock fake
- **所屬**：S-DA-02 / **層級**：adapter
- **scenarioIds**：02-6（偽造批准不成 grant）；adapter 單元覆蓋 verified-only
- **允許修改**：`src/adapters/{registry_mem,identity_mock,certification_fake,clock_fixed}.rs`（新）、`tests/registry_identity.rs`（新）
- **要做的事**：InMemoryRegistry（**預設空**；登記前經 IdentityPort 驗證；**測試外不 seed**；支援撤銷）；MockIdentity（只對 fixture 回 verified；偽造批准→不 verified）；FakeCertification（valid/fp/digest 可控）；FixedClock。
- **允許修改補充**：`src/adapters/mod.rs`（只加 `pub mod x;`）。
- **補充**：
  - 四個 fake 都要能注入 `Unavailable`（T05 之後不能再改它們）。
  - registry 經建構時注入的 `IdentityPort` 驗證，不 import 其他 adapter。`Unavailable` 也算未驗證 → 拒絕登記。
  - 登記時拒絕：issuer 與 subject 相同、含萬用字元 `*`。版本必須大於同一 `grant_id`，以及同一 action＋resource＋target（不論 subject、`grant_id`）已登記過的最大版本（含已撤銷），否則拒絕登記（理由見 03 §3.1.1）。不可用重新登記讓已撤銷的版本復活。
  - 撤銷只把狀態改成 revoked，不改版本。`grant` 回傳四項相符、最後登記的那一張（含已撤銷的），不可退回更早的有效 grant。
  - `revoke` 不要求撤銷者證明，P2 不實作；列為 P3 啟用前必備的待辦（03 §3.3）。
- **完成定義**：共通＋02-6 與 adapter 單元 Green；斷言空 registry 不被 seed。
- **工時**：3 h

### T05 PD-DA-EVALUATE-APP-01：app/evaluate 串接＋FileAuditStore
- **所屬**：S-DA-01,02 / **層級**：應用＋adapter（≤2）
- **scenarioIds**：01-1、01-2、01-5、01-6、02-12、02-13（integration）
- **TDD 封包**：06 §2 整合表、§3（02-12/02-13）、§1 fixtures
- **允許修改**：`src/app/evaluate.rs`、`src/adapters/audit_file.rs`（新，append-only）、`src/adapters/platform_fake.rs`（新，只讀）、`src/adapters/policy_fake.rs`（新，只讀）、`src/adapters/mod.rs`（只加 `pub mod x;`）、`tests/evaluate_app.rs`（新）
- **要做的事**：app 經各 Port 收證據→組 snapshot→呼叫 `evaluate_core`（T03）→經 AuditStore append 一筆。空 registry→DENIED＋稽核（grant_id null、evidence_refs 列缺項）；本地 JSON 非 grant；請求文字當資料；全決策皆稽核且**無 token/祕密**；任一依賴 Unavailable→不 ALLOWED（結果依 03 §3.1.2）。
- **補充**：
  - 依 03 §3.1.1 提供 `collect_snapshot` 與 `append_audit`（`pub(in crate::app)`），`evaluate` 自己也用它們；T08、T10 直接呼叫，不重寫。
  - FakePolicy 預設 `dispatch_enabled`、`budget_available` 都是 false；只有測試 fixture 會打開。
  - FakePlatformStatus 要能依呼叫次序給不同結果，並能注入 `Unavailable`、`diff_paths: None`、不同的 PR 實際 target、各閘門綁不同 head、各種 `remote`／`post_merge`、asset 現況（T08、T10、T12 不能再改它）。
  - Clock 或 Policy 失敗：稽核填佔位值並記 `missing:clock`／`missing:policy`，**決策必為 DENIED 或 BLOCKED，絕不可能 ALLOWED**。
  - `next_decision_id` 或 `append` 失敗：原本 ALLOWED → BLOCKED，其他維持原決策。
  - FileAuditStore 只做 `to_fields`→JSON 的轉換；寫入前呼叫 `validate`，不過就回 `Rejected`、不寫。重新開啟檔案後 `decision_id` 不可重複。既有內容讀不懂 → 回錯誤，不可覆寫或截斷。
- **保護範圍**：`core/`（T03 規則不改）、其他 adapters。
- **完成定義**：共通＋上列 integration Green。
- **工時**：4 h

### T06 PD-DA-DIFFSCOPE-01：core/diff_scope（AT-G1）＋evaluator 掛鉤
- **所屬**：S-DA-03 / **層級**：領域（純）
- **scenarioIds**：03-1、03-2、03-3、03-4；03-5（結構，掃描）、03-6（文字當資料）
- **TDD 封包**：06 §4
- **允許修改**：`src/core/diff_scope.rs`（新）、`src/core/evaluator.rs`（掛鉤，不改既有判定）、`tests/diff_scope.rs`（新）
- **要做的事**：`classify_diff(paths, protected)`：命中受保護路徑（guard/validate-board/hooks/CI/`.feature`）→ gate-weakening；evaluator 對 `pr.merge` 命中即 **DENIED，不論是否有 grant**；一般檔不擋；路徑比對用 **LESSONS 邊界語意**（結尾分隔符、`\\`、大小寫、`..`、`.bak`、兄弟目錄），不用字串前綴。受保護路徑清單為輸入（安全預設）。
- **補充**：
  - 清單來自 `PolicyStatus.protected_paths`，寫法見 03 §3.1.1。實際清單＝內建預設**加上**設定，**設定只能增加、不能縮減**；設定為空 → DENIED。
  - `diff_paths` 為 `None` → DENIED，不可當成空清單。無法正規化的路徑視為命中。
  - 沒有任何輸入欄位承載 PR 內文；03-6 以「請求文字欄位含該句，結果不變」測。
  - Owner 2026-12-25 決定：逐項清單無法保證完整，另加「產品資料夾」判定（03 §3.1.1），由 T14 實作。本張範圍不變。
- **治理標注**：**不碰 guard**。
- **完成定義**：共通＋03-* Green；02-* 不退步。
- **工時**：3 h

### T07 PD-DA-EXECUTOR-FAKE-01：MergeExecutorPort＋FakeMergeExecutor
- **所屬**：S-DA-04 / **層級**：adapter
- **scenarioIds**：04-2（fake-only 結構，型別＋掃描＋layering）
- **允許修改**：`src/adapters/merge_fake.rs`（新）、`tests/executor_structural.rs`（新，或併入 structural.rs）
- **要做的事**：FakeMergeExecutor 記憶體記錄「本該合併什麼」＋驗 expected head；**不 import net/process**；MergeExecutorPort **無 force/bypass 參數**（結構掃描＋layering 釘死）。
- **相依**：T01、T03（T03 之前 `authorize` 產生不了憑證）。
- **允許修改補充**：`src/adapters/mod.rs`（只加 `pub mod x;`）、`tests/support/`。
- **補充**：`apply_merge` 只收 `AuthorizedMerge`，測試的憑證由 `authorize` 取得。要能注入 `Rejected`、`Unavailable`（含「其實已套用」與「沒套用」兩種）與不相符的 receipt，並記錄每次呼叫的 repository、PR number、expected head、target（T08、T10 不能再改它）。憑證的 head 與 fake 目前的 head 不同 → `Rejected`，不留合併紀錄；空的 head 本來就拿不到憑證。
- **完成定義**：共通＋04-2 的型別/掃描/layering Green；斷言「到不了真實遠端」。
- **工時**：2 h

### T08 PD-DA-EXECUTE-APP-01：app/execute preflight＋operation key＋post-merge
- **所屬**：S-DA-04 / **層級**：應用
- **scenarioIds**：04-1、04-3、04-4、04-5、04-6（integration）
- **TDD 封包**：06 §5 整合表
- **相依**：T05、T06、T07。
- **允許修改**：`src/app/execute.rs`、`tests/execute_app.rs`（新）
- **要做的事**：ALLOWED→preflight 重讀（授權/政策/認證/head/平台）→組 operation key（repo+PR+head+target+action）→序列化競爭→呼叫 FakeMergeExecutor（T07）→驗回傳 SHA/target→post-merge pass→COMPLETE_AND_TRIGGER；head 改變→BLOCKED、executor 不呼叫；無 expected head→拒絕；稽核記 fake external_operation_id、無祕密。
- **補充**：步驟、順序與每種失敗的回傳照 03 §3.4 的「`execute` 的步驟」。特別是：
  - 傳入的 `decision` 不可採信；**一定要用 `collect_snapshot` 重讀全部證據並呼叫 `authorize`**，每次 `execute` 只呼叫一次。錯誤型別是 `Refusal`。
  - 只有 `remote == NotApplied` 才呼叫 executor；`Applied`／`Unknown` → `Ok(RECONCILE)`。
  - 先寫 ALLOWED 稽核、再 `reserve`、再呼叫；稽核寫不進去就不執行。
  - `Rejected` → `release`＋`Err(BLOCKED)`；`Unavailable` → 保留 InFlight＋`Ok(RECONCILE)`，不重試。`Err` 永不為 ALLOWED。
  - 核對 receipt 與 `RemoteState::Applied` 的 `result_ref`、`target`；`post_merge` 還沒有結論 → RECONCILE，不可算完成。
  - 序列化靠 `reserve` 的原子性。本張還沒有冪等 adapter，測試用自己的 stub。`publish` 傳 `None`；`AuthorizedOperation::Publish` 分支先回 `Err(BLOCKED)`，由 T12 接上。
- **保護範圍**：`core/`、`adapters/`（T07 不改）。
- **完成定義**：共通＋04-* integration Green。
- **工時**：4 h

### T09 PD-DA-IDEMPOTENCY-01：IdempotencyStorePort＋去重
- **所屬**：S-DA-05 / **層級**：應用＋adapter
- **scenarioIds**：05-1、05-2、05-3、05-4
- **TDD 封包**：06 §6
- **允許修改**：`src/adapters/idempotency_mem.rs`（新）、`src/adapters/mod.rs`（只加 `pub mod x;`）、`src/app/execute.rs`（去重掛鉤）、`tests/idempotency.rs`（新）
- **要做的事**：只以 operation key 去重（grant 版本是紀錄內容）；重複事件→NO_DUPLICATE_EFFECT、executor 不再呼叫、無第二筆副作用稽核；不同 head＝新 operation；in-flight 重放→解析為已記錄結果；store 無祕密。
- **補充**：
  - 重放結果照 03 §3.4 的表：`InFlight` → `Ok(RECONCILE)`；已完成的 `BLOCK_DOWNSTREAM_AND_ESCALATE` → **回原結果，不可回 `NO_DUPLICATE_EFFECT`**。查重在 preflight 之前，命中時不寫稽核。
  - **重新核發 grant 不能重送**：同 key 已有任何版本的紀錄，`reserve` 就回該紀錄。`complete`／`release` 的版本不符 → `Rejected`。
  - 實作唯讀的 `in_flight`，讓卡住的操作查得到（03 §3.4「卡住的操作」）。
  - `complete` 只接受 `COMPLETE_AND_TRIGGER` 與 `BLOCK_DOWNSTREAM_AND_ESCALATE`；`release` 只能移除 InFlight。
  - 05-4（Owner 2026-12-25 修訂）：每筆紀錄最多只有 operation key、grant 版本、狀態、保留時間（`reserved_at`）與稽核編號（`decision_id`）。`decision_id` 已實作，`reserved_at` 尚未實作（§4.1）；沒有任何自由文字欄位。
- **完成定義**：共通＋05-* Green；T08 不退步。
- **工時**：2 h

### T10 PD-DA-RECONCILE-01：app/reconcile 撤銷/對帳/平台/post-merge 失敗
- **所屬**：S-DA-06 / **層級**：應用
- **scenarioIds**：06-1、06-2、06-3、06-4、06-5、06-6、06-7
- **TDD 封包**：06 §7
- **允許修改**：`src/app/reconcile.rs`、`tests/reconcile.rs`（新）
- **要做的事**：提交前撤銷→DENIED、不執行；送出後撤銷/遠端不明→RECONCILE（查權威、不盲目重試、不承諾撤回）；平台拒絕→BLOCKED never bypass；post-merge 失敗→BLOCK_DOWNSTREAM_AND_ESCALATE、下游不釋放、需另行授權恢復；**絕不 force-push**；所有拒絕路徑無未授權遠端副作用；稽核無祕密。
- **補充**：
  - 簽名用 `ReconcilePorts`；key 自己組、派發時的版本取自紀錄。規則照 03 §3.4 的「`reconcile`」。它沒有 executor，不可能重送。
  - 能確定結果時才 `complete`，讓紀錄離開 InFlight；**絕不呼叫 `release`**。
  - 派發後重新核發 grant → 不自動結案，回 `Ok(RECONCILE)`。沒有紀錄 → `Err(BLOCKED)`，由 Owner 人工結案。
  - 06-1 與 executor 拒絕的部分走 `execute`；測試可呼叫它，但本張不改 `execute.rs`。
- **完成定義**：共通＋06-* Green。
- **工時**：4 h

### T11 PD-DA-ASSET-CONTRACTS-01：Action::AssetPublish＋asset 證據映射
- **所屬**：S-DA-07 / **層級**：領域（純）
- **scenarioIds**：07-4（同 core 同不變量，無 domain 分叉）
- **TDD 封包**：06 §8 單元表
- **允許修改**：`src/core/contracts.rs`（加 `Action::AssetPublish`、asset 證據型別）、`tests/asset_core.rs`（新）
- **要做的事**：加 asset.publish 的 action/resource(asset ID)/target(channel) 與 immutable digest/manifest 證據映射；**evaluator 不分叉**（同一 `evaluate_core`）；asset.publish 的 default-deny/exact/forbidden 與 pr.merge 一致。
- **補充**：`AssetVersion`、`AssetEvidence` 與相關欄位已在 T01 定好，本張只加 `Action::AssetPublish`、它的 `as_str`、`OperationKey::for_request`、`required_evidence` 與 `AuthorizedOperation::for_allowed_request` 的 asset 部分（缺 version／digest 或為空 → `None`），不加欄位，也不改 `evaluator.rs`。「grant 綁定的 digest」＝`AuthorityRequest.asset.digest`，「現行 digest」＝`PlatformStatus.asset.digest`；version 或 digest 不同 → BLOCKED。受保護路徑規則只適用 pr.merge。
- **完成定義**：共通＋07-4 unit Green；pr.merge 既有 unit 不退步。
- **工時**：2 h

### T12 PD-DA-PUBLISH-FAKE-01：PublishExecutorPort＋FakePublishExecutor＋發布路徑
- **所屬**：S-DA-07 / **層級**：應用＋adapter
- **scenarioIds**：07-1、07-2、07-3、07-6
- **TDD 封包**：06 §8 整合表
- **允許修改**：`src/adapters/publish_fake.rs`（新）、`src/adapters/mod.rs`（只加 `pub mod x;`）、`src/app/execute.rs`（asset 分支，共用 preflight/operation key）、`tests/publish_app.rs`（新）
- **要做的事**：FakePublishExecutor 以 version＋digest 為鍵、拒覆寫；ALLOWED asset→發布→COMPLETE_AND_TRIGGER（不接真實 registry）；digest 變更→BLOCKED；重發同 version+digest→NO_DUPLICATE_EFFECT；不明→RECONCILE（查 registry）；無祕密。
- **允許修改補充**：`tests/support/`（加 asset 的合格快照）。
- **補充**：fake 只收 `AuthorizedPublish`，測試的憑證由 `authorize` 取得。receipt 的 asset ID、channel、version、digest 都要核對。與 merge 共用 03 §3.4 的同一套步驟，只差呼叫哪個 executor。`ExecutePorts.publish` 為 `None` → `Err(BLOCKED)`。同一 version 但 digest 不同 → fake 回 `Rejected`，不覆寫。
- **完成定義**：共通＋07-1/07-2/07-3/07-6 Green；merge 路徑不退步。
- **工時**：3 h

### T13 PD-DA-REGRESSION-01：v0.2.0 回歸保留＋全包分層/結構最終確認
- **所屬**：S-DA-07 / **層級**：回歸/保護
- **scenarioIds**：07-5（v0.2.0 回歸綠）
- **允許修改**：本文件的 T13 與 §7、06 §8 的 07-5、看板的本卡與 07-5；不改 v0.2.0 基線原始碼，不加 `tests/regression.rs`（CI 讀不到基線，加了只會是空測試）
- **Owner 決定（2026-12-25）**：v0.2.0 基線套件（`AIAD_UniversalLoopRuntime_v0.2.0.zip`）與其內容**不進版控**。07-5 由**獨立驗證者在本機執行**，以紀錄驗收，CI 不涵蓋；仍不可用空測試或略過代替。
- **驗收方式**：
  1. 核對 zip 的 SHA-256 是 `3d66cc64280519120e30497d2f680400c8ad2a53b47a72f4834637fbe5e16d7d`。從 2026-12-25 起以此為「基線未改」的比對基準；不符就停下回報。
  2. 複製到版控外的空暫存資料夾解開，不動原檔。需要 Python 與套件 `requirements.txt` 列的相依。
  3. 在解開後的套件根目錄執行，兩個都要通過，而且不可有略過的測試：
     - `python -m unittest discover -s runtime_tests -v`
     - `python tests/validate_static.py`（要設環境變數 `PYTHONUTF8=1`，否則在預設編碼不是 UTF-8 的 Windows 會讀檔失敗）
  4. 跑完再核對一次雜湊，把日期、驗證者、Python 版本與結果記在看板卡。
- **驗收紀錄（2026-12-25，獨立驗證者，非本卡開發者）**：PASS。Python 3.12 與 3.14 各 36/36、無略過；`validate_static.py` 通過；zip 與解開的檔案前後雜湊不變。
- **已知限制**：只在 Windows 本機驗證，Linux、macOS 未測。「基線未改」的依據是與本機交付包內同名檔的雜湊相同；版控沒有更早的紀錄可比對。
- **要做的事**：確認保留的 Universal Loop Runtime v0.2.0 回歸套件全綠、基線原始碼未改；跑一次全包 `cargo test -p eluslot-authority`＋layering＋structural＋clippy 作最終保護性確認。
- **完成定義**：共通＋07-5 Green；全包所有 AT 測試與保護性測試 Green。
- **工時**：2 h

### T14 PD-DA-DIFFSCOPE-02：產品資料夾判定（Owner 2026-12-25 追加）
- **所屬**：S-DA-03 / **層級**：領域（純）
- **scenarioIds**：03-1、03-2、03-3、03-4
- **允許修改**：`src/core/diff_scope.rs`、`src/core/evaluator.rs`（掛鉤）、`tests/diff_scope.rs`；`tests/support/mod.rs` 與 `tests/evaluator.rs` 只換 fixture 路徑，不動斷言；03 §3.1.1、§3.1.2 與本檔的對應段落
- **要做的事**：`pr.merge` 的 `diff_paths` 只要有一個路徑不在 `apps/`、`docs/` 內 → DENIED，用獨立的 verdict 與理由。規則見 03 §3.1.1「產品資料夾」。
- **補充**：
  - 逐項清單與它的比對不變，兩個判定都要通過。03-4 表的「不命中」只指逐項清單，`.feature` 不改。
  - 改名的新舊路徑都要在資料夾內。設定不可放寬。`asset.publish` 不受影響。
  - 判定只會變嚴：原本 DENIED 的仍是 DENIED。
  - **已知限制**：`apps/` 內的 `Cargo.toml`、`build.rs` 與測試檔本身就是檢查的內容，本規則不攔，只能靠獨立驗收把關。
- **測試（unit）**：`s_da_03_3_diff_outside_product_folders_denied`、`s_da_03_3_only_two_folders_of_the_repository_are_open`、`s_da_03_3_rename_across_the_product_folders_denied`、`s_da_03_3_settings_cannot_open_other_folders`、`s_da_03_3_folder_rule_is_for_merges_only`、`s_da_03_1_protected_path_comes_before_the_folder_rule`
- **治理標注**：**不碰 guard**。含規格文字，PR 的合併需 Owner 點名授權。
- **完成定義**：共通＋03-* Green；02-*、07-* 不退步。
- **工時**：2 h

## 4.1 稽核補強：現行程式與規格的差距（2026-12-25）

規格見 03 §3.5。以下是 main `2f3827d6` 的程式與它的差距。**差距 1、2 已實作；差距 3、4 尚未建卡、未派工。**

| # | 現況 | 目標 |
|---|---|---|
| 1（已實作） | `execute` 寫 ALLOWED 之後，`reserve` 失敗或回已有的紀錄時直接回覆，沒有第二筆稽核 | 補「未送出」稽核 |
| 2（已實作） | `complete` 只存結果，紀錄沒有 `decision_id`；`append_audit` 也不回傳它。多筆結果稽核只能靠 reason 比對哪一筆算數 | 紀錄指到對應的稽核 |
| 3 | 紀錄沒有任何時間；`in_flight` 只有 key、版本與狀態 | 紀錄含 `reserved_at` |
| 4 | `FakePublishExecutor` 已拒絕內容 digest 改變與同 version 不同 digest。`ports/` 的說明寫了後者，並以「錯誤的意思與 `MergeExecutorPort` 相同」間接涵蓋「不確定就回 `Unavailable`」；**沒有寫的是「內容 digest 已變就拒絕」** | port 說明補上「內容 digest 已變就拒絕」與寫入後核對的要求 |

**後續工單（依序）**

| 暫定 ID | 內容 | 改動範圍 | 相依 | 工時 | P3 接真實執行端前必須完成 |
|---|---|---|---|---|---|
| PD-DA-NOTSENT-AUDIT-01 | **已實作**。差距 1；`append_audit` 改為回傳 `decision_id` | `app/evaluate.rs`、`app/execute.rs`、`tests/execute_app.rs` | 無 | 3 h | **是** |
| PD-DA-RECORD-AUDITID-01 | **已實作**。差距 2；結果與 `decision_id` 一次寫入 | `ports/`、`idempotency_mem.rs`、`app/execute.rs`、`app/reconcile.rs`、03 §3.1.1 與相關測試 | PD-DA-NOTSENT-AUDIT-01 | 5 h | **是** |
| PD-DA-RECORD-TIME-01 | 差距 3 | 同上 | PD-DA-RECORD-AUDITID-01 | 3 h | **是** |
| PD-DA-PUBLISH-CONTRACT-01 | 差距 4；只改說明，並確認 fake 的測試涵蓋三項要求 | `ports/`、03 §3.1.1、`tests/publish_app.rs` | 無 | 1 h | 合併端不需要；**接真實發布執行端前必須完成**（`asset.publish` 真實化不在 P3 範圍） |

- 改 `ports/` 的簽名時，所有測試的 stub 要一起改才能編譯，所以 PD-DA-RECORD-AUDITID-01 與 PD-DA-RECORD-TIME-01 會超過 5 個檔；每張仍只有一個行為。
- **`Copy` 的影響**：`OperationState`、`OperationRecord` 現在是 `Copy`，存入文字後就不是了。PD-DA-RECORD-AUDITID-01 要一起改：取值改成借用或 `clone`，四個測試檔用 `const` 定義的 `Completed` 狀態改成函式，`tests/surface.rs` 固定的簽名也要更新。所以工時由 4 h 改為 5 h；PD-DA-RECORD-TIME-01 排在它後面，不必再做一次，維持 3 h。
- 原本規劃的 PD-DA-RECORD-SPEC-01（修訂規格）**不再需要**：Owner 已決定，規格由本次修訂完成；§3.1.1 的程式片段由上面各張在改程式時同步。
- 要在 P3 的 `PD-P3-DA-RECON-01`（檔案式冪等紀錄）之前完成：P3 工單不改 `ports`，而且檔案格式一旦有資料，再加欄位就要遷移。
- 「卡住操作的定期檢查與通知」（P3 07 的派工前必補項目）要用 `reserved_at`，所以排在 PD-DA-RECORD-TIME-01 之後。

**已決定（Owner 2026-12-25）**

- **D-AUD-1＝A**：S-DA-05-4 改為每筆紀錄最多只有 operation key、grant 版本、狀態、保留時間（`reserved_at`）與稽核編號（`decision_id`）；「不存 token 或憑證」不變。保留時間與 key 存在同一筆，不會不一致。
- **D-AUD-2＝核准修訂凍結的 `ports/`**：只限 03 §3.5 列出的契約（`IdempotencyStorePort` 的 `reserve`、`complete`，`OperationRecord`、`OperationState`，以及 `PublishExecutorPort` 的說明文字）。其他 `ports/` 內容仍凍結。

## 5. 切片規則檢查

| 規則 | T01 | T02 | T03 | T04 | T05 | T06 | T07 | T08 | T09 | T10 | T11 | T12 | T13 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 情境 1–3 | 骨架* | 1 ✓ | 多*（純判定分支） | 1 ✓ | 多*（同 app 落地） | 4* | 結構 | 多*（同 execute 路徑） | 4* | 多*（同 reconcile 路徑） | 1 ✓ | 4* | 1 ✓ |
| 改檔 ≤5 | 多*（全新骨架） | ✓ 2 | ✓ 3 | 6* | 6* | ✓ 3 | ✓ 3 | ✓ 2 | ✓ 4 | ✓ 2 | ✓ 2 | ✓ 4 | ✓ 1 |
| 跨層 ≤2 | 骨架 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 2 | ✓ 1 | ✓ 1 | ✓ 1 | ✓ 2 | ✓ 1 | ✓ 1 | ✓ 2 | ✓ 保護 |
| 可獨立合併 | ✓ | ✓(T01) | ✓(T02) | ✓(T01) | ✓(T01,T03,T04) | ✓(T03) | ✓(T01,T03) | ✓(T05,T06,T07) | ✓(T08) | ✓(T08) | ✓(T03) | ✓(T08,T11) | ✓ |
| 不開「第 1/N 部分」 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| 不需 Feature Flag | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |

**標 `*` 的例外（理由）**
- **T01 骨架**：全新 crate 的可編譯骨架是一個 cohesive 單位，再切會留下無法編譯的狀態；無行為情境，分層/結構掃描為保護性。
- **T03（多情境）**：同一個純判定函式 `evaluate_core` 的各分支（exact/mandatory/有效期/閘門/forbidden），拆開只會留半條規則；1 層、檔案少、一個代理上下文放得下。
- **T05／T08／T10／T12（多情境）**：各自是同一條落地路徑（evaluate／execute／reconcile／publish）的成功＋邊界＋治理/安全斷言，屬同一個改動，拆開會互相改到同幾行。
- **T04／T05（6 個檔）**：其中一個是 `adapters/mod.rs` 的一行接線，其餘是很小的 fake。

## 6. 範圍外

- **建看板卡（步驟 8）**：本文件不建卡、不動 `docs/board.json`。
- **guard 本體的修改**：本批不動；AT-G1 規則住 authority core。
- **真實 GitHub/asset registry adapter、排程器、CLI、啟用任何真實能力**：不在這批（P3／後續階段；見 03/04 範圍外）。

## 7. 本步驟交付與下一步

- **交付**：本工單文件（`docs/product-plan/delegated-authority/07-tasks.md`）；13 張 Task 定義，對應 06 §10 追溯表的 Task 欄。
- **已決定（Owner 2026-12-25）**：T13 的 v0.2.0 基線檔不進版控；07-5 由獨立驗證者在本機執行並留紀錄，見 T13。
- **已決定（Owner 2026-12-25 稽核補強）**：D-AUD-1、D-AUD-2，見 §4.1。PD-DA-RECORD-TIME-01、PD-DA-PUBLISH-CONTRACT-01 仍未建卡、未派工。
- **仍待 Owner**：**OQ-Epic（步驟 8 建卡前必定，建議 A＝`EPIC-P2-DELAUTH`）**、crate 確切路徑（T01 落地確認，建議 `crates/authority`）。其餘 Q1–Q7 已拍板。
- **下一步需要 Owner**：核准本工單後才進步驟 8（建 Backlog 看板卡）。步驟 8 才會以**外科式最小 diff** 追加 `docs/board.json`（Epic→Feature→Story→Task，灰燈/Backlog），本機跑 `validate-board` 驗證後再提交，**絕不整檔重新序列化**。
