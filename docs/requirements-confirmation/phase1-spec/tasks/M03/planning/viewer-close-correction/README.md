# M03 預覽 close 失敗狀態與 refresh 先後修正包

工單：`PD-P1-M03-VIEWER-CLOSE-CORRECTION-01`。這是規劃文件與文件模型，不是產品程式，也不是驗收結果。

原包 `../viewer-close-integration/` 與 `../viewer-refresh-integration/` 已封存，內容不變。本包只記錄差異，其餘規格沿用原包。舊規則散在哪些文件、各被哪個修正包取代，見 `../superseded-rules.json`。

## 使用者 2026-12-24 的決定

原則：請求有問題只回錯誤；預覽本身有問題才停用。

| 決定 | 內容 |
|---|---|
| 關閉失敗 | 比照 refresh：確定沒有執行關閉時，只回原錯誤，預覽不變 |
| (a) | generation（`StaleOwner`）或文件、session（`MissingBinding`）不符，但預覽本身有效：只回錯誤，預覽不變。refresh 與 close 都適用 |
| (b) | 預覽的身分紀錄損壞：停用，回 `DependencyNotReady`，不論呼叫者是誰、請求格式對不對 |
| (c) | 對已關閉的預覽再關一次：成功，回「已關閉」，不重複釋放名額。前提是呼叫者有權限且識別碼相符 |
| (d) | 關閉與 refresh 同時發生以關閉為準：開始關閉後的 refresh 一律拒絕；refresh 先成功時，關閉更新後的預覽 |

(a) 取代 `../viewer-refresh-correction/README.md`「維持原設計」第 1、2 項；(b) 確認第 4 項。

## close 之後的狀態

| 情況 | 現有預覽 | 介面 |
|---|---|---|
| 未授權、格式錯誤、識別碼過期或不符 | 不變 | 不變 |
| capture 時文件、session、專案或 generation 不符，預覽未撤銷 | 不變 | 不變 |
| provider 尚未就緒，沒有送出關閉 | 不變 | 不變 |
| provider 明確拒絕：`Busy`、`DependencyNotReady` | 不變 | 回到送出前的顯示 |
| provider 明確拒絕：`PreviewClosed`、`MissingBinding`、`StaleOwner` | 停用 | `PreviewStale` |
| 預覽已撤銷（例如它綁定的文件或專案已切換） | 停用 | `PreviewStale` |
| 身分紀錄損壞 | 停用 | `PreviewStale` |
| provider 的結果缺失或無法採信 | 不變 | `CloseUncertain` |
| 已關閉，但回應遺失，或回應時擁有者已改變 | 已關閉 | `CloseUncertain` |
| 已關閉，同一擁有者再關一次 | 已關閉 | `Closed` |

錯誤碼與 details 都和原包相同，只有最後一列從 `PreviewClosed` 改為成功。「不變」也表示原本已停用的預覽不會因此恢復，原本顯示 `CloseUncertain` 的也維持。離開 `CloseUncertain` 的方法是使用者再按一次關閉；如果那次被 `Busy` 拒絕，仍是 `CloseUncertain`，refresh 也仍被拒絕。

這與原包 `module.feature` 一致：CLOSE-003、CLOSE-004（預覽不變、顯示輸入錯誤）、CLOSE-006、CLOSE-008（結果不明）、CLOSE-007（顯示已關閉，不再關第二次）。

## 識別碼何時改變

依 H2 的 refresh 規則與 refresh 原包，識別碼只在 refresh 成功提交（`preview.atomic.replace`）時改變；refresh 失敗不會改變。因此：

| 順序 | close 帶的識別碼 | 結果 |
|---|---|---|
| close 開始時 refresh 還沒提交 | 目前的識別碼 | 關閉；進行中的 refresh 不論成敗都回 `PreviewClosed` |
| refresh 已提交 | 新的識別碼 | 關閉更新後的預覽 |
| refresh 已提交 | refresh 前的舊識別碼 | host 拒絕，預覽不變；介面用新識別碼自動再送一次（OQ-1） |

