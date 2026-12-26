# AIAD P2.0 Delegated Authority — UI/UX（預製期步驟 2）

> 層級標註：**[L2 介面]**。本文件只到「這個引擎對外露出的介面長什麼樣、各狀態下呼叫方／Owner 看到什麼」這一層。模組邊界／Port／資料流（L1 架構）與實作細節（L3）留給步驟 3 以後，本文件不展開。
>
> 依據：[01-requirements.md](01-requirements.md)（Owner 2026-12-21 核准；Q1＝crate `eluslot-authority` 放 `crates/`、比照 alert-monitor 自足式六角形；Q5＝**純 library crate**，P2 不做真實合併、暫不需要 CLI，若本步發現唯讀 audit／dry-run 真有必要再單獨標出讓 Owner 決定）。狀態：**草案，待 Owner 核准**。

## 1. 結論：這是 headless 授權引擎，P2 不新增任何 GUI／CLI

P2.0 授權引擎是一個**後端 runtime 判定引擎**，不是給人點的應用。它對外只有三種「介面」，全都不是畫面：

| 介面 | 是什麼 | 誰消費 | 本輪是否新增格式 |
|---|---|---|---|
| **決策結果（Decision）** | 一次評估回傳的結構化結果，值為 `authority_audit.schema.json` 定義的五值 **ALLOWED / DENIED / WAIT / BLOCKED / RECONCILE**，附 `reason` 與 `evidence_refs` | 呼叫方（實作期的 app 流程、測試） | 否，沿用規格包 schema |
| **稽核事件（Audit event）** | 每次決策 append 一筆、符合 `authority_audit.schema.json` 的 JSON 紀錄；**這是 Owner 唯一會「讀」的人類可讀產物** | Owner（事後回看）、獨立驗證代理 | 否，沿用規格包 schema |
| **執行結案語意（Executor outcome）** | fake executor 的結案狀態：`COMPLETE_AND_TRIGGER` / `BLOCK_DOWNSTREAM` / `NO_DUPLICATE_EFFECT` / `RECONCILE`（只落到 fake，不接真實遠端） | 呼叫方、測試 | 否，沿用 `MERGE_LOOP_SPEC`／`AUTHORITY_TEST_SPEC` 語意 |

所以本步驟主要在定「每種決策狀態下，稽核紀錄與回傳結果長什麼樣、空／降級／錯誤狀態怎麼呈現」，而**不是**設計任何面板、按鈕或對話框。

**本引擎不負責通知**：escalate／推 Telegram 是 `alert-monitor` 的職責，不是授權引擎的。授權引擎的輸出只有「決策回呼叫方」＋「稽核落檔」兩個方向，刻意保持窄。

## 2. 參考產品

授權判定引擎的「介面」慣例，參考三個成熟的 headless 授權／決策系統：

| 產品 | 參考的介面／流程 | 沿用的慣例 |
|---|---|---|
| **Open Policy Agent (OPA)** | 判定引擎本身無 GUI：輸入 query＋input，回 `allow/deny` 決策；另有 **decision logs**（每次判定留一筆結構化紀錄）與 `opa eval --explain`（唯讀解釋） | **決策即結構化結果＋決策日誌**：每次評估回五值決策＋reason＋evidence_refs，並 append 一筆稽核事件；日誌是主要「介面」 |
| **AWS IAM（explicit deny + Policy Simulator + CloudTrail）** | 預設拒絕、顯式拒絕優先；決策附原因；CloudTrail 把每次授權決策變成 append-only 審計事件；Policy Simulator 是**唯讀 dry-run**，不產生真實副作用 | **default-deny＋每決策留審計**（對應 INV-1、INV-13）；dry-run 與真實執行分離（P2 本就只有 fake，天然是 dry-run 性質） |
| **HashiCorp Vault（audit devices）＋ GitHub 分支保護／CODEOWNERS** | Vault 審計裝置 append-only、**祕密一律 HMAC／不落明文**；GitHub 的分支保護是平台權威，合併鍵在條件未達時直接 disabled，使用者無從繞過 | **append-only 且不存祕密的稽核**（INV-13）；**平台保護權威、never bypass**（INV-8）——引擎永遠不提供「繞過」這個介面 |

**偏離慣例（寫明理由）**：

- OPA／IAM 都附一個可互動的 CLI／主控台（`opa eval`、IAM Simulator GUI）。**P2 不做**任何 CLI 或主控台。理由：Owner 已拍板 Q5＝純 library crate；P2 由測試直接呼叫 library 並讀稽核檔／決策結果驗證，沒有真人操作入口的需求；加 CLI 屬未列入需求的範圍（§5 過度設計檢查）。唯一例外的評估見 §6（唯讀 audit／dry-run），列為**單獨標出的待決**，不默默加。
- Vault／CloudTrail 有查詢／儀表板 UI。**P2 不做**。稽核就是一個 append-only 的 JSON 檔（或等效 store），Owner／驗證代理用既有工具讀即可；查詢 UI 屬後續階段，不在 P2。

