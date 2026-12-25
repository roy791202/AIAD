# M03 預覽 refresh 失敗狀態修正包

工單：`PD-P1-M03-VIEWER-REFRESH-CORRECTION-01`。這是規劃文件與文件模型，不是產品程式，也不是驗收結果。

原包 `../viewer-refresh-integration/` 已封存，內容不變；本包只記錄差異，其餘規格沿用原包。

## 修正內容

原包規定任何 refresh 失敗都會停用現有預覽。因此其他視窗的呼叫、格式錯誤的請求，或 refresh 成功後重送舊識別碼，都會讓正常的預覽不能操作。

使用者 2026-12-24 決定：

| refresh 失敗原因 | 現有預覽 |
|---|---|
| `UnauthorizedCaller`（所有路徑，含其他 consumer 或 window） | 完全不變 |
| `PreviewClosed`，因為 `preview_session` 過期或不相符，且目前預覽未關閉 | 完全不變 |
| `InvalidRequest`（所有路徑） | 完全不變 |
| `StaleRevision`，因為請求的 `expected_revision` 不符，但預覽的 revision 與 capture 觀察到的相同 | 完全不變 |
| `StaleRevision`，因為預覽的 revision 已落後於 capture，或 delivery 階段才發現版本改變 | 停用（同原包） |
| 資料來源或相依失效、codec 錯誤 | 停用（同原包） |

所有情況的錯誤碼與 details 都和原包相同。「完全不變」也表示原本已停用的預覽不會因此恢復。

## 維持原設計的情況

以下情況在本包維持原設計（停用預覽）。

**第 1、2 項已被取代**：使用者 2026-12-24 後續決定，文件、session 或 generation 在 capture 時不符，而預覽本身有效時，只回錯誤、預覽不變。以 `../viewer-close-correction/` 為準。本包的模型與案例保留當時的規則，其中 VRC-23、VRC-25 的預期已不適用。同一決定也確認第 4 項維持停用。

1. `MissingBinding`（文件或 session 不符）。
2. `StaleOwner`（generation 不符）。
3. 預覽本身已關閉時的 `PreviewClosed`。
4. 身分紀錄格式錯誤時的 `DependencyNotReady`。這項檢查早於呼叫者檢查，所以當時還不知道呼叫者是誰。
5. 預覽的 revision 比 capture 觀察到的新，且請求版本不符時的 `StaleRevision`。

前三項的新案例標有 `basis`，第 4 項由原包案例與 VRC-41、42 涵蓋，第 5 項由 VRC-43、46 涵蓋。

## 檔案

- `before-after.json`：與原包的規格差異。
- `document_model.py`：修正後的模型，只覆寫失敗後的狀態，其餘呼叫原包模型。
- `fixtures.json`：新案例，以及原包 86 個案例依預期狀態的分組。
- `mutations.json`：故意改壞模型的清單，每一項都必須被案例抓到。
- `source-packet.json`、`artifact-hashes.json`：原包封印與本包檔案的雜湊。
- `checker.py`：檢查程式，只讀不寫。

## 執行

在任何乾淨的 checkout 都能執行，只需要 Python 3，不需要 git：

    python -B checker.py                    # 修正後模型，預期 exit 0
    python -B checker.py --model original   # 原模型，預期 exit 1（RED）

雜湊比對只忽略 CRLF 與 LF 的差別。修改本包檔案後，必須同步更新 `artifact-hashes.json`（LF 內容的 SHA-256）。

## 情境與案例

情境寫在看板的本工單卡片上，編號為工單 ID 加序號。

| 情境 | 內容 | 案例 |
|---|---|---|
| -1 | 未授權呼叫者不影響預覽 | VRC-01～05、17～18、34～40 |
| -2 | 過期或不相符的識別碼不影響預覽 | VRC-06～07 |
| -3 | 格式錯誤的請求不影響預覽 | VRC-08～14 |
| -4 | 真正的失效仍停用預覽 | VRC-15～16、19～20、23～29、32～33、41～43、46 |
| -5 | 重複的 node id 會被拒絕 | VRC-21～22 |
| -6 | 只有請求版本不符時，不影響仍是最新版的預覽 | VRC-30～31、44～45、47～48 |

共 48 個新案例，加上原包 86 個案例各跑兩次，合計 220 項；另有 40 個改壞的模型。原模型有 51 項失敗。

## 補上的檢查缺口

- 原包 86 個案例一開始就是已停用的預覽，看不出「不變」和「停用」的差別。本包讓每個案例再從可操作的預覽跑一次。
- 錯誤 details 逐欄比對，並用改壞的模型證明比對有效。
- 重複 node id 分成 `mock_state` 與 `capabilities` 兩個獨立案例。原包案例會先被另一條規則擋下，所以拿掉重複檢查也不會被發現。

- 多種錯誤同時出現時的回報順序，以及回傳的狀態不可與輸入共用物件，都有案例與對應的改壞模型。

## 未驗證

產品程式、原生視窗身分、併發、UI 操作與獨立驗收都還沒有做。