拒絕 refresh 用 `PreviewClosed`，因為 refresh 的錯誤碼清單沒有 `Busy`，本包不新增錯誤碼。關閉被明確拒絕後，可以重新 refresh；先前被打斷的那次不會恢復。請求本身未授權、格式錯誤或不符時，仍回它自己的錯誤碼。

## 關閉期間查到預覽失效

由主控代理 2026-12-25 決定，用一條規則處理關閉、refresh 與預覽失效接連發生的情況：**關閉期間只延後套用，不丟掉結果。**

關閉開始後，refresh 若查到預覽本身有問題（凡是沒有關閉時會停用的原因），當下不改預覽，只記下待處理的失效。之後依關閉的結果處理：

| 關閉的結果 | 待處理的失效 |
|---|---|
| 成功（包含回應遺失） | 隨預覽清除 |
| 明確被拒，預覽仍在（包含 `Busy`） | 立即停用預覽 |
| 不明 | 維持 `CloseUncertain`，繼續保留；之後再關而被拒，也仍保留 |

請求本身的錯誤不記錄。關閉開始後才送出的 refresh，在讀取快照前就被拒，所以只會記下 capture 時看得到的問題；codec 與 delivery 檢查沒有執行。

模型中只有 `settle` 決定何時套用，`close` 與 `order` 都呼叫它。檢查程式窮舉所有事件順序（`order` 到 7 個事件，`close` 與 `refresh` 合併執行到 6 個事件），每一步都確認：

- 曾查到預覽失效，且尚未關閉、也不在關閉中：預覽不可操作。
- 關閉後不再有任何改變，也只釋放一個名額。
- 只有請求錯誤時，預覽狀態不變。
- 關閉期間 refresh 不改預覽，待處理的失效也不會消失。
- 沒有查到失效的預覽不會被停用。

## 依定案推導的部分

決定沒有逐字寫到，由本包推導。每一條的依據寫在 `before-after.json` 中狀態為「依定案推導」的項目，請審查時確認：

1. 「預覽本身失效」依下列訊號判斷：紀錄標示已關閉或已撤銷；capture 相符但處理途中（delivery）改變；請求相符但 provider 回報綁定失效。只有 capture 不符時，視為請求的問題。
2. (c) 的「有權限」指呼叫者可信，且 consumer 與 window 相符；不要求 generation 與文件仍相符，因為預覽已經關閉。
3. (b) 擴大到整份可信觀察紀錄，不只預覽自己保存的紀錄。原包用同一道檢查驗證整份紀錄，格式錯誤時分不出是哪一方的身分。
4. 關閉中再按一次關閉，回 `Busy`，不送第二次請求。

## 已關閉識別碼的保留

由主控代理 2026-12-24 決定：host 依綁定保留已關閉的識別碼，最多 4 筆，與預覽數量上限相同；超過時先移除最舊的，視窗關閉就清除該視窗的紀錄。所以同一個視窗關閉兩個預覽後，再關第一個仍會成功。

## 使用者 2026-12-25 的決定

**OQ-1：關閉時的識別碼。** 介面立即送出關閉，不等 refresh。

| 被拒的原因 | 介面的動作 |
|---|---|
| refresh 剛提交，識別碼已更換 | 改用新識別碼自動再送一次；再失敗就回錯誤，不送第三次 |
| 其他舊識別碼 | 只回錯誤，不停用預覽，不重送 |
| `Busy`、回應遺失、結果不明 | 不重送 |

這是唯一允許自動重送的情況。「識別碼已更換」只指同一個預覽的 refresh 提交後，剛好換掉這次送出的識別碼。

