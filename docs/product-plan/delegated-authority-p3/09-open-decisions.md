# AIAD P3.0 Delegated Authority — 開工前的規格缺口與待決事項

> **層級：[L1 架構／L2 介面]**。只補規格，不含程式。
> **狀態（2026-12-25）**：Owner 已核准開這張文件工單（PD-P3-SPEC-GAPS-01），並於同日核准 P3 開工，且決定 **D-P3-6＝D、D-P3-7＝A、D-P3-14＝A**。Owner 2026-12-26 決定 **D-P3-2＝A（以 GitHub App 的身分寫 commit status）、D-P3-3＝A、D-P3-4＝A、D-P3-5＝B，以及 D-P3-18（`ci`、`security` 另需驗證 App 的確認記錄，T33）、D-P3-19＝A（兩者各寫一筆）**，見 §2；同日也決定 **D-P3-9＝A**（§6）、**本機停止檔要做**，以及 D-P3-12（每日上限與流程指紋，§4）。**其餘各題都還沒有決定**。Owner 2026-12-26 也決定連結、子模組與執行權限的規則（§7，T32）。凡標「待 Owner 決定」的都不是定案；相關工單在決定前不可開工；例外是 T32：D-P3-16、D-P3-17 未決前先照 §7 較嚴的預設實作，決定後再調整。
> 相關新情境在 `docs/bdd/S-P3-0*.feature` 以 `Pending Owner decision` 註明，已決的改註 `Decided by the Owner`，工單見 [07](07-tasks.md)。

## 0. 請 Owner 決定

§0.1 已由 Owner 決定；**§0.2、§0.3 除了標為「已決」的，都是建議，不是定案**。「卡住」＝決定之前不可開工的工單。

### 0.1 開工前要定的（Owner 已決（2026-12-25））

| 編號 | 問題 | 選項 | 決定 | 影響的工單 |
|---|---|---|---|---|
| D-P3-6 | 允許第二個合併執行端的規則，並修訂 S-DA-04-2？（§3） | A 引擎內指名一個執行端與一個啟動程序的檔案／B 整個 `adapters/github` 放寬／C 不放寬／**D 啟動 `gh` 的程式放組裝 crate 再注入，引擎保留全部 net／process 禁令（以 D-P3-14 選 A 為前提）** | **D**，Owner 已決（2026-12-25） | T05、T24 |
| D-P3-7 | 政策檔放哪裡、什麼格式？（§4） | A `crates/authority/settings/` 一個 JSON，**每個 repo 各自的 `mode`**／B repo 根目錄新資料夾／C 維持 YAML 多檔 | **A**，Owner 已決（2026-12-25）；讀不到或格式錯一律拒絕 | T17、T28 |
| D-P3-14 | 組裝程式放哪裡？（§7） | A 新的 crate／B 在 `eluslot-authority` 裡加執行檔 | **A**，Owner 已決（2026-12-25） | T17、T18、T24、T25、T28、T30 |
| D-P3-15 | P3 是否開工？ | — | **Owner 已於 2026-12-25 核准 P3 開工**，不必再問。決策卡 `PD-P3-DA-OQ-DECIDE-01` 的結案另走 closeout | — |

這三題的決定範圍就是上表的文字。§4 的 `observe` 值仍隨 D-P3-1。**本機停止檔**另由 Owner 決定要做（2026-12-26），規格見 §4。

### 0.2 第一次真實合併（T13）之前要定

| 編號 | 問題 | 選項 | 建議 | 卡住 |
|---|---|---|---|---|
| D-P3-2 | `acceptance` 證據從哪裡來？（§2） | A 驗證專用 GitHub App 寫入的結果／B 驗證專用帳號的 commit status／C 看板或留言 | **A**，Owner 已決（2026-12-26）：驗證專用 GitHub App 以自己的身分寫 commit status，核對建立者的編號與類型。C 不可用 | T20 |
| D-P3-3 | `security` 證據從哪裡來？（§2） | A 既有安全掃描納入 CI／B GitHub 內建掃描／C 視為已含在 `ci` | **A**，Owner 已決（2026-12-26）；測試 repo 用自己的 workflow | T20、T29 |
| D-P3-4 | `post_merge` 證據從哪裡來？（§2） | A 合併後在目標分支上跑的檢查／B 只核對合併結果 | **A**，Owner 已決（2026-12-26）；測試 repo 用自己的 workflow | T09、T20、T29 |
| D-P3-5 | `review` 證據由誰提供？（§2） | A 另設獨立的審查帳號／B Owner 每張親自審。**兩者都要先把 PR 作者的帳號與審查者分開** | **B**，Owner 已決（2026-12-26）：開發改用機器帳號開 PR，Owner 用自己的帳號審查 | T20 |
| D-P3-8 | 簽發、核准、撤銷怎麼證明是 Owner 做的？（§5） | 甲 離線簽章／乙 GitHub 帳號動作／丙 受保護分支上的紀錄 | 測試期乙，與 D-P3-5 用同一組帳號；進正式 repo 前重新評估，取捨見 §5 | T11、T21、T23 |
| D-P3-9 | `docs/board.json` 是否列為受保護路徑？（§6） | A 不列／B 列入 | **A**，Owner 已決（2026-12-26） | T06b |
| D-P3-10 | 卡住的操作多久要通知 Owner、用什麼管道？（§7） | 期限由 Owner 填；管道 A 沿用 ALERT／B 寫檔，並以非 0 結束碼結束 | 測試期 B；期限要長於合併後檢查的最長時間 | T22、T23 |
| D-P3-12 | 預算與 `loop_fingerprint` 的定義？（§4） | 每日上限由 Owner 填；指紋 A 原始碼的雜湊／B 人工填的版本字串 | 每日上限**測試 repo 10、正式 repo 1**（逐 repo 設定）；指紋 **A**：引擎與相依的原始碼雜湊。都是 Owner 已決（2026-12-26） | T18 |
| D-P3-13 | 整合測試在哪裡跑？（§7） | A 先由獨立驗證者在本機手動跑／B 先改 CI | A | T13 |
| D-P3-16 | 新增的檔案一開始就可執行，算不算「改變執行權限」？（§7） | A 算，由 Owner 處理／B 不算，照一般新增檔案 | A；決定前 T32 先照較嚴的 A 做，改成 B 只要拿掉一條規則 | —（不卡 T32，T13 之前確認） |
| D-P3-17 | 因連結、子模組、執行權限被擋時，稽核要不要寫出原因？（§7） | A 不寫，沿用「變更檔案清單不可用」／B 擴充凍結的 `PlatformStatus` 與理由碼 | A；測試期常分不清原因時再改 B | —（不卡 T32，T13 之前確認） |
| D-P3-18 | `ci`、`security` 除了核對來源，還要不要驗證者確認？（§2） | A 要，由驗證專用 GitHub App 在該 head 上寫確認記錄／B 不要 | **A**，Owner 已決（2026-12-26） | T33 |
| D-P3-19 | `ci`、`security` 的確認記錄各一筆，還是合成一筆？並確認記錄的寫法與 `Pending`／`Unknown` 的分法（§2） | A 各一筆／B 合一筆 | **A**，Owner 已決（2026-12-26）；寫法與分法照 §2 | T33 |

