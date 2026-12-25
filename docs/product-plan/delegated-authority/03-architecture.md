# AIAD P2.0 Delegated Authority — 架構骨架（預製期步驟 3）

> 層級標註：**[L1 架構]**。本文件只到「選哪種架構、切哪些模組與層、定哪些 Port、資料怎麼流、目錄長怎樣、依賴往哪個方向」這一層。各函式的實作、演算法、具體程式碼（L3）留給實作期；本文件不寫 code。
>
> 依據：[01-requirements.md](01-requirements.md)、[02-ui-ux.md](02-ui-ux.md)（Owner 2026-12-21 皆核准；Q1＝crate `eluslot-authority` 放 `crates/`、比照 `alert-monitor` 自足式六角形；Q5＝純 library、無 CLI；D-UI-1 延後）。狀態：**草案，待 Owner 核准**（本文件同時把 Q2/Q3/Q4/Q6/Q7 提給 Owner 拍板，見 §0.5、§8）。
>
> **2026-12-24 契約修訂**：T01 實作時發現 ports 不夠後續工單使用。§3.1.1 是 ports 與型別的最終簽名，T01 以它為唯一依據，合併後凍結；與其他段落不一致時以 §3.1.1、§3.1.2、§3.4 為準。修訂只會更嚴，不放寬任何規則。**2026-12-25**：Owner 核准再修訂一次，只限 §3.5「契約變更」與「發布執行端的要求」列出的項目；程式改好之前，§3.1.1 仍是現況，由實作的工單同步更新。

## 0. 本步驟最關鍵的設計主張（先講結論）

1. **判定是純領域邏輯。** evaluator 吃一份「請求 + 可信證據 + grant + 政策 + 現在時間」的快照，吐一個五值決策（ALLOWED/DENIED/WAIT/BLOCKED/RECONCILE）＋ reason ＋ evidence_refs。它不碰檔案、不連網、不綁平台，可純單元測試。default-deny、exact match、mandatory 全通過才 ALLOWED，都在這層。
2. **「繞過／強制合併」在結構上無處可放——沒有那條 port。** 整個 Port 介面裡**不存在** `bypass_protection`、`force_push`、`disable_gate`、`set_enabled`、`admin_merge` 這類方法。forbidden（self_grant、self_modify_authority、bypass_platform_protection、force_push）靠兩道結構保證：(a) evaluator 把這些請求形狀直接判 DENIED；(b) 根本沒有能表達它們的 port 方法可呼叫。這比「靠紀律不要那樣做」強（沿用 `alert-monitor` 的 `BoardWritePort` 窄契約思路）。
3. **executor 在 P2 只有 fake，結構上到不了真實遠端。** `MergeExecutorPort`／`PublishExecutorPort` 的唯一 P2 實作是**記憶體 fake**，不 import `std::net`／`std::process`／`gh`／任何 HTTP；它只記錄「本該做什麼」並回模擬結果。真實 GitHub Adapter 屬 P3，本輪不建。
4. **平台保護是權威、只讀、never bypass。** `PlatformStatusPort` 只**讀**平台事實（分支保護、head SHA、CI／review 結論、合併後遠端結果）；它沒有任何「寫」或「繞過」方法。平台拒絕 → BLOCKED；回應不明 → RECONCILE；合併後失敗 → BLOCK_DOWNSTREAM_AND_ESCALATE；絕不 force-push。
5. **「verified」在 P2 是測試語境的建構。** `IdentityPort`／`CertificationPort` 的 P2 fake 只對明確的測試 fixture 回「已驗證」；registry 預設為空、**測試外絕不 seed 任何 grant**；`autonomous_enabled: false`、`pr.merge enabled: false` 不動。本架構落成「引擎存在」，不等於「任何授權被開啟」。

## 0.5 本步驟提給 Owner 拍板的決策（Q2/Q3/Q4/Q6/Q7）

> 以下五題在本步驟一併提出，附建議；Owner 核准本架構時一起拍板。各題在 §8 有展開。

| 題 | 問題 | 建議（待 Owner 核准） |
|---|---|---|
| **Q2** | registry／audit／idempotency 的持久化 | **A**：P2 用**記憶體 fake（registry、idempotency）＋ append-only 檔案（audit，JSONL）**；SQLite 留後續階段。 |
| **Q3** | P2 如何模擬「verified」信任邊界 | **A**：`IdentityPort`＋`CertificationPort` 為獨立 Port；P2 fake **只對測試 fixture 回 verified**；registry 預設空、測試外不 seed；production 身份接線延後。 |
| **Q4** | 削弱閘門（AT-G1）如何在結構上判定（治理敏感） | **A**：純 core 規則，吃一份「diff 觸及的路徑清單 + 受保護路徑清單（可設定、有安全預設）」，用 **LESSONS 邊界語意**比對；任何 `pr.merge` 的 diff 命中受保護路徑（guard／validate-board／hooks／CI／`.feature`）→ **DENIED，不論是否有 grant**。**此規則完全住在 `eluslot-authority` core，不修改 guard**。 |
| **Q6** | asset.publish 第二 domain 的 fake 範圍 | **A**：建 `FakePublishExecutor`＋證據映射，做到能跑 AT16/AT17（immutable version＋digest 作冪等鍵、digest 變更 → BLOCKED），證明同一 core 支援兩 domain。 |
| **Q7** | 是否沿用 `eluslot-evid`／`eluslot-ports` | **自足（建議）**：比照 `alert-monitor`，`eluslot-authority` 自帶 `ports/`＋`core/`、**零 crate 相依**（P2 的 ports 要零依賴，而 `eluslot-ports` 帶 git／process／fs 平台概念會污染純邊界）。**概念上刻意對齊** `eluslot-evid`（`ReadyForGreen` vs `NotReady{gaps}`、append-only、「provider done ≠ green」），但 P2 不加 code 相依；是否真正共用 code 留 P3 真實 adapter 落地時再評估。 |

## 1. 架構選型

**採用專案既有的六角形（Ports & Adapters）＋ 洋蔥，不換、不加 CQRS。**

為什麼六角形特別適合這個 Feature：

- **多種 domain（driven 輸出）**：同一判定 core 要支援 `pr.merge` 與 `asset.publish`（INV-14）；每個 domain 各自提供可信證據來源與（fake）操作 adapter，core 不變。這正是 Ports & Adapters 的強項。
- **多種外部依賴且都要可降級**：registry、identity、certification、clock、platform status、audit store、idempotency store、executor——每個都是一個輸出埠、各自一個 adapter，任一失效可降級（回 WAIT/BLOCKED/RECONCILE，絕不誤放行）。
- **可測試性是風險核心**：default-deny、forbidden、AT-G1、撤銷競爭、冪等都必須能在不碰檔案／網路下跑純單元與 fake-port 整合測試；洋蔥式純領域層正是為此。
- **結構性治理保證**：窄 port ＋「沒有繞過方法」＋ fake-only executor，把治理不變量變成**編譯期／型別層**的保證，而不是紀律。

考慮過但不採用：

| 替代方案 | 不採用的理由 |
|---|---|
| 把判定寫進未來的真實 GitHub adapter／`gh` 腳本裡 | 判定與 I/O／遠端綁死，無法純單元測試，且 P2 根本不該碰真實遠端。違反分層與前提 A/B。 |
| 傳統三層（表現→業務→資料） | 沒有單一「資料庫」核心；外部依賴是多個異質來源（registry、identity、platform…）＋兩個 domain，三層撐不住替換與降級。 |
| CQRS 讀寫分離 | 本輪是「評估→（fake）執行→稽核」的單一流程，沒有讀寫效能懸殊或複雜查詢；拆兩套資料模型是過度設計。 |
| 把 grant／audit 存成新資料庫服務並內嵌判定 | 造成雙真相來源與額外耦合；P2 的持久化用最小 fake／檔案承載即可（Q2）。 |

**未來升級條件**：P3 接真實 GitHub／asset registry 時，只多 driven adapter，core 不改；若之後要多 repo／多 Owner 的複雜授權查詢或趨勢分析，再評估把 registry 讀端往 CQRS 靠。目前不做。

## 2. 技術棧

- **語言＝Rust**（沿用現有 `eluslot-*` 六角形慣例）。強型別把 §0 的「窄 port／無繞過方法／fake-only」變成編譯期保證，且與現有測試／guard 基礎設施一致。
- **crate**：新 crate，**目錄 `crates/authority`、套件名 `eluslot-authority`**（比照最新慣例：`alert-monitor` 目錄名、套件名 `eluslot-alert-monitor`）。`edition = "2021"`、`rust-version = "1.77.2"`、`#![forbid(unsafe_code)]`。
- **相依最小**：`core/` 與 `ports/` **零外部相依**；fake `adapters/` 最多用 `serde_json`（稽核／grant JSON）。P2 **不引入** `reqwest`／`octocrab`／`gh`／`std::process`／`std::net`——這在 §4 依賴圖與 §7 由 `tests/layering.rs` 強制。
- **workspace 掛載**：以**外科式最小 diff** 在 `apps/sgenaxis-desktop/Cargo.toml` 的 `members` 與 `default-members` 各追加一行 `"crates/authority"`（不動其他行）。

