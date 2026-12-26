# UI/UX 參數確認表

這裡放 Owner 對 UI/UX 參數範圍的逐項決策，是這些參數唯一的決策來源。
測試參考 [ui-parameters.md](../../../.agents/skills/ai-dev-product-tests/references/ui-parameters.md) 只連結到這裡，不抄內容。

## 為什麼需要

`ui-parameters.md` 裡多數參數標「待確認」：只有程式現況，沒有規格。依產品測試共用規則第 5 條，待確認的參數不能拿來判 TDD_PASS，所以邊界測試（min、min+1、max−1、max、max+1）一直沒有寫。Owner 在這裡核可後，參數才能轉成「已核准」並寫成會驗收的邊界測試。

## 批次

| 檔案 | 範圍 | 狀態 |
|---|---|---|
| [B1-project-preferences.json](B1-project-preferences.json) | 專案偏好設定（Settings 的模型與資源政策） | APPROVED |
| [B2-design-tokens.json](B2-design-tokens.json) | 設計 tokens（只列和實作不一致或對應不明的項目） | APPROVED |
| [B3-arch-inspector.json](B3-arch-inspector.json) | 架構 DAG Inspector 節點屬性 | APPROVED |
| [B4-designer-props.json](B4-designer-props.json) | UI Designer 元件共通屬性 | APPROVED |
| [B5-designer-kind-props.json](B5-designer-kind-props.json) | UI Designer 各元件種類專屬屬性 node.properties（R-UI-24；第一版：全局政策＋數值子集） | DRAFT |

一批一個 PR。

## 每一列的欄位

| 欄位 | 誰填 | 說明 |
|---|---|---|
| `id` | 預製期 | `UIP-B<批>-<兩位流水號>` |
| `rules` | 預製期 | 對應 `ui-parameters.md` 的規則 ID（`R-UI-NN`） |
| `param`、`component` | 預製期 | 參數名稱、影響的 UI 元件 |
| `type`、`unit` | 預製期 | 型別、單位 |
| `current` | 預製期 | 程式現況：`default`、`min`、`max`、`outOfRange`、`source`（程式出處） |
| `resolvesConflict` | 預製期 | 這一項能結案的 `ui-parameters.md` §7 衝突；沒有就是空陣列 |
| `decision` | **Owner** | `approve`／`modify`／`defer`／`drop`，見下表 |
| `target` | **Owner** | 只有 `modify` 要填：新的 `default`、`min`、`max`、`outOfRange` 中要改的部分 |
| `reason` | Owner（選填） | 決策理由 |

`outOfRange` 的值：`reject`（拒絕並保留原設定）、`clamp`（夾到界限）、`reset`（重設成預設值）、`ignore`（忽略輸入、不改值）。

## 決策值

| 值 | 意思 | 之後會發生什麼 |
|---|---|---|
| `approve` | 核可現況 | 開「只補測試」的卡：寫邊界測試，程式不動 |
| `modify` | 改成 `target` | 開「改程式加測試」的卡：先寫 RED 測試，再改程式 |
| `defer` | 延後 | 維持「待確認」，不寫斷言 |
| `drop` | 這個參數不需要範圍 | 從測試矩陣移除邊界列，只保留型別或列舉檢查 |

## 核可規則

1. 預製期代理開 PR，`decision` 全部留 `null`，批次 `status` 是 `DRAFT`。
2. Owner 在 PR 裡填寫或修改 `decision`；也可以留言讓代理代填，但仍由 Owner 確認。
3. 合併前：每一列都有 `decision`；`modify` 的列有 `target`；批次 `status` 改成 `APPROVED`，`approvedBy` 是 Owner（不是開發代理），`approvedAt` 是日期。
4. 合併後，另開 PR 更新 `ui-parameters.md`：核可的參數改成「已核准」，核准依據寫 `正式核准：UIP-Bn-NN`。

## 自動檢查

```powershell
python tools/ui_params/check_confirmations.py
```

檢查確認表格式，以及 `ui-parameters.md` 裡寫「已核准」並引用 `UIP-` 的列，都對到已核准批次中 `approve` 或 `modify` 的參數。
