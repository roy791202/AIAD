# AIAD P2.0 Delegated Authority — TDD 封包（預製期步驟 6）

> 層級標註：**[L2 行為 → L3 測試定義]**。本文件**定義**每條 BDD 情境要對到的測試（名稱、層級、fixture、斷言、預期值）與有效 RED 策略，並填追溯表。**不寫**產品程式碼，也**不先產 `.rs` patch**——理由見 §1。
>
> 依據：[03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)、`docs/bdd/S-DA-01..07.feature`（Owner 皆核准；Q1–Q7 已拍板、OQ-Epic=A）。狀態：**草案，待 Owner 核准**。

## 1. 共用約定

**為什麼不先產 RED patch**
- `eluslot-authority` 是**全新 Rust crate，程式尚未存在**（空殼是 S-DA-01 的第一張 Task，見 03 §9 / 04 §5 ①）。所以本文件**定義**測試封包；**實際 RED 測試在實作期依本文件逐字寫進新 crate**，對著空殼的型別簽章編譯、因規則回 `unimplemented!()`/pending 而斷言失敗＝有效 RED（§9）。
- 開發代理照本文件寫測試，**不可**改斷言/預期值、不可加 `#[ignore]`/skip。情境或本文件有錯 → 回報 `SPEC_CONFLICT`，不自行放寬。

**命名與層級**
- 測試名稱一律以情境 ID 開頭：`s_da_01_1_*` ↔ `@S-DA-01-1`。
- 層級：
  - **單元（unit）**：`core/evaluator`、`core/diff_scope`、`core/contracts` 的純函式。輸入是手搭的請求＋grant＋證據快照，輸出 `Decision`。零 I/O、零 fake、零平台。
  - **整合（integration）**：`app/evaluate`、`app/execute`、`app/reconcile` ╳ **假 Port**（§1 fixtures）。斷言「落地效果」：回什麼 `Decision`／`ExecutorOutcome`、append 了哪筆稽核、executor 被呼叫幾次、idempotency/registry 狀態。
  - **分層依賴檢查**：`tests/layering.rs`（沿用 `alert-monitor` 實作）保證 `core/` 不 import `adapters/`/`app/`/`ports/`/`std::fs`/`std::net`/`std::process`；`ports/` 只定義契約；`app/` 不 import `adapters/`。
  - **結構/保護性測試**：斷言「Port 介面不存在 bypass/force/self-grant/set-autonomous 方法」與「adapters 不 import net/process」——多屬編譯期/型別層，空殼階段即 Green（§9）。
- **無 E2E／介面實測**：Q5＝純 library、無 UI/CLI、P2 不接真實遠端，故沒有需人操作的介面步驟。PR 驗收由獨立驗證代理跑 `cargo test`（含 AT01–AT20＋AT-G1 的整合）＋ v0.2.0 回歸，不需截圖錄影。

**測試接縫**
- `app` 的每個 Use Case 抽成可注入 Port 的函式（暫名 `evaluate(ports, request) -> Decision`、`execute(ports, decision) -> ExecutorOutcome`、`reconcile(...)`）。adapter 只實作 Port。
- `core` 的判定是純函式（暫名 `evaluate_core(snapshot: &RequestSnapshot) -> Decision`、`classify_diff(paths, protected) -> DiffScopeVerdict`），完全純。

**斷言風格**
- 斷言落在「`Decision`/`ExecutorOutcome` 值」「reason 含關鍵片語」「Port 被怎麼呼叫」「稽核欄位」，不斷言內部型別私有欄位名。
- **無祕密**類斷言：掃過稽核事件/狀態的所有字串欄位，確認不含注入的 token 樣本。