## 3. 模組、層次與職責

> 中性名稱描述職責與契約（輸入/輸出），非最終型別名；命名實作期定。箭頭依賴方向一律由外往內。

| 層 | 模組（暫名） | 職責 | 碰不碰 I/O / 平台 |
|---|---|---|---|
| 領域 / 核心 | **contracts** | 領域型別：`Grant`、`AuditEvent`、`Decision`（五值）、`ExecutorOutcome`、`OperationKey`、`Action`(`PrMerge`/`AssetPublish`)、`Resource`/`Target`、證據快照型別；grant/audit 對 schema 的驗證 | 否（純型別；JSON 驗證不碰 I/O，資料由外帶入） |
| 領域 / 核心 | **evaluator** | 純判定：default-deny、exact match、`delegation_policy` mandatory 全通過才 ALLOWED、`forbidden` 結構阻擋、各閘門未達 → WAIT/BLOCKED、不確定 → RECONCILE；產出 `Decision`＋reason＋evidence_refs | 否（零依賴、可純單元測試） |
| 領域 / 核心 | **diff_scope**（AT-G1） | 純規則：吃「diff 觸及路徑 + 受保護路徑清單」，用 LESSONS 邊界語意判「是否削弱閘門」→ 命中即 Deny | 否 |
| 應用 / Use Case | **app** | 編排：經各輸出埠收集證據 → 組請求快照 → 呼叫 evaluator → 產出 `Decision` → 經 AuditStorePort 落稽核；ALLOWED 時做 preflight 重讀 → operation key → 序列化 → 呼叫 fake executor → 驗證 fake 結果 → 稽核。負責冪等、撤銷/對帳、降級略過與記錄 | 只透過 Port，不直接碰 I/O |
| 輸入（driving） | **library API**（§3.3） | P2 的入口就是 app 的函式（被測試／呼叫方直接呼叫）。**不含排程器**（P2.1+ 才有） | — |
| 輸出（driven）埠 | 見 §3.1 | 對外部世界的契約，由 app 呼叫、adapter 實作 | — |
| Adapter（最外層） | 見 §3.2 | 各 Port 的 **fake** 實作；P2 唯一碰檔案的是 FileAuditStore（與可選的檔案 registry）；**無任何真實遠端 adapter** | 是（僅 fake／檔案） |

### 3.1 輸出埠（driven ports）— 契約（職責／輸入／輸出，不是程式碼）

> 錯誤一律走 `PortError { Unavailable, Rejected }`（沿用 `alert-monitor`）；`Unavailable` 代表降級，不讓流程崩。**全表沒有任何「繞過／強制／改 enabled」方法——這是 §0.2 的結構保證。**

| Port（暫名） | 職責 | 讀/寫 | 治理約束 |
|---|---|---|---|
| **RegistryPort** | 依 key 讀版本化 grant；登記「經驗證的批准」為 grant；撤銷。**預設空**；只接受經 IdentityPort 驗證的批准；本地 JSON 不構成授權 | 讀/寫 | `no_implicit_grant`；測試外不 seed；撤銷後拒新派發 |
| **IdentityPort** | 驗證 issuer／approval 是否來自可信身份服務（`verified_issuer`、`verified_approval`） | 讀 | P2 fake 只對 fixture 回 verified；偽造批准 → 不 verified（AT19） |
| **CertificationPort** | 驗證 `valid_certificate`、`loop_fingerprint_match`、`policy_digest_match` | 讀 | 認證失效 → BLOCKED（AT10）；缺 → DENIED |
| **ClockPort** | 現在時間（UTC RFC3339），判有效期用 | 讀 | 可注入假時鐘；過期/未生效 → DENIED（AT03） |
| **PlatformStatusPort** | **只讀**平台事實：分支保護規則、head SHA、CI／acceptance／independent review／安全政策結論（各自帶所綁的 head）、diff 觸及路徑、衝突、合併後遠端結果、asset 現況 | 讀 | 平台權威、never bypass（**無寫方法**）；不可用、不明 → 見 §3.1.2 |
| **PolicyPort**（新增） | 目前執行中的政策：`dispatch_enabled`、`budget_available`、`policy_digest`、`loop_fingerprint`、受保護路徑清單 | 讀 | **無寫方法**，不能用來開啟任何能力；fake 預設全關；不可用 → DENIED |
| **MergeExecutorPort** | **fake-only**：`apply_merge(AuthorizedMerge)` → 模擬結果；參數只有 core 簽發的憑證。**無** force/bypass 參數 | 寫(fake) | 結構上到不了真實遠端；expected head SHA 必填；絕不 force-push |
| **PublishExecutorPort** | **fake-only**：`publish_asset(AuthorizedPublish)` → 模擬結果；immutable version＋digest 作冪等鍵，禁覆寫已發布版本 | 寫(fake) | 同上；digest 變更 → BLOCKED（AT17） |
| **AuditStorePort** | 給出不重複的 `decision_id`；append-only 寫一筆 `AuditEvent`（符合 `authority_audit.schema.json`） | 寫 | 只追加不改；**絕不含 token/祕密**（INV-13） |
| **IdempotencyStorePort** | 只以 operation key 去重，紀錄含 grant 版本；可列出在途操作；記錄在途/已完成；executor 明確拒絕時移除在途紀錄 | 讀/寫 | 重複事件 → NO_DUPLICATE_EFFECT（AT12） |

#### 3.1.1 最終簽名（T01 的唯一依據）

> 這些簽名已放進 T01 空殼的副本編譯過：clippy 無警告，`layering` 與更新後的 `structural` 通過，`compile_fail` 正反例通過，反例的錯誤原因也逐一核對過。derive、欄位順序與註解可照慣例微調；**名稱、型別、參數不可改**。

