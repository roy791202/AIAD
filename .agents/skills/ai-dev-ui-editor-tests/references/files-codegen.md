# 檔案、保存與復原、匯入匯出、產生程式碼

> 保存與離開提示的規則屬 M04，見 [m04-documents-history.md](../../ai-dev-product-tests/references/m04-documents-history.md)。檔案身分（G01）未決的部分不斷言。

### 存檔與讀回
- **做什麼**：把設計寫進檔案，重開後完全相同。
- **市面工具**：[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 未保存時檔名加星號；檔案語法錯誤就不能存；外部改了檔案會警告。[Qt Widgets Designer：使用 .ui 檔](https://doc.qt.io/qt-6/designer-using-a-ui-file.html) 的 `.ui` 是 XML，可在編譯或執行時使用。[Cambalache（GTK）：1.0 公告](https://discourse.gnome.org/t/cambalache-s-first-major-milestone/34425) 以專案管理多種介面檔。[Lunacy：文件首頁](https://lunacy.docs.icons8.com/) 有公開說明的自有格式。
- **我們的現況**：部分。`.sgendesign` 有嚴格的讀檔檢查（`uidesign_doc.rs`、`tests/phase1_design_roundtrip.rs`）與存檔前比對（`scene-files.test.cjs`）。現況：種類屬性在 `.sgendesign` 與 `.ess` 都不會保存，讀 `.ess` 後直接存 `.sgendesign` 會因格式名稱被拒（依程式讀出，未在實機重現）。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 設格距、Form 尺寸、參考線與種類屬性，存成 `.sgendesign` 再重開 | 全部相同 | 實機 | 已核准（R-UI-27） |
| 正常 | 讀 `.ess` 後存成 `.sgendesign` | 存檔成功，格式名稱改寫 | ui | 已核准（UIP-B4-13） |
| 邊界 | 格距為 0（關閉）、參考線為空清單 | 照存，不變成預設值 | rust | 已核准（C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01） |
| 無效輸入 | 檔案有未知欄位、重複欄位、錯誤型別 | 拒絕並指出位置，不回傳部分設計 | rust | 已核准（C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01） |
| 無效輸入 | `.ess` 內的 product_pass 是 true | 讀進來是 false（現況不符：讀成 true） | ui | 已核准（R-UI-26） |
| 失敗 | 離開提示選「保存」，但寫入失敗 | 不關閉也不切換；修改與未保存標記都保留，持續顯示原因 | ui | 已核准（R-M04-03） |

- **常見錯誤**：只比對「存檔成功」訊息；存完不重讀；浮點數與順序改變造成假差異。

### 外部修改、備份與版本
- **做什麼**：檔案在別處被改時不互相蓋掉，並能回到先前版本。
- **市面工具**：[Figma：版本紀錄](https://help.figma.com/hc/en-us/articles/360038006754-View-a-file-s-version-history) 定時留存檔點，還原不會刪掉目前內容。[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 可還原到上次保存。[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 在檔案被外部改動時提示。[Penpot：工作區基本操作](https://help.penpot.app/user-guide/designing/workspace-basics/) 自動保存版本並可釘選。[FlutterFlow：工具列](https://docs.flutterflow.io/flutterflow-ui/toolbar/) 有分支與版本控制。
- **我們的現況**：部分。存檔前發現檔案不同會詢問，並可先備份；草稿在重開後回來（`scene-files.test.cjs`、`unsaved-changes.test.cjs`）。沒有版本清單。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 開啟後沒人改過，直接存 | 不詢問，直接寫入 | ui | 參考 |
| 邊界 | 詢問期間檔案又被改一次 | 再問一次，不用舊的同意覆蓋新內容 | ui | 參考 |
| 無效輸入 | 草稿屬於另一個專案 | 不套用，不顯示成目前內容 | ui | 參考 |
| 失敗 | 備份檔寫不進去 | 不覆蓋原檔，說明原因 | rust | 參考 |

- **常見錯誤**：只比對修改時間；自動保存把壞掉的內容蓋掉好的檔案；兩個視窗各自認為自己是最新。

### 匯入與匯出
- **做什麼**：與其他格式互換，或輸出圖片。
- **市面工具**：[wxFormBuilder：專案頁](https://github.com/wxFormBuilder/wxFormBuilder) 可匯入匯出 XRC。[Cambalache（GTK）：0.8.0 公告](https://blogs.gnome.org/xjuan/2021/12/09/cambalache-0-8-0-released/) 匯入時列出不支援的內容。[Figma：匯出格式](https://help.figma.com/hc/en-us/articles/13402894554519-Export-formats-and-settings-for-static-designs) 可輸出 PNG、JPG、SVG、PDF，並說明 SVG 與 PDF 只有 1 倍。[Qt Design Studio：產品頁](https://www.qt.io/design/ui-design-tools) 有從 Figma 匯入的外掛。
- **我們的現況**：部分。讀寫 `.esui`、`.ess`、`.sgendesign`；沒有圖片匯出與其他工具的格式。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 讀 `.esui` 再存回 | 節點、順序、提示不變 | ui | 參考 |
| 邊界 | 檔案沒有 Form 節點 | 補一個預設 Form，並保留其他 UI 節點 | ui | 已核准（R-UI-45） |
| 無效輸入 | 檔案含非 UI 種類的節點 | 只留 UI 節點 | ui | 已核准（R-UI-45） |
| 失敗 | 讀到一半失敗 | 目前開著的設計完全不變 | ui | 參考 |

- **常見錯誤**：靜默丟掉不支援的內容；匯出覆蓋同名檔而沒有問；匯入後 id 重新產生，引用全部失效。

### 產生程式碼
- **做什麼**：由設計產生可執行的介面程式。
- **市面工具**：[wxFormBuilder：專案頁](https://github.com/wxFormBuilder/wxFormBuilder) 產生 C++、Python、Lua、PHP。[SquareLine Studio：文件首頁](https://docs.squareline.io/docs/squareline/) 匯出 C 或 Python。[Qt Widgets Designer：預覽](https://doc.qt.io/qt-6/designer-preview.html) 可直接看產生的程式。[Visual Studio WinForms 設計工具：設計工具選項](https://learn.microsoft.com/en-us/visualstudio/ide/configure-windows-forms-designer-options?view=visualstudio) 改名時可同步更新引用。[FlutterFlow：工具列](https://docs.flutterflow.io/flutterflow-ui/toolbar/) 有錯誤時下載前先警告。[JavaFX Scene Builder：產品頁](https://gluonhq.com/products/scene-builder/) 產生 FXML，把畫面與邏輯分開。[wxFormBuilder：發行頁](https://github.com/wxFormBuilder/wxFormBuilder/releases) 顯示最近一版是 2024 年。
- **我們的現況**：沒有。只有溝通用的預覽 HTML，不是產品程式；不可拿來當程式產生的驗收。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 同一份設計產生兩次 | 兩次輸出完全相同 | rust | 參考 |
| 邊界 | 元件名稱含中文、空白、保留字、重複 | 產生合法且唯一的識別字，並能對回原元件 | rust | 參考 |
| 無效輸入 | 設計含不支援的元件 | 列出是哪個元件，不產生半套程式 | rust | 參考 |
| 失敗 | 使用者改過產生的檔案後再產生 | 不蓋掉手寫部分，或先備份並說明 | rust | 參考 |

- **常見錯誤**：輸出含時間或隨機 id，每次都不同；把使用者文字直接串進程式碼；產生成功就當成編譯通過。
