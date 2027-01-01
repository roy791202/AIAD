# 版面與響應式

> 容器版面、停靠與約束、斷點與不同尺寸。Form 的 layout 欄位目前**延後決定**（UIP-B4-08），相關案例都不可斷言。

### 容器版面（水平、垂直、格狀）
- **做什麼**：由容器決定子元件的位置與大小。
- **市面工具**：放進容器後，子元件就不能自由擺：[Qt Widgets Designer：版面配置](https://doc.qt.io/qt-6/designer-layouts.html)、[Godot：容器](https://docs.godotengine.org/en/stable/tutorials/ui/gui_containers.html)（手動改的位置會被忽略或還原）。[Qt Widgets Designer：版面配置](https://doc.qt.io/qt-6/designer-layouts.html) 可巢狀、可拆除（Break），插入時顯示落點。[Figma：自動版面](https://help.figma.com/hc/en-us/articles/360040451373-Guide-to-auto-layout-in-Figma) 每軸有「包住內容、填滿、固定」三種，還可讓單一子元件脫離流程。[Sketch：Frames](https://www.sketch.com/docs/designing/frames/) 的 Fit／Fill 類似。[Visual Studio WinForms 設計工具：版面選項](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/layout) 有流動與表格兩種容器。
- **我們的現況**：部分。Form 可選 none／hbox／vbox／grid（`#desLayoutMode`，只換 CSS class），非 none 時不能拖曳；沒有間距、內距、巢狀容器。測試只檢查字串存在（`test_pd_uidesigner_edit_p2.py`）。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | Form 有三個按鈕，layout 從 none 改成 vbox | 三個按鈕由上到下排列，互不重疊 | 實機 | 參考 |
| 邊界 | 容器沒有子元件、只有一個子元件 | 不出錯；一個子元件時不留多餘間距 | ui | 參考 |
| 邊界 | vbox 改回 none | 元件回到原本的 x／y，或明確說明採用排好的位置 | ui | 參考 |
| 無效輸入 | 設計檔的 layout 是未知文字 | 當成 none 或拒絕讀檔，並說明；不默默改寫檔案 | ui | 參考 |
| 失敗 | 子元件總高大於容器 | 依事先寫明的規則捲動、溢出或縮小，內容不被默默裁掉 | 實機 | 參考 |

- **常見錯誤**：編輯器用一套排法、預覽與產出用另一套；切換版面時丟掉原座標；「填滿」放進「包住內容」的父層造成循環。

### 停靠、錨點與約束
- **做什麼**：父層改變大小時，決定子元件怎麼跟著變。
- **市面工具**：[Visual Studio WinForms 設計工具：版面選項](https://learn.microsoft.com/en-us/dotnet/desktop/winforms/controls/layout) 的 Anchor 保持與邊的距離、Dock 貼滿一側且受層級影響。[Godot：尺寸與錨點](https://docs.godotengine.org/en/stable/tutorials/ui/size_and_anchors.html) 用 0 到 1 的錨點加像素位移。[Figma：約束](https://help.figma.com/hc/en-us/articles/360039957734-Apply-constraints-to-define-how-layers-resize) 預設貼左上，按住 Ctrl 改大小可暫不套用。[Android Studio Layout Editor：ConstraintLayout](https://developer.android.com/develop/ui/views/layout/constraint-layout) 每個元件至少要一個水平與一個垂直約束，少了編輯器會標錯，執行時沒有約束的那一軸會回到 0。[Xcode Interface Builder：Auto Layout 錯誤類型（封存文件）](https://developer.apple.com/library/archive/documentation/UserExperience/Conceptual/AutolayoutPG/TypesofErrors.html) 把錯誤分成無解、有多解、邏輯錯三類。
- **我們的現況**：沒有。元件只有絕對座標。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 按鈕貼右下、各留 20；父層 400×300 改成 600×500 | 按鈕仍離右、下各 20 | ui | 參考 |
| 邊界 | 左右都貼，父層縮到比兩側留白還窄 | 寬度停在下限，不變負數 | ui | 參考 |
| 無效輸入 | 同一軸設定互相衝突的約束 | 指出衝突的元件與約束，不隨機挑一個 | ui | 參考 |
| 失敗 | 約束指向已刪除的元件 | 標示失效並保留可修復的資訊，存檔與重開不崩潰 | rust | 參考 |

- **常見錯誤**：只在原尺寸看起來正確就算通過；缺約束時編輯畫面與執行結果不同卻沒有提示。

### 斷點與多種尺寸
- **做什麼**：同一個畫面在不同寬度有不同版面，並能逐一檢查。
- **市面工具**：[Axure RP：自適應檢視](https://docs.axure.com/axure-rp/reference/adaptive-views/) 由父檢視往子檢視繼承，子檢視改過的屬性不再跟父檢視走，但文字與互動是共用的。[Framer：響應式斷點課程](https://www.framer.com/academy/lessons/making-a-site-responsive-using-agents) 以主要斷點往下套用，較小的斷點各自覆寫。[FlutterFlow：響應式版面](https://docs.flutterflow.io/concepts/layouts/responsive) 可依尺寸給不同的值或隱藏元件。[Android Studio Layout Editor：Layout Editor](https://developer.android.com/studio/views/layout-editor) 可同時看多種裝置、字級與色覺模擬。[Unreal UMG：依裝置縮放](https://dev.epicgames.com/documentation/unreal-engine/scaling-ui-for-different-devices-in-unreal-engine) 用曲線決定縮放倍率。[Qt Design Studio：2D 檢視](https://doc.qt.io/qtdesignstudio/qtquick-form-editor.html) 可暫時改尺寸預覽而不寫入檔案。
- **我們的現況**：沒有。一份設計只有一個 Form 尺寸；有常用尺寸選單，但不是斷點。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 主要斷點按鈕寬 200，手機斷點改成 100，再把主要斷點改成 240 | 主要 240、手機仍 100（已覆寫的不跟） | ui | 參考 |
| 邊界 | 寬度剛好等於斷點、少 1 | 依事先寫明的規則落在唯一一個斷點 | ui | 參考 |
| 無效輸入 | 兩個斷點設成同一寬度 | 拒絕並說明 | ui | 參考 |
| 失敗 | 刪除一個有覆寫的斷點 | 先提示會失去哪些覆寫；取消時內容不變 | ui | 參考 |

- **常見錯誤**：斷點邊界兩邊都符合或都不符合；測試只看首頁寬度；「暫時預覽」的尺寸被存進設計檔。
