# AIAD P2.0 Delegated Authority — TDD 封包（預製期步驟 6）

> 層級標註：**[L2 行為 → L3 測試定義]**。本文件**定義**每條 BDD 情境要對到的測試（名稱、層級、fixture、斷言、預期值）與有效 RED 策略，並填追溯表。**不寫**產品程式碼，也**不先產 `.rs` patch**——理由見 §1。
>
> 依據：[03-architecture.md](03-architecture.md)、[04-stories.md](04-stories.md)、`docs/bdd/S-DA-01..07.feature`（Owner 皆核准；Q1–Q7 已拍板、OQ-Epic=A）。狀態：**草案，待 Owner 核准**。
>
> **2026-12-24 契約修訂**：簽名與結果以 03 §3.1.1、§3.1.2、§3.4 為準；各節的「補列」與原表同等必要，原有斷言不變。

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
- `app` 的每個 Use Case 抽成可注入 Port 的函式（`evaluate`、`execute`、`reconcile`，簽名見 03 §3.1.1）。adapter 只實作 Port。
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
| `FakePolicy{dispatch, budget, digest, fingerprint, protected_paths}` | 執行中的政策；**預設全關**，只有 fixture 會打開 |
| `FakePlatform{head_sha, ci, acceptance, review, security, protection, no_conflicts, diff_paths, post_merge, remote, asset}` | 只讀平台事實，閘門各帶所綁的 head，可依呼叫次序給不同結果；可注入 head 變、CI pending、review 未過、平台拒絕、回應不明、post-merge 失敗、diff 觸受保護路徑 |
| `RecordingAudit` | 記錄每筆 append 的 `AuditEvent`；**型別上沒有 token 欄位** |
| `FakeMergeExecutor{calls}` | 記錄「本該合併什麼」＋expected head；**型別上無 force/bypass 參數**；不 import net/process |
| `FakePublishExecutor{published}` | version＋digest 為鍵；拒覆寫已發布版本 |
| `InMemoryIdempotency` | 以 operation key 去重，紀錄含 grant 版本 |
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

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 01-2（unit） | `s_da_01_2_audit_placeholder_only_denied_or_blocked` | 含佔位時間或 digest 的事件，decision 分別為五值；另一組缺 `missing:*` | 只有 DENIED／BLOCKED 且列出 `missing:*` 時 `validate` 通過 |
| 01-3（unit） | `s_da_01_3_audit_fields_round_trip` | 合法 `AuditEvent` | `to_fields`→`from_fields` 得到相同值；驗證錯誤只含欄位名稱，不含內容 |
| 01-2（unit） | `s_da_01_2_allowed_with_missing_evidence_rejected` | ALLOWED 事件的 `evidence_refs` 含任一 `missing:*` | `validate` 拒絕 |
| 01-2 | `s_da_01_2_audit_failure_never_allowed` | 全通過的 grant；`append` 或 `next_decision_id` 失敗 | `BLOCKED` |
| 01-2 | `s_da_01_2_file_audit_store_appends_only` | FileAuditStore 寫入、重開、再寫入；另一組既有內容損壞 | 舊內容不變、`decision_id` 不重複；損壞時回錯誤且不改檔；不合法事件不寫入 |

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

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 02-1（unit） | `s_da_02_1_mode_other_than_a4_denied` | 其他都通過，mode＝A3／A5；另一組 status＝draft | 每列 `DENIED` |
| 02-1（unit） | `s_da_02_1_policy_off_or_missing_denied` | `dispatch_enabled` 為 false／預算用盡／policy 為 `None`／digest 為佔位值 | 每列 `DENIED` |
| 02-1（unit） | `s_da_02_1_each_gate_is_mandatory` | ci、acceptance、review、security、protection、no_conflicts 逐一改為 Failed／Unknown／Pending | Failed、Unknown → `BLOCKED`；Pending → `WAIT` |
| 02-1（unit） | `s_da_02_1_action_without_required_evidence_blocked` | `required_evidence` 為空的 action，grant 相符 | 不是 ALLOWED |
| 02-7（unit） | `s_da_02_7_grant_differs_from_running_policy_blocked` | grant 的 digest／fingerprint 與 `PolicyStatus` 不同 | `BLOCKED` |
| 02-10（unit） | `s_da_02_10_each_gate_bound_to_request_head` | 逐一讓每個閘門綁到舊 head 或 `None` | 每列 `BLOCKED` |
| 02-10（unit） | `s_da_02_10_actual_base_must_match_target` | grant 與請求的 target 都是 `develop`；平台回報的 PR base 為 `main`／`None` | `DENIED`／`BLOCKED` |
| 02-1（unit） | `s_da_02_1_authorize_only_when_allowed_and_not_applied` | 每一種非 ALLOWED 的快照；ALLOWED 但 `remote` 為 `Applied`／`Unknown`；ALLOWED 但 repository／PR number／head／target 缺值或為空；全部合格 | 依序：`Refused`；`NeedsReconcile`；不是 `Authorized`；`Authorized`，且憑證每個欄位等於請求與 grant 版本 |
| 02-11（unit） | `s_da_02_11_all_forbidden_actions_denied_with_grant` | 四種 `ForbiddenAction`，並附字串相符的 grant；另一組 issuer＝subject | 每列 `DENIED` |
| 02-13（unit） | `s_da_02_13_strictest_result_wins` | 同時有 DENIED、BLOCKED、WAIT 的原因 | DENIED 先於 BLOCKED 先於 WAIT |
| 02-13 | `s_da_02_13_missing_evidence_result_table` | Registry／Identity／Certification／Clock／Policy／Platform 逐一 `Unavailable` | 結果與 03 §3.1.2 相同；Clock、Policy 的稽核用佔位值並列 `missing:*` |
| 02-6 | `s_da_02_6_version_is_unique_per_target` | 已登記 G1 v1（有效／已撤銷），再登記同 action＋resource＋target 的 G2 v1；另一個 subject 的 v1；G2 v2；不同 target 的 v1 | 前兩者被拒；後兩者接受 |
| 02-6 | `s_da_02_6_registry_never_revives_or_falls_back` | 撤銷後以相同或較舊版本登記；含 `*` 的 grant；Identity `Unavailable` | 登記被拒；`grant` 仍回已撤銷的最新版本 |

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

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 03-1（unit） | `s_da_03_1_unreadable_diff_denied` | `diff_paths` 為 `None` | `DENIED` |
| 03-1（unit） | `s_da_03_1_configured_list_cannot_shrink_defaults` | 設定只列一個無關路徑，diff 觸及預設受保護路徑；另一組設定為空 | 每列 `DENIED` |
| 03-4（unit） | `s_da_03_4_unnormalisable_path_is_a_hit` | 絕對路徑、UNC、`..` 超出 repo 根 | 每列命中 |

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

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 04-3 | `s_da_04_3_supplied_decision_is_not_trusted` | 手工建構的 ALLOWED，但沒有 grant | `Err(DENIED)`；executor 0 次 |
| 04-3 | `s_da_04_3_remote_must_be_not_applied` | preflight 的 `remote`＝`Applied`／`Unknown` | `Ok(RECONCILE)`；executor 0 次 |
| 04-1 | `s_da_04_1_receipt_mismatch_or_pending_reconciles` | receipt 的 SHA／target 與平台不同；`post_merge` 為 Pending／Unknown；重讀失敗 | 每列 `Ok(RECONCILE)`；紀錄留在 InFlight |
| 04-6 | `s_da_04_6_audit_failure_before_dispatch_blocks` | 執行前 `append` 失敗；另一組執行後才失敗 | 前者 `Err(BLOCKED)`、executor 0 次；後者 `Ok(RECONCILE)`、紀錄留在 InFlight |
| 04-5 | `s_da_04_5_rejected_releases_unavailable_keeps` | executor 回 `Rejected`／`Unavailable` | 前者 `Err(BLOCKED)` 且紀錄移除；後者 `Ok(RECONCILE)`、紀錄留著、不重試 |
| 04-1 | `s_da_04_1_retargeted_pr_is_not_merged` | 決策後 PR 的 base 被改成別的分支 | `Err(DENIED)`；executor 0 次 |
| 04-5 | `s_da_04_5_store_failure_blocks` | `state` 或 `reserve` 失敗 | `Err(BLOCKED)`；executor 0 次 |

