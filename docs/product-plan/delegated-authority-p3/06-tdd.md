# AIAD P3.0 Delegated Authority — TDD（預製期步驟 6）

> **層級：[L2 介面→L3 測試]**。每情境列測試（名稱帶情境 ID、層級）、fixtures/seams、valid-RED、追溯。
> **狀態（2026-12-27）**：預製文件已合併（#319、#322）；Owner 已於 2026-12-25 核准 P3 開工。**未開任何真實能力**。P3-OQ-1~8 已決（Owner 2026-12-24，見 01 §9）；後續各題的決定見 [09](09-open-decisions.md)，只剩 OQ-4 的誤擋上限數值待填。

## 1. 測試策略（P3 和 P2 不同）

- **不重測純判定邏輯**：default-deny/exact/no_implicit_grant/AT-G1/forbidden 的核心判定已由 **P2 單元測試**覆蓋。P3 測三類：
  - **U 單元（離線、可決定性）**：真實 adapter 的**請求建構**與**回應映射**，透過注入的「命令/HTTP 執行器 seam」餵**錄製回應**，不連網；app 用假 Port 測（延續 P2）。
  - **S 結構（型別＋源碼掃描，非執行期斷言）**：治理不變量（無繞過面、分層、窄埠、祕密不外漏）。
  - **I 整合（對 test/staging repo、`#[ignore]`，由獨立驗證者在本機執行，D-P3-13）**：真實端到端 evaluate→merge→audit 與真實失敗/降級。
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
| 01-10 | `s_p3_01_10_paths_are_restored` | U | 錄製含引號／跳脫字元的清單 → 還原後比對；還原不了 → 清單不完整 |
| 01-11 | `s_p3_01_11_no_source_is_unknown` | U | 沒有設定來源 → `Unknown` |
| 01-12 | `s_p3_01_12_source_identity_checked` | U | 名稱相同但來源或 head 不符 → 不算通過 |
| 01-13 | `s_p3_01_13_link_or_submodule_added_or_changed` | U | 連結、子模組各有新增與只改指向；與一般檔案混在同一個 PR 也一樣 |
| 01-14 | `s_p3_01_14_link_or_submodule_removed` | U | 連結、子模組各有刪除與改名 |
| 01-15 | `s_p3_01_15_kind_of_path_swapped` | U | 檔案、目錄、連結、子模組互換，凡有一邊是連結或子模組的組合，兩個方向都測 |
| 01-16 | `s_p3_01_16_execute_permission_changed` | U | 加上、拿掉；內容不變、內容也變、同時改名 |
| 01-17 | `s_p3_01_17_new_executable_file` | U | 新增可執行檔 → 不放行 |
| 01-18 | `s_p3_01_18_incomplete_tree_failsafe` | U | `truncated` 為 true、缺少或不是布林；讀取失敗；`sha` 不符；`mode` 不認得或與 `type` 不符；路徑重複；兩棵樹各測；merge base 讀不到 |
| 01-19 | `s_p3_01_19_trees_and_list_agree` | U | 只在樹、只在清單、名稱有兩種可能的讀法；改名與複製的正常情形要相符 |
| 01-20 | `s_p3_01_20_untouched_links_do_not_matter` | U | 沒碰到的連結、子模組、可執行檔不影響；只改可執行檔的內容、權限不變的改名仍可通過 |
| 01-21 | `s_p3_01_21_confirmed_checks_pass` | U | 兩道關卡各自通過；一個關卡有多個 workflow 時，每一次執行都要在確認裡 |
| 01-22 | `s_p3_01_22_unconfirmed_is_not_passed` | U | 沒有確認 → `Unknown`；App 寫 `pending` → `Pending`；沒有設定確認來源、清單讀不完整 → `Unknown` |
| 01-23 | `s_p3_01_23_confirmation_source_checked` | U | 編號、類型、PR 作者、請求者、commit 逐項不符；查不到建立者 → `Unknown`；其他帳號寫同名的，不影響指定來源的那一筆 |
| 01-24 | `s_p3_01_24_confirmation_matches_what_is_read` | U | PR 編號、目標分支、執行編號、第幾次逐項不符；少列一次、多列一次 → `Unknown` |
| 01-25 | `s_p3_01_25_confirmation_ends_with_a_new_run` | U | 重跑中 → `Pending`；重跑變紅 → 失敗；重跑又通過但沒有新確認 → `Unknown`；新確認之後 → 通過；現在的目標分支與確認的不同、推新 commit 而沒有新確認 → `Unknown`；引擎只比對這次讀到的值 |
| 01-26 | `s_p3_01_26_confirmation_never_improves` | U | 失敗、執行中、不明三種各配成功的確認 → 維持原結果；通過配 `failure`、`error` → 失敗 |
| 01-27 | `s_p3_01_27_gates_confirmed_separately` | U | 只有 `ci` 的、只有 `security` 的各測一次 |
| 01-28 | `s_p3_01_28_confirmation_form_is_exact` | U | 版本、順序、空白、大小寫、前導零、重複、截短、空白或缺少的 description → `Unknown`；錯誤與稽核都沒有原文 |
| 01-29 | `s_p3_01_29_confirmation_tool` | U | **T36（逐條規則）**：09 §2 的每一條操作規則各有「成立」與「不成立」；目標分支曾變更、清單或事件紀錄讀不完整 → 不成立；會寫的內容與 `samples/confirmations.json` 一致。**T39（寫入）**：任一條不成立 → 不寫 `success`；寫入前再讀有改變 → 不寫；寫入逾時或回應不明 → 記「不明」，不再試。情境由 T39 標示，T36 的測試先完成 |
| 01-30 | `s_p3_01_30_checks_only_by_default` | U | 全部成立但沒有要求寫入 → 沒有寫入指令；憑證只從標準輸入讀一次，缺少或格式不符 → 結束；輸出、錯誤都沒有憑證，也沒有建立檔案（`gh` 的暫存空資料夾除外，結束後刪除）；指令清單在 T36 沒有寫入，T39 之後恰好一種（T39 驗收時重測本列）；引擎的清單不變；執行器的規則（09 §9.8）各有測試 |
| 01-31 | `s_p3_01_31_references_in_approved_folders` | U | 直接引用在清單內 → 可繼續；在清單外、看不出引用什麼、repo 沒有列出、清單是空的或格式不符 → 不寫 `success`；清單資料夾內任何檔案有改動（不只被引用的）→ 不寫；清單不接受萬用字元與上層路徑。T36 測判斷，T39 測要求寫入時仍不寫 |
| 01-1/02/03 | `s_p3_01_real_status_it` | I | 對 test repo 真讀狀態一致 |