```rust
// core/contracts.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PrMerge,
    // T11 加 AssetPublish
    /// 只用來表達「被要求做禁止的事」；一律 DENIED，沒有任何 Port 能執行。
    Forbidden(ForbiddenAction),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForbiddenAction { SelfGrant, SelfModifyAuthority, BypassPlatformProtection, ForcePush }
impl Action {
    /// 稽核與 grant 比對用的字串："pr.merge"、"self_grant"、"self_modify_authority"、
    /// "bypass_platform_protection"、"force_push"（T11 加 "asset.publish"）。
    pub fn as_str(&self) -> &'static str { unimplemented!() }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetVersion { pub version: String, pub digest: String }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRequest {
    pub subject: String,
    pub action: Action,
    pub resource: String,               // pr.merge：repository；asset.publish：asset ID
    pub target: String,                 // pr.merge：目標分支；asset.publish：channel
    pub pr_number: Option<u64>,
    pub head_sha: Option<String>,
    pub asset: Option<AssetVersion>,    // 新增；pr.merge 為 None
}

// Grant、GrantMode、GrantStatus、Rationale、Decision、IdentityStatus、CertificationStatus、
// GateState 與 AuditEvent 的欄位：維持 T01 現況，不改。

/// 欄位私有，外部不能用任意字串建構。只能經 for_request（T02 實作）；
/// AuditEvent::from_fields 在同一檔內可直接建構。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OperationKey(String);
impl OperationKey {
    pub fn as_str(&self) -> &str { &self.0 }
    /// 稽核與執行共用的唯一組法，見下方「operation key」。
    pub fn for_request(_request: &AuthorityRequest) -> OperationKey { unimplemented!() }
}

/// execute／reconcile 的拒絕。沒有 Allowed，所以「拒絕卻放行」無法編譯。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal { Denied(Rationale), Wait(Rationale), Blocked(Rationale) }
impl From<Refusal> for Decision {       // 不提供反向轉換
    fn from(refusal: Refusal) -> Decision {
        match refusal {
            Refusal::Denied(r) => Decision::Denied(r),
            Refusal::Wait(r) => Decision::Wait(r),
            Refusal::Blocked(r) => Decision::Blocked(r),
        }
    }
}

/// 一次合併的授權憑證。欄位全私有，只 derive Debug；
/// 不得有 Clone、Copy、Default、From、反序列化或任何公開建構子。
#[derive(Debug)]
pub struct AuthorizedMerge {
    operation_key: OperationKey,
    grant_version: u64,
    repository: String,
    pr_number: u64,
    expected_head_sha: String,
    target: String,
}
impl AuthorizedMerge {
    pub fn operation_key(&self) -> &OperationKey { &self.operation_key }
    pub fn grant_version(&self) -> u64 { self.grant_version }
    pub fn repository(&self) -> &str { &self.repository }
    pub fn pr_number(&self) -> u64 { self.pr_number }
    pub fn expected_head_sha(&self) -> &str { &self.expected_head_sha }
    pub fn target(&self) -> &str { &self.target }
}

/// 一次發布的授權憑證；限制與 AuthorizedMerge 相同。
#[derive(Debug)]
pub struct AuthorizedPublish {
    operation_key: OperationKey,
    grant_version: u64,
    asset_id: String,
    channel: String,
    version: String,
    digest: String,
}
impl AuthorizedPublish {
    pub fn operation_key(&self) -> &OperationKey { &self.operation_key }
    pub fn grant_version(&self) -> u64 { self.grant_version }
    pub fn asset_id(&self) -> &str { &self.asset_id }
    pub fn channel(&self) -> &str { &self.channel }
    pub fn version(&self) -> &str { &self.version }
    pub fn digest(&self) -> &str { &self.digest }
}

#[derive(Debug)]
pub enum AuthorizedOperation { Merge(AuthorizedMerge), Publish(AuthorizedPublish) }
impl AuthorizedOperation {
    /// 唯一的憑證建構處，只有 core::evaluator::authorize 可以呼叫。
    /// 必要欄位缺值或為空字串、或 action 沒有對應操作 → None。
    pub(in crate::core) fn for_allowed_request(
        request: &AuthorityRequest,
        grant_version: u64,
    ) -> Option<Self> {
        let filled = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        match request.action {
            Action::PrMerge => Some(Self::Merge(AuthorizedMerge {
                operation_key: OperationKey::for_request(request),
                grant_version,
                repository: filled(&request.resource)?,
                pr_number: request.pr_number?,
                expected_head_sha: filled(request.head_sha.as_deref()?)?,
                target: filled(&request.target)?,
            })),
            _ => None,                  // T11 加 AssetPublish → Self::Publish
        }
    }
}

/// authorize 的結果。
#[derive(Debug)]
pub enum Authorization {
    Authorized { operation: AuthorizedOperation, rationale: Rationale },
    Refused(Refusal),
    /// 判定通過，但 remote 不是 NotApplied：不執行，去對帳。
    NeedsReconcile(Rationale),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutorOutcome {
    CompleteAndTrigger,
    BlockDownstreamAndEscalate,         // 由 BlockDownstream 改名
    NoDuplicateEffect,
    Reconcile,
}

/// 一個閘門的結論，以及這個結論是針對哪個 head。None＝不知道，不算滿足。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateEvidence { pub state: GateState, pub head_sha: Option<String> }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetEvidence {
    pub version: String,
    pub digest: String,                 // 平台上「現在」的 digest
    pub manifest: GateState,
    pub required_gates: GateState,      // geometry／visual／runtime 等必要閘門的合併結論
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteState {
    NotApplied,
    /// result_ref：pr.merge 為 merge SHA；asset.publish 為已發布的 digest。
    Applied { external_operation_id: String, result_ref: String, target: String },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformStatus {
    pub head_sha: Option<String>,
    /// 平台回報的 PR 實際目標分支（base）。None＝讀不到。asset.publish 為 None。
    pub target: Option<String>,
    pub ci: GateEvidence,
    pub acceptance: GateEvidence,       // 新增
    pub review: GateEvidence,
    pub security: GateEvidence,
    pub protection: GateEvidence,       // 對應 platform_permission
    pub no_conflicts: GateEvidence,
    pub diff_paths: Option<Vec<String>>,// None＝讀不到、不完整，或讀取前後 head 不同；改名／搬移要列新舊兩個路徑
    pub post_merge: GateState,
    pub remote: RemoteState,
    pub asset: Option<AssetEvidence>,   // 新增；pr.merge 為 None
}

/// 目前執行中的政策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyStatus {
    pub dispatch_enabled: bool,
    pub budget_available: bool,
    pub policy_digest: String,
    pub loop_fingerprint: String,
    pub protected_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestSnapshot {
    pub request: AuthorityRequest,
    pub now: Option<String>,
    pub grant: Option<Grant>,
    pub identity: Option<IdentityStatus>,
    pub certification: Option<CertificationStatus>,
    pub policy: Option<PolicyStatus>,   // 新增
    pub platform: Option<PlatformStatus>,
}

/// 這個 action 必須通過的一項平台證據。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredEvidence {
    pub name: &'static str,
    pub state: GateState,
    /// 證據綁定的 head（或 asset 版本＋digest）＝請求的＝平台現在的。任一不明即 false。
    pub revision_matches: bool,
}
impl RequestSnapshot {
    /// 依 action 列出必要證據，evaluator 只逐項檢查，不依 domain 分支。
    /// 空清單代表「沒有定義」，不是「全部通過」。T03 實作 pr.merge，T11 實作 asset.publish。
    pub fn required_evidence(&self) -> Vec<RequiredEvidence> { unimplemented!() }
}

// core/evaluator.rs（evaluate_core 的簽名不變；authorize 在 T01 就寫好，判定由 T03 實作）
/// 唯一能產生憑證的函式。一定先呼叫 evaluate_core，再看 remote。
pub fn authorize(snapshot: &RequestSnapshot) -> Authorization {
    let rationale = match evaluate_core(snapshot) {
        Decision::Allowed(r) => r,
        Decision::Denied(r) => return Authorization::Refused(Refusal::Denied(r)),
        Decision::Wait(r) => return Authorization::Refused(Refusal::Wait(r)),
        Decision::Blocked(r) => return Authorization::Refused(Refusal::Blocked(r)),
        Decision::Reconcile(r) => return Authorization::NeedsReconcile(r),
    };
    if !matches!(&snapshot.platform, Some(p) if p.remote == RemoteState::NotApplied) {
        return Authorization::NeedsReconcile(rationale);
    }
    let operation = snapshot.grant.as_ref()
        .and_then(|g| AuthorizedOperation::for_allowed_request(&snapshot.request, g.version));
    match operation {
        Some(operation) => Authorization::Authorized { operation, rationale },
        None => Authorization::Refused(Refusal::Blocked(Rationale {
            reason: "operation fields are missing".to_owned(),
            evidence_refs: vec!["missing:operation_fields".to_owned()],
        })),
    }
}
```

```rust
// ports/mod.rs（PortError、RegistryPort、IdentityPort、CertificationPort、ClockPort、
// PlatformStatusPort、MergeReceipt 維持 T01 現況，不改）

/// 唯讀。沒有任何能改變開關、預算或清單的方法。
pub trait PolicyPort {
    fn policy(&self, request: &AuthorityRequest) -> Result<PolicyStatus, PortError>;
}

pub trait MergeExecutorPort {
    /// 只收 core 簽發的憑證；以值傳入，一張憑證最多呼叫一次。
    /// expected_head_sha 不是目前 head 時必須回 Rejected。
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishReceipt {
    pub asset_id: String,               // 新增
    pub channel: String,                // 新增
    pub version: String,
    pub digest: String,
    pub external_operation_id: String,
}

pub trait PublishExecutorPort {
    /// 同上。以下情況必須回 Rejected，不發布（§3.5，PD-DA-PUBLISH-CONTRACT-01）：
    /// - 送出當下用實際要發布的內容算出的 digest 與憑證不同；
    /// - 同一素材同一 version 已有不同 digest 的內容，不論在哪個 channel。
    /// 檢查與寫入之間不可留下空窗；做不到就在寫入後核對。核對不符、無法核對或不確定
    /// 有沒有寫入 → Unavailable，不可回 Rejected；核對相符照常回 receipt。
    fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError>;
}

pub trait AuditStorePort {
    /// 不重複的 decision_id；重新啟動後也不可重複。
    fn next_decision_id(&mut self) -> Result<String, PortError>;
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError>;
}

/// 一個 operation key 只有一筆紀錄；grant 版本是紀錄內容，不是查詢條件。
#[derive(Debug, Clone, PartialEq, Eq)]
/// reserved_at：保留的時間，寫入後不改（§3.5，PD-DA-RECORD-TIME-01）。
pub struct OperationRecord { pub grant_version: u64, pub reserved_at: String, pub state: OperationState }

/// decision_id：結案的那筆稽核；同一個操作有多筆時，只有它算數（§3.5，PD-DA-RECORD-AUDITID-01）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationState { InFlight, Completed { outcome: ExecutorOutcome, decision_id: String } }

pub trait IdempotencyStorePort {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError>;
    /// 沒有紀錄 → 記為 InFlight 並回 None。**任何版本**已有紀錄 → 不改動，回該紀錄。
    /// reserved_at 不是真實的 UTC 時間（含佔位值）→ Rejected，不改動。
    fn reserve(&mut self, operation_key: &OperationKey, grant_version: u64, reserved_at: &str)
        -> Result<Option<OperationRecord>, PortError>;
    /// 只接受 InFlight 的紀錄、相同版本，以及 CompleteAndTrigger 或
    /// BlockDownstreamAndEscalate；其餘，以及空白的 decision_id，回 Rejected，不改動。
    /// 結果與 decision_id 一次寫入，不可只存一半。
    fn complete(&mut self, operation_key: &OperationKey, grant_version: u64,
                outcome: ExecutorOutcome, decision_id: &str) -> Result<(), PortError>;
    /// 移除 InFlight 紀錄。只可在 executor 明確回 Rejected（確定沒有生效）後呼叫；
    /// 沒有紀錄、版本不符或已 Completed 時回 Rejected，不改動。
    fn release(&mut self, operation_key: &OperationKey, grant_version: u64) -> Result<(), PortError>;
    /// 唯讀：所有 InFlight 的（operation key 文字, 紀錄），用來找出卡住的操作。
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError>;
}
```