每日上限的理由：測試 repo 要連續做成功與失敗的整合測試，1 會讓測試拖好幾天；正式 repo 從最小開始。

### 0.3 可延到 Prod（正式 repo）之前

| 編號 | 問題 | 選項 | 建議 | 卡住 |
|---|---|---|---|---|
| D-P3-1 | 還沒開啟時怎麼量誤報率？（§1） | A 新增獨立的觀察入口／B 改 `evaluate` 的判定／C 不量 | A | T19、T30 |
| D-P3-11 | OQ-4 誤報率數值，以及最晚何時定？（§1） | 數值由 Owner 填；期限 A 第一次真實合併前／B 進入正式 repo 前 | B | T30 |

**延後需要 Owner 同意**，因為要同時改 [08](08-release-plan.md) 的關卡：階段 0.5（觀察）移到階段 1 之後、2 之前；階段 1 的「誤報率低」改為「誤放 0」。理由是測試 repo 的 PR 都是為測試而做，量出的誤擋比例沒有代表性。Owner 若不同意，T19、T30 就要排在 T13 之前。

**第一次測試合併之後才需要的卡**：T14、T14b、T16、T19、T29、T30、T31；其中 T19、T29、T30 的延後要 Owner 同意。其餘都是第一次真實合併的前置，見 [07 的最短路徑](07-tasks.md)。

## 1. 問題 A：旗標關閉時量不到誤報率

**現況**：[08 §3、§4](08-release-plan.md) 原本寫旗標關閉時「照常判定」並用來量誤報率。P2 的判定在 `dispatch_enabled` 為 false 時一律 DENIED，而且只保留最嚴重一級的理由，所以看不出「如果開著會怎樣」。

**選項**
- **A 觀察入口（建議）**：新增 `app` 的 `observe`，與 `evaluate`、`execute` 分開。
- B 改 `evaluate`：會動到凍結的判定，且 ALLOWED 的意思變得不明確。
- C 不量：階段 0.5 的關卡失去依據。

**A 的規格**
- 輸入只有 `EvaluatePorts` 與請求。`EvaluatePorts` 沒有冪等儲存與執行端，所以**型別上不可能保留紀錄或送出合併**。
- 只在標的 repo 自己的 `mode` 是 `observe` 時，由組裝程式呼叫。接線、統計與執行方式由 **T30** 負責；T19 只做入口。那個組裝不建立執行端，也不建立冪等儲存。讀到的 `dispatch_enabled` 不是 false → 拒絕執行，不產生結果。
- 用同一份快照，只把「派工開關」這一項視為開啟，再跑同一個 `evaluate_core`。其他證據照原樣，不補也不猜。
- 回傳自己的型別 `Observation`，不是 `Decision`，不可拿去 `execute`。即使誤用，`execute` 也會重新讀取政策並得到 DENIED。
- 稽核寫**一筆 DENIED**（這是真實結果），`evidence_refs` 加上 `mode:observe`、`would_be:<結果>`，以及**每一個原本的理由** `would_be_reason:<理由碼>`；真實結果的理由（派工關閉）照常記在原欄位。只有結果而沒有理由，就看不出誤擋的原因。不寫 ALLOWED，不必改稽核 schema。寫不進去就不算一次觀察。
- `mode` 是 `off` 時，`evaluate`、`execute` 仍是 DENIED；`observe` 時兩者也仍是 DENIED。

**怎麼計算**：以 Owner 對同一個 PR 的處理結果為準，分開計兩個數字，不可合併成一個。
- **誤放**：觀察結果是 ALLOWED，但 Owner 認為不該自動合併。上限是 **0**（OQ-4 的硬閘：0 未授權副作用）。
- **誤擋**：觀察結果不是 ALLOWED，但 Owner 認為可以。上限由 Owner 決定（D-P3-11）。

**影響**：新工單 T19、T30；08 §3–§6。`app` 只多一個入口，既有函式的簽名不變；這個新增也屬 D-P3-1 的核准範圍。

## 2. 問題 B：證據從哪裡來、憑什麼相信

**共同前提（沒有成立，下面的選項都做不到）**
- 目前 PR 的作者與合併者是**同一個 Owner 帳號**，平台不允許自己核准自己的 PR。所以 D-P3-5 的 B 要等開發代理改用另一個帳號開 PR 之後才做得到；在那之前 `review` 是 `Unknown`。
- 開發代理與 Owner **共用一台電腦**。任何身分的金鑰或登入狀態，只要放在代理讀得到的地方，那個身分就不成立；§5 三個做法也一樣。
- 防護需求：(1) 開發、驗證、Owner 是三個不同的身分；(2) 開發代理的執行環境讀不到、也用不到另外兩個身分的憑證或已登入的工作階段；(3) 引擎的 token 只給引擎，不是 Owner 的個人登入；(4) 由獨立驗證者確認 (2) 之後，才可把任何證據當成有效。
- 怎麼隔離由 Owner 決定，細節不寫在公開 repo。**沒有備妥就維持 `off`**。

**現況**：core 要求 `ci`、`acceptance`、`review`、`security`、`protection`、`no_conflicts` 全部通過並綁定同一個 head（P2 的 03 §3.1.1），結案還要 `post_merge`。P3 文件原本只寫了檢查、審查與平台保護。