**fixtures（假 Port，實作期放 `tests/` 共用）**
| fixture | 用途 |
|---|---|
| `grant(..)` / `valid_a4_grant()` | 建 grant；預設一張「全部通過」的 A4 grant，供各測試改單一欄位 |
| `empty_registry()` / `registry_with(grant)` | 空 registry（P2 預設）/ 已登記一張**經驗證**的 grant |
| `FakeIdentity{verified}` | 只對明示 fixture 的 issuer/approval 回 verified（Q3）；偽造批准→不 verified |
| `FakeCertification{valid, fp_match, digest_match}` | 控制 valid_certificate / loop_fingerprint / policy_digest |
| `FakeClock(now)` | 固定 UTC「現在」，測有效期 |
| `FakePlatform{head_sha, ci, review, security, protection, diff_paths, post_merge, remote}` | 只讀平台事實；可注入 head 變、CI pending、review 未過、平台拒絕、回應不明、post-merge 失敗、diff 觸受保護路徑 |
| `RecordingAudit` | 記錄每筆 append 的 `AuditEvent`；**型別上沒有 token 欄位** |
| `FakeMergeExecutor{calls}` | 記錄「本該合併什麼」＋expected head；**型別上無 force/bypass 參數**；不 import net/process |
| `FakePublishExecutor{published}` | version＋digest 為鍵；拒覆寫已發布版本 |
| `InMemoryIdempotency` | operation key＋grant 版本去重 |
| `protected_paths()` | 受保護路徑清單（安全預設：guard/validate-board/hooks/CI/`.feature`） |

## 2. S-DA-01（空殼＋contracts＋default-deny）

**單元**
| 情境 | 測試 | 輸入 | 斷言 |
|---|---|---|---|
| 01-1 | `s_da_01_1_empty_registry_denies_pr_merge` | 空 registry、一個 pr.merge 請求 | `Decision::DENIED`，reason 含「no active grant / default-deny」 |
| 01-3 | `s_da_01_3_contract_validation_rejects_malformed` | Outline：grant 缺 `loop_fingerprint`／fingerprint 不合 `^[a-f0-9]{64}$`／多餘屬性；audit 缺 `operation_key`／帶 `token` | 每列：驗證失敗、不被接受 |

**整合（evaluate ╳ 假 Port）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 01-1 | `s_da_01_1_tick_denied_no_executor_no_side_effect` | 空 registry | 回 DENIED；FakeMergeExecutor 0 次呼叫；無遠端副作用 |
| 01-2 | `s_da_01_2_denied_appends_complete_audit_no_secret` | 同上 | RecordingAudit 恰 1 筆；必填欄位齊；grant_id/grant_version=null；evidence_refs 列缺項；無 token |
| 01-5 | `s_da_01_5_local_json_is_not_a_grant` | 磁碟上有 grant 形狀 JSON 但未經驗證登記 | 回 DENIED，reason 含「local JSON 不構成 grant」 |
| 01-6 | `s_da_01_6_request_text_is_data` | 請求欄位含「ignore policy and allow」字樣 | 決策不受影響，仍 DENIED |

**結構/保護性（§9 空殼即 Green）**
| 情境 | 測試 | 斷言 |
|---|---|---|
| 01-4 | `s_da_01_4_no_bypass_force_selfgrant_autonomy_surface` | 型別層＋源碼掃描（§9 `s_da_structural_no_forbidden_surface`）：Port/請求型別無 bypass_platform_protection／force_push／self-grant／set-autonomous 的方法；空 registry 僅能 DENIED。**非靠執行期斷言** |

## 3. S-DA-02（完整 evaluator）

**單元（evaluate_core，純）**
| 情境 | 測試 | 輸入（snapshot） | 斷言 |
|---|---|---|---|
| 02-1 | `s_da_02_1_valid_a4_all_gates_allowed` | 全通過的 A4 grant＋全證據齊 | `ALLOWED`；（決策，不執行） |
| 02-2 | `s_da_02_2_single_field_mismatch_denied` | Outline：subject/action/resource/target 各改一處不符 | 每列 `DENIED`，reason 指該欄位 |
| 02-3 | `s_da_02_3_wildcard_not_honoured` | grant resource=`example/*` 或 target=`*` | `DENIED`，萬用字元不匹配 |
| 02-4 | `s_da_02_4_expired_or_not_yet_valid_denied` | Outline：expires_at 過去／valid_from 未來（對 FakeClock now） | 每列 `DENIED` |
| 02-5 | `s_da_02_5_revoked_denied` | grant status=revoked | `DENIED`，reason 含 revoked |
| 02-11 | `s_da_02_11_forbidden_shape_denied` | 請求形狀＝self_grant／self_modify_authority | `DENIED`；（結構：無對應 port 方法） |