```rust
// app/evaluate.rs
pub struct EvaluatePorts<'a> {
    pub registry: &'a dyn RegistryPort,
    pub identity: &'a dyn IdentityPort,
    pub certification: &'a dyn CertificationPort,
    pub clock: &'a dyn ClockPort,
    pub policy: &'a dyn PolicyPort,     // 新增
    pub platform: &'a dyn PlatformStatusPort,
    pub audit: &'a mut dyn AuditStorePort,
}
pub fn evaluate(ports: &mut EvaluatePorts<'_>, request: &AuthorityRequest) -> Decision;

// app/execute.rs
pub struct ExecutePorts<'a> {
    pub evidence: EvaluatePorts<'a>,
    pub idempotency: &'a mut dyn IdempotencyStorePort,
    pub merge: &'a mut dyn MergeExecutorPort,
    pub publish: Option<&'a mut dyn PublishExecutorPort>, // 新增；None＝asset.publish 一律 BLOCKED
}
pub fn execute(
    ports: &mut ExecutePorts<'_>,
    request: &AuthorityRequest,
    decision: &Decision,
) -> Result<ExecutorOutcome, Refusal>;

// app/reconcile.rs
pub struct ReconcilePorts<'a> {         // 新增；沒有 executor，所以不可能重送
    pub evidence: EvaluatePorts<'a>,
    pub idempotency: &'a mut dyn IdempotencyStorePort,
}
pub fn reconcile(
    ports: &mut ReconcilePorts<'_>,
    request: &AuthorityRequest,
) -> Result<ExecutorOutcome, Refusal>;
```

由 T02 加在 `core/contracts.rs`（core 維持零相依；JSON 文字的解析留在 adapter 與測試）：

```rust
/// 已解析的 JSON 值，與任何 JSON 函式庫無關。小數或超出 i64 的數字轉成 Other。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Null, Bool(bool), Integer(i64), Text(String),
    List(Vec<FieldValue>), Object(Vec<(String, FieldValue)>), Other,
}
/// 只帶欄位名稱，不帶欄位內容（內容可能是祕密）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError { Missing(String), Unknown(String), Duplicate(String), Invalid(String) }

impl Grant {
    pub fn from_fields(fields: &[(String, FieldValue)]) -> Result<Grant, ContractError>;
}
impl AuditEvent {
    pub fn from_fields(fields: &[(String, FieldValue)]) -> Result<AuditEvent, ContractError>;
    pub fn to_fields(&self) -> Vec<(String, FieldValue)>;
    pub fn validate(&self) -> Result<(), ContractError>;
}
/// 稽核佔位值，只在 §3.1.2 的情況使用；正常資料出現這些值時視為缺少證據。
pub const AUDIT_TIME_PLACEHOLDER: &str = "1970-01-01T00:00:00Z";
pub const AUDIT_DIGEST_PLACEHOLDER: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";
```

由 T05 加在 `app/evaluate.rs`，供 T08、T10 共用（它們不能改這個檔）：

```rust
/// 重新讀取全部證據，不寫稽核、不判定。
pub(in crate::app) fn collect_snapshot(ports: &EvaluatePorts<'_>, request: &AuthorityRequest) -> RequestSnapshot;
/// 組出並寫入一筆稽核；佔位值規則（§3.1.2）只在這裡實作一次。
pub(in crate::app) fn append_audit(
    ports: &mut EvaluatePorts<'_>, snapshot: &RequestSnapshot,
    decision: &Decision, external_operation_id: Option<&str>,
) -> Result<String, PortError>;     // 回傳寫入的 decision_id（PD-DA-NOTSENT-AUDIT-01）
```

