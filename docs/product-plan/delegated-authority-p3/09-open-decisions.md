# AIAD P3.0 Delegated Authority — 開工前的規格缺口與待決事項

> **層級：[L1 架構／L2 介面]**。只補規格，不含程式。
> **狀態（2026-12-25）**：Owner 已核准開這張文件工單（PD-P3-SPEC-GAPS-01），**沒有**核准以下任何一項選擇。凡標「待 Owner 決定」的都不是定案；相關工單在決定前不可開工。
> 相關新情境在 `docs/bdd/S-P3-0*.feature` 以 `Pending Owner decision` 註明，工單見 [07](07-tasks.md)。

## 0. 請 Owner 決定

「最晚」＝這張工單開工之前。

| 編號 | 問題 | 選項 | 建議 | 最晚 |
|---|---|---|---|---|
| D-P3-1 | 旗標關閉時怎麼量誤報率？（§1） | A 新增獨立的觀察入口／B 改 `evaluate` 的判定／C 不量 | A | T19 |
| D-P3-2 | `acceptance` 證據從哪裡來？（§2） | A 驗證專用 GitHub App 的檢查結果／B 驗證專用帳號的 commit status／C 看板或留言 | A；B 可接受；C 不可用 | T20 |
| D-P3-3 | `security` 證據從哪裡來？（§2） | A 既有安全掃描納入 CI／B GitHub 內建掃描／C 視為已含在 `ci` | A | T20 |
| D-P3-4 | `post_merge` 證據從哪裡來？（§2） | A 合併後在目標分支上跑的檢查／B 只核對合併結果 | A | T09 |
| D-P3-5 | `review` 證據由誰提供？（§2） | A 與開發身分不同的審查帳號／B Owner 每張親自審 | A | T20 |
| D-P3-6 | 允許第二個合併執行端的規則，並修訂 S-DA-04-2？（§3） | A 只允許指名的一個／B 整個 `adapters/github` 放寬／C 不放寬 | A | T05 |
| D-P3-7 | 政策檔放哪裡、什麼格式？（§4） | A `crates/authority/settings/` 一個 JSON／B repo 根目錄新資料夾／C 維持 YAML 多檔 | A | T17 |
| D-P3-8 | 簽發、核准、撤銷怎麼證明是 Owner 做的？要不要機器人帳號？（§5） | 甲 離線簽章／乙 GitHub 帳號動作／丙 受保護分支上的紀錄 | **不代選**，取捨見 §5 | T11 |
| D-P3-9 | `docs/board.json` 是否列為受保護路徑？（§6） | A 不列／B 列入 | A | T06b |
| D-P3-10 | 卡住的操作多久要通知 Owner、用什麼管道？（§7） | 期限由 Owner 填；管道 A 沿用 ALERT／B 只寫檔 | 期限要長於合併後檢查的最長時間；管道 A | T22 |
| D-P3-11 | OQ-4 誤報率數值，以及最晚何時定？（§1） | 數值由 Owner 填；期限 A 第一次真實合併前／B Prod 前 | A，因為階段 0.5 與 1 的關卡就要用 | T13 |
| D-P3-12 | 預算與 `loop_fingerprint` 的定義？（§4） | 預算上限由 Owner 填；指紋 A 引擎原始碼的雜湊／B 人工填的版本字串 | 指紋 A | T18 |
| D-P3-13 | 整合測試在哪裡跑？（§7） | A 先由獨立驗證者在本機手動跑／B 先改 CI | A | T13 |
| D-P3-14 | 組裝程式放哪裡？（§7） | A 新的 crate／B 在 `eluslot-authority` 裡加執行檔 | A | T25 |
| D-P3-15 | P3 預製審查是否結束、`PD-P3-DA-OQ-DECIDE-01` 是否結案？ | 是／否 | 是；本文件的待決事項另外追蹤 | T01 |

## 1. 問題 A：旗標關閉時量不到誤報率

**現況**：[08 §3、§4](08-release-plan.md) 原本寫旗標關閉時「照常判定」並用來量誤報率。P2 的判定在 `dispatch_enabled` 為 false 時一律 DENIED，而且只保留最嚴重一級的理由，所以看不出「如果開著會怎樣」。