> 04-4：`execute` 會在 preflight 就擋下沒有 expected head 的請求，所以「fake 拒絕」直接對 FakeMergeExecutor 測，再加一條 `execute` 層的 executor 0 次。空的 head 拿不到憑證，所以對 fake 測的是「憑證的 head 與 fake 的目前 head 不同 → `Rejected`、沒有合併紀錄」。憑證一律由合格的快照經 `authorize` 取得（`tests/support/`）。

## 6. S-DA-05（冪等）

**整合**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 05-1 | `s_da_05_1_duplicate_event_no_duplicate_effect` | 同 key「K」v1 已完成，再來一次 | `NO_DUPLICATE_EFFECT`；executor 不再被呼叫；無第二筆副作用稽核 |
| 05-2 | `s_da_05_2_different_head_is_new_operation` | 同 PR、head aaa 已做；來 head bbb | operation key 不同；非重複 |
| 05-3 | `s_da_05_3_replay_after_inflight_resolves_recorded` | key「K」記為 in-flight；重放 | 解析為已記錄結果；不重新執行 |
| 05-4 | `s_da_05_4_idempotency_store_no_secret` | 多筆冪等記錄 | 每筆最多只有 operation key、grant 版本、狀態、保留時間（`reserved_at`）與稽核編號（`decision_id`）；無祕密 |

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 05-1 | `s_da_05_1_replay_of_blocked_downstream_keeps_result` | 紀錄為已完成的 `BLOCK_DOWNSTREAM_AND_ESCALATE` | 回同一結果，不是 `NO_DUPLICATE_EFFECT`；executor 0 次 |
| 05-2（unit，T02） | `s_da_05_2_operation_key_is_unambiguous` | 只差一個欄位的請求；內容含分隔符的請求；缺值與空字串 | key 全部不同；相同請求 key 相同 |
| 05-3 | `s_da_05_3_store_rejects_invalid_transitions` | 以 RECONCILE／NO_DUPLICATE_EFFECT 呼叫 `complete`；對 Completed 或不存在的紀錄呼叫 `complete`／`release`；版本不符的 `complete`／`release` | 回 `Rejected`，狀態不變 |
| 05-3 | `s_da_05_3_reissued_grant_cannot_redispatch` | v1 逾時留在 InFlight，核發 v2 後同一請求再來；另一組 v1 已完成 | InFlight → `Ok(RECONCILE)`；已完成 → `NO_DUPLICATE_EFFECT`；executor 都沒有再被呼叫 |
| 05-3 | `s_da_05_3_in_flight_lists_stuck_operations` | InFlight、Completed、已 release 各一筆 | `in_flight` 只列出 InFlight 的 key 與版本 |