**共同規則**
1. 每項證據都要有**指定來源**：核對產生結果的身分；來自 workflow 的還要核對 workflow 檔路徑、觸發事件與 head SHA。**檢查名稱相同，或只知道來自 GitHub Actions，都不算**。來源清單放在政策檔（§4）。
2. 結果要綁定**被判定的 head SHA**。`post_merge` 例外，綁定合併後的 commit SHA。
3. 沒有定義來源、來源不符、讀不到、結論不是明確成功 → `Unknown`，不放行。已指定的來源明確回報還在執行 → `Pending`。
4. PR 作者能自己寫的內容（PR 標題、內文、留言、看板卡、分支內的檔案）**都不是證據**。

| 證據 | 來源 | PR 作者能否偽造 | 綁定 | 現在有沒有 |
|---|---|---|---|---|
| `ci` | 政策檔列出的必要檢查全部成功；每個檢查逐項核對所屬執行的 **workflow 檔路徑、事件（`pull_request`）、head SHA**，都要與政策檔相符；同一檢查重跑時只看最新一次。**另需驗證 App 的確認記錄**（D-P3-18，見下） | workflow 檔在受保護路徑，改了就 DENIED。**已知限制**：`apps/` 內的測試與建置檔可被同一個 PR 修改，靠獨立驗收把關 | head | 檢查有；確認**沒有**，由 T33 實作，App 要由 Owner 建立 |
| `acceptance` | 驗證專用 GitHub App 寫的 commit status（D-P3-2，已決）：指定的名稱（context），建立者的帳號編號與類型（`Bot`）都要相符，且不是 PR 作者 | App 的身分由平台記錄，別的身分寫同名的不算 | head | **沒有**，App 要由 Owner 建立 |
| `review` | 平台上的核准審查，審查者是 Owner 的帳號（D-P3-5，已決）：帳號編號在政策檔名單內，且不是 PR 作者、請求的 subject | 平台不允許作者核准自己的 PR；名單由政策檔控制。依賴上面的共同前提 | 審查紀錄的 commit 必須等於 head；之後再推送或被撤回就失效 | **沒有**；作者與 Owner 是同一個帳號 |
| `security` | 指定 workflow 的安全掃描（D-P3-3，已決），來源規則同 `ci`，**包括驗證 App 的確認記錄** | 同 `ci` | head | **沒有**；`scripts/pd_sec_scan_01.py` 存在，但沒有任何 workflow 執行它 |
| `protection` | 平台的 ruleset 與合併狀態 | 不能 | head | 有 |
| `no_conflicts` | 平台回報的可合併狀態；平台還在計算 → `Unknown` | 不能 | head | 有 |
| `post_merge` | 指定 workflow 在合併後的檢查（D-P3-4，已決），來源核對同 `ci`，但事件是 `push`，分支是目標分支；不需要確認記錄 | 合併後才產生 | 合併後的 commit | **沒有**；現有 workflow 只在 PR 與手動時執行 |

**`acceptance`（D-P3-2）**
- **A 驗證專用 GitHub App（Owner 已決（2026-12-26））**：由獨立驗證者以 App 身分在 head 上寫 commit status。平台會記錄建立者，其他身分無法冒用。成本是要建立並保管 App 金鑰。
  - 引擎逐筆讀 `/commits/{head}/statuses`；合併版的 `/status` 沒有建立者，不可用。
  - 政策檔寫的是 App 在平台上的**機器人帳號編號**，不是 App 編號；類型必須是 `Bot`。
  - 只看指定來源、指定名稱的最新一筆：`success` 才通過，`pending` 是 `Pending`，`failure`、`error` 是失敗。別的身分寫同名的不影響結果；同名的那一筆查不到建立者 → `Unknown`。
- **B 驗證專用帳號**：在 head 上寫 commit status。較簡單，但引擎每次都要核對**建立者的帳號編號**在政策檔名單內，且不是 PR 作者，不能只看名稱；查不到建立者就是 `Unknown`。
- **C 看板或留言**：PR 作者可以改，也沒有綁定 head，**不可採用**。

**`security`（D-P3-3）**
- **A 既有掃描納入 CI（Owner 已決（2026-12-26））**：成為一個必要檢查，規則同 `ci`。正式 repo 要改 workflow，是 Owner 的 `guard-change` 工單（T29，可延到 Prod）；測試 repo 先用自己的 workflow。
- **B GitHub 內建掃描**：不必維護腳本，但要先確認涵蓋範圍是否足夠。
- **C 視為已含在 `ci`**：等於沒有安全結論，不建議。

**`ci`、`security` 的確認記錄（D-P3-18，Owner 已決（2026-12-26）；T33）**

除了上面的來源核對，還要有驗證專用 GitHub App 在該 head 上寫的**確認記錄**，`ci`、`security` 才算 `Passed`。`post_merge` 不在這次決定內，規則不變。

- **形式**：commit status，由寫 `acceptance` 的同一個 App 寫入。核對方式與 `acceptance` 相同：在該 head 上、指定的名稱（context）、建立者的機器人帳號編號與類型（`Bot`），而且不是 PR 作者或請求的 subject。
- **`ci`、`security` 各寫一筆**，名稱不同，也與 `acceptance` 的名稱不同（D-P3-19＝A，Owner 已決（2026-12-26））。理由：兩者完成的時間不同，重跑其中一個不必連另一個也重新確認；每筆較短，放得進長度上限；被擋時看得出是哪一個。
- **內容**：寫在 `description`，固定一種寫法，全部是 ASCII：

```text
v1 pr=<PR 編號> base=<目標分支> runs=<執行編號>.<第幾次>,<執行編號>.<第幾次>
```

  例：`v1 pr=123 base=main runs=1001.1,1002.1,1003.2`。數字不加前導零；`runs` 依執行編號由小到大，不重複；同一次執行含多個必要檢查時只列一次。
- **引擎逐項核對**，任何一項不一致或寫法不符 → `Unknown`：
  - `pr`、`base` 等於這次讀到的 PR 與目標分支，也等於請求的內容。
  - `runs` 與引擎為該關卡的**全部**必要檢查所採用的執行完全相同（編號與第幾次），不多也不少。讀到的工作（job）也要屬於同一次。
- **結果**：先看檢查，再看確認。確認文字的寫法與下表 `Pending`、`Unknown` 的分法也已由 Owner 確認（D-P3-19，2026-12-26）。

| 檢查本身 | 指定來源最新一筆確認 | 關卡結果 |
|---|---|---|
| 失敗、執行中、不明 | 任何 | 維持檢查的結果（失敗、`Pending`、`Unknown`） |
| 通過 | 沒有、讀不到、內容不一致，或沒有設定確認來源 | `Unknown` |
| 通過 | 內容一致，狀態 `pending`（驗證者已開始、還沒確認完） | `Pending` |
| 通過 | 內容一致，狀態 `failure`、`error` | 失敗 |
| 通過 | 內容一致，狀態 `success` | **`Passed`** |