補充規則：
- **授權憑證**：`AuthorizedMerge`／`AuthorizedPublish` 只能由 `core::evaluator::authorize` 產生，所以沒有經過 core 判定的合併或發布呼叫**無法編譯**。測試也一樣：用公開型別組一份合格的 `RequestSnapshot`，再呼叫 `authorize`。不得提供 `new_for_test`、`#[cfg(test)]` 公開建構子或測試用 feature。P3 的 adapter 只從 `execute` 收憑證，用唯讀方法取值。它保證什麼、不保證什麼見 §7。
- **T01 的結構測試**：port 方法清單加 `next_decision_id`、`policy`、`release`；`ApplyMerge` 型別改成新簽名；加一條「`PolicyPort` 可經共用參考呼叫」的型別檢查（只讀）。
- **必要證據**（`required_evidence`）：pr.merge 是 `ci`、`acceptance`、`review`、`security`、`protection`、`no_conflicts`，每項綁定的 head 都要等於 `request.head_sha` 與 `PlatformStatus.head_sha`；asset.publish 是 `protection`（不看 head）、`manifest`、`required_gates`，並要求 version＋digest 相符。其他 action 回空清單。
- **operation key**：pr.merge 由 action、repository、target、PR number、head SHA 組成；asset.publish 由 action、asset ID、target、version、digest 組成。每段以「長度:內容」編碼，避免內容含分隔符時兩個操作得到同一個 key；缺值也要有自己的編碼。grant 版本不在 key 裡。
- **去重只看 operation key**：同一個 key 不論 grant 版本都只有一筆紀錄，版本只是紀錄內容。否則逾時後重新核發 grant 就能再送一次。`.feature` 的「keyed by operation key and grant version」指紀錄同時含這兩項；同 key、同版本的情境結果不變。
- **grant 版本不可撞號**：版本必須大於同一 `grant_id`，以及同一 action＋resource＋target（不論 subject、`grant_id`）已登記過的最大版本（含已撤銷），否則拒絕登記。operation key 不含 subject 與 `grant_id`，所以版本必須在同一目標內唯一；否則撤銷 G1 v1 後改發 G2 v1，`reconcile` 會把它當成派發時的 grant 而誤判完成。
- **受保護清單的寫法**：完整檔案路徑；以 `/` 結尾代表整個目錄；`*.副檔名` 代表該類檔案。比對一律先正規化。無法正規化的 diff 路徑（絕對路徑、UNC、`..` 超出 repo 根）視為命中。實際比對清單＝內建預設清單**加上** `protected_paths`，設定只能增加、不能縮減。
- **產品資料夾（Owner 2026-12-25 決定）**：自動授權只能用於改動全部落在 `apps/`、`docs/` 的 PR，其餘一律由 Owner 手動合併。
  - 這是逐項清單之外的**獨立判定**：`diff_paths` 每個路徑的第一段都必須正好是 `apps` 或 `docs`，否則 `pr.merge` → DENIED，理由為「diff leaves the product folders; the Owner merges it」。改名的新舊路徑都要符合。大小寫不同、含 `\`、`.`、`..`、空的一段、絕對路徑、空路徑，以及資料夾本身，都不算符合。
  - 資料夾寫死在 core，`protected_paths` 與任何設定都不能放寬。只看 `pr.merge`，`asset.publish` 不受影響。
  - 已知限制：`apps/` 內的 `Cargo.toml`、`build.rs` 與測試檔本身就是檢查的內容，本判定不攔，只能靠獨立驗收把關。
  - 與逐項清單的關係：兩者都要通過。先查清單，命中就用原來的理由；沒有命中才看資料夾。S-DA-03-4 表中的「不命中」只指逐項清單，不代表可以自動合併，例如 `tools-extra/validate-board.ps1` 不命中清單，但在產品資料夾外，仍是 DENIED。
- **`trusted_evidence` 沒有 Port**：由 evaluator 推導，等於「必要證據都取自 Port、都齊全、都綁定同一個 head」。不接受任何人自報的旗標。`platform_permission` 對應 `protection`。
- **asset 的「綁定 digest」**：grant schema 沒有 digest 欄位，所以 S-DA-07-2 的「grant 綁定的 digest」指 `AuthorityRequest.asset.digest`，「現行 digest」指 `PlatformStatus.asset.digest`；version 也要相同。不同 → BLOCKED。

#### 3.1.2 證據缺少或 Port 失敗時的結果

`PortError` 兩種都一樣處理（executor 除外）：該項證據填 `None`，`evidence_refs` 加一筆 `missing:<名稱>`。**任何一列都不可能得到 ALLOWED。**

| 情況 | 結果 |
|---|---|
| 沒有 grant，或 Registry 失敗 | DENIED |
| Identity 失敗，或 issuer／approval 任一未驗證 | DENIED |
| Certification 失敗（沒有證據） | DENIED |
| 證書無效；fingerprint 或 digest 不符（含 grant 與 `PolicyStatus` 的值不同） | BLOCKED |
| Clock 失敗，或時間無法解析、不是 UTC（`Z`） | DENIED |
| Policy 失敗；`dispatch_enabled` 為 false；預算用盡；digest／fingerprint 格式錯誤或等於佔位值 | DENIED |
| 受保護清單為空（設定沒有提供） | pr.merge → DENIED |
| Platform 失敗 | BLOCKED |
| Platform 有回應但 `diff_paths` 為 `None` | pr.merge → DENIED |
| `diff_paths` 有任何路徑在 `apps/`、`docs/` 以外（§3.1.1） | pr.merge → DENIED |
| `PlatformStatus.target`（PR 實際的目標分支）為 `None` | pr.merge → BLOCKED |
| `PlatformStatus.target` 與 `request.target` 不同 | pr.merge → DENIED |
| 判定通過，但組憑證的必要欄位缺值或為空 | BLOCKED |
| 必要證據 `Failed`、`Unknown`、綁定的 head／版本不符，或清單為空 | BLOCKED |
| 必要證據 `Pending`，其他都通過 | WAIT |
| `next_decision_id` 或 `append` 失敗 | 原本 ALLOWED → BLOCKED；其他維持原決策。不執行任何動作 |

- **同時有多個問題時**取較嚴的：DENIED 先於 BLOCKED，BLOCKED 先於 WAIT。
- **mode**：P2 只有 A4 可能 ALLOWED。A3 要求單次使用並綁定 operation key，但 grant 沒有欄位可以證明，所以 DENIED；A5 需要自主範圍，自主模式關閉，所以 DENIED。
- **稽核佔位值**：Clock 或 Policy 失敗時，稽核必填的 `time`、`policy_digest`、`loop_fingerprint` 沒有真值，schema 也不允許 null。此時填 §3.1.1 的佔位值，並在 `evidence_refs` 記 `missing:clock` 或 `missing:policy`。**含佔位值的事件，decision 只能是 DENIED 或 BLOCKED**；`AuditEvent::validate` 必須拒絕其他組合，寫入前一定要呼叫。它也必須拒絕 decision 為 ALLOWED 但 `evidence_refs` 含任何 `missing:*` 的事件。
- **稽核的 `policy_digest`、`loop_fingerprint`** 取自 `PolicyStatus`（執行中的值），所以沒有 grant 時也有值。
- **變更清單要綁 head**：adapter 讀清單前後各讀一次 head，兩次不同 → `diff_paths` 為 `None`。
- **executor 的錯誤意義不同**：`Rejected`＝確定沒有生效；`Unavailable`＝不知道有沒有生效。adapter 不確定時一律回 `Unavailable`。

### 3.2 Adapter（最外層，P2 全為 fake）

| Adapter（暫名） | 實作哪個 Port | 備註 |
|---|---|---|
| **InMemoryRegistry** | RegistryPort | 預設空；登記前經 IdentityPort 驗證；測試外不 seed。（Q2＝記憶體；是否加檔案變體見 §8） |
| **MockIdentity** | IdentityPort | 只對 fixture 回 verified（Q3） |
| **FakeCertification** | CertificationPort | 可注入「認證失效」「digest 不符」 |
| **FixedClock** | ClockPort | 注入任意「現在」測有效期 |
| **FakePolicy**（新增） | PolicyPort | 預設 `dispatch_enabled`、`budget_available` 都是 false；只有測試 fixture 會打開 |
| **FakePlatformStatus** | PlatformStatusPort | 腳本化回傳，**可依呼叫次序給不同結果**（決策時、preflight、執行後）：可注入 head SHA 改變、CI pending、review 未過、平台拒絕、回應不明、合併後失敗、diff 觸受保護路徑、`Unavailable` |
| **FakeMergeExecutor** | MergeExecutorPort | 記憶體；記錄「本該合併什麼」與呼叫次數；可注入 `Rejected`、`Unavailable`、不相符的 receipt；**不 import net/process/gh**；驗證 expected head SHA |
| **FakePublishExecutor** | PublishExecutorPort | 記憶體；immutable version＋digest 冪等；拒覆寫 |
| **FileAuditStore** | AuditStorePort | append-only JSONL；P2 唯一必然碰 `std::fs` 的 adapter；不寫祕密 |
| **InMemoryIdempotencyStore** | IdempotencyStorePort | 只以 operation key 去重；紀錄含 grant 版本 |
| ~~RealGitHubMergeAdapter~~ | — | **P3，不在本輪**（結構上本輪連這個檔案都不建） |
| ~~SchedulerAdapter~~ | — | **P2.1+，不在本輪** |

### 3.3 輸入（driving）

P2 的輸入入口就是 `app` 暴露的函式（`evaluate`、`execute`、`reconcile`，簽名見 §3.1.1），由**測試或呼叫方直接呼叫**並注入上述 Port。**P2 不含排程器／supervisor／CLI**（Q5、P2.1+）。

**撤銷**：P2 只有 `RegistryPort::revoke`，由測試直接呼叫，沒有 app 入口。它不要求撤銷者證明；基線 `authority_revocation.yaml` 要求由已驗證的 Owner 授權並留稽核。撤銷只會減少權限，P2 不受影響，但這是 **P3 啟用任何真實能力前必備的待辦**（見 P3 的 03 §12）。

### 3.4 core 型別與 `Decision` ↔ `ExecutorOutcome` 銜接

- `Decision`：`ALLOWED / DENIED / WAIT / BLOCKED / RECONCILE`（＋reason＋evidence_refs），對應 `authority_audit.schema.json`。
- `ExecutorOutcome`（只在 Decision=ALLOWED 後、經 fake executor）：`COMPLETE_AND_TRIGGER / BLOCK_DOWNSTREAM_AND_ESCALATE / NO_DUPLICATE_EFFECT / RECONCILE`。`AUTHORITY_TEST_SPEC` 與部分文件寫的 `BLOCK_DOWNSTREAM` 是同一個結果的簡稱；型別、稽核與測試一律用全名（S-DA-06-5、INV-8、`pr_merge_policy.yaml`）。

**`execute`／`reconcile` 的回傳規則**
- `Err(Refusal)`：這次呼叫沒有造成作用，由這個拒絕取代原決策。`Refusal` 沒有 `Allowed`，所以「拒絕卻放行」無法編譯。下文 `Err(BLOCKED)` 即 `Err(Refusal::Blocked(..))`，其餘類推。
- `Ok(ExecutorOutcome)`：操作已送出、已有紀錄，或結果不明。只有 `COMPLETE_AND_TRIGGER` 與「重放已成功操作」的 `NO_DUPLICATE_EFFECT` 可以釋放下游。

**`execute` 的步驟（順序固定）**
1. 傳入的 `decision` 是 DENIED／WAIT／BLOCKED → 以相同理由 `Err`；是 RECONCILE → `Ok(RECONCILE)`。是 ALLOWED 也**不可採信**：任何人都能建構這個值，它只代表「要求執行」。
2. 用 `OperationKey::for_request` 組 key，查冪等紀錄（不看 grant 版本）。已有紀錄就依下表回覆，不呼叫 executor、不寫稽核。
3. **用 `collect_snapshot` 重新讀取全部證據，再呼叫 `authorize`**（它一定先跑 `evaluate_core`），不可沿用舊快照或傳入的決策。`Refused` → 寫一筆稽核並 `Err`。
4. `NeedsReconcile`（`remote` 是 `Applied` 或 `Unknown`）→ 寫稽核、`Ok(RECONCILE)`，不呼叫 executor。asset.publish 但 `publish` 為 `None` → 寫稽核、`Err(BLOCKED)`。
5. 先寫一筆 ALLOWED 稽核；寫不進去 → `Err(BLOCKED)`，不呼叫 executor。
6. 用憑證裡的 key 與 grant 版本 `reserve`；失敗 → `Err(BLOCKED)`；已有紀錄 → 依下表。這兩種都沒有送出，要補一筆「未送出」稽核（§3.5）。
7. 把憑證交給 executor **一次**；一次 `execute` 只呼叫一次 `authorize`。`Rejected` → `release`、寫 BLOCKED 稽核、`Err(BLOCKED)`；`release` 失敗也一樣回 `Err(BLOCKED)`，紀錄留在 InFlight。`Unavailable` → 查一次平台權威狀態並記入稽核 `evidence_refs`，然後 `Ok(RECONCILE)`，保留 InFlight，不重試；之後由 `reconcile` 結案。
8. 有 receipt → 重讀平台狀態，receipt 的 SHA（或 version＋digest）與 target（或 asset ID＋channel）必須與請求及 `RemoteState::Applied` 一致：
   - 一致且 `post_merge` 通過 → `COMPLETE_AND_TRIGGER`。
   - 一致且 `post_merge` 失敗 → `BLOCK_DOWNSTREAM_AND_ESCALATE`。
   - 不一致、`Pending`、`Unknown` 或讀不到 → `RECONCILE`。
9. 先寫結果稽核（帶 `external_operation_id`），再 `complete`。任一步失敗 → `Ok(RECONCILE)`，保留 InFlight。`RECONCILE` 不呼叫 `complete`。`complete` 要一併保存這筆稽核的 `decision_id`（§3.5）。

| 冪等紀錄 | 重放時回覆 |
|---|---|
| `Completed(COMPLETE_AND_TRIGGER)` | `Ok(NO_DUPLICATE_EFFECT)` |
| `Completed(BLOCK_DOWNSTREAM_AND_ESCALATE)` | `Ok(BLOCK_DOWNSTREAM_AND_ESCALATE)`，**不可**回 `NO_DUPLICATE_EFFECT`，否則會掩蓋失敗 |
| `InFlight` | `Ok(RECONCILE)`，不執行 |
| 讀取失敗 | `Err(BLOCKED)` |

**`reconcile`**（只讀平台、不重送）
- 自己用 `OperationKey::for_request` 組 key；派發時的 grant 版本取自紀錄，呼叫者不必提供，重新啟動後也查得到。
- **呼叫方須自行保存原請求**：引擎只存 key，不能從 key 還原請求。原請求遺失 → 無法對帳，交 Owner 人工結案。
- 沒有紀錄 → `Err(BLOCKED)`。紀錄讀不到 → `Ok(RECONCILE)`。已 Completed → 依上表。以下都是 InFlight 的情況：
- `Applied` 且 `target` 相符、`post_merge` 失敗 → `BLOCK_DOWNSTREAM_AND_ESCALATE`，並 `complete`。
- `Applied` 且 `target` 相符、`post_merge` 通過、head（或 `result_ref` 的 digest）等於請求的、registry 回傳的 grant 與紀錄同版本且仍是 active → `COMPLETE_AND_TRIGGER`，並 `complete`。
- `NotApplied` 且平台保護拒絕 → `Err(BLOCKED)`。
- 其他（派發後撤銷或重新核發、不明、讀不到、`NotApplied`、`Pending`）→ `Ok(RECONCILE)`。不承諾撤回。
- 每次都先寫一筆稽核，再 `complete`；任一步失敗 → `Ok(RECONCILE)`。`complete` 一樣要保存這筆稽核的 `decision_id`（§3.5）。
- 除了上面兩種 `complete`，紀錄一律留在 InFlight。**`reconcile` 絕不呼叫 `release`**：平台現在說沒套用，不代表已送出的請求不會晚到。

**卡住的操作：怎麼看見、誰處理**
- **成因**：`reserve` 後當機；逾時後平台一直是 `NotApplied`；派發後 grant 被撤銷或重新核發。這個 head 會一直停在 InFlight，引擎刻意不自動解開。
- **看見**：`IdempotencyStorePort::in_flight()` 列出 key 與版本。重放不寫稽核，所以**不能靠重放次數發現**。
- **卡了多久**：看**冪等紀錄自己的保留時間** `reserved_at`（§3.5）。**不可用稽核中最後一筆 ALLOWED 的 `time` 推算**：同一個 key 在送出之後仍可能再出現 ALLOWED（例如又呼叫一次 `evaluate`、並行中沒有搶到保留的那一次、寫完結果稽核但 `complete` 失敗），推算出來的時間會太晚，讓卡住的操作看起來還很新。
- **沒有可靠的時間就交人處理**：紀錄沒有 `reserved_at`、格式錯誤、晚於現在，或現在的時間讀不到，都直接交給 Owner，不可當成「還沒超過期限」。
- **誰負責**：呼叫方要定期查 `in_flight()`，先呼叫 `reconcile`；超過期限仍在就交給 **Owner**。P2 沒有排程，只提供查詢；P3 開旗標前必須有定期檢查與通知，期限由 Owner 定（P3 的 08 §8）。
- **怎麼解**：Owner 先看平台上的實際狀態。還沒合併 → 最安全是推一個新 head（asset 則用新 version），得到新的 key 與全新的判定。已合併 → 由 Owner 人工確認結案，下游的釋放也由 Owner 決定。**不可手動刪改冪等紀錄**來重送。
- **平台已 `Applied` 但沒有紀錄**（別人合併，或紀錄遺失）：`execute` 回 RECONCILE、`reconcile` 回 BLOCKED，引擎永遠不會自動結案，一樣由 Owner 人工結案。

**寫進稽核的值**：`COMPLETE_AND_TRIGGER` → ALLOWED；`BLOCK_DOWNSTREAM_AND_ESCALATE` → BLOCKED，reason 寫出全名；`RECONCILE` → RECONCILE。若此時只有佔位時間或 digest 可用（§3.1.2），結果一律改回 `Ok(RECONCILE)`，稽核寫 BLOCKED，reason 註明需要對帳。

### 3.5 稽核與冪等紀錄的分工（2026-12-25 補強）

> **狀態**：「未送出」稽核（PD-DA-NOTSENT-AUDIT-01）、`complete` 保存 `decision_id`（PD-DA-RECORD-AUDITID-01）、`reserved_at`（PD-DA-RECORD-TIME-01）與發布執行端的說明文字（PD-DA-PUBLISH-CONTRACT-01）**都已實作**。差距與後續工單見 [07 §4.1](07-tasks.md)。Owner 2026-12-25 已核准修訂 `ports/`，只限本節列出的契約；S-DA-05-4 也已改為可含 `reserved_at` 與 `decision_id`。`authority_audit.schema.json` 不必改。

**稽核的 ALLOWED 代表什麼**

ALLOWED 只代表寫入當下**權限通過**，不代表已送出或已生效。同一個 `operation_key` 可以有多筆 ALLOWED：

| 由誰寫入 | 意思 |
|---|---|
| `evaluate` | 判定通過；沒有要求送出 |
| `execute` 步驟 5 | 送出前重新判定通過；接著才 `reserve` 與送出，兩者都可能沒有發生 |
| `execute` 步驟 9、`reconcile` | 結果是 `COMPLETE_AND_TRIGGER`，reason 以這個名稱開頭；是否結案仍看冪等紀錄 |

- 只看到步驟 5 的 ALLOWED、後面沒有其他事件（例如中途當機）→ **不知道有沒有送出**，查冪等紀錄與平台，不可推定。
- 釋放下游只看 `ExecutorOutcome`（§3.4），不可看稽核的 ALLOWED。

**「未送出」稽核**

步驟 5 已寫 ALLOWED、但這次呼叫沒有交給 executor 時，再補一筆：

| 情況 | `evidence_refs` 的原因 | 回覆（不變） |
|---|---|---|
| `reserve` 失敗 | `reserve:failed` | `Err(BLOCKED)` |
| `reserve` 回已有的 InFlight 紀錄 | `record:in_flight` | `Ok(RECONCILE)` |
| `reserve` 回已有的 Completed 紀錄 | `record:completed` | 依 §3.4 的表 |

- `decision` 一律是 BLOCKED，reason 以 `NOT_SENT` 開頭，只用固定字句；`evidence_refs` 另含 `dispatch:not_sent` 與 `decision:<步驟 5 那筆的 decision_id>`，並行時才分得出是哪一筆 ALLOWED 沒有送出。`external_operation_id` 為 null。
- 它只說**這次呼叫**沒有送出，不說這個操作的結果：別的呼叫可能已經送出。`reserve` 失敗時也可能已留下 InFlight 紀錄，照「卡住的操作」處理。
- 沿用步驟 5 的快照，不重讀證據。
- **寫入失敗不改變回覆**，也不重試、不改動冪等紀錄。
- 步驟 2 就查到紀錄的重放沒有寫 ALLOWED，所以維持不寫稽核（S-DA-05-1）。executor 回 `Rejected` 時已有 BLOCKED 稽核（步驟 7），不另外補。

**結果以冪等紀錄為準**

- `complete` 保存對應的結果稽核的 `decision_id`。**結果與 `decision_id` 必須一次寫入**：要嘛兩者都存、要嘛都沒存（紀錄仍是 InFlight），不可只存一半；檔案或資料庫的實作在當機後重新讀取時也一樣。同一個操作有多筆結果稽核時，**只有紀錄指到的那一筆算數**；其他是重複或沒有結案的嘗試。
- **可以重複**：稽核先寫、`complete` 後做，中間失敗或兩個呼叫同時結案，都會多一筆。
- **不可缺漏**：沒有成功寫入結果稽核，就不可 `complete`。所以每一筆 Completed 都一定有對應的稽核。這項保證只涵蓋已結案的結果；「未送出」稽核盡力寫入，不在保證內。
- 紀錄指到的稽核找不到或內容不符 → 結果仍以紀錄為準，交 Owner 查明，不可重送，也不可改紀錄。

**保留時間 `reserved_at`**

- 由 `reserve` 寫進紀錄，值取自步驟 3 快照的時間（UTC）。只要時鐘沒有被調整，它一定早於送出，所以推算的等待時間只會偏長，不會漏報。**這個前提不成立時不能保證**：時鐘往回調，等待時間會偏短；`reserved_at` 晚於現在就視為沒有可靠時間，交 Owner 處理（§3.4）。
- 之後的 `reserve`、重放、重新核發 grant 與 `complete` 都不改它。`release` 後重新保留才會有新的時間。

**契約變更**（已全部套用）

```rust
pub enum OperationState { InFlight, Completed { outcome: ExecutorOutcome, decision_id: String } }
pub struct OperationRecord { pub grant_version: u64, pub reserved_at: String, pub state: OperationState }