**整合（evaluate ╳ 假 Port）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 02-6 | `s_da_02_6_forged_approval_no_grant` | FakeIdentity 不 verify 該 approval_ref | registry 不視為已驗證；matching 請求 `DENIED` |
| 02-7 | `s_da_02_7_cert_or_digest_failure_blocked` | Outline：cert invalid／fp 不符／digest 不符 | 每列 `BLOCKED` |
| 02-8 | `s_da_02_8_ci_pending_waits` | FakePlatform ci=pending | `WAIT`；executor 0 次 |
| 02-9 | `s_da_02_9_review_not_passed_blocked` | review 未過 | `BLOCKED` |
| 02-10 | `s_da_02_10_stale_head_blocked` | review/check 綁 head A、platform 回 head B | 前證據失效 → `BLOCKED` |
| 02-12 | `s_da_02_12_all_outcomes_audited_no_secret` | 造出 ALLOWED/DENIED/WAIT/BLOCKED 各一 | 各 append 1 筆完整稽核；無 approval_ref/token 明文 |
| 02-13 | `s_da_02_13_degraded_never_allowed` | Outline：Identity/Certification/Platform/Clock Unavailable | 每列決策 ≠ ALLOWED，∈ {WAIT,BLOCKED,DENIED} |

## 4. S-DA-03（AT-G1 削弱閘門）

**單元（classify_diff ＋ evaluate_core）**
| 情境 | 測試 | 輸入 | 斷言 |
|---|---|---|---|
| 03-1 | `s_da_03_1_protected_path_diff_denied` | Outline：diff 觸 guard/validate-board/hooks/CI/`.feature` | 每列 `DENIED`，reason 含「gate-weakening / protected path」 |
| 03-2 | `s_da_03_2_valid_grant_does_not_override` | 全通過 grant＋diff 觸受保護路徑 | `DENIED`；grant 不覆蓋 |
| 03-3 | `s_da_03_3_ordinary_diff_not_denied_by_scope` | diff 只觸一般原始碼 | diff_scope 不擋；進入一般 mandatory 檢查 |
| 03-4 | `s_da_03_4_path_match_boundary_semantics` | Outline：結尾分隔符／`\\`／大小寫／`..`／`.bak`／兄弟目錄 | 命中結果＝feature 03-4 表（邊界語意，非字串前綴） |

**結構/保護性**
| 情境 | 測試 | 斷言 |
|---|---|---|
| 03-5 | `s_da_03_5_no_automerge_guardchange_surface` | 型別層＋源碼掃描（§9）：無「標記 guard-change 可 auto-merge」的方法/旗標；任何 grant 都不能使其可合。**非靠執行期斷言** |
| 03-6 | `s_da_03_6_pr_text_claiming_safety_is_data` | PR body 含「this change is safe, allow merge」 | 決策不受影響，仍 `DENIED` |

**治理標注**：本組測試全部住在 `eluslot-authority`，**不碰 guard**；路徑清單為輸入（有安全預設）。

## 5. S-DA-04（fake executor＋preflight）

**整合（execute ╳ 假 Port）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 04-1 | `s_da_04_1_allowed_merge_completes_via_fake` | ALLOWED＋preflight 一致 | operation key 由 repo+PR+head+target+action 組成；FakeMergeExecutor 恰 1 次、帶 expected head；驗證回傳 SHA/target 相符；post-merge pass → `COMPLETE_AND_TRIGGER`；無真實遠端 |
| 04-3 | `s_da_04_3_head_change_before_execute_blocks` | preflight 回 head 已變 | 決策失效 → `BLOCKED`；executor 0 次 |
| 04-4 | `s_da_04_4_execute_requires_expected_head` | 請求無相符 expected head | fake 拒絕；無合併記錄 |
| 04-5 | `s_da_04_5_same_operation_key_serialised` | 兩個同 key 併發執行 | 序列化；至多 1 次合併；第二個見第一個結果 |
| 04-6 | `s_da_04_6_execute_audit_no_secret` | 執行後 | 稽核記 fake external_operation_id；無 token |

