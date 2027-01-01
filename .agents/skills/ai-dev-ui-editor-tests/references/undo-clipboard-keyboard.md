# 復原、剪貼簿、快速鍵與無障礙

> Undo 的範圍與交易邊界是**待決策**（G02，R-UI-28），相關案例都不可斷言。

### 復原與重做
- **做什麼**：撤回上一個動作，並能再做一次。
- **市面工具**：[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 的復原包含樣式、階層與選取，開新檔會清掉前一份的紀錄。[FlutterFlow：工具列](https://docs.flutterflow.io/flutterflow-ui/toolbar/) 右鍵可看變更清單並跳到某一步。[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html)、[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 有復原與重做；[Cambalache（GTK）：1.0 公告](https://discourse.gnome.org/t/cambalache-s-first-major-milestone/34425) 在 1.0 公告列出復原與重做。
- **我們的現況**：部分。只有「清空文件」能復原與重做（`uidesign_recovery.js`，沒有測試）；移動、改屬性、刪除都不能復原。主畫面的 Ctrl+Z 走另一套選取紀錄，不是設計內容。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 清空文件、確認、按復原 | 節點、尺寸、參考線、選取全部回到清空前 | ui | 參考 |
| 正常 | 移動元件後復原、再重做 | 回到原位、再回到新位置 | ui | 參考 |
| 邊界 | 沒有可復原的內容時按復原 | 按鈕停用，或說明沒有可復原，內容不變 | ui | 參考 |
| 邊界 | 一次拖曳產生上百個移動事件 | 只算一筆復原 | ui | 參考 |
| 無效輸入 | 清空後又改了內容，再按復原 | 拒絕（內容已變），不蓋掉新修改 | ui | 參考 |
| 失敗 | 復原途中畫面更新失敗 | 資料不遺失，可再試一次並說明原因 | ui | 參考 |

- **常見錯誤**：復原後修改標記沒有回到正確狀態；復原紀錄跨到另一個專案；每輸入一個字就是一筆。

### 剪貼簿
- **做什麼**：複製、剪下、貼上元件或屬性。
- **市面工具**：[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 貼上的是可讀文字，可與文字檔互通，父層已刪除時貼到最上層。[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 選到文字欄位時，剪貼簿改作用在文字。[Penpot：圖層](https://help.penpot.app/user-guide/designing/layers/) 可以只複製屬性再貼到別的圖層。[Visual Studio WinForms 設計工具：教學](https://learn.microsoft.com/en-us/visualstudio/designers/walkthrough-windows-forms-designer?view=vs-2022) 可一次複製多個按鈕。
- **我們的現況**：沒有。只有 Ctrl+D 複製（見 components-variants.md）。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 複製 Button，貼上兩次 | 多兩個元件，id 都不同，位置錯開 | ui | 參考 |
| 邊界 | 複製後原件被刪再貼上 | 仍能貼出，內容是複製當時的 | ui | 參考 |
| 無效輸入 | 剪貼簿是一般文字或壞掉的資料 | 不改設計，說明無法貼上 | ui | 參考 |
| 失敗 | 剪下後貼上失敗 | 原件還在，或可復原 | ui | 參考 |

- **常見錯誤**：貼上時沿用原 id；貼上外部內容沒有檢查種類與大小；焦點在輸入框時刪掉整個元件。

### 快速鍵
- **做什麼**：用鍵盤完成常用動作。
- **市面工具**：[FlutterFlow：工具列](https://docs.flutterflow.io/flutterflow-ui/toolbar/) 有命令面板；[Visual Studio XAML 設計工具／Blend：畫板輔助鍵](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/artboard-modifier-keys-in-blend?view=visualstudio) 列出沒有選單對應的輔助鍵；[Godot：2D 編輯器](https://docs.godotengine.org/en/stable/tutorials/2d/introduction_to_2d.html) 每個工具一個單鍵。[Figma：用鍵盤操作](https://help.figma.com/hc/en-us/articles/360040328653-Use-Figma-products-with-a-keyboard) 用方向鍵與 Tab 移動與選取，並說明哪些動作仍需要滑鼠。
- **我們的現況**：部分。Delete／Backspace 刪除、Ctrl+D 複製；輸入中不觸發。沒有測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 畫布有焦點、選取 Button 時按 Delete | 刪除它，選取移到 Form | ui | 參考 |
| 邊界 | 焦點在 Inspector 輸入框時按 Backspace | 只刪文字，元件還在 | ui | 參考 |
| 無效輸入 | 選取 Form 時按 Delete | 不刪除，說明 Form 不可刪 | ui | 參考 |
| 失敗 | 確認對話框開著時按 Delete | 不刪除背後的元件 | ui | 參考 |

- **常見錯誤**：只用按鍵名稱判斷，換鍵盤配置就失效；設計視窗隱藏時快速鍵還在作用；Ctrl+Z 被另一個面板接走。

### 無障礙與焦點順序
- **做什麼**：編輯器自己能用鍵盤操作；設計出來的介面也能設定 Tab 順序與標籤。
- **市面工具**：[Qt Widgets Designer：Tab 順序模式](https://doc.qt.io/qt-6/designer-tab-order.html) 依序點號碼設定 Tab 順序；[Qt Widgets Designer：夥伴模式](https://doc.qt.io/qt-6/designer-buddy-mode.html) 把標籤接到輸入欄。[Godot：鍵盤與焦點](https://docs.godotengine.org/en/stable/tutorials/ui/gui_navigation.html) 可指定四個方向與前後的焦點，沒指定就由引擎猜，複雜版面常猜錯。[Android Studio Layout Editor：Layout Editor](https://developer.android.com/studio/views/layout-editor) 提供色覺與字級檢查。[W3C（標準，不是工具）：WCAG 2.2 拖曳動作](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html) 要求拖曳有替代做法。
- **我們的現況**：部分。尺規與按鈕有名稱；元件是原生按鈕，可用 Tab 走到、用 Enter 選取，但選取後畫布重畫，焦點掉回 BODY；種類屬性裡沒有通用的 Tab 順序設定。沒有測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 只用鍵盤放置、選取、移動、改名一個元件 | 全部做得到，焦點看得見 | 實機 | 參考 |
| 邊界 | 元件有 0 個、1 個、50 個 | Tab 依寫明的順序走訪，走得出畫布 | 實機 | 參考 |
| 無效輸入 | 兩個元件設成同一個 Tab 順序 | 指出重複，或用寫明的規則決定先後 | ui | 參考 |
| 失敗 | 刪除目前有焦點的元件 | 焦點移到下一個合理位置，不掉回頁面開頭 | 實機 | 參考 |

- **常見錯誤**：只加 aria 文字而沒有鍵盤操作；選取只用顏色表示；把視覺順序當成 Tab 順序。