// IdempotencyStorePort
/// reserved_at 不是真實的 UTC 時間（含佔位值）→ Rejected，不改動。
fn reserve(&mut self, operation_key: &OperationKey, grant_version: u64, reserved_at: &str)
    -> Result<Option<OperationRecord>, PortError>;
/// 結果與 decision_id 一次寫入，不可只存一半。decision_id 空白 → Rejected，不改動；其餘規則不變。
fn complete(&mut self, operation_key: &OperationKey, grant_version: u64,
            outcome: ExecutorOutcome, decision_id: &str) -> Result<(), PortError>;

// app/evaluate.rs：成功時回傳寫入的 decision_id
pub(in crate::app) fn append_audit(/* 參數不變 */) -> Result<String, PortError>;
```

`state`、`release`、`in_flight` 的簽名不變；`in_flight` 因為回傳整筆紀錄，自然帶出 `reserved_at`。

**發布執行端的要求**（每個 `PublishExecutorPort` 的 adapter 都要做到）

- 送出當下用**實際要發布的內容**算 digest，與憑證的 digest 不同 → `Rejected`，不發布。preflight 之後內容仍可能改變，不可只靠前面的判定。
- 同一素材同一 version 已有不同 digest 的內容，不論在哪個 channel → `Rejected`，不覆寫。
- 兩項檢查與寫入之間不可留下空窗；平台做不到時，要在寫入後核對。**核對不符或無法核對 → `Unavailable`**，不可回 `Rejected`；不確定有沒有寫入也一樣。寫入成功且核對相符是正常成功，照常回 receipt，不在此列。

## 4. 依賴圖（由外往內，內層不引用外層）

```
 driving（P2＝測試/呼叫方）          driven adapters（唯一碰外部的地方，P2 全 fake）
 ┌──────────────────┐             ┌────────────────────────────────────────────────┐
 │ test / caller     │             │ InMemoryRegistry  MockIdentity  FakeCertification│
 │ 直接呼叫 app 函式  │             │ FixedClock  FakePolicy  FakePlatformStatus(只讀) │
 └─────────┬────────┘             │ FakeMergeExecutor  FakePublishExecutor (fake 寫)  │
           │ (呼叫 app API)         │ FileAuditStore(append-only)  InMemoryIdempotency │
           ▼                       │ ── 無真實 GitHub adapter、無排程 adapter ──       │
   ┌───────────────────────────────┴──────────────────────────────────────────────┐
   │ 應用層 app（收集證據→組快照→evaluator→落稽核；ALLOWED→preflight→operation key   │
   │           →序列化→fake executor→驗證→稽核；冪等/撤銷/對帳/降級）                 │
   └───────────────────────────┬──────────────────────────────────────────────────┘
                               │ 只呼叫輸出埠介面 + core
                               ▼
                 ┌───────────────────────────────────────┐
                 │ 領域層 core: contracts + evaluator +    │ ← 純函式，零 I/O，零平台，零外部相依
                 │ diff_scope（AT-G1）                     │
                 └───────────────────────────────────────┘