**選項**
- **A 觀察入口（建議）**：新增 `app` 的 `observe`，與 `evaluate`、`execute` 分開。
- B 改 `evaluate`：會動到凍結的判定，且 ALLOWED 的意思變得不明確。
- C 不量：階段 0.5 的關卡失去依據。

**A 的規格**
- 輸入只有 `EvaluatePorts` 與請求。`EvaluatePorts` 沒有冪等儲存與執行端，所以**型別上不可能保留紀錄或送出合併**。
- 只在政策檔的 `mode` 是 `observe`、標的 repo 在白名單時由組裝程式呼叫。讀到的 `dispatch_enabled` 不是 false → 拒絕執行，不產生結果。
- 用同一份快照，只把「派工開關」這一項視為開啟，再跑同一個 `evaluate_core`。其他證據照原樣，不補也不猜。
- 回傳自己的型別 `Observation`，不是 `Decision`，不可拿去 `execute`。即使誤用，`execute` 也會重新讀取政策並得到 DENIED。
- 稽核寫**一筆 DENIED**（這是真實結果），`evidence_refs` 加上 `mode:observe` 與 `would_be:<結果>`。不寫 ALLOWED，不必改稽核 schema。寫不進去就不算一次觀察。
- `mode` 是 `off` 時，`evaluate`、`execute` 仍是 DENIED；`observe` 時兩者也仍是 DENIED。

**怎麼計算**：以 Owner 對同一個 PR 的處理結果為準，分開計兩個數字，不可合併成一個。
- **誤放**：觀察結果是 ALLOWED，但 Owner 認為不該自動合併。上限是 **0**（OQ-4 的硬閘：0 未授權副作用）。
- **誤擋**：觀察結果不是 ALLOWED，但 Owner 認為可以。上限由 Owner 決定（D-P3-11）。

**影響**：新工單 T19；T13（進入真實合併）；08 §3–§6。`app` 只多一個入口，既有函式的簽名不變；這個新增也屬 D-P3-1 的核准範圍。

## 2. 問題 B：證據從哪裡來、憑什麼相信

**現況**：core 要求 `ci`、`acceptance`、`review`、`security`、`protection`、`no_conflicts` 全部通過並綁定同一個 head（P2 的 03 §3.1.1），結案還要 `post_merge`。P3 文件原本只寫了檢查、審查與平台保護。

**共同規則**
1. 每項證據都要有**指定來源**：核對產生結果的身分與工作流程，只有名稱相同不算。來源清單放在政策檔（§4）。
2. 結果要綁定**被判定的 head SHA**。`post_merge` 例外，綁定合併後的 commit SHA。
3. 沒有定義來源、來源不符、讀不到、結論不是明確成功 → `Unknown`，不放行。已指定的來源明確回報還在執行 → `Pending`。
4. PR 作者能自己寫的內容（PR 標題、內文、留言、看板卡、分支內的檔案）**都不是證據**。

| 證據 | 來源 | PR 作者能否偽造 | 綁定 | 現在有沒有 |
|---|---|---|---|---|
| `ci` | 政策檔列出的必要檢查全部成功；核對檢查來自 GitHub Actions 與指定的 workflow | workflow 檔在受保護路徑，改了就 DENIED。**已知限制**：`apps/` 內的測試與建置檔可被同一個 PR 修改，靠獨立驗收把關 | head | 有 |
| `acceptance` | **待 Owner 決定（D-P3-2）** | 視選項，見下 | head | **沒有** |
| `review` | **待 Owner 決定（D-P3-5）**：平台上的核准審查，審查者在政策檔名單內，且不是 PR 作者、請求的 subject | 平台不允許作者核准自己的 PR；名單由政策檔控制 | 審查紀錄的 commit 必須等於 head；之後再推送就失效 | **沒有**獨立的審查身分 |
| `security` | **待 Owner 決定（D-P3-3）** | 視選項，見下 | head | **沒有**；`scripts/pd_sec_scan_01.py` 存在，但沒有任何 workflow 執行它 |
| `protection` | 平台的 ruleset 與合併狀態 | 不能 | head | 有 |
| `no_conflicts` | 平台回報的可合併狀態；平台還在計算 → `Unknown` | 不能 | head | 有 |
| `post_merge` | **待 Owner 決定（D-P3-4）** | 合併後才產生，來源規則同 `ci` | 合併後的 commit | **沒有**；現有 workflow 只在 PR 與手動時執行 |

