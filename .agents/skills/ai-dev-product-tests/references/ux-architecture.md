# UX 功能區：模組架構圖與 Inspector

> 產品主旨是「圖形化介面軟體工廠」，模組架構圖（DAG）是讓使用者設計系統模組與相依的功能區。本檔放 **架構圖編輯與 Inspector 的行為／互動測試依據**（節點編輯、拖曳、吸附、縮放、平移、收合、esml 存讀）；節點屬性的數值範圍見 `ui-parameters.md` §2.4。
> 路徑以 repo 根為基準；產品前綴 `apps/sgenaxis-desktop/`（下稱 `APP/`）。
> 狀態語意同 `SKILL.md`：模組採納／待確認／待決策。

## 1. 範圍與來源

| 功能區 | 入口／元件 | BDD 場景 | 既有程式／測試 |
|---|---|---|---|
| 模組架構圖 | `#panel-arch`（側欄 `#nav-arch`）、畫布 `#archBoard`、Inspector `archNode*`／`archWi*`／`archDep*`／`archUi*` | `docs/bdd/S-UIPARAM-FIX-B3-NUM2.feature`（Inspector 數值等值寫法與上界）、`S-UIPARAM-FIX-B3-ESML.feature`（esml 匯入套用共用驗證器，相依 B3-NUM2） | `APP/ui/arch-inspector-numbers.test.cjs`、`arch-layout-order.test.cjs`、`tests/test_pd_arch_dag_shell_01.py`、`test_pd_arch_ui_verify_01.py`、`test_pd_arch_xml_format_01.py`、`test_pd_remain_arch_ui_01_chrome.py`、`test_pd_remain_ports_ui_01_chrome.py` |

程式：`APP/ui/app.js`（`ARCH_*`、`setArchGridPx`、`setArchFormSize`、`setArchZoom`、`snapArchNode`、`applyArchInspectorInputs`、`readArchCommonInspector`、`normalizeArchInt`、`archDocToXml`、`archDocFromXml`）、`APP/ui/index.html`（`archNode*`／`archWi*`／`archDep*`／`archUi*`）。
附註：`docs/bdd/PD-P1-M03-VIEWER-CLOSE-REVIEW-01.feature`、`PD-P1-M03-VIEWER-REFRESH-REVIEW-01.feature` 是 M03 的獨立再驗收流程（不是本區的產品 UX），只在審查流程引用。

## 2. 業務規則

| 規則 ID | 規則 | 類型 | 出處 |
|---|---|---|---|
| R-ARCH-01 | 畫布 DAG 編輯：新增節點、拖曳、吸附（命中對齊線或 Grid）、縮放（0.4–2 倍）、中鍵平移、滾輪縮放；拖曳座標不可為負 | 模組採納 | `ui-parameters.md` R-UI-29～R-UI-32；`test_pd_arch_dag_shell_01.py` |
| R-ARCH-02 | Inspector 數值驗證：width／height、WorkItem tokens、Deployment timeout 只收整數等值寫法（"1.0"、"1e3"）、拒絕小數、上界 `Number.MAX_SAFE_INTEGER`；共用 `normalizeArchInt` | 模組採納 | `S-UIPARAM-FIX-B3-NUM2.feature`、`arch-inspector-numbers.test.cjs`；範圍見 `ui-parameters.md` R-UI-33／R-UI-37／R-UI-38 |
| R-ARCH-03 | esml 存檔寫入並讀回節點屬性；esml **匯入**時套用與 Inspector 相同的數值驗證（共用驗證器，相依 R-ARCH-02／B3-NUM2） | 模組採納 | `S-UIPARAM-FIX-B3-ESML.feature`；`ui-parameters.md` R-UI-41 |
| R-ARCH-04 | Module 收合只改 UI Layout 不改架構關係；layoutOrder（order）在有 moduleRef 時可改、Module 內 1..n 連號不重複 | 模組採納 | `arch-layout-order.test.cjs`；`ui-parameters.md` R-UI-34／R-UI-46 |

**狀態（每個流程都要涵蓋）**：空（空底板）、載入中、正常、錯誤（esml 格式錯、Inspector 數值超界）、降級（localStorage 草稿與 `scene/default.esml` 不一致時的取捨，見待決策）。

## 3. 已有測試對照

| 規則 ID | 測試檔::函式 | 已涵蓋類別 | 缺口 |
|---|---|---|---|
| R-ARCH-01 | `tests/test_pd_arch_dag_shell_01.py::test_arch_grid_infinite_extend`、`test_arch_middle_button_pan_and_wheel_zoom` | 只檢查字串存在 | 拖曳／吸附／縮放的行為邊界測試缺（見 `ui-parameters.md` §4.4） |
| R-ARCH-02 | `APP/ui/arch-inspector-numbers.test.cjs` | 正常、邊界、無效輸入 | esml 讀檔字串的數值收斂（0x10／+5 等非十進位整數，見待決策） |
| R-ARCH-03 | `tests/test_pd_arch_xml_format_01.py` | 正常（格式） | esml 匯入套用共用驗證器的行為測試隨 B3-ESML 新增 |
| R-ARCH-04 | `APP/ui/arch-layout-order.test.cjs` | 正常、邊界 | — |

## 4. 測試矩陣

以 Inspector 數值（R-ARCH-02）為代表：

| 規則 ID | 類別 | 輸入 | 預期 | 層 |
|---|---|---|---|---|
| R-ARCH-02 | 正常 | width `"120"` | 120 | ui |
| R-ARCH-02 | 邊界 | `"1.0"`／`"1e3"`／`"9007199254740991"` | 1／1000／MAX_SAFE_INTEGER | ui |
| R-ARCH-02 | 邊界 max+1 | `"9007199254740992"` | 超界，width／height 保留原值 | ui |
| R-ARCH-02 | 無效輸入 | `"1.5"`／`"-5"`／`"abc"` | width 歸自動（""）、tokens／timeout 保留原值 | ui |
| R-ARCH-02 | 失敗 | 空白 | width 自動、timeout 回 600、tokens 不改 | ui |

其餘節點屬性、esml 存讀、收合／order 的四類矩陣見 `ui-parameters.md` §2.4／§4.4。

## 5. 開發段（RED）

- UI：`node --test` 跑 `APP/ui/arch-inspector-numbers.test.cjs`、`arch-layout-order.test.cjs`。
- BDD：`S-UIPARAM-FIX-B3-NUM2.feature`、`S-UIPARAM-FIX-B3-ESML.feature`（ESML 相依 NUM2 的共用驗證器，先合 NUM2 再做 ESML）。
- esml 匯入的數值文法（是否收緊成純十進位整數、排除 "0x10"／"+5"）在 ESML 工單前由 Owner／高階拍板，未定前不寫會失敗的過嚴斷言。

## 6. 驗證段

獨立驗證代理在實機架構圖操作：新增各類節點、拖曳吸附、縮放平移、Inspector 填入邊界數值、匯出 esml 再匯入、收合 Module 與改 order，逐一截圖。證據放 `reports/dispatch-pd/<卡ID>-evidence/`。

## 7. 已知衝突

- esml 匯入讀檔字串現在也接受非十進位整數（"0x10"→16、"+5"→5），對 Inspector 無害但對匯入可能過寬；B3-ESML 工單前需定文法。
- localStorage 草稿與 `scene/default.esml` 誰是權威（G01）、Inspector 屬性 Undo（G02）列待決策，不寫斷言。
- 多數架構圖行為的既有測試只檢查「字串存在」，缺真正邊界行為測試。