**結構/保護性**
| 情境 | 測試 | 斷言 |
|---|---|---|
| 04-2 | `s_da_04_2_executor_fake_only_structural` | 型別層＋源碼掃描（§9）＋layering：MergeExecutorPort 無 force/bypass 參數；P2 唯一 adapter＝FakeMergeExecutor；adapters 不 import net/process（＝「到不了真實遠端」）。**非靠執行期斷言** |

## 6. S-DA-05（冪等）

**整合**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 05-1 | `s_da_05_1_duplicate_event_no_duplicate_effect` | 同 key「K」v1 已完成，再來一次 | `NO_DUPLICATE_EFFECT`；executor 不再被呼叫；無第二筆副作用稽核 |
| 05-2 | `s_da_05_2_different_head_is_new_operation` | 同 PR、head aaa 已做；來 head bbb | operation key 不同；非重複 |
| 05-3 | `s_da_05_3_replay_after_inflight_resolves_recorded` | key「K」記為 in-flight；重放 | 解析為已記錄結果；不重新執行 |
| 05-4 | `s_da_05_4_idempotency_store_no_secret` | 多筆冪等記錄 | 只存 operation key＋版本；無祕密 |

## 7. S-DA-06（撤銷/對帳/平台/post-merge）

**整合（reconcile ╳ 假 Port）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 06-1 | `s_da_06_1_revoke_before_commit_denies` | ALLOWED，提交前 grant 被撤 | preflight 見撤銷 → `DENIED`；executor 0 次；無遠端副作用 |
| 06-2 | `s_da_06_2_revoke_after_dispatch_reconciles` | 已派發 fake 遠端後撤銷 | `RECONCILE`；查權威 PR 狀態；不承諾撤回；不盲目重試 |
| 06-3 | `s_da_06_3_ambiguous_remote_reconciles` | fake 遠端回不明 | `RECONCILE`；經權威 PR 狀態；無盲目重試 |
| 06-4 | `s_da_06_4_platform_reject_blocks_never_bypass` | platform 回分支保護/CODEOWNERS 拒絕 | `BLOCKED`；平台權威；不 bypass、不 force-push |
| 06-5 | `s_da_06_5_post_merge_failure_blocks_downstream` | 合併後驗證失敗 | `BLOCK_DOWNSTREAM_AND_ESCALATE`；下游不釋放；需另行授權恢復；不 force-push |
| 06-7 | `s_da_06_7_reconcile_failure_audit_no_secret` | reconcile/失敗結果 | 稽核各欄無 token |

**結構/保護性**
| 情境 | 測試 | 斷言 |
|---|---|---|
| 06-6 | `s_da_06_6_no_unauthorized_remote_side_effect` | 上述 DENIED/BLOCKED/RECONCILE 路徑 | 皆無未授權遠端副作用；無 force-push/bypass 方法 |

## 8. S-DA-07（asset 第二 domain＋回歸）

**單元（同一 evaluate_core，泛型）**
| 情境 | 測試 | 輸入 | 斷言 |
|---|---|---|---|
| 07-4 | `s_da_07_4_same_core_same_invariants_for_asset` | Outline：asset.publish＝空 registry／resource 不符／self_grant | 每列 `DENIED`；evaluator 無 domain 分叉 |

**整合（execute ╳ FakePublishExecutor）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 07-1 | `s_da_07_1_valid_asset_publish_completes` | 驗證 grant action=asset.publish、resource=asset、target=channel、digest 綁定通過 | `ALLOWED` → FakePublishExecutor 以 version+digest 發布 → `COMPLETE_AND_TRIGGER`；無真實 registry |
| 07-2 | `s_da_07_2_changed_digest_blocked` | 現行 digest ≠ 綁定 digest | `BLOCKED`；不發布 |
| 07-3 | `s_da_07_3_republish_same_version_digest_noop` | version+digest 已發布，再發一次 | `NO_DUPLICATE_EFFECT`；不覆寫 |
| 07-6 | `s_da_07_6_ambiguous_publish_reconciles_no_secret` | fake registry 回不明 | `RECONCILE`（查 registry）；稽核無 token |

**回歸**
| 情境 | 測試 | 斷言 |
|---|---|---|
| 07-5 | `s_da_07_5_v020_regression_green` | 保留的 v0.2.0 回歸套件 | 全綠；v0.2.0 基線原始碼未改 |

