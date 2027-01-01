# 文字與素材

> 文字內容、溢出、字型、在地化、圖片與圖示。

### 文字內容與溢出
- **做什麼**：在元件上輸入文字，並決定放不下時怎麼辦。
- **市面工具**：就地編輯：[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html)（雙擊或 F2）、[JavaFX Scene Builder：內容面板（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/content-panel.htm)、[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html)（Shift+Enter 換行、Esc 還原）。[Android Studio Layout Editor：偽語系](https://developer.android.com/guide/topics/resources/pseudolocales)、[Godot：偽在地化](https://docs.godotengine.org/en/stable/tutorials/i18n/pseudolocalization.html) 用加長與反向的假文字，提早找出放不下與寫死的字串。
- **我們的現況**：部分。文字只能在 Inspector 輸入；畫布顯示種類與名稱，不畫真正的文字。畫布輸出有跳脫（`escapeHtml`），沒有測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | Label 文字輸入「你好」並存檔重開 | 內容逐字相同 | rust | 參考 |
| 邊界 | 空字串、一千字、含換行與表情符號 | 都能存讀；畫布不被撐破 | ui | 參考 |
| 無效輸入 | 名稱輸入 `<b>x</b>` | 畫布與預覽都顯示原字，不變成粗體、不執行 | ui | 參考 |
| 失敗 | 文字比元件寬 | 依寫明的規則截斷、換行或加大，並看得出被截斷 | 實機 | 參考 |

- **常見錯誤**：只測英文；用字元數估寬度；把使用者文字直接串進 HTML。

### 字型
- **做什麼**：選擇字型，缺少時提示並替換。
- **市面工具**：[Figma：缺字型提示](https://help.figma.com/hc/en-us/articles/360039956994-Missing-font-alert-in-Figma-Design) 缺字型時在側欄提示，替換會影響所有協作者，所以先存一個版本。[Penpot：設計 tokens](https://help.penpot.app/user-guide/design-systems/design-tokens/) 標示缺字型。[Android Studio Layout Editor：Layout Editor](https://developer.android.com/studio/views/layout-editor) 可把字型加進專案或執行時下載。
- **我們的現況**：沒有。`fontRef` 只存文字，沒有字型清單與缺字型提示。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 選已安裝的字型 | 預覽使用該字型 | 實機 | 參考 |
| 邊界 | 字型名稱含中文或空白 | 可選、可存、重開後相同 | ui | 參考 |
| 無效輸入 | 設計檔指定沒有安裝的字型 | 提示缺少哪一個，顯示替代字型，原名稱保留在檔案 | ui | 參考 |
| 失敗 | 替換字型途中取消 | 所有元件維持原字型 | ui | 參考 |

- **常見錯誤**：存檔時把缺少的字型名稱換成替代字型；不同電腦算出的文字寬度不同，截圖比對全失敗。

### 圖片與圖示資源
- **做什麼**：引用素材檔，並處理遺失與搬移。
- **市面工具**：[Qt Widgets Designer：資源檔](https://doc.qt.io/qt-6/designer-resources.html) 用資源檔管理，檔案必須在資源檔所在資料夾或其下。[Qt Design Studio：產品頁](https://www.qt.io/design/ui-design-tools) 可從外部設計工具匯入。[Cambalache（GTK）：0.8.0 公告](https://blogs.gnome.org/xjuan/2021/12/09/cambalache-0-8-0-released/) 匯入時列出不支援的項目，並輸出到不同檔名以免覆蓋。
- **我們的現況**：部分。Image、Icon 有 `assetId`、`placeholderAssetId` 等文字欄位；沒有挑選器、縮圖與遺失檢查。素材規則屬 M05，見 [m05-assets.md](../../ai-dev-product-tests/references/m05-assets.md)。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | Image 指定存在的素材 | 畫布顯示縮圖，檔案只存引用 | 實機 | 參考 |
| 邊界 | 0 位元組的圖、極大的圖 | 顯示無法讀取或縮圖，不卡住畫面 | 實機 | 參考 |
| 無效輸入 | 素材 id 不存在、路徑指到專案外 | 標示遺失或拒絕，不讀取專案外的檔案 | rust | 參考 |
| 失敗 | 編輯途中素材檔被刪 | 顯示替代圖並保留引用，放回檔案後恢復 | 實機 | 參考 |

- **常見錯誤**：存絕對路徑；找不到素材就把引用清空；同名檔當成同一個素材。