- **什麼時候不再相符**：檢查重跑、有新的執行、推新的 commit，或現在的目標分支與確認的不同。重跑變紅就是失敗，舊確認不影響。引擎只比對這次讀到的 head、目標分支與執行；能不能重新確認，依下方的操作規則，**目標分支變更過的 PR 不再確認**。
- **同一個 commit 屬於多張 PR**：只看最新一筆，所以同一時間只有它指明的那張可以通過；其他的要重新確認。
- **長度**：平台的 `description` 上限約 140 字元（已有佐證，但官方 schema 未載明；T33 開工時再查證）。固定部分與 PR 編號約 30 字元；目標分支名稱 40 字元、執行編號 12 位數時可列 4 次執行。AIAD 目前是 3 個 workflow、`main`，約 70 字元。**放不下就不可寫**，也不可截短或省略；結果是不放行，由 Owner 處理。
- **影響**：設定多兩個確認來源（§4）；需要 App 才可能得到 ALLOWED，與 `acceptance` 相同。

**驗證者寫確認之前必須做的事**（操作規則，每一筆都要做）
1. 直接從平台讀 PR 現在的 head 與目標分支，不採用 PR 內文、留言或開發者提供的值。
2. 逐一確認要列出的執行屬於**這張 PR**、對象是**這個目標分支**。下面每一點都要成立：
   - 執行的事件是 `pull_request`，head SHA 等於 PR 現在的 head。
   - 用執行的 head repo 與 `head_branch` 列出**所有狀態**（開啟、關閉、已合併）的 PR，清單讀完整，結果**只有這一張**。
   - 這張 PR 的事件紀錄中，**目標分支從未變更過**，含平台自動變更（例如 `base_ref_changed`、`automatic_base_change_succeeded`）。變更過，或紀錄讀不完整，就不寫 `success`；變更過而要自動合併的，請從新分支、以新的 commit 另開 PR。
   - 不以執行資料裡的 `pull_requests` 欄位作為依據。
3. 確認該次執行用的 workflow 與 `main` 相同。範圍是 workflow 檔，以及它**引用的本 repo 檔案**：
   - 引用的檔案包括：本 repo 內的可重用 workflow 與 action；步驟直接執行或以名稱指定的腳本、測試與設定檔；以及它們再載入或執行的本 repo 腳本與模組。
   - `apps/` 內被檢查的程式、測試與建置檔不在這個範圍，由獨立驗收把關（見上表「已知限制」）。
   - 比對方法：這張 PR 的變更檔案清單（含改名前的路徑）沒有這些檔；目標分支上的版本與 `main` 相同；而且從 head 與目標分支的 merge base 到目標分支現在，沒有任何 commit 動過這些檔。清單讀不完整，或目標分支的歷史被改寫過，就不寫 `success`。
   - 這些檔更新之後，要推**含有該更新的新 commit**（合併或 rebase 目標分支）；只重跑或重開 PR 都不夠。
4. 確認每個必要檢查都已完成並成功，記下執行編號與第幾次。
5. 寫入前再讀一次：head、目標分支、最新的執行都沒有改變，而且事件紀錄讀完整、目標分支仍是從未變更過（標準同步驟 2）。
6. 以驗證 App 的身分寫入；開發代理不可執行這一步，也用不到 App 的金鑰。驗證者留下查核紀錄，不含憑證。
- 任一項無法確認 → 不寫 `success`；查到不符 → 寫 `failure`。
- 檢查重跑或有新的執行之後，整套重做，不可沿用上次的結論。目標分支變更過的 PR 不再寫 `success`，做法見步驟 2。
- 確認之後若加標籤、編輯 PR 等動作觸發了新的執行，要重新確認；標籤與 PR 內文先定好，再寫確認。
- 引擎採用的最新執行不屬於這張 PR 時，在這張 PR 重跑檢查或推新的 commit，再重新確認。

**`review`（D-P3-5，Owner 已決（2026-12-26）：B）**
- 只看 Owner 帳號最後一次表態：核准、要求修改或撤回。只有留言不改變先前的表態。
- 核准的 commit 必須等於 head。要求修改在推送之後仍然有效，直到撤回或重新核准。
- 名單有多個帳號時，一個核准就夠；但只要有一個要求修改，就是失敗。

**`post_merge`（D-P3-4）**
- **A 合併後檢查（Owner 已決（2026-12-26））**：目標分支收到合併 commit 後執行指定的檢查，引擎讀那個 commit 的結果。事件是 `push`，同樣核對 workflow 路徑、事件與合併後的 commit SHA。正式 repo 要改 workflow（T29，可延到 Prod）；測試 repo 用自己的 workflow。
- **B 只核對合併結果**：只知道有合併，不知道合併後是否正常，S-P3-04-4、S-P3-07-9 就沒有意義。
- **A 的必然結果**：檢查需要時間，剛合併時是 `Pending`，所以 `execute` 通常先回 RECONCILE，由定期檢查（T22）呼叫 `reconcile` 結案。這是正常流程，不是失敗。S-P3-07-1 要等到結案才算通過。

**影響**：T03（沒有來源的證據先回 `Unknown`）、新工單 T20、T29、T33、T09、T13。D-P3-2、3、5、18 的來源沒有全部備妥之前，**引擎不會得到 ALLOWED**；這是預期的安全結果。測試 repo 要另外備妥相同名稱的檢查與審查、驗證身分。

## 3. 問題 C：只允許一個真實合併執行端

**現況**：S-DA-04-2 要求唯一的執行端是 `FakeMergeExecutor`，且 adapters 不可引用網路或程序。`tests/executor_structural.rs` 與 `tests/layering.rs` 都照此檢查。OQ-7 已決定用注入的 seam，但沒有一併處理這個情境。

**T01 已建立的基礎**（#387 已合併，2026-12-25）：單一檔案 `adapters/seam.rs`，有 `CommandRunner`、`HttpClient`、`SecretSource` 三個介面，各有一個 fake；adapter 只能引用 `seam`，不可互相引用；net／process 禁令沒有放寬。以下與它一致。

