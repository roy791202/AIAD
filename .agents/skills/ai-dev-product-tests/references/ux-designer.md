# UX 功能區：UI Designer

> 產品主旨是「圖形化介面軟體工廠」，UI Designer 是讓使用者畫出介面的功能區。本檔放 **Designer 使用的行為／互動測試依據**（放置、選取、拖曳、吸附、Inspector、存讀）；元件的數值參數範圍（Grid、Form 尺寸、x/y/w/h、縮放、各種類屬性）見 `ui-parameters.md` §2.3。
> 路徑以 repo 根為基準；產品前綴 `apps/sgenaxis-desktop/`（下稱 `APP/`）。
> 狀態語意同 `SKILL.md`：模組採納／待確認／待決策。
> 逐功能的測試案例與市面工具做法見 [ai-dev-ui-editor-tests](../../ai-dev-ui-editor-tests/SKILL.md)；規則（R-DSGN）只以本檔為準。

## 1. 範圍與來源

| 功能區 | 入口／元件 | BDD 場景 | 既有程式／測試 |
|---|---|---|---|
| UI Designer | `#panel-uidesign`、Widget Box `#sec-uidesign-widgets`、畫布 `#designBoard`、Inspector `des*` | `docs/bdd/S-UIPARAM-FIX-B4-04B.feature`（拖曳位移依即時縮放，情境 `@S-UIPARAM-FIX-B4-04B-N`） | `APP/ui/designer-drag-zoom.test.cjs`、`designer-snap.test.cjs`、`designer-form-guides.test.cjs`、`tests/test_pd_uidesign_index_01.py`、`test_pd_shell_uidesign_view_01.py`、`test_pd_uidesigner_canvas_edit_01.py`、`test_pd_uidesigner_edit_p1.py`、`test_pd_uidesigner_edit_p2.py` |

程式：`APP/ui/app.js`（`DESIGN_*`、`setDesignGridPx`、`setDesignFormSize`、`beginDesignDrag`、`onDesignPointerMove`、`designDragOffset`、`applyPropsFromInputs`、`UI_BHV_SECTIONS`、`ensureUiKindProperties`）、`APP/ui/index.html`（`des*` 控制項）、`APP/crates/sgenaxis-host/src/uidesign_doc.rs`。

## 2. 業務規則

| 規則 ID | 規則 | 類型 | 出處 |
|---|---|---|---|
| R-DSGN-01 | 從 Widget Box 放置元件到畫布、選取、拖曳移動；拖曳位移依**當下畫布縮放**換算（縮放中途改變時，已走距離定案、之後的移動用新倍率） | 模組採納 | `S-UIPARAM-FIX-B4-04B.feature`、`designer-drag-zoom.test.cjs` |
| R-DSGN-02 | 拖曳與 Inspector 套用時，每軸取吸附距離內最近對齊線吸附；沒有對齊線時對齊 Grid（Grid 關閉時不對齊）；Form layout 非 none 時行為隨 layout | 模組採納（既有測試）／部分待確認 | `designer-snap.test.cjs`、`designer-form-guides.test.cjs`；範圍見 `ui-parameters.md` R-UI-18 |
| R-DSGN-03 | Inspector 套用元件屬性（名稱／x／y／w／h／zIndex／行為提示／各種類專屬屬性）的互動與夾值 | 模組採納（參數範圍） | `ui-parameters.md` §2.3（R-UI-17～R-UI-27、R-UI-43～R-UI-45；種類專屬屬性 R-UI-24 見已核准的 B5） |
| R-DSGN-04 | 存檔與讀回：`.sgendesign`／`.esui`／`.ess` 三條路徑對 `meta.guides`、`node.properties` 的保存不一致（部分格式會丟失） | 待決策（G01 檔案身分）／部分 modify 待改程式 | `ui-parameters.md` R-UI-27、R-UI-28；`uidesign_doc.rs` |