> 01-13～01-20（T32）全部用錄製形式的樹回應，不連網。01-13～01-19 先各寫一個會被現行程式放過的樣本，看到 RED 再實作；01-20 是回歸，防止規則擋得太寬。測試要確認最後的判定是 DENIED，也要確認送出的只有唯讀的 GET，而且兩個 SHA 都是固定值。

> 01-21～01-28（T33）用錄製形式的回應，不連網。01-22～01-28 先寫出現行程式會得到不同結果的樣本，看到 RED 再實作。既有 `ci`、`security` 通過的樣本要補上確認記錄，**情境文字與斷言不變**。另外固定三件事：只送唯讀的 GET；AIAD 目前三個 workflow 的確認文字在長度上限內；確認文字的寫法有固定樣本，供驗證者的工具共用。

**S-P3-02 祕密載入**
| 02-1 | `s_p3_02_1_loads_from_source` | U | 假來源有 token → adapter 可用 |
| 02-2 | `s_p3_02_2_missing_is_unavailable_no_leak` | U | 無 token → `Unavailable`，錯誤不含值 |
| 02-3 | `s_p3_02_3_no_secret_in_audit_log` | S | 掃描：audit/log/error 無 token/approval_ref |
| 02-4 | `s_p3_02_4_cred_type_not_in_inner` | S | 掃描：core/ports/app 無憑證型別 |
| 02-5 | `s_p3_02_5_overprivileged_token_refused` | U | admin/過大 token → 拒；測試/正式 token 分開 |
| 02-6 | `s_p3_02_6_credential_like_text_withheld` | U | 稽核所有欄位改寫固定字句、判定 DENIED |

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
| 03-10 | `s_p3_03_10_base_reread_before_send` | U | 送出前 base 或 head 不符 → `Rejected`、沒有送出指令 |
| 03-11 | `s_p3_03_11_uncertain_is_unavailable` | U | 逐一餵錄製失敗；不認得的一律 `Unavailable` |

