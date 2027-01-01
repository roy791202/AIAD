---
trigger: model_decision
description: "UI 編輯器測試參考：要為 UI 編輯器（`#panel-uidesign` 與編輯、預覽視窗）寫測試、開發或驗收時使用。 依功能列出該測什麼、市面工具怎麼做；一次只讀一份。"
---
# UI 編輯器測試參考

> 先讀主索引 [ai-dev-pipeline](../../.agents/skills/ai-dev-pipeline/SKILL.md)。規則、核准狀態與驗證段以 [ux-designer.md](../../.agents/skills/ai-dev-product-tests/references/ux-designer.md)（R-DSGN）與 [ui-parameters.md](../../.agents/skills/ai-dev-product-tests/references/ui-parameters.md)（R-UI）為準；本檔與它們衝突時，以它們為準。
> 市面工具調研日 2027-01-02，標「未查證」的不可當成事實引用。

## 一、市面功能不是我們的需求

1. 市面工具有某個功能，只代表可以參考。**不代表我們要做，也不代表我們做錯。**
2. 每個案例的「依據」欄只有兩種：
   - **已核准（規則或確認表編號）**：可以寫成斷言。先打開編號所指的來源，確認仍然有效。
   - **參考**：不可寫成會驗收的斷言，不可拿來判 PASS 或 FAIL。Owner 核准後，先寫進規格或確認表，再回來改標記。
3. 數值（上限、下限、距離）只有一個來源：ui-parameters.md 與 `docs/requirements-confirmation/ui-parameters/` 的 B4、B5 確認表。這裡不抄數字；「參考」案例裡的數字只是示範。
4. 復原範圍（G02）與檔案身分（G01）還沒決定，相關案例一律是參考。
5. 寫測試或程式的代理，不可以是驗收的代理。

## 二、你正在測什麼

| 你正在… | 只讀這一份 |
|---|---|
| 縮放、平移、尺規、參考線、格線、吸附 | [canvas-view.md](../../.agents/skills/ai-dev-ui-editor-tests/references/canvas-view.md) |
| 選取、移動、改大小、對齊、層級、群組、鎖定 | [selection-transform.md](../../.agents/skills/ai-dev-ui-editor-tests/references/selection-transform.md) |
| 容器版面、錨點與約束、斷點 | [layout-responsive.md](../../.agents/skills/ai-dev-ui-editor-tests/references/layout-responsive.md) |
| 元件盤、放置、複製、可重用元件、變體、插槽 | [components-variants.md](../../.agents/skills/ai-dev-ui-editor-tests/references/components-variants.md) |
| Inspector、種類屬性、樣式、tokens、主題 | [properties-styles.md](../../.agents/skills/ai-dev-ui-editor-tests/references/properties-styles.md) |
| 文字、字型、圖片素材 | [text-assets.md](../../.agents/skills/ai-dev-ui-editor-tests/references/text-assets.md) |
| 行為提示、事件、原型流程、預覽 | [interaction-preview.md](../../.agents/skills/ai-dev-ui-editor-tests/references/interaction-preview.md) |
| 復原、剪貼簿、快速鍵、無障礙 | [undo-clipboard-keyboard.md](../../.agents/skills/ai-dev-ui-editor-tests/references/undo-clipboard-keyboard.md) |
| 存檔、備份、匯入匯出、產生程式碼 | [files-codegen.md](../../.agents/skills/ai-dev-ui-editor-tests/references/files-codegen.md) |
| 大量元件、讀檔上限 | [large-documents.md](../../.agents/skills/ai-dev-ui-editor-tests/references/large-documents.md) |
| 查哪些工具看過、狀態、官方文件連結 | [market-tools.md](../../.agents/skills/ai-dev-ui-editor-tests/references/market-tools.md) |

## 三、每個功能的固定欄位

`做什麼`、`市面工具`（附官方文件）、`我們的現況`（有／部分／沒有，附檔案或測試）、`案例`（正常、邊界、無效輸入、失敗四類都要有）、`常見錯誤`。「現況」是 2027-01-02 讀程式的結果，動手前先重查。

| 層 | 怎麼跑 | 用在 |
|---|---|---|
| ui | `node --test ui/<檔名>.test.cjs`（在 `apps/sgenaxis-desktop/`） | 計算、狀態改變、訊息 |
| rust | `cargo test -p eluslot-host` | 檔案格式、存讀、預覽內容 |
| 實機 | 獨立驗證代理操作真正的 App，截圖或錄影 | 看得到的位置、焦點、手感、視窗 |

## 四、寫這類測試的共通規則

1. **檢查結果，不檢查字串**：「原始碼裡有這個函式名稱」不算行為測試。
2. **一個動作看四件事**：設計內容、畫面、Inspector、修改標記。常見的錯是只有其中一個更新。
3. **座標分清楚**：螢幕座標與畫布座標不同；至少測一個不是 1 的倍率。
4. **失敗後內容不變**：拒絕或中斷時，比對整份設計，不只比對改到的欄位。
5. **存檔要讀回來比**：不以「已儲存」訊息當證據。
6. **只在 node 通過的，不可以說實機通過**。

缺口清單（已核准但沒有行為測試的功能、市面有而我們沒有的候選）在 `docs/ui-design/UI-EDITOR-TEST-GAPS.md`。