**選項**
- **A 引擎內指名放行**：一個執行端，加上引擎內一個可以啟動程序的檔案。要在引擎的禁令開一個例外。
- B 放寬整個 `adapters/github`：範圍較大，OQ-7 時已不採。
- C 不放寬：P3 無法進行。
- **D 放在組裝 crate（Owner 已決（2026-12-25））**：真正啟動 `gh` 的程式放 `crates/authority-runner/`，實作引擎的 `CommandRunner` 再注入。引擎沒有任何例外，S-DA-04-2 只需改「唯一執行端」一句（標題與 `Given` 後來也更新，見下）。

**D 的規格**
- `MergeExecutorPort` 只能有兩個實作：`adapters/merge_fake.rs` 的 `FakeMergeExecutor`，與 `adapters/github/merge.rs` 的 `GitHubMergeExecutor`。測試以完整清單比對，多一個或少一個都失敗。
- **引擎的所有檔案都不可使用網路或啟動程序**，沒有例外；`github` adapter 只使用 `CommandRunner` 介面。
- 組裝 crate 只有一個檔案可以啟動程序，由該 crate 自己的結構測試檢查，而且只收 T12c 白名單產生的指令。
- `HttpClient` 保留為介面與 fake。GitHub 存取採 `gh`，所以目前不做真的實作。
- 其餘禁令（`force`、`bypass`、`self_grant`、任意指令、URL 字串）全部保留。
- 順序：T01 只加「adapter 不可互相引用」並保留全部禁令，不加任何 `MergeExecutorPort` 實作；T05 加指名的執行端；T24 才在組裝 crate 加真的會啟動程序的檔案，而且要在 T12c 的指令白名單之後。
- 代價：引擎的測試看不到組裝 crate，所以那個 crate 也要受保護（§4 的前置）並有自己的結構測試。

**S-DA-04-2 的修訂**（D-P3-6，Owner 已決（2026-12-25），「唯一執行端」一句；標題與 `Given` 由 Owner 2026-12-26 核准一併更新，其他文字不動）。當時的文件 PR 沒有修改 `docs/bdd/S-DA-04.feature`：`tests/executor_structural.rs` 當時要求清單恰好只有 `FakeMergeExecutor`，先改會不符，所以由 T05 與測試一起改，並需 `spec-change`：

```gherkin
  @S-DA-04-2
  Scenario: The merge executors are a closed, named list (INV-7)
    Given the MergeExecutorPort surface and its adapters
    Then the port exposes no force-push or bypass-protection parameter
    And the only adapters are the in-memory FakeMergeExecutor and the one designated GitHub merge adapter
    And the adapters layer imports no network or process facility
```

改動三處：第一個 `And`（原文：`And the only P2 adapter is the in-memory FakeMergeExecutor`）、標題（原文：`The executor is structurally fake-only (INV-7)`）與 `Given`（原文：`Given the MergeExecutorPort surface and its P2 adapter`）。標題與 `Given` 原本決定不動，Owner 2026-12-26 改為一併更新。

**影響**：T05、T12、T24，以及 `tests/executor_structural.rs`（執行端清單）。`tests/layering.rs` 不放寬。

## 4. 問題 D：政策檔的位置與格式

**現況**：02 提到 `pr_merge_policy.yaml`、`authority_registry.yaml`，但 repo 沒有這些檔案；`eluslot-authority` 只允許相依 `serde_json`，不能讀 YAML。

**選項**
- **A `apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json`（Owner 已決（2026-12-25））**：這個目錄已在引擎**內建**的受保護清單，設定無法解除。一個檔案就只有一個 digest，不會讀到新舊混合的設定。
- B repo 根目錄新資料夾：在產品資料夾之外，同樣不能自動合併，但要另外列入保護清單。
- C 沿用 YAML 多檔：要新增相依，且多檔可能不一致。

**格式**（A 的範例；repo、編號與名稱都是假的）

```json
{
  "version": 1,
  "repositories": [
    {
      "name": "owner/test-repo",
      "mode": "off",
      "max_merges_per_day": 10,
      "evidence_sources": {
        "ci": [{ "check": "tests", "workflow": ".github/workflows/ci.yml", "event": "pull_request" }],
        "ci_confirmation": [{ "context": "confirmed/ci", "bot_account_id": 200 }],
        "security": [{ "check": "scan", "workflow": ".github/workflows/scan.yml", "event": "pull_request" }],
        "security_confirmation": [{ "context": "confirmed/security", "bot_account_id": 200 }],
        "post_merge": [{ "check": "smoke", "workflow": ".github/workflows/after.yml", "event": "push" }],
        "acceptance": [{ "context": "acceptance", "bot_account_id": 200 }],
        "review": [{ "reviewer_account_id": 300 }]
      }
    }
  ],
  "protected_paths": ["apps/sgenaxis-desktop/crates/authority-runner/"]
}
```

- `repositories`：白名單，每個 repo 各自設定。`name` 是 `owner/name`，用平台回報的正式寫法，逐字比對；不收萬用字元，也不可重複。T17 交付時是空的，誰都不能合併；測試 repo 建好後由 Owner 填入（S-P3-08-6）。
- `mode`：**每個 repo 各自**是 `off`、`observe` 或 `on`，沒有全域的 `mode`。所以把測試 repo 設成 `on`，不會讓只供觀察的 repo 一起開放。沒有列出的 repo 等於 `off`。本案其他文件的「`pr_merge_policy.enabled` 開啟」等於**該 repo** 的 `mode` 是 `on`。
- 不改 port：`PolicyPort::policy` 本來就收到整個請求，所以依**請求的 repo** 回答，只有該 repo 的 `mode` 是 `on` 時 `dispatch_enabled` 才是 true。
- `evidence_sources`：workflow 類的每一項寫檢查名稱、workflow 檔路徑與事件；commit status 類（`acceptance` 與兩個 `*_confirmation`）寫名稱（context）與機器人帳號編號，三者的名稱不可相同，`*_confirmation` 各最多一項；審查類寫帳號編號。空的代表沒有來源，得到 `Unknown`。
  - `check` 是 job 的名稱。`event` 固定跟著閘門：`ci`、`security` 是 `pull_request`，`post_merge` 是 `push`；寫別的就無效。
  - **`bot_account_id` 填 GitHub App 的機器人帳號編號，不是 App 編號（App ID）**。查法：`gh api "users/<App 名稱>[bot]" --jq .id`。兩種都是數字，程式分不出來；填錯的結果是該項（`acceptance`，或有確認記錄的 `ci`、`security`）一直是 `Unknown`，不會放行。
  - `reviewer_account_id` 填審查者帳號的編號，查法：`gh api users/<帳號> --jq .id`。