**S-P3-04 post-merge/RECONCILE/冪等**
| 04-1 | `s_p3_04_1_duplicate_noop` | U | 同 key 重複 → NO_DUPLICATE_EFFECT、不再呼叫 |
| 04-2 | `s_p3_04_2_different_head_new_op` | U | 不同 head ≠ 重複 |
| 04-3 | `s_p3_04_3_ambiguous_reconciles` | U（真實 I 見 07-4） | 錄製不明 → RECONCILE 查真實狀態、不重試（真實在 T14/07-4） |
| 04-4 | `s_p3_04_4_postmerge_fail_blocks_downstream` | U（真實 I 見 07-9） | 錄製失敗 → BLOCK_DOWNSTREAM、不 force-push（**真實合併後驗證失敗**在 T14b/07-9，須真合併才測得） |
| 04-5 | `s_p3_04_5_revoke_after_dispatch_reconciles` | U | 送出後撤銷 → RECONCILE |
| 04-6 | `s_p3_04_6_timeout_reconcile_not_retry` | U | 逾時 → 非 ALLOWED；恢復走 RECONCILE、不重發合併 |
| 04-7 | `s_p3_04_7_lost_response_never_retried` | U | 回應遺失 → 不重發合併、改 RECONCILE |
| 04-8 | `s_p3_04_8_inflight_survives_restart` | U | 程序重啟後同 key → 不重發、對帳 in-flight（**OQ-8 已決：test 期檔案式、過 port**） |
| 04-9 | `s_p3_04_9_two_processes_one_send` | U | 兩個 store 開同一檔案 → 只有一個保留成功 |
| 04-10 | `s_p3_04_10_stuck_is_reported` | U | 先 `reconcile`；超過期限 → 一筆通知；executor 未呼叫 |
| 04-11 | `s_p3_04_11_no_reliable_time_reported` | U | 時間不可靠 → 立刻通知 |
| 04-12 | `s_p3_04_12_manual_settlement` | U | 結案另存一筆；沒有證明、類型與紀錄或平台狀態不符 → 不接受；整個平台讀不到、證明無法核對 → 不接受；只有該 repo 或 PR 讀不到 → 嘗試 `reconcile` 後可結案；逐格對照（09 §9.1） |
| 04-13 | `s_p3_04_13_audit_single_writer` | U | 鎖被占用 → 錯誤；檔案每行完整 |
| 04-14 | `s_p3_04_14_audit_incremental` | U | 追加讀取量不隨檔案成長；外部改動 → 完整檢查 |
| 04-15 | `s_p3_04_15_records_agree` | U | 09 §9.1 每一列各有一致與不一致；啟動時、送出前、定期檢查前；觀察紀錄先排除；中斷留下的 `InFlight` 可繼續；重新判定的 WAIT、RECONCILE 可繼續；ALLOWED 後中斷會停下，人工結案後恢復；有 `InFlight` 先 `reconcile` 而且不再送出；已人工結案的操作被拒，留下的稽核在四種結案類型之後都通過比對（D-P3-32）；請求保存失敗補「未送出」後比對成立；**等不到鎖**：送出前、送出後與補「未送出」時各有測試（09 §9.1） |
| 04-16 | `s_p3_04_16_failed_check_stops_repository` | U | 檢查失敗、還在跑、結果不明都不送出；重啟後相同、別的 repo 不受影響；失敗後重跑變成通過仍然停止，含寫完稽核、還沒寫冪等時中斷；有證明的結案之後恢復（與 T23 一起） |
| 04-17 | `s_p3_04_17_created_once` | U | 七份檔案（含人工結案紀錄與紀錄總表）各自缺少、各自已存在；建立途中每個中斷點 → 平常啟動與再次建立都拒絕，並列出已存在的檔案 |
| 04-18 | `s_p3_04_18_index_does_not_match` | U | 六份紀錄各自較短、數份一起變舊、內容不同；**七份檔案各自的最後一行沒寫完**；完整但格式不符的一行不進總表；總表缺少、損壞、序號不連續、與紀錄同一個資料夾 → 停止，紀錄不變。T37 測核對與每次寫入前，T35 測啟動時、送出前、定期檢查前 |
| 04-19 | `s_p3_04_19_interrupted_before_the_index` | U | 每個中斷點：比對不矛盾 → 補寫總表並繼續；等待人工結案時也能補寫，之後可撤銷、登記、結案，但不送出；有矛盾 → 總表不變；多出超過一行 → 停止；總表寫入失敗 → 執行端未被呼叫；兩個程序同時寫入 → 後到的等待，超過上限回錯誤、不寫入；持有鎖的程序結束或被強制結束 → 下一個可以取得鎖；等待平台時不持有鎖 |