**狀態（每個流程都要涵蓋）**：空（空畫布只有 Form）、載入中、正常、錯誤（讀檔格式錯、尺寸超界）、降級（HOST 丟棄 JS 擴充欄位時仍可編輯）。

## 3. 已有測試對照

| 規則 ID | 測試檔::函式 | 已涵蓋類別 | 缺口 |
|---|---|---|---|
| R-DSGN-01 | `APP/ui/designer-drag-zoom.test.cjs`（B4-04 既有＋B4-04B 新增） | 正常、邊界（縮放中途改變） | 實機 Tauri 真實拖曳未測 |
| R-DSGN-02 | `APP/ui/designer-snap.test.cjs`、`designer-form-guides.test.cjs` | 正常、邊界 | layout 非 none 的吸附行為（待確認 UIP-B4-08） |
| R-DSGN-03 | `tests/test_pd_uidesigner_edit_p1.py`、`edit_p2.py`、`canvas_edit_01.py` | 多為「字串存在」檢查 | 數值邊界的行為測試大多缺（見 `ui-parameters.md` §4.3） |
| R-DSGN-04 | `uidesign_doc.rs` 內 `roundtrip_sgendesign` 等 | 正常（HOST 已宣告欄位） | JS 擴充欄位經 HOST 存檔讀回未測 |

## 4. 測試矩陣

以拖曳位移（R-DSGN-01）為代表：

| 規則 ID | 類別 | 輸入 | 預期 | 層 |
|---|---|---|---|---|
| R-DSGN-01 | 正常 | 縮放 1，拖曳 40 螢幕 px | 元件移動 40 畫布 px（吸附／夾限後） | ui |
| R-DSGN-01 | 邊界 | 同一次拖曳中縮放 1→2 | 已走距離保留、之後移動除以 2 | ui |
| R-DSGN-01 | 邊界 | 縮放 0.5／2 下拖曳固定螢幕距離 | 位移 ×2／÷2（含 Grid 吸附） | ui |
| R-DSGN-01 | 無效輸入 | 縮放值非有限或 ≤0 | 視為 1，不除以 0 | ui |
| R-DSGN-01 | 失敗 | 拖曳超出 Form 邊界 | 放開時夾回 Form 內 | ui |

其餘屬性、吸附、存讀的四類矩陣見 `ui-parameters.md` §4.3（approve 列預期＝現況、modify 列預期＝target）。

## 5. 開發段（RED）

- UI：`node --test` 跑 `APP/ui/designer-*.test.cjs`；新行為先寫失敗斷言看到 RED（沿用 `node:vm` 切片 `app.js` 的慣例）。
- BDD：`S-UIPARAM-FIX-B4-04B.feature` 以 `designer-drag-zoom.test.cjs` 對應。
- 種類專屬屬性（R-UI-24）：確認表 B5 已核准（2026-12-19），範圍斷言以 B5 為準；B5 標為延後的項目不寫範圍斷言。

## 6. 驗證段

獨立驗證代理在實機 Designer 操作：放置元件、縮放中途拖曳、拉對齊線吸附、Inspector 改屬性、存成三種格式再讀回，逐一截圖（特別是存讀一致性）。證據放 `reports/dispatch-pd/<卡ID>-evidence/`。

## 7. 已知衝突

- `.sgendesign` 現在會保存 `meta.guides`（C1 保存契約，看板卡 PD-UIALIGN-DESIGNER-PERSIST-01：Owner 於 2026-12-20 採納，#285 合併），`.ess` 仍會丟；兩種格式都會丟 `node.properties`（`ui-parameters.md` R-UI-27、R-UI-28）；是否以 `.sgendesign` 或 `.esui` 為權威檔，依 G01 列待決策。
- 多數 Designer 行為的既有測試只檢查「字串存在」，缺真正的邊界行為測試。
- 種類專屬屬性範圍依確認表 B5（`docs/requirements-confirmation/ui-parameters/B5-designer-kind-props.json`，2026-12-19 核准）；其中延後的項目仍未決定。
