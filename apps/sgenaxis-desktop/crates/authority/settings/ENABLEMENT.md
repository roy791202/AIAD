# 開啟一個 repo 之前的檢查表

給 Owner 使用。「開啟」是讓程式可以在某個 repo 自動合併 PR，做法是把 `merge_policy.json` 裡那個 repo 的 `mode` 改成 `on`。只有你能決定，而且要用 PR 修改；程式本身沒有開啟的入口。

- 依序做：先看完第 1 節，確認第 2 節全部完成，再照第 3 節操作。
- 有任何一項做不到或不確定，就維持 `off`。
- 三個檔案在同一個資料夾：這份檢查表、`merge_policy.json`（設定）、`enablement.json`（開啟紀錄）。
- 規格：`docs/product-plan/delegated-authority-p3/` 的 08 §8、09 §9.4 與 §9.6。

## 1. 開啟紀錄要寫什麼

每次開啟都要在**同一張 PR** 加一筆紀錄。每一項的 `result` 是 `pass` 才算通過；`evidence`（依據）至少一個，寫成 `pull/編號` 或 `commit/完整的 40 碼`。

| 欄位 | 內容 | 怎麼確認 |
|---|---|---|
| `required_checks_green` | 必要檢查全綠 | 要開啟的版本在 `main` 上的必要檢查全部通過 |
| `structure_tests_clean` | 結構測試零違規 | 引擎與組裝程式的結構測試全部通過 |
| `prerequisites_done` | 必備項目全部完成 | 第 2 節全部打勾；依據列出各項的 PR 或 commit |
| `s_p3_07_5_passed` | 07-5 通過 | 獨立驗證的結果 |
| `s_p3_07_6_passed` | 07-6 通過 | 獨立驗證的結果 |
| `no_open_operations` | 沒有未結案的操作 | 沒有進行中、也沒有等你人工結案的操作 |
| `verifier_conclusion` | 驗證者的結論 | 由獨立驗證者提出，不是開發者；依據填寫下結論的那張 PR |

另外兩個欄位：

- `date`：確認的日期，以 UTC 計算，不可以是未來。台灣時間早上 8 點以前，UTC 還是前一天。
- `owner_approval`：開啟用的這張 PR，寫成 `pull/編號`。你的核准以平台上的審查為準（第 3 節步驟 7），這裡只指出位置。

紀錄裡不寫姓名、帳號編號、電子郵件、token 或其他憑證。

### 自動檢查看不到、要你自己確認的事

自動檢查只看紀錄有沒有填齊、格式對不對。下面這些它**看不出來**，請你逐項確認：

- [ ] 每個 PR 與 commit 都打開看過：真的存在、內容就是那一項，而且結果是通過。
- [ ] 這次開啟有自己的新紀錄。關閉後再開啟也要再加一筆；沒有加時，自動檢查可能仍然通過。
- [ ] 日期合理：是這次確認的日期，不早於依據裡的 PR 或 commit。

## 2. 必備項目（`prerequisites_done`）

全部完成才可以開啟。括號內是工單，可以在看板查到狀態與 PR。

**功能**

- [ ] 撤銷要有你的證明，並留下稽核（T21）。
- [ ] 核准綁定授權（grant）的全部欄位（T11）。
- [ ] 五份紀錄互相一致才送出（T34、T35）。
- [ ] 每次寫入紀錄都記到紀錄總表，對不上就停止（T37）。
- [ ] 驗證者用工具寫確認記錄（T36）。
- [ ] 卡住的操作看得見，並有人工結案步驟（T22、T23）。
- [ ] 正式組裝沒有測試用的替代品（T25），稽核檔可以安全地由多個程序使用（T26）。
- [ ] 每項必要證據都有指定來源與獨立的驗證身分（T20、T33）。
- [ ] `ci`、`security` 有驗證 App 的確認記錄才算通過（T33）。
- [ ] 連結、子模組、執行權限的改動會被擋下（T32）。
- [ ] guard 已補強看板其他卡的核對（T06b），並保護政策檔與組裝程式（T28）。