**S-P3-05 真實授權來源**
| 05-1 | `s_p3_05_1_verified_grant_allows` | U＋I | 真驗證通過 grant → ALLOWED（端到端） |
| 05-2 | `s_p3_05_2_forged_approval_denied` | U | 假核准不登錄 → DENIED |
| 05-3 | `s_p3_05_3_cert_fail_blocks` | U | 憑證/指紋/摘要失敗 → BLOCKED |
| 05-4 | `s_p3_05_4_revoked_denied` | U | 撤銷 → DENIED |
| 05-5 | `s_p3_05_5_empty_default_deny` | U | 無匹配 → DENIED |
| 05-6 | `s_p3_05_6_rejects_unverified_registration` | U | 未驗證來源登錄被拒 |
| 05-7 | `s_p3_05_7_unproven_revocation_refused` | U | 無證明／內容不符 → 拒絕並留紀錄 |
| 05-8 | `s_p3_05_8_proven_revocation` | U | 撤銷後 DENIED；已送出 → RECONCILE |
| 05-9 | `s_p3_05_9_approval_bound_to_content` | U | 逐一改動每個欄位 → 未驗證 |
| 05-10 | `s_p3_05_10_canonical_repo_name` | U | 非正式寫法 → 登記拒絕；請求不匹配 |
| 05-11 | `s_p3_05_11_owner_entry` | U | 登記與撤銷各有成功、沒有核准、總表不符；**寫入紀錄後、寫總表前中斷，再執行 → 回報同一筆，紀錄只有一行**；同版本不同內容 → 拒絕；已撤銷 → 回報已撤銷；引擎執行中撤銷 → 下一次判定 DENIED；有停止檔時可用（D-P3-33）；平常啟動不登記；內容從核准的 commit 讀取；只送唯讀指令 |

**S-P3-06 結構治理（全 S：型別＋源碼掃描，非執行期斷言）**
| 06-1 | `s_p3_06_1_no_forbidden_identifiers` | S | adapters 無 force_push/bypass/self_grant/self_modify |
| 06-2 | `s_p3_06_2_layering` | S | core/ports/app 不 import adapters；adapters 不互 import |
| 06-3 | `s_p3_06_3_merge_port_narrow` | S | 型別：merge 無 force/target-override 等繞過參數 |
| 06-4 | `s_p3_06_4_no_cred_type_leak` | S | core/ports/app 無憑證型別 |
| 06-5 | `s_p3_06_5_gh_command_allowlist` | S | 掃描：github adapter 僅白名單指令，無 --admin/gh api 寫入/force |
| 06-6 | `s_p3_06_6_engine_has_no_process` | S | 引擎維持全部禁令；組裝 crate 只有一個檔案可啟動程序 |
| 06-7 | `s_p3_06_7_designated_executors` | S | 完整清單比對，多一個或少一個都失敗 |
| 06-8 | `s_p3_06_8_no_fakes_with_real_executor` | U＋S | 逐一換成 fake 或缺少 → 不啟動 |
| 06-9 | `s_p3_06_9_request_stored_first` | U | 判定不是 ALLOWED → 不保存；寫不進去 → 不送出；重啟後可對帳 |
| 06-10 | `s_p3_06_10_credentials_and_identities` | U | 逐一不符；每個 repo 都檢查；設定內的身分兩兩相同（審查者可以是 Owner）；格式不符 → 不啟動 `gh` |
| 06-11 | `s_p3_06_11_only_one_runs` | U | 第二個不送出、非 0 結束碼；前一個結束後可再啟動 |
| 06-12 | `s_p3_06_12_program` | U | 每個指令：參數完整、缺少、多餘、不認得，兩個位置（紀錄資料夾、總表）各自缺少或不是絕對路徑；09 §9.9 情形表的**每一列各得到指定的一個結束碼**，並測試同時符合兩項時的先後；**沒有列出的情形得到 12**；**每一種結果都有結束碼**：`Decision`、`Refusal`、`ExecutorOutcome`、`PortError`、`NotStarted` 的 `Check`、`Comparison`、`Standing`、`SettlementKind` 的每一種逐一列出，對應時不用萬用分支，新增一種而沒有指定時編譯不過或測試不通過；引擎與組裝的固定理由也各有一筆；**執行中被強制結束 → 呼叫的一方讀到的碼算還不確定**；程式內部錯誤也不得到 0 或 10～14。`send` 沒有明確選項 → 不判定、不 `reconcile`、不補寫總表，七份檔案逐位元組不變（T35 測函式，本張測程式）；沒有使用正式憑證的選項；輸出與錯誤沒有憑證。S：只有這一個執行檔，送出、檢查與結案只經過 `start` |

