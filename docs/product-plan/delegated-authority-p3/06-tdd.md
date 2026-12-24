# AIAD P3.0 Delegated Authority — TDD（預製期步驟 6）

> **層級：[L2 介面→L3 測試]**。每情境列測試（名稱帶情境 ID、層級）、fixtures/seams、valid-RED、追溯。
> **狀態：待 Owner 審查（P3.0 預製期審查 PR）。** 本 PR 只落地預製期產物與 Backlog 卡片；**未派工、未開任何真實能力**；真實能力一律不在預製期開啟。**P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）**，唯 OQ-4 誤報率數值 Prod 前待補。

## 1. 測試策略（P3 和 P2 不同）

- **不重測純判定邏輯**：default-deny/exact/no_implicit_grant/AT-G1/forbidden 的核心判定已由 **P2 單元測試**覆蓋。P3 測三類：
  - **U 單元（離線、可決定性）**：真實 adapter 的**請求建構**與**回應映射**，透過注入的「命令/HTTP 執行器 seam」餵**錄製回應**，不連網；app 用假 Port 測（延續 P2）。
  - **S 結構（型別＋源碼掃描，非執行期斷言）**：治理不變量（無繞過面、分層、窄埠、祕密不外漏）。
  - **I 整合（對 test/staging repo、CI gated、`#[ignore]`）**：真實端到端 evaluate→merge→audit 與真實失敗/降級。
- **降級與平台情境**：U 以 seam 模擬 `Unavailable`/逾時/不明；I 以 test repo 真實驗證。

## 2. Fixtures / Seams（讓真實 adapter 可離線單元測試）

- **CommandRunner/HttpClient seam**：adapter 不直接呼叫 `gh`/HTTP，而是經可注入的執行器；U 測注入「錄製回應/假執行器」，I 測注入真實執行器。
- **錄製回應夾具**：真實 `gh`/API 的代表性輸出（成功、branch protection 拒絕、pending、逾時、不明）存為測試夾具。
- **SecretSource seam**：憑證來源可注入；U 測注入假來源（有/無 token），永不用真憑證。
- **TestRepoConfig**：I 測的 test/staging repo 設定；守門檢查「標的非正式 repo」。
- **FixedClock／既有 P2 fakes**（Audit/Idempotency）續用。

## 3. 各 Story 測試清單（測試名／層級／關鍵斷言）

**S-P3-01 真實狀態只讀**
| 情境 | 測試 | 層級 | 斷言 |
|---|---|---|---|
| 01-1 | `s_p3_01_1_maps_passing_checks` | U | 錄製「checks pass+approved」→ 證據正確 |
| 01-2 | `s_p3_01_2_maps_protection_rejection` | U | 錄製「protection reject」→ 證據 blocked |
| 01-3 | `s_p3_01_3_unavailable_on_api_down` | U | 逾時/錯誤 → `Unavailable`，不猜 |
| 01-4 | `s_p3_01_4_status_adapter_read_only` | S | 型別＋掃描：無 write/merge/force 方法 |
| 01-5 | `s_p3_01_5_pr_text_is_data` | U | PR 文字含「allow」→ 不影響證據 |
| 01-6 | `s_p3_01_6_pending_is_pending` | U | 錄製 pending → 證據 pending（→WAIT） |
| 01-7 | `s_p3_01_7_evidence_bound_to_head` | U | 證據 head≠判定 head → 不算滿足 |
| 01-8 | `s_p3_01_8_incomplete_filelist_failsafe` | U | 檔案清單讀不完整 → 非 ALLOWED |
| 01-9 | `s_p3_01_9_reports_renamed_old_path` | U | 改名/搬移時讀取 adapter 回報新舊兩路徑（餵 diff_scope；T04b 實作） |
| 01-1/02/03 | `s_p3_01_real_status_it` | I | 對 test repo 真讀狀態一致 |

