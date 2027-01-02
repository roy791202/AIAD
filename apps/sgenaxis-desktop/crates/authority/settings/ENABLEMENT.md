# 開啟一個 repo 之前的檢查表

規格：`docs/product-plan/delegated-authority-p3/` 的 09 §9.6、08 §8。

把 `merge_policy.json` 裡任何 repo 的 `mode` 改成 `on`，只能由 Owner 以 PR 進行。**同一張 PR** 要在 `enablement.json` 加一筆開啟紀錄；沒有相符、齊全、每一項都通過的紀錄，測試就不通過。程式沒有開啟的入口，判定時也不讀這份紀錄。

## 1. 紀錄裡的每一項

每一項的 `result` 只有 `pass` 才算通過，`evidence` 至少一個，寫成 `pull/編號` 或 `commit/完整的 40 碼`。

| 欄位 | 內容 | 怎麼確認 |
|---|---|---|
| `required_checks_green` | 必要檢查全綠 | 要開啟的版本在 `main` 上的必要檢查全部通過 |
| `structure_tests_clean` | 結構測試零違規 | 引擎與組裝程式的結構測試全部通過 |
| `prerequisites_done` | 必備項目全部完成 | 下一節逐項打勾；依據列出各項的 PR 或 commit |
| `s_p3_07_5_passed` | 07-5 通過 | 獨立驗證的結果 |
| `s_p3_07_6_passed` | 07-6 通過 | 獨立驗證的結果 |
| `no_open_operations` | 沒有未結案的操作 | 狀態紀錄裡沒有進行中或等待人工結案的操作 |
| `verifier_conclusion` | 驗證者的結論 | 由獨立驗證者提出，不是開發者 |

`owner_approval` 寫 Owner 核准的那張 PR（`pull/編號`），也就是開啟用的這一張。Owner 的核准以平台上的紀錄為準，這個欄位只指出位置。

紀錄裡不寫姓名、帳號編號、電子郵件或憑證。

## 2. 必備項目（`prerequisites_done`）

缺一項就維持 `off`。

- [ ] 撤銷要有 Owner 證明，並留稽核（T21）
- [ ] 核准綁定 grant 的全部欄位（T11）
- [ ] 五份紀錄互相一致才送出（T34、T35）
- [ ] 驗證者以工具寫確認記錄（T36）
- [ ] token 的權限在建立時由 Owner 逐項確認並留紀錄；真的 `gh` 已用唯讀指令確認能在精簡環境下運作（D-P3-21）
- [ ] guard 對看板其他卡的核對已補強（T06b）
- [ ] 卡住的操作看得見，並有人工結案步驟（T22、T23）
- [ ] 正式組裝沒有 fake 或記憶體版（T25），稽核檔可安全供多個程序使用（T26）
- [ ] 每項必要證據都有指定來源與獨立的驗證身分（T20、T33）
- [ ] guard 已保護政策檔與組裝 crate（T28）
- [ ] 連結、子模組、執行權限的改動會被擋下（T32）
- [ ] `ci`、`security` 有驗證 App 的確認記錄才算通過（T33）
- [ ] 獨立驗證者已確認三個身分的憑證互相分開，並留下結論（09 §2）
- [ ] 已向 Owner 說明殘餘風險（08 §8）
- [ ] 只在進正式 repo 前：Owner 人工處理步驟已寫好並確認（T31），誤擋上限已填（D-P3-11）

## 3. 開啟用的 PR 要改的內容

1. `merge_policy.json` 的 `identities`：Owner 與引擎的名稱、帳號編號。名稱要與 grant 的 `issuer`、`subject` 完全相同。交付時的名稱與編號 `0` 表示還沒填，這時任何 repo 都不能是 `on` 或 `observe`，否則整份檔案無效。
2. `merge_policy.json` 的 `repositories`：repo 名稱、`mode`、每日上限、證據來源。
3. `enablement.json`：加一筆紀錄。關閉後再開啟，要再加一筆，不改舊的。

政策檔有任何改動，原本的 grant 就不再相符，要重新簽發。關閉時只要把 `mode` 改成 `off`，不需要紀錄。

## 4. 紀錄範本

放進 `records`；`<...>` 換成真實的值，逐項確認後才把 `not_checked` 改成 `pass`。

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