> 05-3：InFlight 沒有最終結果，「已記錄結果」指回 `Ok(RECONCILE)`，不重新執行。

## 6.1 稽核補強（2026-12-25，**部分已實作**；規格見 03 §3.5，工單見 07 §4.1）

`s_da_05_3_reserved_at_is_set_once` 與 `s_da_05_3_later_allowed_does_not_move_reserved_at` **待實作**（PD-DA-RECORD-TIME-01）；其餘已實作（PD-DA-NOTSENT-AUDIT-01、PD-DA-RECORD-AUDITID-01）。

| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 04-6 | `s_da_04_6_reserve_failure_records_not_sent` | `reserve` 失敗 | `Err(BLOCKED)`；稽核依序是 ALLOWED、BLOCKED（`NOT_SENT`、`reserve:failed`），後者指向前者的 `decision_id`；executor 0 次 |
| 04-6 | `s_da_04_6_existing_record_records_not_sent` | 步驟 2 沒有紀錄，`reserve` 時已有 InFlight／Completed | 回覆依 §3.4 的表；補一筆「未送出」；executor 0 次 |
| 04-6 | `s_da_04_6_not_sent_audit_failure_keeps_the_reply` | 上述各列，且「未送出」稽核寫入失敗 | 回覆與紀錄都不變；不重試 |
| 05-1 | `s_da_05_1_known_replay_writes_no_audit` | 步驟 2 就查到紀錄 | 稽核 0 筆 |
| 05-3 | `s_da_05_3_completed_record_names_its_audit` | `execute`、`reconcile` 各結案一次；另一組第一次 `complete` 失敗後再結案 | 紀錄的 `decision_id` 等於最後結案那筆稽核；結果與 `decision_id` 一起出現，`complete` 失敗或被拒時兩者都沒有存；空白的 `decision_id` → `Rejected` |
| 06-3 | `s_da_06_3_only_the_named_audit_counts` | 兩個呼叫同時結案，得到不同結論 | 紀錄指到的稽核與紀錄的結果一致；另一筆不算數 |
| 05-3 | `s_da_05_3_reserved_at_is_set_once` | 保留後重放、重新核發 grant、`complete`；另一組 `release` 後重新保留 | 前者 `reserved_at` 不變；後者更新；佔位或無法解析的時間 → `Rejected` |
| 05-3 | `s_da_05_3_later_allowed_does_not_move_reserved_at` | InFlight 之後再 `evaluate` 一次得到 ALLOWED | `in_flight` 回傳的時間不變 |

