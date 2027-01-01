# 畫布與檢視

> 縮放、平移、尺規、參考線、格線、吸附。規則與標記方式見 [SKILL.md](../SKILL.md)。
> 數值一律以 [ui-parameters.md](../../ai-dev-product-tests/references/ui-parameters.md) §2.3 與確認表 B4 為準，本檔只寫「上限」「下限」，不抄數字。

### 縮放與平移
- **做什麼**：改變看畫布的倍率與位置，不改設計內容。
- **市面工具**：多數工具有「顯示全部」「顯示選取」與 100%：[Figma：縮放與檢視選項](https://help.figma.com/hc/en-us/articles/360041065034-Adjust-your-view-settings-in-the-Editor)、[Sketch：尺規、參考線與格線](https://www.sketch.com/docs/canvas/rulers-guides-grids)、[Visual Studio XAML 設計工具／Blend：XAML 設計工具](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/creating-a-ui-by-using-xaml-designer-in-visual-studio?view=vs-2022)（另外可選滾輪要不要配輔助鍵，見 [Visual Studio XAML 設計工具／Blend：設計工具選項](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/xaml-designer?view=visualstudio)）、[Godot：2D 編輯器](https://docs.godotengine.org/en/stable/tutorials/2d/introduction_to_2d.html)。平移多用空白鍵或中鍵拖曳：[Penpot：工作區基本操作](https://help.penpot.app/user-guide/designing/workspace-basics/)、[Visual Studio XAML 設計工具／Blend：畫板輔助鍵](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/artboard-modifier-keys-in-blend?view=visualstudio)、[Unity UI Builder：介面總覽](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/uielements/uibuilder/uib-interface-overview)。Unity 會提供按鈕找回跑出視野的畫布。
- **我們的現況**：部分。滾輪縮放與中鍵平移有（`app.js` 的 `setDesignZoom`、`wireCanvasMiddleNav`）；沒有倍率顯示、100%、顯示全部，也沒有以游標為中心縮放。測試只有 `designer-drag-zoom.test.cjs`（縮放下的拖曳位移）。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 倍率 1 時往前滾一格 | 倍率加一格；設計檔內容與修改標記不變 | ui | 已核准（R-UI-23） |
| 邊界 | 在上限再放大一格、在下限再縮小一格 | 停在上限、停在下限 | ui | 已核准（R-UI-23） |
| 邊界 | 倍率 1 時滾輪縮放，游標停在元件角落 | 該角落仍在游標下（以游標為中心） | 實機 | 參考 |
| 無效輸入 | 把 NaN、0、負數傳給拖曳換算 | 當成 1，不除以 0、座標不變成 NaN | ui | 已核准（R-DSGN-01） |
| 失敗 | 中鍵平移到一半視窗失去焦點（pointercancel） | 平移結束，之後移動滑鼠畫布不再跟著跑 | ui | 參考 |

- **常見錯誤**：縮放後忘了換算滑鼠位移；把倍率寫進設計檔而產生假的「未保存」；只測整數倍率，漏掉累加 0.1 的浮點誤差。

### 尺規與參考線
- **做什麼**：從尺規拉出參考線，幫忙對齊；不屬於產出的介面。
- **市面工具**：從尺規拖出、拖回刪除是共通做法：[Godot：2D 編輯器](https://docs.godotengine.org/en/stable/tutorials/2d/introduction_to_2d.html)、[Penpot：工作區基本操作](https://help.penpot.app/user-guide/designing/workspace-basics/)（還能直接輸入位置、用 Delete 刪）、[Sketch：尺規、參考線與格線](https://www.sketch.com/docs/canvas/rulers-guides-grids)（點尺規就建立，也能一次清掉同方向的線）。[Axure RP：格線、參考線與吸附](https://docs.axure.com/axure-rp/reference/grid-guides-snapping/) 分「單頁」與「全部頁面」兩種，可鎖定，也能一次產生一組。參考線不會出現在瀏覽器裡的成品。
- **我們的現況**：有。拉出、移動、拖出 Form 或雙擊刪除、存入 `meta.guides`；沒有輸入位置、鎖定、一次清除。測試：`designer-form-guides.test.cjs`（B4-10）；刪除與移動沒有測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 從水平尺規拖到 Form 內放開 | 新增一條水平參考線，位置依格線與吸附規則 | ui | 已核准（R-UI-43） |
| 邊界 | 放開點在 Form 內，但格線進位後會超出 Form 寬 | 夾回 Form 寬，不存超出的值 | ui | 已核准（UIP-B4-10） |
| 邊界 | 把參考線拖到剛好 0 與剛好 Form 高 | 照存，不被當成刪除 | ui | 已核准（R-UI-43） |
| 無效輸入 | 讀入參考線陣列含字串 `"abc"` | 明確拒絕並指出欄位，不靜默丟掉 | rust | 已核准（C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01） |
| 失敗 | 拖曳參考線途中 pointercancel | 線留在合法位置或回到原位，不出現半條線 | ui | 參考 |

- **常見錯誤**：把參考線畫進預覽或產出；Form 縮小後參考線留在 Form 外；拖曳時每動一下就重寫設計檔。

### 格線與吸附
- **做什麼**：移動時自動貼齊格線、其他元件、Form 邊與中線。
- **市面工具**：兩種模式並存：[Visual Studio WinForms 設計工具：設計工具選項](https://learn.microsoft.com/en-us/visualstudio/ide/configure-windows-forms-designer-options?view=visualstudio) 可選「貼齊格線」或「對齊線」；[Visual Studio WinForms 設計工具：對齊線](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/walkthrough-arranging-controls-on-windows-forms-using-snaplines) 說明移動時按 Alt 暫時不吸附，還會對齊文字基線與建議間距。[Figma：對齊、旋轉、位置與尺寸](https://help.figma.com/hc/en-us/articles/360039956914-Adjust-alignment-rotation-position-and-dimensions) 按住 Ctrl 暫停吸附；[Qt Design Studio：2D 檢視](https://doc.qt.io/qtdesignstudio/qtquick-form-editor.html) 可選吸附時是否順便建立錨點。[Penpot：工作區基本操作](https://help.penpot.app/user-guide/designing/workspace-basics/)、[Sketch：尺規、參考線與格線](https://www.sketch.com/docs/canvas/rulers-guides-grids) 在多個元件間提示等距。[Axure RP：格線、參考線與吸附](https://docs.axure.com/axure-rp/reference/grid-guides-snapping/) 預設會貼格線，可以關掉。
- **我們的現況**：部分。最近對齊線優先、沒有才貼格線（`designer-snap.test.cjs`）；沒有暫停吸附的按鍵、等距提示、文字基線。layout 不是 none 時不吸附（UIP-B4-08 延後決定）。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 元件左邊離另一元件左邊在吸附距離內 | 貼齊那條線，並顯示對齊線 | ui | 已核准（R-UI-18） |
| 正常 | 附近沒有對齊線、格線開啟 | 兩軸各自貼到格線 | ui | 已核准（R-UI-18） |
| 邊界 | 距離剛好等於吸附距離、再多 1 | 前者吸附，後者改貼格線 | ui | 已核准（UIP-B4-02） |
| 邊界 | 同時有兩條線在範圍內 | 貼較近的一條 | ui | 已核准（UIP-B4-02） |
| 無效輸入 | 格距設成 1、負數、`"abc"`、超過上限 | 依 R-UI-17 改成規定的值，不拋錯 | ui | 已核准（R-UI-17） |
| 失敗 | 吸附結果會把元件推出 Form | 放開時元件仍在 Form 內 | ui | 已核准（R-UI-20） |
| 正常 | 移動時按住「暫停吸附」鍵 | 位置等於滑鼠位置，不貼任何線 | ui | 參考 |

- **常見錯誤**：吸附距離用畫布單位還是螢幕單位沒講清楚，縮放後手感不同；拿元件自己當對齊對象；顯示的對齊線和實際貼齊的邊不是同一條。