**OQ-2：關閉失敗的回應。** 回應必須附上預覽目前的狀態，讓介面分得出「沒有關閉」與「已關閉但回應遺失」。host 自己也無法確定時，回報「不明」，不假報結果。模型以 `preview_now` 表示這項要求；它不是欄位名稱，欄位格式另開工單決定。那張工單也要讓介面分得出被拒的原因是「識別碼剛被 refresh 更換」還是其他舊識別碼，並決定介面如何得知新識別碼。

## 已知限制

refresh 的身分紀錄沒有專案、root 與 epoch，所以自己看不出專案已切換，只能靠 host 標示已關閉。要補欄位須先採納 VIS-D1～D5。

H2-D1～D8、C1、VIS-D1～D5 的其餘項目仍未採納。

## 補上的審查缺口

- 名額扣到負數：原模型在 `slots=0` 時會變成 -1，現在最低為 0。
- 重播無法重現：`../viewer-refresh-review/fixtures.json` 有兩筆輸入在存檔後被後續步驟改動。封存檔不改；`replay-correction.json` 記錄實際執行的輸入，檢查程式確認 54 筆都能重播。
- `../viewer-refresh-correction/before-after.json` 補上 README 已列、JSON 漏列的第 5 種情況。

## 檔案

- `before-after.json`：與原包的規格差異。
- `document_model.py`：修正後的模型。`close` 與 `refresh` 只覆寫有改變的部分，其餘呼叫原模型；`order` 是關閉與 refresh 的先後規則，`settle` 決定關閉期間查到的失效何時套用，`remember` 是已關閉識別碼的保留規則，`click` 是介面按一次關閉的送出規則。
- `fixtures.json`：新案例，以及原包案例依預期狀態的分組。
- `mutations.json`：故意改壞模型的清單，每一項都必須被指定的案例抓到。
- `replay-correction.json`：兩筆重播紀錄的正確輸入。
- `source-packet.json`、`artifact-hashes.json`：引用的包與本包檔案的雜湊。
- `checker.py`：檢查程式，只讀不寫。

## 執行

在任何乾淨的 checkout 都能執行，只需要 Python 3，不需要 git：

    python -B checker.py                    # 修正後模型，預期 exit 0
    python -B checker.py --model original   # 先前的模型，預期 exit 1（RED）

RED 用的先前模型是：close 用封存的原模型，refresh 用 `../viewer-refresh-correction/` 的模型。先後、保留與送出規則先前沒有模型，所以不列入 RED。`checker.py` 也會重新搜尋舊規則的句子，並與 `../superseded-rules.json` 比對句子內容：預覽相關資料夾內漏列就失敗，其他位置的命中只提示。整個檢查約 1 分鐘，剛 clone 時首次讀檔較慢。修改本包檔案後，必須同步更新 `artifact-hashes.json`（LF 內容的 SHA-256）。

## 情境與案例

情境寫在看板的本工單卡片上，編號為工單 ID 加序號。

| 情境 | 內容 | 案例 |
|---|---|---|
| -1 | 請求有問題的 close 不影響預覽 | VCC-10～12、18、22、29 |
| -2 | 綁定不符只回錯誤（refresh） | VCR-01～03、08～09 |
| -3 | 預覽本身有問題則停用 | VCC-13～17、21、VCR-04～07、10～12 |
| -4 | 重複關閉視為成功 | VCC-01～07、24～28、VCO-08～10、VCL-01～07 |
| -5 | 只有結果不明才顯示 CloseUncertain | VCC-02、09、19～20、23、VCO-18～19、VCS-01、10～12 |
| -6 | 關閉與 refresh 以關閉為準 | VCR-13～28、VCO-01～07、12～17、20～26、VCS-02～09、VCJ-01～10、ALL-ORDER、ALL-JOINED |
| -7 | 名額不會低於 0 | VCC-08～09、VCO-11 |

共 112 個新案例與 2 項窮舉，加上原 close 包 142 個案例各跑兩次，以及 refresh 既有的 220 項，合計 618 項。

## 未驗證

產品程式、原生視窗身分、併發與鎖定、provider 關閉的原子性、UI 操作與獨立驗收都還沒有做。