**`acceptance`（D-P3-2）**
- **A 驗證專用 GitHub App（建議）**：由獨立驗證者以 App 身分在 head 上寫入檢查結果。平台會記錄是哪個 App，其他身分無法冒用。成本是要建立並保管 App 金鑰。
- **B 驗證專用帳號**：寫 commit status，核對建立者。較簡單，但每次都要核對建立者，不能只看名稱。
- **C 看板或留言**：PR 作者可以改，也沒有綁定 head，**不可採用**。

**`security`（D-P3-3）**
- **A 既有掃描納入 CI（建議）**：成為一個必要檢查，規則同 `ci`。要改 workflow，由 Owner 另開 `guard-change` 工單。
- **B GitHub 內建掃描**：不必維護腳本，但要先確認涵蓋範圍是否足夠。
- **C 視為已含在 `ci`**：等於沒有安全結論，不建議。

**`post_merge`（D-P3-4）**
- **A 合併後檢查（建議）**：目標分支收到合併 commit 後執行指定的檢查，引擎讀那個 commit 的結果。要改 workflow（Owner 另開 `guard-change` 工單）；測試 repo 也要有同樣的檢查。
- **B 只核對合併結果**：只知道有合併，不知道合併後是否正常，S-P3-04-4、S-P3-07-9 就沒有意義。
- **選 A 的必然結果**：檢查需要時間，剛合併時是 `Pending`，所以 `execute` 通常先回 RECONCILE，由定期檢查（T22）呼叫 `reconcile` 結案。這是正常流程，不是失敗。S-P3-07-1 要等到結案才算通過。

**影響**：T03（沒有來源的證據先回 `Unknown`）、新工單 T20、T09、T13。D-P3-2、3、5 沒有全部決定並備妥之前，**引擎不會得到 ALLOWED**；這是預期的安全結果。測試 repo 要另外備妥相同名稱的檢查與審查、驗證身分。

## 3. 問題 C：只允許一個真實合併執行端

**現況**：S-DA-04-2 要求唯一的執行端是 `FakeMergeExecutor`，且 adapters 不可引用網路或程序。`tests/executor_structural.rs` 與 `tests/layering.rs` 都照此檢查。OQ-7 已決定用注入的 seam，但沒有一併處理這個情境。

**選項**：A 指名放行（建議）；B 放寬整個 `adapters/github`，範圍較大，OQ-7 時已不採；C 不放寬，P3 就無法進行。

**A 的規格**
- `MergeExecutorPort` 只能有兩個實作：`adapters/merge_fake.rs` 的 `FakeMergeExecutor`，與 `adapters/github/merge.rs` 的 `GitHubMergeExecutor`。測試以完整清單比對，多一個或少一個都失敗。
- 只有 `adapters/seam/process_runner.rs` 可以啟動程序。其他 adapter（含 `github`）只能使用 `CommandRunner` 介面。
- **任何 adapter 都不可使用網路**。GitHub 存取採 `gh`，所以 `HttpClient` 目前不需要，不建。
- 共用的 seam 介面（`CommandRunner`、`SecretSource`）放 `adapters/seam/`。adapter 之間不可互相引用，只可引用 `seam`；`seam` 不可引用任何 adapter。
- 其餘禁令（`force`、`bypass`、`self_grant`、任意指令、URL 字串）全部保留。
- 順序：T01 只加「adapter 不可互相引用」並保留全部禁令，不加任何 `MergeExecutorPort` 實作；T05 加指名的執行端；T24 才加真的會啟動程序的檔案，而且要在 T12c 的指令白名單之後。

**S-DA-04-2 的修訂提案**（待 Owner 決定；本 PR **沒有**修改 `docs/bdd/S-DA-04.feature`，核准後由 T05 套用，並需 `spec-change`）：