- `max_merges_per_day`：0 以上的整數，0 代表不可合併。
- `protected_paths`：只能在內建清單之外**增加**，不可為空。寫從 repo 根目錄起算的路徑，用 `/` 分隔，不收萬用字元、`.`、`..`。
- 同一個清單裡不可有兩筆相同的內容；repo 名稱只差大小寫也算重複。大小上限 64 KiB。
- 每個欄位都必填。**以下任一種情況，整份檔案無效，一律 DENIED**：檔案不存在、讀不到、超過大小上限、不是 UTF-8、不是合法 JSON、缺欄位、多欄位、同一欄位出現兩次、型別或值不對、`version` 不認得。不使用預設值，也不沿用上次的內容。

**前置：任何 repo 的 `mode` 離開 `off`（含 `observe`）之前**，Owner 要先把 `settings/` 與組裝 crate 加進 guard 的 `guard-change` 清單（T28），並完成連結、子模組與執行權限的判斷（T32，§7），以及 `ci`、`security` 的確認記錄（T33，§2；三者與 [07](07-tasks.md) 開頭的規定相同）。引擎內建的清單只擋「自動合併」；這兩處目前不在 guard 的清單，人工合併時不會特別要求標籤。

**由誰讀**：讀檔、SHA-256、預算、時鐘都放**組裝 crate**（T17、T18），透過既有的 `PolicyPort`、`ClockPort` 交給引擎。引擎只允許相依 `serde_json`（`tests/surface.rs`），不為此放寬；`sha2` 已在 workspace 的 `Cargo.lock`。

**從哪裡讀**
- 只讀 **AIAD 自己 repo 的 `main`**，先取得 commit SHA，再讀那個 commit 的檔案。不讀工作目錄，也不讀標的 repo 或 PR 的版本。測試 repo 的內容因此不能改變自己的權限。
- 每次判定重新讀取。讀不到就 DENIED。

**立刻停止**（Owner 已決（2026-12-26），要做）：改檔案要經過 PR，不夠快。另設**本機停止檔**：存在或無法確認時，所有 repo 的 `mode` 都視為 `off`。它只能關閉，不能開啟，也不能改其他設定。
- 不讀內容，只看有沒有。是資料夾或連結也算有；檔名只要以它開頭就算（不分大小寫），例如編輯器自動補成 `STOP.txt`。
- 它的路徑由組裝程式以絕對路徑傳入（T25 決定位置），所在資料夾要先存在。資料夾不存在、讀不到，或路徑不是絕對路徑，都當作停止。
- 每次判定都在讀完政策檔之後才看，所以判定途中放上去也有效。已經送出的合併不受影響，照常對帳。

**執行中的數值（D-P3-12）**
- `policy_digest`：上述檔案原始內容的 SHA-256。檔案任何改動（包括改另一個 repo）都會讓所有舊 grant 失效，要重新簽發。這樣較麻煩，但不會漏。
- `loop_fingerprint`（Owner 已決（2026-12-26）：A）：**引擎與相依的原始碼雜湊**（SHA-256），由組裝 crate 在建置時記下，改版後舊 grant 自動失效；組裝 crate 自己的 `src/` 照原建議一併計入。涵蓋的檔案清單與算法由 T18 寫明。不採 B（人工填版本字串，容易忘記更新）。
- 預算：凍結的 `IdempotencyStorePort` 只能列出未結案的操作，**數不出當日合併數**。改用 T18 的**請求紀錄**：組裝程式先判定，得到 ALLOWED 才保存原請求，保存成功才送出（§7）。當日數量＝同一個 repo 當天（UTC）保存的其他請求數，不含正在判定的這一筆。最後沒送出的也算，所以只會多算，不會少算。讀不到、有損壞就當作沒有預算。
- 每日上限：測試 repo 10、正式 repo 1（Owner 已決（2026-12-26））；0 代表不可合併。檔案格式不分測試與正式，由 Owner 在加入 repo 時填對。**中途調高（或改政策檔任何一處）會改變 `policy_digest`，所有 repo 的舊 grant 都失效，要重新簽發**，所以測試 repo 一開始就給夠用的數字。
- 邊界：上限 1 時，當天第一筆可過、第二筆不可過；`execute` 重新判定同一筆時不把自己算進去。
- 時鐘：`SystemClock` 回系統 UTC 時間；讀不到就回錯誤，由 P2 規則得到 DENIED。

**影響**：新工單 T17、T18、T28；T06b、T15、T20 都讀這一份檔案。

## 5. 問題 E：怎麼證明是 Owner 做的

**共同前提**：與 §2 相同。目前開發代理與 Owner 共用帳號與電腦，**在身分與憑證分開之前，下面三個做法都不能證明是 Owner 做的**。甲的金鑰、乙的登入、丙的合併權限，都不可放在代理用得到的地方。

**現況**：`RegistryPort::revoke` 只收 `grant_id`，不知道是誰撤銷。基線要求撤銷由已驗證的 Owner 授權、擋住新派工、並留稽核。T11 的簽發與核准也有同樣的問題：OQ-5 只決定簽發者是 Owner，沒有決定怎麼證明。

**共同要求（與選哪個做法無關）**
- 證明要**綁定內容**：涵蓋 grant 的全部欄位（或撤銷的 `grant_id`、版本、原因、時間），任何欄位改變，證明就失效。引擎**逐欄比對**，不需要雜湊；選的做法若要算雜湊或核對簽章，那一段放組裝 crate。
- 證明缺少、格式錯誤或無法核對 → 不接受。簽發因此失敗；撤銷則 grant 維持原狀，並寫一筆拒絕紀錄。
- **緊急停止不需要證明**，用 §4 的本機停止檔。正式撤銷才需要。
- 三個做法都可以**不改 port**：真實 registry 在讀取 grant 時核對撤銷紀錄；直接呼叫 `revoke` 一律拒絕。若 Owner 希望由 port 傳入證明，則要另外核准修訂 INV-P3-6 的凍結。

**三個可行做法**