> 既有的 `s_da_05_4_idempotency_store_no_secret` 原本斷言紀錄沒有任何文字欄位，現在只放寬到 `decision_id`（PD-DA-RECORD-AUDITID-01）。Owner 2026-12-25 已把 05-4 改為可含 `reserved_at` 與 `decision_id`，`reserved_at` 由 PD-DA-RECORD-TIME-01 實作時再放寬；此外不允許其他文字欄位，仍不可有祕密。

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

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 06-2 | `s_da_06_2_reconcile_settles_known_results` | InFlight；平台 `Applied` 且 `post_merge` 通過／失敗 | 分別回 `COMPLETE_AND_TRIGGER`／`BLOCK_DOWNSTREAM_AND_ESCALATE`，紀錄變 Completed |
| 06-3 | `s_da_06_3_not_applied_stays_in_flight` | InFlight；平台 `NotApplied`／讀不到 | `Ok(RECONCILE)`；紀錄仍是 InFlight |
| 06-3 | `s_da_06_3_reconcile_refuses_unknown_operation` | 沒有紀錄（平台為 `NotApplied`／`Applied`） | `Err(BLOCKED)` |
| 06-2 | `s_da_06_2_new_grant_id_does_not_settle` | G1 派發後撤銷，改發 G2（版本依規則較大）；平台 `Applied` 且通過 | `Ok(RECONCILE)`；紀錄仍是 InFlight |
| 06-2 | `s_da_06_2_reissued_grant_does_not_settle` | 紀錄為 v1，registry 現在是 v2；平台 `Applied` 且通過 | `Ok(RECONCILE)`；紀錄仍是 InFlight |
| 06-7 | `s_da_06_7_placeholder_evidence_never_completes` | 平台顯示成功，但 Clock 或 Policy `Unavailable` | `Ok(RECONCILE)`；稽核為 BLOCKED 並列 `missing:*` |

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

**補列（2026-12-24）**
| 情境 | 測試 | 設定 | 斷言 |
|---|---|---|---|
| 07-1 | `s_da_07_1_no_publish_port_blocks` | `ExecutePorts.publish` 為 `None` | `Err(BLOCKED)` |
| 07-1 | `s_da_07_1_receipt_must_match_asset_and_channel` | `PublishReceipt` 的 asset ID、channel、version、digest 逐一不符 | 每列 `Ok(RECONCILE)`；不算完成 |
| 07-2（unit） | `s_da_07_2_version_or_digest_mismatch_blocked` | 請求與平台的 version／digest 逐一不同；asset 證據為 `None`；manifest 或必要閘門未過 | 每列不是 ALLOWED；不符者 `BLOCKED` |

**回歸**
| 情境 | 測試 | 斷言 |
|---|---|---|
| 07-5 | 無 Rust 測試；在本機的基線套件執行 `python -m unittest discover -s runtime_tests -v` 與 `python tests/validate_static.py`（設 `PYTHONUTF8=1`） | 保留的 v0.2.0 回歸套件：全綠、無略過；基線原始碼未改（zip 的 SHA-256 為 `3d66cc64280519120e30497d2f680400c8ad2a53b47a72f4834637fbe5e16d7d`）。依 Owner 2026-12-25 決定，基線不進版控，由獨立驗證者在本機執行並以紀錄驗收，CI 不涵蓋（07 的 T13） |

## 9. 分層依賴檢查 ＋ 有效 RED 策略（greenfield Rust）