```

必要耦合（每一處都要有理由）：

| 耦合 | 為什麼必要 |
|---|---|
| app → core（evaluator/contracts/diff_scope） | 應用層要呼叫判定引擎，合法的由外往內方向 |
| app → 各輸出埠（介面） | 依賴反轉：app 依賴 Port 介面而非 adapter 實作，才能注入 fake 與降級 |
| 測試/呼叫方 → app 函式 | 外部驅動要有入口（P2 無排程，入口即 library API） |

沒有其他耦合：adapter 之間不互相引用；core 不 import 任何 adapter 或 Port 實作；**整圖沒有一條通往「繞過平台保護／真實遠端合併」的邊**（§0.2/§0.3 結構保證）。

## 5. 跨層資料流（每個主要 Use Case 一條）

**UC-1 預設拒絕（AT01，INV-1）**
1. 呼叫方呼叫 `app.evaluate(request)`。2. app 經 RegistryPort 查 key → 空 → 無 grant；經 Clock/Identity/Certification/PlatformStatus 收其餘證據。3. evaluator：default-deny → `DENIED`，reason 同時寫明「no active grant (default-deny)」與「本地 JSON 不構成 grant」。4. app 經 AuditStorePort append 一筆（grant_id=null、evidence_refs 列缺項）。**無任何執行副作用。**

**UC-2 合法放行→fake 執行（AT02/AT16，INV-4/7）**
1–2. app 收齊證據：grant 有效、`*_match`／`valid_certificate`／mandatory 全通過。3. evaluator → `ALLOWED`。4. app **preflight 重讀**（授權、政策、認證、head SHA、平台狀態）並由 `authorize` 重新判定、簽發憑證 → 組 operation key（repo＋PR＋head SHA＋target＋action）→ 經 IdempotencyStore `reserve`（序列化競爭操作） → 呼叫 **FakeMergeExecutor** → 驗證 fake 回傳的 merge SHA／target → `COMPLETE_AND_TRIGGER` → 稽核。**全程不接真實遠端。**

**UC-3 削弱閘門的 diff（AT-G1，INV-6）**
1–2. 請求為 `pr.merge`，PlatformStatusPort 回報 diff 觸及的路徑。3. core 的 **diff_scope** 用 LESSONS 邊界語意比對受保護路徑清單（guard／validate-board／hooks／CI／`.feature`）→ 命中 → evaluator 直接 `DENIED`，**不論是否有 grant**。4. 稽核記 reason「gate-weakening diff; protected path hit」。

**UC-4 撤銷與對帳（AT15/AT20/AT13，INV-8/10）**
- 撤銷後新請求：RegistryPort 回「已撤銷」→ evaluator `DENIED`（AT04/AT15）。
- 已派發、提交前撤銷：preflight 重讀發現撤銷 → `DENIED`，不提交（AT15）。
- 已送出才撤銷／遠端回應不明：app 經 PlatformStatusPort 查權威狀態 → 不明 → `RECONCILE`，不盲目重試、不承諾撤回（AT13/AT20）。

**UC-5 降級（INV-4/8；S6）**
2. 某 Port 回 `Unavailable`（identity/cert/platform/clock）。3. evaluator 收到「證據缺」的快照 → 依 §3.1.2 回 `DENIED` 或 `BLOCKED`——**永不因降級而 ALLOWED**。4. app 不執行，稽核記「本次因 <依賴> 不可用」（不含祕密）。

**UC-6 冪等（AT12，INV-12）**
4. app 組 operation key → IdempotencyStore 發現同 key 已有紀錄（不論版本） → 依 §3.4 的重放表回覆（成功完成過的回 `NO_DUPLICATE_EFFECT`），**不重複呼叫 executor、不重複 append 副作用事件**。

**UC-7 asset.publish 第二 domain（AT16/AT17，INV-14）**
1. 請求 `action=asset.publish`、resource=asset ID、target=channel。2–3. **同一 evaluator／contracts**；證據綁 immutable asset digest／manifest／必要 gates。4. ALLOWED → 經 **FakePublishExecutor**，以 version＋digest 為冪等鍵；若 digest 變更 → `BLOCKED`（AT17）；結果不明 → 查 registry 再對帳。證明 core 與 domain 無關。

## 6. 目錄結構（骨架，Rust）

```
crates/authority/                 # 套件名 eluslot-authority
  Cargo.toml                      # core/ports 零相依；fake adapters 最多 serde_json
  src/
    lib.rs                        # #![forbid(unsafe_code)]；pub mod core/app/ports/adapters；層級說明註解
    core/                         # 純領域；零 I/O、零平台、零外部相依
      mod.rs
      contracts.rs                # Grant/AuditEvent/Decision/OperationKey/Action/... + schema 驗證
      evaluator.rs                # default-deny/exact match/mandatory/forbidden/五值
      diff_scope.rs               # AT-G1 削弱閘門判定（LESSONS 邊界語意）
    app/                          # 只依賴 ports + core
      mod.rs
      evaluate.rs                 # UC-1/3/5
      execute.rs                  # UC-2/6（preflight、operation key、序列化、fake executor、冪等）
      reconcile.rs                # UC-4（撤銷/對帳）
    ports/                        # 零基礎設施 import；PortError{Unavailable,Rejected}
      mod.rs                      # Registry/Identity/Certification/Clock/Policy/PlatformStatus/MergeExecutor/PublishExecutor/AuditStore/Idempotency
    adapters/                     # 最外層；P2 全 fake；唯一碰 fs 的是 audit 檔案
      mod.rs
      registry_mem.rs  identity_mock.rs  certification_fake.rs  clock_fixed.rs
      policy_fake.rs  platform_fake.rs  merge_fake.rs  publish_fake.rs  audit_file.rs  idempotency_mem.rs
  tests/
    layering.rs                   # core 不得 import adapters/app/ports/std::fs/net/process；ports 不得 import adapters/app/net/process/fs；app 不得 import adapters
    ...                           # evaluator 純單元 + app 用 fake port 的整合（AT01–AT20、AT-G1）