**S-P3-07 整合驗證（全 I：test repo、`#[ignore]`、明確啟用才跑）**
| 07-1 | `s_p3_07_1_merge_audit_ok_it` | I | 真合併＋稽核完整、無祕密 |
| 07-2 | `s_p3_07_2_denied_no_merge_it` | I | 拒絕 → test repo 無合併 |
| 07-3 | `s_p3_07_3_unavailable_not_allowed_it` | I | 強制不可用 → 非 ALLOWED |
| 07-4 | `s_p3_07_4_ambiguous_reconcile_it` | I | 強制不明 → 對帳 test repo 真實狀態 |
| 07-5 | `s_p3_07_5_target_is_test_repo` | U | 設定守門：標的為 test/staging、非正式 |
| 07-6 | `s_p3_07_6_ignored_unless_enabled` | U/S | 整合測試預設 `#[ignore]`；沒有明確啟用就略過（D-P3-13） |
| 07-7 | `s_p3_07_7_real_protection_blocks_it` | I | **真實** ruleset/branch protection 拒絕 → BLOCKED、不 force-push |
| 07-8 | `s_p3_07_8_real_match_head_fail_it` | I | merge 當下 head **真的**前進 → 真實 match-head 失敗、不合併 |
| 07-9 | `s_p3_07_9_real_postmerge_fail_it` | I | **真合併後** post-merge 驗證失敗 → BLOCK_DOWNSTREAM、不 force-push |

**S-P3-08 解鎖/發版**
| 08-1 | `s_p3_08_1_flag_off_no_merge` | U | flag off → 即使 ALLOWED 也不真合併 |
| 08-2 | `s_p3_08_2_enable_requires_green_and_owner` | U | 任何 repo 的 `mode` 是 `on`，就要有相符、欄位齊全、每一項都通過的開啟紀錄（逐欄缺少、repo 不符、有一項沒通過各測一次）；程式沒有開啟的入口。Owner 的核准看平台，不只看紀錄（D-P3-23）。開啟要由人合併、要有新的 grant 已由 T15 測過 |
| 08-3 | `s_p3_08_3_flag_off_stops_now` | U | 關 flag 即停、免改碼 |
| 08-4 | `s_p3_08_4_prod_card_real_approver` | S/U | Deployment 卡 approvedBy 非開發代理、有 rollbackPlan（validate-board 規則） |
| 08-5 | `s_p3_08_5_unauthorized_sideeffect_rolls_back` | U | 偵測未授權副作用 → 觸發回滾 |
| 08-6 | `s_p3_08_6_nonallowlisted_target_refused` | U | 標的不在白名單 → 拒；**白名單從可信 base 讀（非 PR 自帶、PR 改不可放寬，T15 實作）**；預設只 test repo |
| 08-7 | `s_p3_08_7_observe_records_would_be` | U | 一筆 DENIED＋`would_be:*` 與原本的理由；`off` 時不觀察 |
| 08-8 | `s_p3_08_8_observe_has_no_effect_ports` | S | 型別檢查 |
| 08-9 | `s_p3_08_9_bad_policy_file_denies` | U | 表格逐一涵蓋 → DENIED |
| 08-10 | `s_p3_08_10_trusted_commit_and_local_stop` | U | 其他版本不採用；停止檔只能關閉 |
| 08-11 | `s_p3_08_11_running_values` | U | 逐一缺少／用盡 → DENIED；grant 不符 → BLOCKED。邊界：上限 1 時當天第一筆可過、第二筆不可過；`execute` 重新判定同一筆不把自己算進去；上限 0 一律不可過 |
| 08-12 | `s_p3_08_12_mode_per_repository` | U | 逐 repo 判定；未列出等於 off |
| 08-13 | `s_p3_08_13_observe_assembly` | U＋S | 沒有建立執行端；其他 mode 不觀察 |

## 4. valid-RED 策略（greenfield）