```gherkin
  @S-DA-04-2
  Scenario: Only the designated executors exist (INV-7, amended for P3)
    Given the MergeExecutorPort surface and its adapters
    Then the port exposes no force-push or bypass-protection parameter
    And the only adapters of the port are the in-memory FakeMergeExecutor and the one designated GitHub merge adapter
    And no adapter imports a network facility
    And no adapter imports a process facility, except the one designated command runner
```

**影響**：T01、T05、T12、T24，以及 `tests/layering.rs`、`tests/executor_structural.rs`、`tests/surface.rs`。

## 4. 問題 D：政策檔的位置與格式

**現況**：02 提到 `pr_merge_policy.yaml`、`authority_registry.yaml`，但 repo 沒有這些檔案；`eluslot-authority` 只允許相依 `serde_json`，不能讀 YAML。

**選項**
- **A `apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json`（建議）**：這個目錄已在引擎**內建**的受保護清單，設定無法解除。一個檔案就只有一個 digest，不會讀到新舊混合的設定。
- B repo 根目錄新資料夾：在產品資料夾之外，同樣不能自動合併，但要另外列入保護清單。
- C 沿用 YAML 多檔：要新增相依，且多檔可能不一致。

**格式**（範例值，不是定案）

```json
{
  "version": 1,
  "mode": "off",
  "allowed_repositories": [],
  "protected_paths": ["apps/sgenaxis-desktop/crates/authority-runner/"],
  "evidence_sources": {
    "ci": [], "acceptance": [], "review": [], "security": [], "post_merge": []
  },
  "budget": { "max_merges_per_day": 0 }
}
```

- `mode`：`off`、`observe`、`on`。本案其他文件的「`pr_merge_policy.enabled` 開啟」等於 `mode` 是 `on`。
- `allowed_repositories`：`owner/name`，用平台回報的正式寫法，逐字比對；不收萬用字元。一開始是空的，誰都不能合併；測試 repo 建好後由 Owner 填入，那時就只有它（S-P3-08-6）。
- `protected_paths`：只能在內建清單之外**增加**，不可為空。
- 每個欄位都必填。**以下任一種情況，整份檔案無效，一律 DENIED**：檔案不存在、讀不到、超過大小上限、不是 UTF-8、不是合法 JSON、缺欄位、多欄位、同一欄位出現兩次、型別或值不對、`version` 不認得。不使用預設值，也不沿用上次的內容。

**從哪裡讀**
- 只讀 **AIAD 自己 repo 的 `main`**，先取得 commit SHA，再讀那個 commit 的檔案。不讀工作目錄，也不讀標的 repo 或 PR 的版本。測試 repo 的內容因此不能改變自己的權限。
- 每次判定重新讀取。讀不到就 DENIED。

**立刻停止**：改檔案要經過 PR，不夠快。另設**本機停止檔**：存在或無法確認時，`mode` 視為 `off`。它只能關閉，不能開啟，也不能改其他設定。

**執行中的數值（D-P3-12）**
- `policy_digest`：上述檔案原始內容的 SHA-256。所以從 `observe` 改成 `on` 之後，舊 grant 會失效，要重新簽發。
- `loop_fingerprint`：文件**查不到**定義。A（建議）＝建置時記下引擎 `src/` 內容的 SHA-256，引擎改版後舊 grant 自動失效；B＝人工填版本字串，容易忘記更新。
- 預算：當日已送出的合併數小於上限才算有預算；數不出來就當作沒有。上限由 Owner 填，範例的 0 代表不可合併。
- 時鐘：`SystemClock` 回系統 UTC 時間；讀不到就回錯誤，由 P2 規則得到 DENIED。

**影響**：新工單 T17、T18；T06b、T15、T15b、T20 都讀這一份檔案。

## 5. 問題 E：怎麼證明是 Owner 做的

**現況**：`RegistryPort::revoke` 只收 `grant_id`，不知道是誰撤銷。基線要求撤銷由已驗證的 Owner 授權、擋住新派工、並留稽核。T11 的簽發與核准也有同樣的問題：OQ-5 只決定簽發者是 Owner，沒有決定怎麼證明。