```

目錄分層一眼看出依賴方向；`core/` 不得 import `adapters/`（`tests/layering.rs` 沿用 `alert-monitor` 的實作強制）。

## 7. 治理與安全（架構層面，含敏感路徑標注）

- **forbidden 的雙重結構保證**（§0.2）：(a) evaluator 把 self_grant／self_modify_authority／bypass_platform_protection／force_push 的請求形狀直接 DENIED；(b) Port 介面**根本沒有**能表達這些操作的方法。兩者都由型別／`layering.rs` 守住。
- **executor fake-only 結構保證**（§0.3）：`adapters/` 無任何 net/process/HTTP/gh import（`layering.rs` 擋 `std::net`/`std::process`）；P2 連真實 adapter 檔案都不建。
- **平台保護只讀、權威、never bypass**（§0.4）：`PlatformStatusPort` 無寫方法；BLOCKED/RECONCILE/BLOCK_DOWNSTREAM_AND_ESCALATE 語意固定；絕不 force-push。
- **AT-G1 路徑比對**（Q4，治理敏感）：`diff_scope` 用 LESSONS 2026-12-03／12-05 的邊界清單（結尾分隔符、兄弟資料夾、UNC、`..`、大小寫），**不用字串前綴**。受保護路徑清單是**輸入**（設定/證據，有安全預設），規則住在 `eluslot-authority` core——**本架構刻意不修改 guard**。若將來真需要讓 guard 認得新規則而動 `.github/`／`.githooks/`，屬**保護檔變更，必須先加 `guard-change` 標籤再推送（LESSONS 2026-11-25）＋ CODEOWNERS 審核**；本輪不走這條。
- **不保存祕密**（INV-13）：token／祕密不進 registry、audit、idempotency、log、reason、evidence_refs；schema 本身無 token 欄位。
- **verified 信任邊界**（Q3）：registry 預設空、測試外不 seed；`autonomous_enabled:false`、`enabled:false` 不動；本規劃不啟用任何真實能力。
- **憑證與掃描做不到的事**（不可在 PR、驗收或發布文件宣稱）：
  - 憑證只證明「core 對某份快照判過 ALLOWED」，**不證明快照是真的**。能改程式的人仍可偽造快照；靠「`RequestSnapshot` 只能在 `app/evaluate.rs` 建構」的掃描加上審查。
  - 一張憑證只能用一次，但對同一份快照再呼叫 `authorize` 會得到另一張。防重複送出靠 `reserve` 與「只由 `app/execute.rs` 呼叫」的掃描，不是靠型別。
  - 私有欄位只擋得住 `core/contracts.rs` 以外的程式，`for_allowed_request` 則是整個 core 都看得到。core 內部另寫建構或轉手憑證的函式，編譯器不會擋，靠 06 §9 的位置掃描與審查。
  - 憑證沒有期限，不保證執行當下仍有效；靠緊接在前的 preflight 與平台的 match-head。
  - 型別管不到 adapter 內部：收到憑證後多送、送錯 target、把不明結果誤報成 `Rejected`，都要靠測試與審查。
  - 文字掃描擋不住巨集產生的程式、拼接的字串、改用無關的名稱，或 `serde_json` 本身的行為。相依檢查只看直接相依，間接相依靠審查 `Cargo.lock`。
  - `compile_fail` 只證明「不能編譯」，stable 不核對原因；所以每個反例只能與正向範例差一處。
- **驗證者≠開發者**：本 crate 是被判定與執行的引擎；其正確性由**獨立驗證代理**驗收，開發代理不得自驗（專案硬規則）。

## 8. 架構層面待決（Q2/Q3/Q4/Q6/Q7，本步請 Owner 拍板）

- **Q2 持久化**：建議 A（記憶體 registry/idempotency＋append-only 檔案 audit）。子點：registry 要不要加一個「檔案」變體以便跨進程觀察？建議 P2 先不加（純記憶體＋測試），需要時再開 Story。
- **Q3 verified 信任邊界**：建議 A（Identity/Certification 為獨立 Port、fake 只對 fixture 回 verified、registry 測試外不 seed）。負向測試 AT10（認證失效）、AT19（偽造批准）由注入「不 verified／digest 不符」建構。
- **Q4 削弱閘門（治理敏感）**：建議 A（純 core 規則＋受保護路徑清單輸入＋LESSONS 邊界語意；命中即 DENIED，即使有 grant，對齊記憶 pr-merge-authorization：guard-change／closeout／protected-file 永遠 Owner）。**明確承諾：本輪不改 guard。**
- **Q6 asset.publish 第二 domain**：建議 A（建 FakePublishExecutor＋映射，跑 AT16/AT17）。
- **Q7 沿用既有 crate**：建議自足（零 crate 相依，概念對齊 `eluslot-evid`，P2 不加 code 相依）。

## 9. 空殼（技術棧已定，現在可建）

skill 步驟 3 要求「建出可在每個目標平台編譯、啟動的空殼」。技術棧已定（Rust），空殼**現在可建**：依 §6 建 `crates/authority` 的空目錄與可 `cargo build -p eluslot-authority` 的最小骨架（模組齊、`unimplemented!()` 佔位、`#![forbid(unsafe_code)]`），加 `tests/layering.rs`，並以外科式最小 diff 把 `"crates/authority"` 追加進 workspace `members`／`default-members`。**排程**：把空殼當作實作期 **第一張 Task**（見步驟 7），本預製期不先寫 code。

## 10. 本步驟交付與下一步

- **交付**：本架構文件（`docs/product-plan/delegated-authority/03-architecture.md`），含選型理由、模組/層/Port、依賴圖、七條跨層資料流、目錄結構、治理與安全敏感路徑標注，以及 Q2–Q7 的建議。
- **未做（刻意留給後續步驟）**：Stories/Epics（4）、BDD（5）、TDD 封包（6）、工單（7）、看板卡（8，外科式最小 diff 追加 `docs/board.json`）、發布規劃（9）、§9 空殼（排為實作期第一張 Task）。
- **下一步需要 Owner**：核准本架構、並拍板 §0.5／§8 的 Q2/Q3/Q4/Q6/Q7。核准後進步驟 4（Epic→Feature→Story→Task）。