## 3. 狀態與呈現（空／正常／錯誤／降級）

skill 要求定義各狀態（空、載入、錯誤、降級）。對 headless 引擎而言，這些狀態就是**決策結果＋稽核紀錄**的樣貌。所有文字為**示意**，定稿在 BDD（步驟 5）。

| # | 狀態 | 觸發 | 呼叫方看到（Decision） | 稽核紀錄呈現 |
|---|---|---|---|---|
| **S0** | **空（registry 為空／預設）** | registry 無任何有效 grant（**P2 的預設**，INV-1） | `DENIED`，`reason="no active grant (default-deny)"` | append 一筆，`decision=DENIED`、`grant_id=null`、`grant_version=null`、`evidence_refs` 列出缺哪些證據 |
| **S1** | **合法放行** | 必要閘門全通過、grant 有效且各項 `*_match`／`valid_certificate` 齊全（INV-4） | `ALLOWED` | append 一筆，`decision=ALLOWED`、帶 `grant_id`/`grant_version`/`head_sha`/digests/`evidence_refs`；**P2 的放行只交給 fake executor** |
| **S2** | **拒絕（授權面）** | 無授權／過期／已撤銷／偽造批准／repo·branch·subject·action·resource·target 不符／self_grant·self_modify·bypass·force_push（INV-2/3/5/10） | `DENIED`，`reason` 指明哪一條 | append 一筆，`decision=DENIED`，reason 精確到失敗條件 |
| **S3** | **阻擋（閘門面）** | head SHA 改變／review 未通過／認證失效／平台保護拒絕／**削弱閘門的 diff（AT-G1）**（INV-6/8/11） | `BLOCKED`，`reason` 指明閘門 | append 一筆，`decision=BLOCKED`，`head_sha` 記當下值 |
| **S4** | **等待** | CI pending／必要檢查尚未完成（INV-11） | `WAIT`，`reason="checks pending"` | append 一筆，`decision=WAIT`（不產生任何執行副作用） |
| **S5** | **對帳** | 遠端回應不明／派發後提交前撤銷／已送出才撤銷（INV-8/10） | `RECONCILE`，`reason` 指明不確定來源 | append 一筆，`decision=RECONCILE`；**不盲目重試、不承諾撤回遠端** |
| **S6** | **降級（外部依賴不可用）** | 身份服務／時鐘／認證／平台狀態 Port 回「不可用」或逾時 | **不誤判為 ALLOWED**：依缺哪個證據回 `WAIT`／`BLOCKED`／`RECONCILE`（unknown evidence → DENIED 之上，缺平台狀態 → 不放行） | append 一筆，記「本次因 <依賴> 不可用，未取得 <證據>」，不含祕密 |
| **S7** | **冪等（重複事件）** | 同一 operation key 重放（INV-12） | `NO_DUPLICATE_EFFECT`（executor 結案語意）：回既有結果，不重複執行 | **不 append 第二筆副作用事件**；去重依 operation key＋不可變版本／digest |

**關鍵呈現規則（把不變量變成可見行為）**：

- **空即拒**（S0）：registry 空是 P2 的正常預設狀態，不是錯誤；它的「呈現」就是**每個請求都被 DENIED**。這正是 default-deny 的可觀察樣貌。
- **降級不放行**（S6）：任何外部證據缺失或不明，結果只會往「更保守」走（WAIT/BLOCKED/RECONCILE/DENIED），**永遠不會因為降級而放行**。這是 INV-4／INV-8 的介面層保證。
- **每個決策都有 reason**：五值決策都附 `reason`，Owner 讀稽核就能回看「為什麼這個請求在這個時間被判成這樣」（可觀測性，需求 §5）。
- **reason／evidence_refs 不含祕密**（INV-13）：任何狀態的文字都不得出現 token 或祕密。

## 4. 稽核紀錄是唯一的人類可讀產物（格式沿用，不自創）

Owner／驗證代理實際會「看」的，就是稽核事件 JSON（`authority_audit.schema.json`）。本步驟不改這個格式，只確認它在各狀態下被填成什麼：

- 必填欄位齊全：`decision_id`、`subject`、`action`、`resource`、`target`、`reason`、`operation_key`、`time`（UTC）、`decision`、`grant_id`、`grant_version`、`evidence_refs`、`head_sha`、`policy_digest`、`loop_fingerprint`、`external_operation_id`。
- **`decision=ALLOWED` 只代表權限通過，不代表已送出或已生效**。操作的結果以冪等紀錄為準，見 03 §3.5。
- 可為 null 的欄位（`grant_id`、`grant_version`、`head_sha`、`external_operation_id`）在對應狀態（如 S0 無 grant、S4 尚未執行）據實填 null。
- **不含 token**：schema 本身沒有 token 欄位；實作亦不得把祕密塞進 `reason`／`evidence_refs`／任何自由文字（INV-13）。

