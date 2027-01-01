# 選取與變形

> 選取、移動、改大小、旋轉、對齊與分布、層級、群組、鎖定與隱藏。

### 單選與多選
- **做什麼**：決定接下來的操作作用在哪些元件。
- **市面工具**：點選、Shift 加減選、框選是共通做法：[Figma：選取圖層](https://help.figma.com/hc/en-us/articles/360040449873-Select-layers-and-objects)（Ctrl 點選深層、Enter 進入子層、Esc 取消）、[Godot：2D 編輯器](https://docs.godotengine.org/en/stable/tutorials/2d/introduction_to_2d.html)、[Penpot：圖層](https://help.penpot.app/user-guide/designing/layers/)。[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html) 多選後，改屬性會套到所有有同名屬性的元件；[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 則寫明 Inspector 不支援同時編輯多個。疊在下面的元件：[Visual Studio XAML 設計工具／Blend：畫板輔助鍵](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/artboard-modifier-keys-in-blend?view=visualstudio) 用 Alt 逐層點。
- **我們的現況**：部分。只有單選（`designDoc.selection` 存一個 id）；沒有多選、框選、全選、Esc 取消。沒有行為測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 點選 Button | 它成為目前選取 | ui | 已核准（R-DSGN-01） |
| 邊界 | 兩個元件完全重疊，點重疊處 | 選到畫面最上層（zIndex 較大）的那個 | 實機 | 參考 |
| 邊界 | 框選框剛好碰到元件邊緣 | 依事先寫明的規則（碰到就算或完全包住才算），兩種方向結果一致 | ui | 參考 |
| 無效輸入 | 設計檔的 selection 指向不存在的 id | 畫面正常，選取退回 Form 或無選取，不拋錯 | ui | 參考 |
| 失敗 | 選取後刪除該元件 | 選取移到 Form，Inspector 不再寫回已刪除的元件 | ui | 參考 |

- **常見錯誤**：切換選取時，Inspector 還沒離開的欄位寫到新選取的元件上；把「選取改變」當成內容修改。

### 移動與鍵盤微調
- **做什麼**：用拖曳或方向鍵改變位置。
- **市面工具**：方向鍵微調幾乎都有：[Figma：對齊、旋轉、位置與尺寸](https://help.figma.com/hc/en-us/articles/360039956914-Adjust-alignment-rotation-position-and-dimensions)（小步與大步可設定）、[Penpot：工作區基本操作](https://help.penpot.app/user-guide/designing/workspace-basics/)、[Visual Studio XAML 設計工具／Blend：畫板輔助鍵](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/artboard-modifier-keys-in-blend?view=visualstudio)。[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html) 相反：單按方向鍵貼格線，加 Ctrl 才移 1 像素。[Visual Studio WinForms 設計工具：對齊線](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/walkthrough-arranging-controls-on-windows-forms-using-snaplines) 的 Ctrl＋方向鍵會跳到下一個對齊位置。[W3C（標準，不是工具）：WCAG 2.2 拖曳動作](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html) 要求拖曳以外也要有點按就能完成的做法。
- **我們的現況**：部分。拖曳有（`beginDesignDrag`、`designDragOffset`），另可在 Inspector 輸入 X／Y；沒有方向鍵微調。測試：`designer-drag-zoom.test.cjs`。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 倍率 2，滑鼠往右拖 100 | 元件 x 加 50（吸附前） | ui | 已核准（R-DSGN-01） |
| 邊界 | 同一次拖曳中倍率 1 變 2 | 已走的距離保留，之後的移動除以 2 | ui | 已核准（R-DSGN-01） |
| 邊界 | 把比 Form 小的元件拖到 Form 右下角外面放開 | 元件完整留在 Form 內 | ui | 已核准（R-UI-20） |
| 無效輸入 | 只有 1 像素的抖動就放開 | 當成點選，位置與修改標記都不變 | ui | 參考 |
| 失敗 | 拖曳中視窗失去焦點 | 拖曳結束在最後的合法位置，下一次移動滑鼠不再拖 | ui | 參考 |
| 正常 | 選取後按右方向鍵一次、按住 Shift 再按一次 | 移動一小步、一大步，各為一筆可復原的修改 | ui | 參考 |

- **常見錯誤**：用放開點而不是位移量算位置，抓住元件中間時會跳一下；夾在 Form 內之前先吸附，結果又被推出界。

### 改變大小
- **做什麼**：用角或邊的控制點、或輸入寬高。
- **市面工具**：拖控制點改大小：[Qt Widgets Designer：元件編輯模式](https://doc.qt.io/qt-6/designer-widget-mode.html)（四角與四邊中點）、[Visual Studio XAML 設計工具／Blend：XAML 設計工具](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/creating-a-ui-by-using-xaml-designer-in-visual-studio?view=vs-2022)。輔助鍵：[Qt Design Studio：2D 檢視](https://doc.qt.io/qtdesignstudio/qtquick-form-editor.html) 用 Shift 維持比例、Alt 從中心；[Penpot：圖層](https://help.penpot.app/user-guide/designing/layers/) 相同。[Visual Studio WinForms 設計工具：版面選項](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/layout) 說明最小與最大尺寸永遠有效。[Figma：對齊、旋轉、位置與尺寸](https://help.figma.com/hc/en-us/articles/360039956914-Adjust-alignment-rotation-position-and-dimensions) 的欄位可以輸入算式。
- **我們的現況**：部分。只能在 Inspector 輸入 W／H 或選 Form 尺寸；沒有控制點、維持比例。Form 尺寸有測試（`designer-form-guides.test.cjs`），一般元件的最小寬高沒有行為測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 元件 W 改成 200 | 寬變 200（套用時也會跑吸附，X、Y 可能改變，不在這裡斷言） | ui | 已核准（R-UI-21） |
| 邊界 | W 輸入下限、下限－1 | 照存、改成下限 | ui | 已核准（R-UI-21） |
| 邊界 | Form 寬輸入下限－1 與上限＋1 | 不可低於下限、不可超過上限 | ui | 已核准（R-UI-19） |
| 無效輸入 | W 清成空白 | 不改，保留原值 | ui | 已核准（R-UI-21） |
| 失敗 | Form 縮小後子元件在外面 | 子元件夾回 Form 內 | ui | 已核准（R-UI-19） |
| 正常 | 拖右下角控制點並按住 Shift | 寬高同比例改變 | ui | 參考 |
| 邊界 | 從左上角往右下拖過對角 | 尺寸停在下限，元件不翻面、位置不亂跳 | ui | 參考 |

- **常見錯誤**：從左或上改大小時忘了同時改 x／y；先算比例再夾下限，結果比例跑掉。

### 對齊、分布與層級
- **做什麼**：把選取的元件排整齊，或改變誰蓋住誰。
- **市面工具**：[Figma：對齊、旋轉、位置與尺寸](https://help.figma.com/hc/en-us/articles/360039956914-Adjust-alignment-rotation-position-and-dimensions)：單選對齊父層，多選互相對齊；分布時最外側不動。[Axure RP：整理元件](https://docs.axure.com/axure-rp/reference/organizing-widgets/) 寫明對齊至少兩個、分布至少三個。[Figma：智慧選取](https://help.figma.com/hc/en-us/articles/360040450233-Arrange-layers-with-Smart-selection) 可拖把手改等距。層級：[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 有最上、最下、上移、下移；[Qt Design Studio：Navigator](https://doc.qt.io/qtdesignstudio/qtquick-navigator.html) 用樹狀清單拖曳。[Visual Studio WinForms 設計工具：版面選項](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/layout) 提醒層級也會影響停靠順序。
- **我們的現況**：部分。六種對齊只對 Form（工具列 `uidesign.align.*`）；沒有多選對齊與分布；層級只有加 1／減 1。沒有行為測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 按「對齊右」 | 元件右邊等於 Form 右邊 | ui | 參考 |
| 邊界 | 元件比 Form 寬時按「水平置中」 | x 為 0，不變成負數 | ui | 參考 |
| 正常 | zIndex 為 3 時按「上移層級」一次 | zIndex 變成 4 | ui | 已核准（R-UI-22） |
| 邊界 | zIndex 為 0 或沒有值時按上移 | 依 R-UI-22 先當成 1 再加 | ui | 已核准（R-UI-22） |
| 無效輸入 | 選到 Form 或沒有選取時按對齊 | 不改任何元件，顯示請先選子元件 | ui | 參考 |
| 失敗 | 三個元件總寬大於最外側距離時做分布 | 依事先寫明的規則重疊或拒絕，不產生 NaN | ui | 參考 |

- **常見錯誤**：對齊後又跑一次吸附，把元件移走；置中得到小數座標卻只在整數情況測試；兩個元件 zIndex 相同時順序不固定。

### 群組、鎖定、隱藏與元件樹
- **做什麼**：一起操作多個元件，避免誤改，並從清單找到被蓋住的元件。
- **市面工具**：[Godot：2D 編輯器](https://docs.godotengine.org/en/stable/tutorials/2d/introduction_to_2d.html)、[Penpot：圖層](https://help.penpot.app/user-guide/designing/layers/)、[Qt Design Studio：Navigator](https://doc.qt.io/qtdesignstudio/qtquick-navigator.html)、[Axure RP：整理元件](https://docs.axure.com/axure-rp/reference/organizing-widgets/) 都有鎖定與隱藏，但鎖定後能不能改屬性不同：Penpot 鎖畫布仍可改屬性，Qt Design Studio 連屬性都不能改。[JavaFX Scene Builder：選單（2.0 文件）](https://docs.oracle.com/javase/8/scene-builder-2/user-guide/menu-bar.htm) 可以把選取包進容器再拆開。[Visual Studio XAML 設計工具／Blend：XAML 設計工具](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/creating-a-ui-by-using-xaml-designer-in-visual-studio?view=vs-2022) 用文件大綱顯示階層。
- **我們的現況**：沒有。沒有群組、鎖定、隱藏，也沒有元件樹；節點一律直接放在 Form 下。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 鎖定 Button 後在畫布拖它 | 位置不變，仍能從清單選到並解鎖 | ui | 參考 |
| 邊界 | 群組只有一個元件，或群組裡再有群組 | 可建立或明確拒絕；解散後元件的絕對位置不變 | ui | 參考 |
| 無效輸入 | 把父元件拖進自己的子元件 | 拒絕，樹不變 | ui | 參考 |
| 失敗 | 存檔後重開 | 鎖定與隱藏狀態照存，或明確說明不保存 | rust | 參考 |

- **常見錯誤**：沒寫明「隱藏」只影響編輯畫面，還是成品也看不到（Axure 是後者）；解散群組時沒有換算座標；刪除群組只刪外層，留下孤兒。