**共同要求（與選哪個做法無關）**
- 證明要**綁定內容**：對 grant 全部欄位（或撤銷的 `grant_id`、版本、原因、時間）算 SHA-256，證明的是這個值。任何欄位改變，證明就失效。
- 證明缺少、格式錯誤或無法核對 → 不接受。簽發因此失敗；撤銷則 grant 維持原狀，並寫一筆拒絕紀錄。
- **緊急停止不需要證明**，用 §4 的本機停止檔。正式撤銷才需要。
- 三個做法都可以**不改 port**：真實 registry 在讀取 grant 時核對撤銷紀錄；直接呼叫 `revoke` 一律拒絕。若 Owner 希望由 port 傳入證明，則要另外核准修訂 INV-P3-6 的凍結。

**三個可行做法（不代選）**

| | 甲 離線簽章 | 乙 GitHub 帳號動作 | 丙 受保護分支上的紀錄 |
|---|---|---|---|
| 做法 | Owner 用自己保管的金鑰簽署紀錄，引擎用政策檔中的公鑰核對 | Owner 在 GitHub 上核准指定的項目，引擎核對帳號編號 | 紀錄檔經 Owner 合併進 `main`，引擎只讀 `main` |
| 可信的前提 | 金鑰只有 Owner 能用，開發環境拿不到 | 開發代理**不使用** Owner 的帳號 | 平台能保證只有 Owner 可以合併這類檔案 |
| 需要機器人帳號 | 撤銷、簽發本身不需要 | **需要** | **需要**，並要設定 CODEOWNERS 或等效規則 |
| GitHub 停擺時 | 仍可核對已取得的紀錄 | 不能核對，得到 DENIED | 不能讀取，得到 DENIED |
| 成本 | 金鑰保管、遺失與更換程序；要選定核對簽章的方法（現在 crate 不允許新增相依） | 帳號與權限管理；要多讀一種平台資料 | 每次簽發與撤銷都要一張 PR，最慢 |
| 主要風險 | 金鑰外流 | 帳號共用 | 分支規則被放寬 |

**T11 能否用同一做法**：可以，建議三件事（簽發、核准、撤銷）用同一種，只需維護與審查一套核對。欄位：甲＝簽章；乙＝核准動作的編號與帳號編號；丙＝紀錄檔所在的 commit。`approval_ref` 只存可公開的編號，不存金鑰或 token。

**機器人帳號**：即使選甲，§2 的 `acceptance`、`review` 仍需要與開發者不同的身分，所以**至少要新增一個驗證身分**。選乙或丙時，還要把開發代理與 Owner 的帳號分開。

**影響**：T11、新工單 T21；選乙或丙還會影響 T20。

## 6. `docs/board.json` 是否受保護（待 Owner 決定）

**矛盾**：01 的 CS-P3-2 把它列為受保護；程式的內建清單沒有它，測試也把它當一般檔案。

- **A 不列（建議）**：guard 規定每張工單的 PR 都要更新自己的看板卡，列入後**沒有任何正常 PR 能自動合併**。看板內容也不是證據（§2），改看板不會讓合併通過。代價：自動合併的 PR 可能順帶改到其他卡片，要靠獨立驗收把關。
- **B 列入**：看板的每次改動都由 Owner 合併；代價是自動合併基本上用不到。

選 A 時由 T06b 一併修正 01 的文字；選 B 時由政策檔的 `protected_paths` 加入，不改 core。

## 7. 其他補充規格

**卡住的操作（T22、T23；D-P3-10）**
- 定期列出 `in_flight()`，每一筆先 `reconcile`，仍未結案才看時間。期限從 `reserved_at` 起算。時間缺少、格式錯誤、晚於現在，或現在時間讀不到 → 立刻交 Owner。
- 平台一直不回報時也走這條路，不自動解開、不重送。
- 通知只含操作編號的雜湊、等待時間與狀態，不含請求原文。管道建議沿用 ALERT。
- **人工結案**：寫在另一份只能追加的紀錄（操作編號、Owner 的證明、結論、時間），**不改冪等紀錄**。結案後停止通知，但引擎仍不重送，也不釋放下游；下游由 Owner 處理。

**正式組裝（T24、T25；D-P3-14）**
- 用真實執行端時，記憶體版與所有 fake 都不可出現。缺少任何一個真實 adapter 就不啟動，不可用 fake 補上。
- 送出前先保存原請求，重啟後才能對帳（P2 的 03 §3.4）。寫不進去就不送出。
- 建議放新的 crate `apps/sgenaxis-desktop/crates/authority-runner/`，引擎本身維持沒有執行檔。它**不在**引擎的內建受保護清單，所以要寫進 `protected_paths`（§4 範例已列）。