## 5. 過度設計檢查

| 檢查項目 | 結果 |
|---|---|
| GUI／主控台／儀表板 | 無 |
| CLI 入口 | **無**（Q5＝純 library；唯一評估見 §6，列為單獨待決、不默默加） |
| 新稽核／grant JSON 格式 | 無（沿用規格包 `authority.schema.json`／`authority_audit.schema.json`） |
| 通知／告警通道（Telegram、email） | 無（屬 `alert-monitor`，不是授權引擎的職責） |
| 查詢／搜尋／篩選 UI | 無 |
| 互動（ack／approve／override 按鈕） | 無（Owner 核准是走「可信身份服務的 verified_approval」，不是引擎上的按鈕——INV-3） |
| 「繞過」或「強制」入口 | **無，且刻意不存在**（bypass_platform_protection／force_push 在 forbidden，結構上不提供此介面——INV-5/8） |
| 動畫、對話框、音效、設定頁 | 無 |
| 排程器／supervisor 介面 | 無（P2.1+ 後續階段） |

## 6. 單獨標出的待決（Q5 要求：不默默加）

> Owner 的 Q5 指示：若本步發現唯讀 audit／dry-run 真有必要，單獨標出讓 Owner 再決定。以下據實評估——**結論是 P2 不需要，建議延後**，但照指示把它標出來讓 Owner 拍板。

### D-UI-1 — 要不要一個唯讀 audit 檢視 / dry-run explain？

- **是什麼**：一個唯讀的小工具，把稽核 JSON 漂亮列印，或對一個假想請求印出「會得到什麼決策、為什麼（explain）」——類似 `opa eval --explain` 或 IAM Policy Simulator，但**只讀、不產生任何副作用、不接真實遠端**。
- **P2 需要嗎**：**不需要**。理由：
  1. P2 由測試直接呼叫 library、斷言決策與讀稽核檔即可驗證（§1）；沒有真人操作場景。
  2. 加任何可執行入口都違反 Q5（純 library）的拍板，也擴大攻擊面與工單數。
  3. 稽核就是 JSON，Owner 用既有工具即可讀。
- **建議**：**延後**。真有需要再於後續階段（或 P2.5 Supervisor 一帶）單獨開 Story，且限定「唯讀、無副作用、不接真實遠端」。
- **請 Owner 拍板**：(a)（建議）延後，P2 維持純 library、零入口；(b) P2 就加一個唯讀 audit pretty-printer（純讀 JSON，無評估）；(c) P2 加一個 dry-run explain（會跑 evaluator 但保證零副作用、零遠端）。**預設採 (a)**，除非 Owner 另指示。

## 7. 要在步驟 3（架構）確認的事（不在本步定）

- **決策結果型別與 executor 結案語意的對應**：五值決策（audit schema）與 executor 的 `COMPLETE_AND_TRIGGER`/`BLOCK_DOWNSTREAM`/`NO_DUPLICATE_EFFECT`/`RECONCILE` 怎麼在型別上銜接（§1、§3 S7）——架構步定。
- **稽核 store 的落地形式**（Q2 連帶）：append-only 檔案 vs SQLite；本 UI/UX 只要求「append-only、不存祕密、符合 schema」，實體形式架構步定。
- **「verified」信任邊界的介面**（Q3）：S0/S2 的「無授權／偽造批准 → DENIED」要靠 IdentityPort／CertificationPort 的 mock 判定；這些 Port 的介面在架構步定。
- **削弱閘門（AT-G1）判定所需的輸入介面**（Q4，治理敏感）：S3 的「diff 動到受保護路徑 → BLOCKED/DENIED」需要一個「diff 範圍／受保護路徑」的輸入契約；路徑比對用 LESSONS 邊界清單（不用字串前綴）。此契約的形狀在架構步定；若最後需要動 guard，屬保護檔變更（`guard-change`＋CODEOWNERS），本步不碰。

## 8. 本步驟交付與下一步

- **交付**：本 UI/UX 文件（`docs/product-plan/delegated-authority/02-ui-ux.md`）+ §6 的 D-UI-1 單獨待決（建議延後、維持純 library）。
- **未做（刻意留給後續步驟）**：架構骨架（步驟 3）、Stories/Epics（4）、BDD（5）、TDD 封包（6）、工單（7）、看板卡（8，外科式最小 diff 追加 `docs/board.json`）、發布規劃（9）。
- **下一步需要 Owner**：核准本文件後才進步驟 3（架構）。建議 Owner 順手對 **D-UI-1** 給方向（預設 (a) 延後）；Q2–Q4、Q6、Q7 在架構步一起提。