| | 甲 離線簽章 | 乙 GitHub 帳號動作 | 丙 受保護分支上的紀錄 |
|---|---|---|---|
| 做法 | Owner 用自己保管的金鑰簽署紀錄，引擎用政策檔中的公鑰核對 | Owner 在 GitHub 上核准指定的項目，引擎核對帳號編號 | 紀錄檔經 Owner 合併進 `main`，引擎只讀 `main` |
| 可信的前提 | 金鑰只有 Owner 能用，開發環境拿不到 | 開發代理**不使用** Owner 的帳號 | 平台能保證只有 Owner 可以合併這類檔案 |
| 需要機器人帳號 | 撤銷、簽發本身不需要 | **需要** | **需要**，並要設定 CODEOWNERS 或等效規則 |
| GitHub 停擺時 | 仍可核對已取得的紀錄 | 不能核對，得到 DENIED | 不能讀取，得到 DENIED |
| 成本 | 金鑰保管、遺失與更換程序；要選定核對簽章的方法（現在 crate 不允許新增相依） | 帳號與權限管理；要多讀一種平台資料 | 每次簽發與撤銷都要一張 PR，最慢 |
| 主要風險 | 金鑰外流 | 帳號共用 | 分支規則被放寬 |

**建議（待 Owner 決定）**：測試期用乙，開發改用機器帳號，Owner 用自己的帳號核准，與 D-P3-5 是同一個動作與同一組帳號，新增的東西最少。進正式 repo 前重新評估甲或丙，因為那時帳號被誤用的後果較大。

**T11 能否用同一做法**：可以，建議三件事（簽發、核准、撤銷）用同一種，只需維護與審查一套核對。欄位：甲＝簽章；乙＝核准動作的編號與帳號編號；丙＝紀錄檔所在的 commit。`approval_ref` 只存可公開的編號，不存金鑰或 token。

**機器人帳號**：不論選哪一個，都要讓開發代理改用機器帳號。`acceptance` 由驗證專用 GitHub App 寫入（D-P3-2，Owner 已決（2026-12-26）），不必另開驗證帳號；開發代理用不到這個 App 的金鑰。開發帳號不可兼作驗證。

**影響**：T11、新工單 T21；選乙或丙還會影響 T20。

## 6. `docs/board.json` 是否受保護（Owner 已決（2026-12-26）：A 不列）

**矛盾**：01 的 CS-P3-2 把它列為受保護；程式的內建清單沒有它，測試也把它當一般檔案。

- **A 不列（Owner 已決）**：guard 規定每張工單的 PR 都要更新自己的看板卡，列入後**沒有任何正常 PR 能自動合併**。看板內容也不是證據（§2），改看板不會讓合併通過。代價：自動合併的 PR 可能順帶改到其他卡片，要靠獨立驗收把關。
- **B 列入**：看板的每次改動都由 Owner 合併；代價是自動合併基本上用不到。

01 的文字已一併修正。

## 7. 其他補充規格

**卡住的操作（T22、T23；D-P3-10）**
- 定期列出 `in_flight()`，每一筆先 `reconcile`，仍未結案才看時間。期限從 `reserved_at` 起算。時間缺少、格式錯誤、晚於現在，或現在時間讀不到 → 立刻交 Owner。
- 平台一直不回報時也走這條路，不自動解開、不重送。
- 通知只含操作編號的雜湊、等待時間與狀態，不含請求原文。測試期建議寫檔，並讓檢查程式以非 0 結束碼結束，由排程或執行的人看見；進正式 repo 前再接 ALERT。寫檔失敗也以非 0 結束碼結束。
- **人工結案**：寫在另一份只能追加的紀錄（操作編號、Owner 的證明、結論、時間），**不改冪等紀錄**。結案後停止通知，但引擎仍不重送，也不釋放下游；下游由 Owner 處理。

**正式組裝（T24、T25；D-P3-14，Owner 已決（2026-12-25））**
- 用真實執行端時，記憶體版與所有 fake 都不可出現。缺少任何一個真實 adapter 就不啟動，不可用 fake 補上。
- 送出前先保存原請求，重啟後才能對帳（P2 的 03 §3.4）。寫不進去就不送出。這份請求紀錄由 T18 做，也用來算當日預算（§4）。
- 放新的 crate `apps/sgenaxis-desktop/crates/authority-runner/`，引擎本身維持沒有執行檔。它**不在**引擎的內建受保護清單，所以要寫進 `protected_paths`（§4 範例已列），也要加進 guard 的清單（T28）。

**稽核檔（T26、T27、T31）**
- 同一時間只有一個程序能寫；拿不到鎖就回錯誤，由 P2 規則擋下合併。
- 追加時不再每次讀整份檔案（T31，測試期檔案小，可延後），但啟動時與檔案被外部改動時仍要完整檢查。損壞仍然拒絕寫入。
- 請求欄位含疑似憑證的文字 → 判定 DENIED，稽核的所有欄位（含 operation key）改寫固定字句，不留原文。樣式比對無法涵蓋所有形式，不可宣稱「保證沒有祕密」。

**憑證的環境變數（T02）**：建議測試用 `ELUSLOT_AUTHORITY_TEST_GITHUB_TOKEN`、正式用 `ELUSLOT_AUTHORITY_PROD_GITHUB_TOKEN`。兩者不可互相替代；缺少就是 `Unavailable`，不退回讀 `GH_TOKEN` 或 `gh` 既有的登入，否則可能用到 Owner 的登入。文件只寫名稱，不寫值。

**發版核准（T16、S-P3-08-4）**：看板卡的 `approvedBy` 是可以編輯的文字。**引擎與 Prod 關卡都不可只憑看板認定已核准**，要另外核對 Owner 的證明（§5）。

**名稱（T10）**：repo 名稱以平台回報的正式寫法登記；大小寫或 Unicode 寫法不同的，登記時拒絕，請求時不匹配。**政策檔設定的 repo 名稱必須等於 GitHub 回傳的 `full_name`**；大小寫不同，或 repo 已改名而設定沒跟著改，都會被擋，要由 Owner 更新設定。

**路徑（T04b）**：讀取 adapter 要先還原引號與跳脫字元，再交給 core。還原不了 → 清單不完整，不放行。

**連結、子模組與執行權限（T32；Owner 2026-12-26 決定）**

Owner 2026-12-26 決定：PR 含符號連結、子模組，或改變執行權限的檔案，**整個 PR 一律不自動合併，由 Owner 處理**。以下是把它寫成規格的做法。