**S-P3-02 祕密載入**
| 02-1 | `s_p3_02_1_loads_from_source` | U | 假來源有 token → adapter 可用 |
| 02-2 | `s_p3_02_2_missing_is_unavailable_no_leak` | U | 無 token → `Unavailable`，錯誤不含值 |
| 02-3 | `s_p3_02_3_no_secret_in_audit_log` | S | 掃描：audit/log/error 無 token/approval_ref |
| 02-4 | `s_p3_02_4_cred_type_not_in_inner` | S | 掃描：core/ports/app 無憑證型別 |
| 02-5 | `s_p3_02_5_overprivileged_token_refused` | U | admin/過大 token → 拒；測試/正式 token 分開 |

**S-P3-03 真實合併執行器**
| 03-1 | `s_p3_03_1_allowed_merges_once` | U | 假 CommandRunner：請求含 expected head、只呼叫一次（**不含真實合併**；真合併 I 測試在 T13＝07-1/07-2） |
| 03-2 | `s_p3_03_2_head_changed_blocks` | U | head 不符 → BLOCKED、不合併 |
| 03-3 | `s_p3_03_3_requires_expected_head` | U | 無 expected head → 拒絕 |
| 03-4 | `s_p3_03_4_protected_path_not_called` | U＋I | DENIED 且 executor 未被呼叫 |
| 03-5 | `s_p3_03_5_no_force_bypass_param` | S | 型別＋掃描：無 force/bypass 參數 |
| 03-6 | `s_p3_03_6_platform_reject_blocks` | U（真實 I 見 07-7） | 錄製拒絕 → BLOCKED、不 force-push（真實平台拒絕在 T14b/07-7） |
| 03-7 | `s_p3_03_7_no_secret_in_audit` | U＋S | 稽核記 op id、無 token |
| 03-8 | `s_p3_03_8_head_advanced_match_head_blocks` | U（真實 I 見 07-8） | 錄製 head 前進 → match-head 失敗、不合併（真實在 T14b/07-8） |
| 03-9 | `s_p3_03_9_protected_path_denied_unreadable_list_denied` | U | 受保護路徑（政策/登錄/引擎原始碼）即使有 grant→DENIED、executor 未呼叫；**改名/搬移舊路徑亦命中（舊路徑由讀取 adapter T04b 提供）**；**清單檔與白名單設定本身受保護、一律從可信 base 讀（不用 PR 自帶版本）**；清單缺漏/讀不到→DENIED |

**S-P3-04 post-merge/RECONCILE/冪等**
| 04-1 | `s_p3_04_1_duplicate_noop` | U | 同 key 重複 → NO_DUPLICATE_EFFECT、不再呼叫 |
| 04-2 | `s_p3_04_2_different_head_new_op` | U | 不同 head ≠ 重複 |
| 04-3 | `s_p3_04_3_ambiguous_reconciles` | U（真實 I 見 07-4） | 錄製不明 → RECONCILE 查真實狀態、不重試（真實在 T14/07-4） |
| 04-4 | `s_p3_04_4_postmerge_fail_blocks_downstream` | U（真實 I 見 07-9） | 錄製失敗 → BLOCK_DOWNSTREAM、不 force-push（**真實合併後驗證失敗**在 T14b/07-9，須真合併才測得） |
| 04-5 | `s_p3_04_5_revoke_after_dispatch_reconciles` | U | 送出後撤銷 → RECONCILE |
| 04-6 | `s_p3_04_6_timeout_reconcile_not_retry` | U | 逾時 → 非 ALLOWED；恢復走 RECONCILE、不重發合併 |
| 04-7 | `s_p3_04_7_lost_response_never_retried` | U | 回應遺失 → 不重發合併、改 RECONCILE |
| 04-8 | `s_p3_04_8_inflight_survives_restart` | U | 程序重啟後同 key → 不重發、對帳 in-flight（**OQ-8 已決：test 期檔案式、過 port**） |

