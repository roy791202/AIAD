# 大型文件與效能

> 大量元件時的操作速度、記憶體與上限。沒有核准的時間或數量目標，所以**不可寫出秒數斷言**；只有讀檔的資源上限已經有測試。

### 大量元件的編輯
- **做什麼**：元件很多時仍能選取、拖曳、捲動。
- **市面工具**：[Figma：記憶體用量](https://help.figma.com/hc/en-us/articles/360040528173-Reduce-memory-usage-in-files) 每個分頁約有 2 GB 限制，接近時警告，滿了就鎖住檔案並提供復原模式；隱藏圖層與大量變體也佔記憶體。[Unreal UMG：最佳做法](https://dev.epicgames.com/documentation/en-us/unreal-engine/umg-best-practices-in-unreal-engine) 建議用快取與事件更新，少用每格重算。[Visual Studio WinForms 設計工具：設計工具選項](https://learn.microsoft.com/en-us/visualstudio/ide/configure-windows-forms-designer-options?view=visualstudio) 允許調長設計工具的等待時間。[Visual Studio XAML 設計工具／Blend：XAML 設計工具](https://learn.microsoft.com/en-us/visualstudio/xaml-tools/creating-a-ui-by-using-xaml-designer-in-visual-studio?view=vs-2022) 可停用專案程式碼，讓設計畫面載得起來。
- **我們的現況**：部分。每次修改重畫整個畫布，沒有只畫可見範圍，也沒有量測。沒有測試。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 500 個元件時拖曳一個 | 只有它移動，其他元件的資料不變 | ui | 參考 |
| 邊界 | 1 個與 5000 個元件 | 都能開啟；記錄時間當基準，先不判 PASS／FAIL | 實機 | 參考 |
| 無效輸入 | 5000 個元件全部同座標 | 仍能逐一選到（靠清單或逐層點選） | 實機 | 參考 |
| 失敗 | 重畫時拋出例外 | 資料沒有損壞，仍可存檔，說明原因 | ui | 參考 |

- **常見錯誤**：在一台快的電腦上量一次就定標準；量測時視窗在背景；只測放置，不測刪除與存檔。

### 讀檔上限與損壞檔案
- **做什麼**：太大或損壞的檔案要明確拒絕，不讓程式當掉。
- **市面工具**：[Figma：記憶體用量](https://help.figma.com/hc/en-us/articles/360040528173-Reduce-memory-usage-in-files) 滿載時仍可進入復原模式處理。[Unity UI Builder：附錄（套件 1.0 文件）](https://docs.unity3d.com/Packages/com.unity.ui.builder@1.0/manual/uib-appendix.html) 語法錯誤時不允許存檔。[Unity UI Builder：介面總覽](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/uielements/uibuilder/uib-interface-overview) 以獨立窗格顯示產生的文字，方便查錯。
- **我們的現況**：有。位元組、深度、節點數、字串長度的上限在 `uidesign_doc.rs`，測試 `tests/phase1_design_roundtrip.rs`（c1_21 到 c1_24、r01 到 r10）。這些上限來自 C1 保存契約；實際數值只看該檔。注意：介面按「開啟」「存檔」時是否都走這一套檢查，要另外在 command 層測。
- **案例**：

| 類別 | 輸入 | 預期 | 層 | 依據 |
|---|---|---|---|---|
| 正常 | 一般大小的設計存成 `.sgendesign` 再讀 | 格距、Form 尺寸、參考線、種類屬性都保留（種類屬性現況不符） | rust | 已核准（R-UI-27） |
| 邊界 | 剛好等於上限、上限＋1 | 前者接受；後者以明確的資源代碼拒絕 | rust | 已核准（C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01） |
| 無效輸入 | 檔案在中途被截斷 | 拒絕，不回傳部分設計 | rust | 已核准（C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01） |
| 失敗 | 產生的文字超過輸出上限 | 以明確的資源代碼拒絕，不回傳部分文字 | rust | 已核准（C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01） |

- **常見錯誤**：先整份讀進記憶體才檢查大小；只在內部函式測上限，真正的按鈕走另一條路；錯誤訊息把整份檔案內容印出來。