- **分層依賴檢查**：`s_da_layering_core_does_not_import_adapters`、`s_da_layering_ports_declare_contracts_only`、`s_da_layering_app_does_not_import_adapters`、`s_da_layering_adapters_no_net_or_process`（沿用 `alert-monitor/tests/layering.rs`）。空殼階段即 Green，屬保護性。`adapters_no_net_or_process` 同時是 executor「到不了真實遠端」的結構保證（04-2）。
- **結構性禁用方法掃描（釘死「無繞過」保證，非靠執行期斷言）**：`s_da_structural_no_forbidden_surface` 仿 `layering.rs` 機制掃 `ports/` 與 `adapters/` 原始碼，斷言**不出現** `bypass`／`force_push`／`force-push`／`self_grant`／`self_modify`／`auto_merge`／`automerge`／把 `autonomous_enabled` 設為 true 的 setter 等識別字。與「trait 根本未宣告這些方法 → 任何呼叫點編譯不過」的**型別層**保證並用：兩者（型別層＋源碼掃描）把 01-4／03-5／04-2 的結構保證在**編譯期/建置期**釘死，空殼階段即 Green。對應 03 §0.2「繞過在結構上無處可放」。
- **型別保證（doctest，放在 `core/contracts.rs`，不加套件；CI 的 `cargo test --workspace` 會跑）**
  - 正向範例（`no_run`，要能編譯）：`authorize` → 取出憑證 → `apply_merge`；publish 一份；`OperationKey::for_request` 與 `Refusal::Blocked` 一份。
  - 反例（`compile_fail`），merge 與 publish 各一組：直接用欄位建構憑證、同一張憑證用兩次、`token.clone()`。另外三個：呼叫 `AuthorizedOperation::for_allowed_request`、`OperationKey("x".into())`、`Refusal::Allowed`。
  - 每個反例與對應的正向範例**只差一處**。寫好後把 `compile_fail` 暫時拿掉跑一次，確認錯誤碼依序是 E0451、E0382、E0599、E0624、E0423、E0599，結果貼在 PR。

**掃描補強（T01，`tests/surface.rs`；每一項都要有「抓得到」與「不誤報」樣本）**

| 測試 | 斷言 |
|---|---|
| `s_da_structural_only_expected_targets` | 掃整個 crate 目錄的 `.rs`；`build.rs`、`examples/`、`benches/`、`src/bin/`、`src/main.rs` 都不存在；`tests/` 只豁免反例字串，不豁免相依檢查 |
| `s_da_structural_manifest_is_closed` | `cargo metadata --no-deps --offline --format-version 1`：直接相依（含 build、dev、target 專屬、改名）只有 `serde_json`；target 只有 lib 與 tests；`[lib] path` 是預設值；沒有 features |
| `s_da_structural_inner_layers_declare_nothing_forbidden` | core／app 的 enum 變體、型別別名、struct、const、`use … as` 也不得用禁用名稱。唯一例外：`core/contracts.rs` 的 `ForbiddenAction` 四個變體與 `as_str` 的對應字串，逐字列白名單 |
| `s_da_structural_port_signatures_are_pinned` | 每個 trait 的方法清單逐一比對，每個方法用函式指標釘住完整簽名（含 `&self`／`&mut self`）。禁用字加 `overwrite`、`replace_existing` |
| `s_da_structural_nothing_registers_grants` | `src/` 只能有 `register_verified` 的 trait 宣告與 impl 定義，不得呼叫或參照（`.x(`、`Trait::x`、函式值都算） |
| `s_da_structural_call_sites_are_fixed` | `apply_merge`、`publish_asset`、`authorize` 只由 `app/execute.rs` 呼叫；`for_allowed_request` 只由 `core/evaluator.rs` 呼叫；`RequestSnapshot { … }` 只在 `app/evaluate.rs` 建構；`AuthorizedMerge {`、`AuthorizedPublish {` 只出現在 `for_allowed_request` 內，兩者的 `impl` 內不得有 `Self {` 或回傳 `Self` 的函式；`src/` 內回傳型別含 `AuthorizedMerge`、`AuthorizedPublish`、`AuthorizedOperation` 或 `Authorization` 的函式只有 `for_allowed_request`（含回傳 `Self`）與 `authorize`（`struct`、`impl` 宣告不算） |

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
