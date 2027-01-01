# 互動、事件與預覽

> 行為提示、信號與事件、原型流程與狀態、預覽。

### 行為提示與事件連線
- **做什麼**：說明元件做什麼，或把事件接到動作。
- **市面工具**：[Qt Widgets Designer：信號與槽模式](https://doc.qt.io/qt-6/designer-connection-mode.html) 從來源拖到目的，選信號與槽，Esc 放棄，也能接到 Form 本身；[Qt Widgets Designer：使用 .ui 檔](https://doc.qt.io/qt-6/designer-using-a-ui-file.html) 提醒不建議在新程式用名稱自動連接。[Xcode Interface Builder：Interface Builder（Xcode 4 封存文件）](https://developer.apple.com/library/archive/documentation/IDEs/Conceptual/Xcode4TransitionGuide/InterfaceBuilder/InterfaceBuilder.html) 從物件拉到程式碼建立 outlet／action。[Visual Studio WinForms 設計工具：教學](https://learn.microsoft.com/en-us/visualstudio/designers/walkthrough-windows-forms-designer?view=vs-2022) 選多個按鈕可一次產生處理函式。[FlutterFlow：App Builder](https://docs.flutterflow.io/flutterflow-ui/builder) 在屬性面板加動作。
- **我們的現況**：部分。有行為提示、BDD 與 TDD 提示文字（不執行），沒有連線編輯。`commandRef` 等只存文字，沒有檢查是否存在。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 行為提示輸入 `"a, ,b"`；BDD、TDD 提示前後各帶一個空白 | 行為提示存成 `a`、`b` 兩筆；BDD、TDD 提示照輸入的存，空白也保留 | ui | 已核准（R-UI-44） |
| 邊界 | 行為提示全空白、只有逗號 | 存成空清單 | ui | 已核准（R-UI-44） |
| 無效輸入 | 把信號接到參數不相容的動作 | 不能建立，並說明原因 | ui | 參考 |
| 失敗 | 刪除連線的目的元件 | 連線標成失效或一起刪除（先寫明），不留下指向空白的連線 | ui | 參考 |

- **常見錯誤**：用名稱而不是 id 連線，改名就斷；把提示文字當成已經做好的功能。

### 原型、狀態與流程
- **做什麼**：不寫程式就能看到畫面切換與狀態變化。
- **市面工具**：[Figma：原型觸發](https://help.figma.com/hc/en-us/articles/360040035834-Prototype-triggers) 列出點擊、拖曳、停留、按鍵、延遲等觸發。[Penpot：原型](https://help.penpot.app/user-guide/prototyping-testing/prototyping/) 可有多個流程起點。[Sketch：原型](https://www.sketch.com/docs/prototyping/)、[Axure RP：動態面板](https://docs.axure.com/axure-rp/reference/dynamic-panels/) 分別有覆蓋層與同一時間只顯示一個狀態的面板。[Qt Design Studio：States](https://doc.qt.io/qtdesignstudio/quick-states.html) 依順序檢查條件，第一個成立的狀態生效，並以基本狀態為底。[SquareLine Studio：文件首頁](https://docs.squareline.io/docs/squareline/) 有事件與動畫面板。
- **我們的現況**：沒有。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 按鈕點擊接到「畫面 B」，在預覽按一下 | 顯示 B；設計檔不變 | 實機 | 參考 |
| 邊界 | 兩個狀態的條件同時成立 | 依寫明的順序只套用一個 | ui | 參考 |
| 無效輸入 | 流程沒有起點，或動作指向已刪除的畫面 | 預覽前列出問題，不開空白頁 | ui | 參考 |
| 失敗 | A、B 互相自動跳轉且延遲為 0 | 能停止預覽，編輯器不卡住 | 實機 | 參考 |

- **常見錯誤**：離開狀態後沒有還原屬性；在某個狀態編輯時，其實改到基本狀態。

### 預覽
- **做什麼**：用接近成品的樣子查看設計，不改設計。
- **市面工具**：[Qt Widgets Designer：預覽](https://doc.qt.io/qt-6/designer-preview.html) 可用不同樣式與裝置外框預覽；[Avalonia 預覽器：設計期資料](https://docs.avaloniaui.net/docs/guides/implementation-guides/how-to-use-design-time-data) 說明設計期屬性只影響預覽。[LVGL Pro Editor：編輯器總覽](https://lvgl.io/docs/pro/editor/overview.mdx) 用真正的執行核心畫。[Unity UI Builder：介面總覽](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/uielements/uibuilder/uib-interface-overview) 的工具列有預覽互動的開關。[Visual Studio XAML 設計工具／Blend：設計工具選項](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/xaml-designer?view=visualstudio) 可在高倍率時停止畫特效。
- **我們的現況**：有。Build 產生 HTML（`uidesign_build_preview`），Viewer 隱藏工具與 Inspector。測試：`designer-preview-open.test.cjs`、`uidesign_doc.rs` 內的預覽測試。預覽沒有用到 zIndex、Form 尺寸與種類屬性，和畫布不完全相同。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 空白設計與一般設計建置預覽 | 頁面有「非產品 PASS」橫幅，並標示 `product_pass=false` | rust | 已核准（R-M03-03） |
| 邊界 | 只有 Form、標題空白 | 仍有橫幅與預設標題 | rust | 已核准（R-M03-03） |
| 正常 | 元件 x 為 30、寬 200 | 預覽的位置與寬度相同 | rust | 參考 |
| 邊界 | 兩個重疊元件，陣列順序與 zIndex 相反 | 預覽的上下關係和畫布一致（現況依陣列順序） | 實機 | 參考 |
| 無效輸入 | 設計標成 `product_pass: true` | 拒絕，錯誤指出 product_pass，不寫出檔案 | rust | 已核准（R-M03-03） |
| 失敗 | 預覽檔寫入失敗，或瀏覽器打不開 | 顯示原因；打不開時檔案仍在並顯示位置 | ui | 參考 |
| 正常 | 在 Viewer 拖曳元件 | 元件不動，設計不變 | ui | 參考 |

- **常見錯誤**：預覽成功就說功能完成；預覽視窗顯示舊版卻沒有標示；編輯與預覽各有一套畫法，越改越不同。