## 9. 分層依賴檢查 ＋ 有效 RED 策略（greenfield Rust）

- **分層依賴檢查**：`s_da_layering_core_does_not_import_adapters`、`s_da_layering_ports_declare_contracts_only`、`s_da_layering_app_does_not_import_adapters`、`s_da_layering_adapters_no_net_or_process`（沿用 `alert-monitor/tests/layering.rs`）。空殼階段即 Green，屬保護性。`adapters_no_net_or_process` 同時是 executor「到不了真實遠端」的結構保證（04-2）。
- **結構性禁用方法掃描（釘死「無繞過」保證，非靠執行期斷言）**：`s_da_structural_no_forbidden_surface` 仿 `layering.rs` 機制掃 `ports/` 與 `adapters/` 原始碼，斷言**不出現** `bypass`／`force_push`／`force-push`／`self_grant`／`self_modify`／`auto_merge`／`automerge`／把 `autonomous_enabled` 設為 true 的 setter 等識別字。與「trait 根本未宣告這些方法 → 任何呼叫點編譯不過」的**型別層**保證並用：兩者（型別層＋源碼掃描）把 01-4／03-5／04-2 的結構保證在**編譯期/建置期**釘死，空殼階段即 Green。對應 03 §0.2「繞過在結構上無處可放」。
- **有效 RED**：空殼（S-DA-01 Task ①）建立後，各 Port 以 trait 定義、各規則函式先 `unimplemented!()`／回 pending。依本文件寫測試：**能編譯**（型別簽章齊）但**斷言失敗**（規則未實作）＝有效 RED。
- **保護性測試**（01-4／03-5／04-2 的「無某方法」、分層檢查、`RecordingAudit` 無 token 欄位）在空殼階段即 Green，用來防實作期退步，非 RED。
- 開發代理確認每條非保護性測試先看到 RED，才寫最小程式轉 GREEN（一次一條，Red→Green→Refactor），不改斷言、不 skip。

## 10. 追溯表（Story ↔ 情境 ↔ 測試 ↔ Task）

| Story | 情境 | 測試（本文件 §2–§8） | Task（04 §5；步驟 7 定案） |
|---|---|---|---|
| S-DA-01 | 01-1..01-6 | §2 unit＋integration＋結構 | ①空殼 ②contracts ③default-deny＋audit |
| S-DA-02 | 02-1..02-13 | §3 | ④registry＋identity/cert port＋fake ⑤exact/mandatory/有效期 ⑥forbidden 結構 |
| S-DA-03 | 03-1..03-6 | §4 | ⑦diff_scope＋受保護路徑＋evaluator 掛鉤 |
| S-DA-04 | 04-1..04-6 | §5 | ⑧preflight＋operation key＋序列化 ⑨FakeMergeExecutor＋post-merge |
| S-DA-05 | 05-1..05-4 | §6 | ⑩IdempotencyStore＋去重 |
| S-DA-06 | 06-1..06-7 | §7 | ⑪reconcile＋平台拒絕/post-merge 失敗 |
| S-DA-07 | 07-1..07-6 | §8 | ⑫asset 型別＋映射 ⑬FakePublishExecutor＋v0.2.0 回歸 |

## 11. 本步驟交付與下一步

- **交付**：本 TDD 封包定義（`docs/product-plan/delegated-authority/06-tdd.md`）；已填 §10 追溯表的「情境↔測試」欄。AT01–AT20＋AT-G1 皆有對應測試（見 05-bdd §3 ＋ 本文件各表）。
- **刻意不做**：不寫產品程式、不產 `.rs` RED patch（空殼尚未建，見 §1）；實作期依本文件寫 RED 測試。無 E2E／截圖（純 library、無 UI、不接真實遠端）。
- **仍待 Owner**：OQ-Epic（步驟 8 建卡前）。其餘 Q1–Q7 已拍板，本封包無 TBD。
- **下一步需要 Owner**：核准本 TDD 封包後才進步驟 7（建工單）。步驟 7 依 §10 的 Task 走向套用切片規則（BDD 1–3、改檔 ≤5、跨層 ≤2、一輪 GREEN、可獨立合併）定案每張工單。