**稽核檔（T26、T27）**
- 同一時間只有一個程序能寫；拿不到鎖就回錯誤，由 P2 規則擋下合併。
- 追加時不再每次讀整份檔案，但啟動時與檔案被外部改動時仍要完整檢查。損壞仍然拒絕寫入。
- 請求欄位含疑似憑證的文字 → 判定 DENIED，稽核的所有欄位（含 operation key）改寫固定字句，不留原文。樣式比對無法涵蓋所有形式，不可宣稱「保證沒有祕密」。

**名稱（T10）**：repo 名稱以平台回報的正式寫法登記；大小寫或 Unicode 寫法不同的，登記時拒絕，請求時不匹配。

**路徑（T04b）**：讀取 adapter 要先還原引號與跳脫字元，再交給 core。還原不了 → 清單不完整，不放行。

**整合測試（D-P3-13）**：選 A 時，S-P3-07-6 改為「預設略過，只有明確啟用（獨立驗證者在本機，或日後在 CI）才執行」。新增的 `#[ignore]` 會被 `scripts/check_added_test_disables.py` 擋下，除非同一行註明 `ci:allow-test-disable` 與理由；理由只能是「需要測試 repo 與 token」。

**自動合併的範圍**：Owner 2026-12-25 已決定，只限改動全部在 `apps/`、`docs/` 的 PR；P2 core 已實作（P2 的 03 §3.1.1），P3 不需要新工單。測試 repo 的 PR 也要符合才可能通過。P3 自己的程式 PR 都碰到 `crates/authority/`，一律由 Owner 手動合併。

## 8. 盤點到的矛盾與過時文字

| # | 內容 | 處理 |
|---|---|---|
| 1 | 旗標關閉「照常判定」與程式不符 | §1；08 改為 `mode` 三態，標待決 |
| 2 | S-DA-04-2 禁止第二個執行端 | §3；提案文字，未改 `.feature` |
| 3 | `docs/board.json` 是否受保護 | §6，待決；01 已加註 |
| 4 | YAML 設定檔不存在，且不能讀 YAML | §4；02 已加註 |
| 5 | 結構測試禁止 `src/` 呼叫 `register_verified` | 07 的 T10 寫明：登記入口由組裝程式呼叫，引擎內仍不可呼叫 |
| 6 | 白名單由誰把關寫了兩種 | 統一：`PolicyPort` 把白名單併入 `dispatch_enabled`，03、07 已改 |
| 7 | UC-3 寫送出前逾時回 `Unavailable` → BLOCKED | 03 已改：執行端確定沒送出才回 `Rejected`；其他一律 `Unavailable` → RECONCILE |
| 8 | OQ-4 數值「Prod 前」與較早的關卡衝突 | 待決（D-P3-11），01、08 已加註 |
| 9 | 整合測試只在 CI 跑，又建議先在本機跑 | 待決（D-P3-13），07 補上 `#[ignore]` 的規定 |
| 10 | 相依表與相依圖不同 | 07 以表為準，圖重畫 |
| 11 | T13 缺少前置 | 07 補上 T04、T05b、T12、T12b 與新工單 |
| 12 | 「P2 尚未實作」 | 01、03、04、05、07、08 已更新 |
| 13 | P2 稽核三張仍列為前置 | 07 已改為已完成 |
| 14 | 「guard 非必要檢查」 | 01 已更新（2026-12-25 查核為必要檢查） |
| 15 | P2 有檔案式冪等紀錄與系統時鐘 | 03 已更正為只有記憶體版與固定時鐘 |
| 16 | T05 看板標題寫「真實合併」 | 看板標題已改 |
| 17 | OQ 決策卡與 Epic 舊 note 仍寫待決 | 看板追加 note；是否結案由 Owner 決定（D-P3-15） |
| 18 | 06 追溯表的情境數過舊、Task 欄空白 | 06 已重列 |
| 19 | P2 的 07 仍寫 OQ-Epic 待決 | P2 的 07 已更正 |
