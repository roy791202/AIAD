# 元件、變體與插槽

> 元件盤、放置、複製、可重用元件、變體、插槽。

### 元件盤與放置
- **做什麼**：從清單選一種元件放到畫布。
- **市面工具**：[Qt Widgets Designer：版面配置](https://doc.qt.io/qt-6/designer-layouts.html)、[JavaFX Scene Builder：內容面板（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/content-panel.htm) 用拖放並標示落點；[Visual Studio WinForms 設計工具：對齊線](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/walkthrough-arranging-controls-on-windows-forms-using-snaplines) 拖放時就顯示對齊線，也能直接拉出大小。[Android Studio Layout Editor：Layout Editor](https://developer.android.com/studio/views/layout-editor) 的元件盤可搜尋、可加常用。[Unity UI Builder：介面總覽](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/uielements/uibuilder/uib-interface-overview) 雙擊加到選取的旁邊。
- **我們的現況**：部分。點一下就放到 Form（依序位移），沒有拖放落點、搜尋；種類清單在 `UI_BHV_SECTIONS`。測試只檢查字串存在（`test_pd_uidesigner_edit_p1.py`）。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 點 Button | Form 多一個 Button，成為目前選取 | ui | 已核准（R-DSGN-01） |
| 邊界 | 連點同一種十次 | 十個的位置從核准的起點依序位移 | ui | 已核准（R-UI-20） |
| 邊界 | 連點同一種十次 | 十個元件的 id 都不同 | ui | 參考 |
| 無效輸入 | 放置非 UI 種類（例如架構節點） | 拒絕並說明，文件不變 | ui | 參考 |
| 失敗 | Form 縮到最小時放置 | 元件夾在 Form 內且選得到 | ui | 參考 |
| 正常 | 點元件盤的 Form | 選到既有的 Form，不新增第二個 | ui | 參考 |

- **常見錯誤**：用同名或流水號當 id，重開後撞號；放置失敗卻已標成有修改。

### 複製元件
- **做什麼**：產生一個內容相同的新元件。
- **市面工具**：[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html) 按 Ctrl 拖曳即複製，可跨 Form 貼上；[Visual Studio XAML 設計工具／Blend：畫板輔助鍵](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/artboard-modifier-keys-in-blend?view=visualstudio) 用 Alt 拖曳；[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 另有「貼進容器」。
- **我們的現況**：有。Ctrl+D（`duplicateSelectedDesignNode`），名稱加「副本」、位移 16。沒有測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 複製寬 200、有行為提示的 Slider | 新元件寬、提示、種類屬性都相同，id 不同 | ui | 參考 |
| 邊界 | 元件在 Form 右下角時複製 | 副本仍在 Form 內（現況只加位移、不夾，會跑出去） | ui | 參考 |
| 無效輸入 | 選取 Form 時按 Ctrl+D | 不複製，顯示請選子元件 | ui | 參考 |
| 失敗 | 改副本的種類屬性 | 原件不變（沒有共用同一個物件） | ui | 參考 |

- **常見錯誤**：淺複製造成兩個元件共用屬性物件；複製後忘了換 id，存檔時才出錯。

### 可重用元件與實例覆寫
- **做什麼**：一處修改，所有實例一起更新；實例可以有自己的差異。
- **市面工具**：[Figma：實例覆寫](https://help.figma.com/hc/en-us/articles/360039150733-Override-properties-of-a-Component-Instance) 列出能改與不能改的項目（順序、位置、約束不能），換元件時靠圖層名稱對應保留修改。[Sketch：覆寫](https://www.sketch.com/docs/components-and-styles/overrides/) 可單項或整段重設，也能關閉某些覆寫。[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 的範本內部在外層是唯讀。[FlutterFlow：元件](https://docs.flutterflow.io/resources/ui/components/)、[Sketch：元件與樣式](https://www.sketch.com/docs/components-and-styles/)、[Unreal UMG：最佳做法](https://dev.epicgames.com/documentation/en-us/unreal-engine/umg-best-practices-in-unreal-engine) 的共同做法是把常用內容做成可重用元件。
- **我們的現況**：沒有。元件盤有 `Component` 種類，但只存文字屬性，不會展開來源。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 主元件文字改「送出」，實例 A 沒改過、B 改成「確定」 | A 變「送出」，B 仍是「確定」 | ui | 參考 |
| 邊界 | 主元件巢狀三層，改最內層 | 所有層的實例都更新，且只更新一次 | ui | 參考 |
| 無效輸入 | 主元件直接或間接包含自己 | 拒絕並指出循環路徑 | ui | 參考 |
| 失敗 | 刪除仍有實例的主元件 | 先說明影響；實例內容保留且標示來源遺失 | ui | 參考 |

- **常見錯誤**：把整份內容複製進實例，覆寫與繼承分不出來；重設覆寫時連未改的欄位都寫成明確值。

### 變體
- **做什麼**：同一元件的多種狀態或尺寸，用屬性選擇。
- **市面工具**：[Figma：變體](https://help.figma.com/hc/en-us/articles/360056440594-Create-and-use-variants) 左上角是預設變體；兩個變體的屬性組合相同會標衝突，名稱格式錯會標損壞。[Sketch：變體](https://www.sketch.com/docs/components-and-styles/variants/) 會標出不完整、衝突與沒用到的值。[Framer：響應式斷點課程](https://www.framer.com/academy/lessons/making-a-site-responsive-using-agents) 的斷點也以覆寫方式處理差異。
- **我們的現況**：沒有。Button 等有 `variant` 欄位，但只存文字。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | Button 有「大小 × 狀態」四種組合，把狀態換成停用 | 顯示對應組合，實例已改的文字保留 | ui | 參考 |
| 邊界 | 只有一個變體；某個組合不存在 | 前者正常；後者依寫明的規則退回預設並提示 | ui | 參考 |
| 無效輸入 | 兩個變體的屬性值完全相同 | 標成衝突並指出是哪兩個 | ui | 參考 |
| 失敗 | 把已被使用的屬性值改名 | 實例跟著改，或列出受影響的實例；不默默變回預設 | ui | 參考 |

- **常見錯誤**：用清單順序當身分，調整順序後全部錯位；只測預設變體。

### 插槽
- **做什麼**：在可重用元件裡留一塊，讓每個實例放不同內容。
- **市面工具**：[Figma：插槽](https://help.figma.com/hc/en-us/articles/38231200344599-Use-slots-to-build-flexible-components-in-Figma) 可設預設內容、建議數量（超過只警告）、只允許指定元件；「重設」與「清空」是兩件事。[Plasmic：插槽](https://docs.plasmic.app/learn/slots/) 沒覆寫的插槽會繼續跟著預設內容。
- **我們的現況**：沒有。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 卡片插槽預設「空」，實例放兩個按鈕 | 該實例顯示兩個按鈕，其他實例仍是預設 | ui | 參考 |
| 邊界 | 放 0 個與剛好最大數量 | 0 個顯示空插槽而不是預設內容；最大數量不警告 | ui | 參考 |
| 無效輸入 | 放入不允許的元件種類 | 拒絕或警告（先寫明是哪一種），原內容不變 | ui | 參考 |
| 失敗 | 主元件刪掉插槽，但實例已有內容 | 內容保留並提示沒有地方放，不默默刪除 | ui | 參考 |

- **常見錯誤**：把「清空」和「回到預設」做成同一個動作；插槽內元件的 id 在每個實例重複。