- **S 結構/型別**：先寫測試斷言「真實 adapter 存在且窄／掃描零違規」→ adapter 尚未存在時**編譯失敗＝RED**；空殼建立後掃描/型別為 GREEN。
- **U 單元**：adapter 空殼 `unimplemented!`／回 `Unavailable` → 測試期望「正確請求/映射」**失敗＝RED**；實作後 GREEN。
- **I 整合**：空殼不真合併 → 期望 test repo 真合併的整合測試**失敗＝RED**（明確啟用才跑）；實作後對 test repo GREEN。
- 皆為 greenfield，先看到有效失敗再寫實作。
- **T07/T09 的 valid-RED 確認**：
  - **T07（冪等 04-1/04-2）**：P2 的 app 已具同 key no-op 冪等，所以 04-1/04-2 在 P3 **屬回歸測試（維持 GREEN）**，驗證接上真實 adapter 後仍成立；不勉強製造 RED。冪等後端＝**OQ-8 已決：test 期檔案式、過 port**（跨重啟保證見 04-8）。
  - **T07 新增 04-8（跨程序重啟）**：程序重啟後同 operation key 仍不得重發合併——此為**有效 RED**（空殼無跨重啟紀錄）；持久化後端＝**OQ-8 已決：test 期檔案式、過 port**（跨重啟成立），測試以注入的紀錄儲存 port 表達期望。
  - **T09（post-merge 失敗→BLOCK_DOWNSTREAM＋不重試 04-4/04-7）**：P2 的 app 已有這兩段邏輯；RED 來自真實狀態 adapter 還不會讀 post-merge 結果。app 本身的部分屬回歸，不勉強製造 RED。
  - 以上 app 內部補邏輯皆**不改 app 對外契約**，與「app 介面不變」不矛盾。
- **防護先於真實合併（排程不變量）**：所有對**真實 repo 的寫入（I 測試）集中在整合工單 T13/T14/T14b**，它們相依於 T06b（受保護路徑清單）、T12c（gh 指令白名單）、T15（旗標與標的白名單關卡）；特徵工單（T05/T06/T06b/T08/T11）的 U 測一律用**假 CommandRunner／錄製回應**，不對真實 repo 發出寫入。

## 5. 降級／平台／依賴失效覆蓋

- U：以 seam 餵 `Unavailable`/逾時/不明/拒絕錄製回應（01-3、03-6、04-3/4/5/6）。
- I：對 test repo 以設定強制不可用/不明（07-3/4）。
- 確保「降級永不 ALLOWED、不明→RECONCILE、失敗→BLOCK_DOWNSTREAM」在真實路徑成立。

## 6. 分層／結構檢查（延續 P2，型別＋源碼掃描，不靠執行期斷言）

- `tests/layering.rs` 擴充：新 `adapters/*`、`secrets` 仍不得被 `core/ports/app` import；adapters 不互 import。
- `tests/structural.rs` 擴充：真實 adapter 源碼不得出現 force/bypass/self_grant/self_modify 識別字；憑證型別不外漏；merge 埠型別窄。
- 這些是**結構保證**（S 類），不是執行期 assert。

## 7. 追溯表（Story↔情境↔測試↔Task）

| Story | 情境→測試 | Task（步驟 7） |
|---|---|---|
| S-P3-01 | 01-1..31 → `s_p3_01_*`＋`s_p3_01_real_status_it` | T03、T04、T04b、T20、T32、T33、T36、T39 |
| S-P3-02 | 02-1..6 → `s_p3_02_*` | T02、T12、T12c、T27 |
| S-P3-03 | 03-1..11 → `s_p3_03_*` | T05、T05b、T06、T06b、T12 |
| S-P3-04 | 04-1..19 → `s_p3_04_*` | T07、T08、T09、T22、T23、T26、T31、T34、T35、T37 |
| S-P3-05 | 05-1..11 → `s_p3_05_*` | T10、T11、T21、T38 |
| S-P3-06 | 06-1..12 → `s_p3_06_*`（S；06-10～06-12 是 U） | T01、T05、T12、T12c、T18、T24、T25、T40 |
| S-P3-07 | 07-1..9 → `s_p3_07_*`（I/U） | T13、T14、T14b |
| S-P3-08 | 08-1..13 → `s_p3_08_*` | T15、T16、T17、T18、T19、T30 |

## 8. 下一步

工單見 [07](07-tasks.md)。S-DA-04-2 的現有結構測試與 T05 衝突，處理方式見 [09 §3](09-open-decisions.md)。