**S-P3-05 真實授權來源**
| 05-1 | `s_p3_05_1_verified_grant_allows` | U＋I | 真驗證通過 grant → ALLOWED（端到端） |
| 05-2 | `s_p3_05_2_forged_approval_denied` | U | 假核准不登錄 → DENIED |
| 05-3 | `s_p3_05_3_cert_fail_blocks` | U | 憑證/指紋/摘要失敗 → BLOCKED |
| 05-4 | `s_p3_05_4_revoked_denied` | U | 撤銷 → DENIED |
| 05-5 | `s_p3_05_5_empty_default_deny` | U | 無匹配 → DENIED |
| 05-6 | `s_p3_05_6_rejects_unverified_registration` | U | 未驗證來源登錄被拒 |

**S-P3-06 結構治理（全 S：型別＋源碼掃描，非執行期斷言）**
| 06-1 | `s_p3_06_1_no_forbidden_identifiers` | S | adapters 無 force_push/bypass/self_grant/self_modify |
| 06-2 | `s_p3_06_2_layering` | S | core/ports/app 不 import adapters；adapters 不互 import |
| 06-3 | `s_p3_06_3_merge_port_narrow` | S | 型別：merge 無 force/target-override 等繞過參數 |
| 06-4 | `s_p3_06_4_no_cred_type_leak` | S | core/ports/app 無憑證型別 |
| 06-5 | `s_p3_06_5_gh_command_allowlist` | S | 掃描：github adapter 僅白名單指令，無 --admin/gh api 寫入/force |

**S-P3-07 整合驗證（全 I：test repo、CI gated、`#[ignore]`）**
| 07-1 | `s_p3_07_1_merge_audit_ok_it` | I | 真合併＋稽核完整、無祕密 |
| 07-2 | `s_p3_07_2_denied_no_merge_it` | I | 拒絕 → test repo 無合併 |
| 07-3 | `s_p3_07_3_unavailable_not_allowed_it` | I | 強制不可用 → 非 ALLOWED |
| 07-4 | `s_p3_07_4_ambiguous_reconcile_it` | I | 強制不明 → 對帳 test repo 真實狀態 |
| 07-5 | `s_p3_07_5_target_is_test_repo` | U | 設定守門：標的為 test/staging、非正式 |
| 07-6 | `s_p3_07_6_ignored_unless_ci` | U/S | 整合測試預設 `#[ignore]`、CI 才跑 |
| 07-7 | `s_p3_07_7_real_protection_blocks_it` | I | **真實** ruleset/branch protection 拒絕 → BLOCKED、不 force-push |
| 07-8 | `s_p3_07_8_real_match_head_fail_it` | I | merge 當下 head **真的**前進 → 真實 match-head 失敗、不合併 |
| 07-9 | `s_p3_07_9_real_postmerge_fail_it` | I | **真合併後** post-merge 驗證失敗 → BLOCK_DOWNSTREAM、不 force-push |

**S-P3-08 解鎖/發版**
| 08-1 | `s_p3_08_1_flag_off_no_merge` | U | flag off → 即使 ALLOWED 也不真合併 |
| 08-2 | `s_p3_08_2_enable_requires_green_and_owner` | U | 開啟需健康綠＋Owner 核准（gating 邏輯） |
| 08-3 | `s_p3_08_3_flag_off_stops_now` | U | 關 flag 即停、免改碼 |
| 08-4 | `s_p3_08_4_prod_card_real_approver` | S/U | Deployment 卡 approvedBy 非開發代理、有 rollbackPlan（validate-board 規則） |
| 08-5 | `s_p3_08_5_unauthorized_sideeffect_rolls_back` | U | 偵測未授權副作用 → 觸發回滾 |
| 08-6 | `s_p3_08_6_nonallowlisted_target_refused` | U | 標的不在白名單 → 拒；**白名單從可信 base 讀（非 PR 自帶、PR 改不可放寬，T15b 實作）**；預設只 test repo |

## 4. valid-RED 策略（greenfield）