- **為什麼要另外讀**：GitHub 的 PR 檔案清單沒有模式欄位，分不出一般檔案與連結、子模組。
- **讀什麼**：唯讀的 `GET /repos/{o}/{r}/git/trees/{sha}?recursive=1`，讀兩次：merge base 與 head。**兩個都用固定的 commit SHA**，不用分支名稱。head 是這次判定的 head；merge base 用 T04b 已有的取得方式，改為每次都讀。
- **怎麼比**：逐一路徑比對兩邊的 `mode`、`type`、`sha`；目錄（`040000`）只用來辨認型別，本身不算變更。

| 情形 | 結果 |
|---|---|
| 有變更的路徑，任一邊是連結（`120000`）或子模組（`160000`）：新增、改指向、刪除、改名、與其他型別互換 | 不放行 |
| 同一檔案在 `100644` 與 `100755` 之間改變。改名依檔案清單的新舊路徑成對比較 | 不放行 |
| 新增的檔案一開始就是 `100755` | 不放行（較嚴的預設；**待 Owner 決定，D-P3-16**） |
| 只改可執行檔的內容，或刪除一般的可執行檔 | 不因本規則被擋 |
| repo 內本來就有、這個 PR 沒碰到的連結、子模組、可執行檔 | 不影響 |

- **改名與複製**：改名算新舊兩個路徑都有變更，兩邊的模式成對比較。複製的來源沒有變更，不算；複製出來的檔案算新增，所以複製出來是 `100755` 時也不放行。
- **`.gitmodules`**：這個檔案在 repo 根目錄，不在 `apps/`、`docs/`，改到它的 PR 由既有的資料夾規則擋下，本節不另外處理。
- **讀不完整就不放行**：`truncated` 不是明確的 false、任一棵樹或 merge base 讀不到、回應的 `sha` 不是所要求的 commit、`mode` 不認得或與 `type` 不符、欄位缺少、路徑重複。
- **與檔案清單互相核對**：由兩棵樹算出的變更路徑，必須與 T04b 的檔案清單完全相同（改名算新舊兩個路徑；複製的來源沒有變更，不算）。清單的名稱若有兩種讀法，要恰好一種對得上。不一致就不放行。這也補上一個殘餘風險：目標分支在讀取途中改走又改回時，前後兩次讀到的值相同，單看清單發現不了。
- **結果**：不放行＝`diff_paths` 為 `None`，現有 core 得到 DENIED，不改 `ports`、`core`。代價是稽核只看得到「變更檔案清單不可用」，看不出是哪一種原因（**D-P3-17**）。
- **讀取範圍**：固定的是比對用的 commit。送出前 base 與 head 仍由 T05b 再核對一次，那之後的殘餘風險不變（03 §3）。
- **查證（2026-12-26，公開 repo，唯讀）**：用 commit SHA 讀樹時，回應的 `sha` 就是該 commit；AIAD 的 `main` 約 8,800 筆、2.5 MB，沒有被截斷。平台對單次回應有上限；檔案多的 repo 會被截斷，因此得到 DENIED。啟動 `gh` 的程式（T24）要容得下這個大小，T12c 的白名單要列入這個 GET。

**整合測試（D-P3-13）**：選 A 時，S-P3-07-6 改為「預設略過，只有明確啟用（獨立驗證者在本機，或日後在 CI）才執行」。新增的 `#[ignore]` 會被 `scripts/check_added_test_disables.py` 擋下，除非同一行註明 `ci:allow-test-disable` 與理由；理由只能是「需要測試 repo 與 token」。

**自動合併的範圍**：Owner 2026-12-25 已決定，只限改動全部在 `apps/`、`docs/` 的 PR；P2 core 已實作（P2 的 03 §3.1.1），P3 不需要新工單。測試 repo 的 PR 也要符合才可能通過。P3 自己的程式 PR 都碰到 `crates/authority/`，一律由 Owner 手動合併。

## 8. 盤點到的矛盾與過時文字

| # | 內容 | 處理 |
|---|---|---|
| 1 | 旗標關閉「照常判定」與程式不符 | §1；08 改為每個 repo 各自的 `mode`（三態），標待決 |
| 2 | S-DA-04-2 禁止第二個執行端 | §3；已決，由 T05 改 `.feature` |
| 3 | `docs/board.json` 是否受保護 | §6，已決（不列）；01 已修正 |
| 4 | YAML 設定檔不存在，且不能讀 YAML | §4；02 已加註 |
| 5 | 結構測試禁止 `src/` 呼叫 `register_verified` | 07 的 T10 寫明：登記入口由組裝程式呼叫，引擎內仍不可呼叫 |
| 6 | 白名單由誰把關寫了兩種 | 統一：`PolicyPort` 把白名單併入 `dispatch_enabled`，03、07 已改 |
| 7 | UC-3 寫送出前逾時回 `Unavailable` → BLOCKED | 03 已改：執行端確定沒送出才回 `Rejected`；其他一律 `Unavailable` → RECONCILE |
| 8 | OQ-4 數值「Prod 前」與較早的關卡衝突 | 待決（D-P3-11），01、08 已加註 |
| 9 | 整合測試只在 CI 跑，又建議先在本機跑 | 待決（D-P3-13），07 補上 `#[ignore]` 的規定 |
| 10 | 相依表與相依圖不同 | 07 以表為準，圖重畫 |
| 11 | T13 缺少前置 | 07 補上 T04、T05b、T12 與新工單 |
| 12 | 「P2 尚未實作」 | 01、03、04、05、07、08 已更新 |
| 13 | P2 稽核三張仍列為前置 | 07 已改為已完成 |
| 14 | 「guard 非必要檢查」 | 01 已更新（2026-12-25 查核為必要檢查） |
| 15 | P2 有檔案式冪等紀錄與系統時鐘 | 03 已更正為只有記憶體版與固定時鐘 |
| 16 | T05 看板標題寫「真實合併」 | 看板標題已改 |
| 17 | OQ 決策卡與 Epic 舊 note 仍寫待決 | 看板追加 note；P3 已核准開工，決策卡結案另走 closeout |
| 18 | 06 追溯表的情境數過舊、Task 欄空白 | 06 已重列 |
| 19 | P2 的 07 仍寫 OQ-Epic 待決 | P2 的 07 已更正 |
| 20 | 本文件第一版要求引擎算 SHA-256、由冪等紀錄數當日合併 | §4；改由組裝 crate（T17、T18） |
| 21 | 本文件第一版不建 `HttpClient`、用 `seam/` 目錄，與 T01、07 不同 | §3；改為與 T01 一致 |
