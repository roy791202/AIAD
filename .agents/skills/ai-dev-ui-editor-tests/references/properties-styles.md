# 屬性、樣式、Tokens 與主題

> Inspector 欄位、數值驗證、樣式與 tokens、主題。數值範圍只看確認表 B4、B5。

### Inspector 共通屬性
- **做什麼**：顯示並修改選取元件的名稱、座標、大小、層級與提示文字。
- **市面工具**：[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html) 把改過的屬性標粗，並可一鍵還原預設。[Android Studio Layout Editor：Layout Editor](https://developer.android.com/studio/views/layout-editor) 用紅色標錯誤值、橘色標警告，並分開「已宣告」與「全部」屬性。[Visual Studio XAML 設計工具／Blend：XAML 設計工具](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/creating-a-ui-by-using-xaml-designer-in-visual-studio?view=vs-2022) 可搜尋屬性，並標示值來自預設、資源或綁定。[Figma：對齊、旋轉、位置與尺寸](https://help.figma.com/hc/en-us/articles/360039956914-Adjust-alignment-rotation-position-and-dimensions) 可在數字欄輸入算式。
- **我們的現況**：部分。欄位在 `des*`，離開欄位時套用（`applyPropsFromInputs`）；沒有搜尋、預設值標示、還原。測試：`unsaved-changes.test.cjs` 有「沒改就離開不算修改」；名稱與提示的清洗規則沒有行為測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 名稱改成「儲存」後離開欄位 | 元件名稱更新，出現修改標記 | ui | 已核准（R-UI-25） |
| 邊界 | 名稱清成空字串 | 下一次套用時寫回類型名 | ui | 已核准（R-UI-25） |
| 邊界 | 進入欄位不改就離開 | 不出現修改標記 | ui | 參考 |
| 無效輸入 | 行為提示輸入 `"a, ,b"` | 存成 `a`、`b` 兩筆 | ui | 已核准（R-UI-44） |
| 無效輸入 | X 欄貼上文字 | 不改原值，不存成 NaN | 實機 | 已核准（UIP-B4-04） |
| 失敗 | 欄位還沒離開就按存檔 | 先套用再存，存檔內容包含剛輸入的值 | ui | 參考 |

- **常見錯誤**：切換選取時沒有先套用；套用後把畫面整個重畫，游標位置跑掉；中文輸入法組字中就觸發套用。

### 各種類專屬屬性
- **做什麼**：例如 Slider 的最小值、TextArea 的列數。
- **市面工具**：[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html) 可加自訂的動態屬性；[LVGL Pro Editor：編輯器總覽](https://lvgl.io/docs/pro/editor/overview.mdx) 由元件的 API 定義決定設計畫面出現哪些欄位；[Figma：插槽](https://help.figma.com/hc/en-us/articles/38231200344599-Use-slots-to-build-flexible-components-in-Figma)、[Figma：變體](https://help.figma.com/hc/en-us/articles/360056440594-Create-and-use-variants) 把可調項目公開成元件屬性。
- **我們的現況**：有。`UI_KIND_PROP_RULES`、`applyValidatedKindProps`；測試 `designer-kind-props.test.cjs`（B5）。其餘種類原樣存文字。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | Slider 設合法的最小、最大、目前值 | 三個值都存下 | ui | 已核准（UIP-B5-03） |
| 邊界 | 目前值等於最小值、等於最大值 | 照存 | ui | 已核准（UIP-B5-03） |
| 邊界 | 總筆數 95、每頁 10，目前頁填 10、填 11 | 10 照存；11 拒絕並保留原值 | ui | 已核准（UIP-B5-05） |
| 無效輸入 | 最小值填 `"abc"`、最大值小於最小值 | 拒絕，保留原值 | ui | 已核准（UIP-B5-03） |
| 無效輸入 | TextArea 最大列數小於列數 | 拒絕，保留原值 | ui | 已核准（UIP-B5-07） |
| 失敗 | 存成 `.sgendesign` 後重開 | 種類屬性全部保留（現況不符，見缺口清單第 1 項） | rust | 已核准（UIP-B4-13） |

- **常見錯誤**：逐欄驗證，結果同時改最小與最大時被舊值擋住；被拒絕時只還原畫面，沒有告訴使用者原因。

### 樣式與 Tokens
- **做什麼**：用有名字的值（顏色、字級、間距）統一外觀。
- **市面工具**：[Penpot：設計 tokens](https://help.penpot.app/user-guide/design-systems/design-tokens/) 的 token 可參照別的 token、可計算；改名時會問要不要一起改參照，不改就會斷。[Figma：變數模式](https://help.figma.com/hc/en-us/articles/15343816063383-Modes-for-variables) 可匯入匯出標準 JSON。[Qt Widgets Designer：樣式表](https://doc.qt.io/qt-6/designer-stylesheet.html) 直接編輯樣式表並預覽。[FlutterFlow：App Builder](https://docs.flutterflow.io/flutterflow-ui/builder) 有主題設定頁。
- **我們的現況**：沒有。設計出來的元件沒有樣式設定；`color`、`fontSize` 等欄位只存文字，畫布也不畫出來。產品自己的 tokens 是另一件事，見 ui-parameters.md §2.2。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 把主色 token 改成另一色 | 所有使用它的元件一起變；直接填色的元件不變 | ui | 參考 |
| 邊界 | token 參照三層；停用其中一個集合 | 解析到最後的值；停用後依寫明的順序取下一個 | ui | 參考 |
| 無效輸入 | token A 參照 B、B 參照 A | 指出循環，兩者都不套用，畫面不當掉 | ui | 參考 |
| 失敗 | 刪除仍被使用的 token | 元件保留最後的值並標示失聯，或先要求替換 | ui | 參考 |

- **常見錯誤**：匯出時只輸出算好的值，丟掉名稱；token 名稱大小寫不一致而悄悄失效。

### 主題與模式
- **做什麼**：同一設計切換明暗或品牌。
- **市面工具**：[Figma：變數模式](https://help.figma.com/hc/en-us/articles/15343816063383-Modes-for-variables) 最左欄是預設模式；沒有指定模式的物件跟著預設走，指定過的維持自己的。[Penpot：設計 tokens](https://help.penpot.app/user-guide/design-systems/design-tokens/) 多個主題可以同時啟用，但同一組只能選一個。[Unity UI Builder：介面總覽](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/uielements/uibuilder/uib-interface-overview) 的預覽主題只影響編輯器，不影響執行。[Qt Widgets Designer：預覽](https://doc.qt.io/qt-6/designer-preview.html)、[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 可用不同樣式預覽。
- **我們的現況**：沒有。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 從淺色切到深色 | 使用 token 的顏色全部換掉；設計檔內容不變 | ui | 參考 |
| 邊界 | 某個 token 沒有深色值 | 用預設模式的值，並能查出缺哪些 | ui | 參考 |
| 無效輸入 | 設計檔指定不存在的模式 | 退回預設並提示，不讓畫面變成空白 | ui | 參考 |
| 失敗 | 切換途中發生錯誤 | 畫面維持原模式，不出現一半深一半淺 | ui | 參考 |

- **常見錯誤**：「預覽用的主題」被存進產出；只檢查背景，漏掉文字對比。