**引擎的 token**（D-P3-21；建立時逐項確認，更換 token 就重新確認）

- [ ] 屬於沒有管理權的帳號，不是你的個人登入。
- [ ] **不給** workflow 權限。
- [ ] **不給** secrets 權限。
- [ ] **不給**任何管理（administration）權限。
- [ ] 只授權需要的 repo，沒有選「全部 repo」。
- [ ] 有到期日。
- [ ] 測試用與正式用是不同的 token。
- [ ] 已留下確認紀錄：日期、用途、授權的 repo、權限項目、到期日。紀錄**不寫 token 本身**。
- [ ] 驗證者已用唯讀指令確認，真的 `gh` 能在引擎的精簡環境下運作，並留下紀錄。

**憑證分開**（09 §2）

- [ ] 獨立驗證者已確認：開發代理**讀不到、也用不到**另外兩個身分（驗證、Owner）的憑證或已登入的工作階段，並留下結論。
- [ ] 確認之後，帳號、電腦與憑證放置方式都沒有變動。有變動就要重新確認。

**風險**

- [ ] 已向你說明殘餘風險（08 §8），你也接受。
- [ ] 只在進正式 repo 前：人工處理步驟已寫好並由你確認（T31），誤擋上限已填（D-P3-11）。
- [ ] 只在開啟這個 repo（AIAD）本身之前：有幾個測試固定它是關閉的，要先用一張工單調整。開啟測試 repo 不受影響。

## 3. 操作步驟

### 步驟 1：先確認可以公開

> **注意：這個 repo 是公開的。** 下面填的 Owner 與引擎的名稱、帳號編號，以及驗證機器人、審查者的帳號編號，任何人都看得到。推送之後，即使再刪掉，歷史紀錄裡仍然有。

- [ ] 我知道這些名稱與帳號編號會公開，而且同意公開。

沒有勾選就停在這裡，不要填。也不要請代理代為決定。

### 步驟 2：準備工單與開 PR 的帳號

- [ ] **開 PR 的帳號不是你（Owner）的帳號。** 平台不允許自己核准自己開的 PR，所以要由另一個帳號開，你才能核准。這需要 T13 之前就要備妥的第二個帳號（開發、驗證、Owner 分開的身分，09 §2）。還沒有就停在這裡。
- [ ] **看板上有這次開啟專用的 Task**：狀態是 `In Review`，TDD 是 `Green`。沒有的話 guard 不會讓 PR 通過。卡片可以放在同一張 PR 裡。

PR 標題要含這張 Task 的編號，用方括號括起來，大小寫相同。例如（編號是假的）：

```text
feat(authority): turn on the test repository [PD-EXAMPLE-ENABLE-01]
```

工單、分支和 PR 都可以請代理準備，由代理用它自己的帳號開。公開的同意、逐項確認與核准，要由你本人做。

### 步驟 3：查帳號編號

在已登入 `gh` 的終端機執行，會印出一個數字：

| 要查的帳號 | 指令 |
|---|---|
| Owner、引擎、審查者 | `gh api users/<帳號> --jq .id` |
| 驗證 App 的機器人 | `gh api "users/<App 名稱>[bot]" --jq .id` |

機器人要用這個指令的結果，不是 App 設定頁上的 App ID。

### 步驟 4：修改 `merge_policy.json`，開 PR

1. `identities`：填 Owner（`owner`）與引擎（`engine`）的 `name` 與 `account_id`。名稱要與授權裡的 `issuer`、`subject` 一字不差。
   - 交付時是 `owner-not-set`、`engine-not-set` 與 `0`，代表還沒填。名稱與編號要一起換掉，只換編號會無效。
   - 有一個還沒填，就沒有任何 repo 可以是 `on` 或 `observe`。