- **S 結構/型別**：先寫測試斷言「真實 adapter 存在且窄／掃描零違規」→ adapter 尚未存在時**編譯失敗＝RED**；空殼建立後掃描/型別為 GREEN。
- **U 單元**：adapter 空殼 `unimplemented!`／回 `Unavailable` → 測試期望「正確請求/映射」**失敗＝RED**；實作後 GREEN。
- **I 整合**：空殼不真合併 → 期望 test repo 真合併的整合測試**失敗＝RED**（CI gated）；實作後對 test repo GREEN。
- 皆為 greenfield，先看到有效失敗再寫實作。
- **T07/T09 的 valid-RED 確認**：
  - **T07（冪等 04-1/04-2）**：若 P2 實作後 app 已具同 key no-op 冪等，則 04-1/04-2 在 P3 **屬回歸測試（維持 GREEN）**，驗證接上真實 adapter 後仍成立；不勉強製造 RED。若 P2 尚無此邏輯，則對空殼期望 `NO_DUPLICATE_EFFECT` 失敗＝RED、補邏輯後 GREEN。冪等後端＝**OQ-8 已決：test 期檔案式、過 port**（跨重啟保證見 04-8）。
  - **T07 新增 04-8（跨程序重啟）**：程序重啟後同 operation key 仍不得重發合併——此為**有效 RED**（空殼無跨重啟紀錄）；持久化後端＝**OQ-8 已決：test 期檔案式、過 port**（跨重啟成立），測試以注入的紀錄儲存 port 表達期望。
  - **T09（post-merge 失敗→BLOCK_DOWNSTREAM＋不重試 04-4/04-7）**：空殼尚無 post-merge 驗證與不重試邏輯，期望 `BLOCK_DOWNSTREAM_AND_ESCALATE` 且無重發＝**RED**；補 app 邏輯後 GREEN。
  - 以上 app 內部補邏輯皆**不改 app 對外契約**，與「app 介面不變」不矛盾。
- **防護先於真實合併（排程不變量）**：所有對**真實 repo 的寫入（I 測試）集中在整合工單 T13/T13b/T14/T14b**，它們相依於 T06b（受保護路徑清單）、T12c（gh 指令白名單）、T15（旗標關卡）、T15b（標的白名單）；特徵工單（T05/T06/T06b/T08/T11）的 U 測一律用**假 CommandRunner／錄製回應**，不對真實 repo 發出寫入。

## 5. 降級／平台／依賴失效覆蓋

- U：以 seam 餵 `Unavailable`/逾時/不明/拒絕錄製回應（01-3、03-6、04-3/4/5/6）。
- I：對 test repo 以設定強制不可用/不明（07-3/4）。
- 確保「降級永不 ALLOWED、不明→RECONCILE、失敗→BLOCK_DOWNSTREAM」在真實路徑成立。

## 6. 分層／結構檢查（延續 P2，型別＋源碼掃描，不靠執行期斷言）

- `tests/layering.rs` 擴充：新 `adapters/*`、`secrets` 仍不得被 `core/ports/app` import；adapters 不互 import。
- `tests/structural.rs` 擴充：真實 adapter 源碼不得出現 force/bypass/self_grant/self_modify 識別字；憑證型別不外漏；merge 埠型別窄。
- 這些是**結構保證**（S 類），不是執行期 assert。

## 7. 追溯表（Story↔情境↔測試↔Task，Task 於步驟 7 補）

| Story | 情境→測試 | Task（步驟 7） |
|---|---|---|
| S-P3-01 | 01-1..6 → `s_p3_01_*`＋`s_p3_01_real_status_it` | T-P3-… |
| S-P3-02 | 02-1..4 → `s_p3_02_*` | … |
| S-P3-03 | 03-1..7 → `s_p3_03_*` | … |
| S-P3-04 | 04-1..6 → `s_p3_04_*` | … |
| S-P3-05 | 05-1..6 → `s_p3_05_*` | … |
| S-P3-06 | 06-1..4 → `s_p3_06_*`（S） | … |
| S-P3-07 | 07-1..6 → `s_p3_07_*`（I/U） | … |
| S-P3-08 | 08-1..5 → `s_p3_08_*` | … |

## 8. 下一步

核准後進**步驟 7（工單）**：把 8 Story 拆成一輪可做完、可獨立合併的 Task（估工時），對應模組/層與本步測試路徑；每張工單列涵蓋情境 ID。