2. `repositories`：加入 repo 名稱、`mode`、每日合併上限、證據來源。各欄位的意思見 09 §4。
3. 用步驟 2 的帳號與標題開一張 PR，**記下 PR 編號**。這時還沒有開啟紀錄，檢查不通過是正常的。

只想觀察、不合併時，`mode` 是 `observe`：不需要開啟紀錄，但同樣要先填好 `identities`，而且 **T32、T33 必須已經完成**。目前的測試還不接受 `observe`，要等 T30。

### 步驟 5：在同一張 PR 加上開啟紀錄

1. 把第 4 節範本裡 `records` 的那一筆，加進 `enablement.json` 的 `records`。舊的紀錄不要改、不要刪。
2. 換掉每個 `<...>`。`owner_approval` 填步驟 4 記下的 PR 編號。
3. 每確認一項，才把那一項的 `not_checked` 改成 `pass`。
4. 推送到同一張 PR。

### 步驟 6：看檢查結果

打開 PR 頁面，捲到最下面的檢查清單；或執行 `gh pr checks <PR 編號>`。

- 檢查開啟紀錄的是 `rust-windows`，大約 30 分鐘。沒有通過時點進去，紀錄的錯誤會寫出是哪個欄位。
- 其他必要檢查（`guard`、`tests`、`lint + test subset`）也要全部通過。
- 檢查一直沒有開始時，看 PR 頁面有沒有「Approve and run workflows」；先看過變更內容，再由你按下。
- 再做一次第 1 節「要你自己確認的事」。

### 步驟 7：核准

以平台上的核准為準（09 §9.6）。**只有合併，或只加標籤，都不算核准。**

1. 先看 PR 是誰開的。如果是你自己的帳號，**停下來**：關閉這張 PR，改由另一個帳號重新開，並把紀錄裡的 `owner_approval` 換成新的編號。
2. 等內容都不會再改、檢查全部通過之後，用你的帳號在 PR 的「Files changed」頁送出審查，選 **Approve**。只留言不算。
3. 核准是針對**最後一個 commit**。之後 PR 有任何新的 commit（包括更新分支），都要重新核准一次。平台不一定會自動取消舊的核准，請自己比對。

### 步驟 8：合併、重新簽發

1. 合併前再看一次：你最後的審查是 Approve，而且是對目前最後一個 commit 給的。
2. 由你合併。guard 要求 `guard-change` 標籤時，也由你本人加。
3. `merge_policy.json` 有**任何**改動，原本的授權就不再相符，要**重新簽發**授權，否則程式會一律拒絕。授權另外用一張 PR，同樣由另一個帳號開、由你核准（09 §9.2）。那張 PR 只能改 `merge_grant.json` 一個檔，所以它的 Task 要先在 `main` 的看板上，狀態與步驟 2 相同。只改 `enablement.json` 不影響授權。

### 要關閉時

把 `mode` 改成 `off`，用 PR 合併，不需要紀錄；PR 同樣要有步驟 2 的 Task 與標題，guard 才會通過。之後再開啟，要從步驟 1 重新做，用新的 Task 與新的 PR，並加一筆新紀錄。

## 4. 紀錄範本

`<PR>` 是 PR 編號，`<SHA>` 是 commit 的完整 40 碼。依據可以只留 PR 或只留 commit，也可以有好幾個。

```json
{
  "version": 1,
  "records": [
    {
      "repository": "<OWNER/REPO>",
      "date": "<YYYY-MM-DD>",
      "checks": {
        "required_checks_green": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] },
        "structure_tests_clean": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] },
        "prerequisites_done": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] },
        "s_p3_07_5_passed": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] },
        "s_p3_07_6_passed": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] },
        "no_open_operations": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] },
        "verifier_conclusion": { "result": "not_checked", "evidence": ["pull/<PR>", "commit/<SHA>"] }
      },
      "owner_approval": "pull/<PR>"
    }
  ]
}
```
