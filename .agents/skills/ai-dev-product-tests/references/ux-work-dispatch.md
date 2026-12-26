# UX 功能區：工項看板與發派工作

> 產品主旨是「圖形化介面軟體工廠」，「發派工作」是把需求變成可被代理執行的工項的功能區。本檔放 **工項看板＋Agent 派工＋佈版／監聽／報告的行為／互動測試依據**；board.json 的欄位規則以 `ai-dev-pipeline` 主流程與 `board.schema.json` 為準，本檔只放 UX 呈現與操作。
> 路徑以 repo 根為基準；產品前綴 `apps/sgenaxis-desktop/`（下稱 `APP/`）。
> 狀態語意同 `SKILL.md`：模組採納／待確認／待決策。

## 1. 範圍與來源

| 功能區 | 入口／元件 | BDD 場景 | 既有程式／測試 |
|---|---|---|---|
| 工項看板 | `#panel-board`（側欄 `#nav-tasks`、狀態篩選 `data-filter=overview/gray/yellow/orange/red/green/accepted`） | `docs/bdd/S-BOARD-LIVE-JSON-01.feature`、`-02`、`-03`（情境 ID `@S-BOARD-LIVE-JSON-0N-M`） | `APP/ui/board-live-boot.test.cjs`、`tests/test_board_files.py`、`test_board_rules.py`、`test_board_orange.py`、`test_board_orange_ui.py`、`test_board_owner_action.py`、`test_board_live_json_02.py` |
| Agent 派工 | `#panel-agent`（`data-cmd="work.assign"`、`#nav-agent`） | — | `tests/test_dispatcher.py` |
| 佈版／部署 | `#panel-deploy`（`#nav-deploy`） | — | `tests/test_pd_deploy_ui_01_chrome.py` |
| 監聽投影 | `#panel-listen`（`#nav-listen`，Command only：FS／Git／Agent 投影） | — | `tests/test_pd_shell_board_01.py` 等 shell 測試 |
| 模組／系統報告 | `#panel-report`（`#nav-report`，pd_report 投影，不回寫規格） | — | `tests/test_pd_reports_index_01.py` |

## 2. 業務規則

| 規則 ID | 規則 | 類型 | 出處 |
|---|---|---|---|
| R-WORK-01 | 看板從 `docs/board.json` 載入並顯示每張卡的 id、title、燈號；載入失敗（檔案不存在、JSON 壞、權限）顯示可讀的原因，不顯示假資料 | 模組採納 | `S-BOARD-LIVE-JSON-01.feature` |
| R-WORK-02 | 狀態篩選（總覽／待辦灰／進行中黃／待核准橘／Bug 紅／已完成綠／已驗收）正確切換所顯示的卡片集合 | 模組採納（既有 UI 測試） | `#panel-board` `status-item`、`test_board_orange_ui.py` |
| R-WORK-03 | 五色燈號語意（灰未開始／綠進行中／黃風險／紅阻擋／藍完成）與上層匯總規則一致 | 模組採納 | `ai-dev-pipeline` SKILL §健康燈號、`test_board_rules.py` |
| R-WORK-04 | 板面即時更新：`board.json` 變動時看板重新載入（live） | 模組採納 | `S-BOARD-LIVE-JSON-02`／`-03`、`board-live-boot.test.cjs` |
| R-WORK-05 | Agent 派工入口在無 Provider／無工項時顯示空狀態與導引（回到看板、設定 Provider），不送出空派工 | 待確認 | `#panel-agent` 空狀態、`test_dispatcher.py` |

### 2.1 佈版／部署（deploy 子段）
佈版面板呈現能力・產物・狀態（Planned→Deploying→Verifying→Released／Rolled Back）；僅投影，實際發布與回滾依主流程。空狀態導回看板。來源：`#panel-deploy`、`tests/test_pd_deploy_ui_01_chrome.py`。多為待確認（無專屬 BDD）。

### 2.2 監聽投影（listen 子段）
FS／Git／Agent 事件投影，**Command only**（唯讀投影，不在此下達動作）。空狀態導回 Agent 派工或看板。來源：`#panel-listen`。待確認。

### 2.3 報告（report 子段）
模組／系統報告是 `pd_report` 的投影，**不回寫規格**。來源：`#panel-report`、`tests/test_pd_reports_index_01.py`。待確認。

**狀態（每個流程都要涵蓋）**：空（無卡／無 Provider／無報告）、載入中、正常、錯誤（board.json 壞或缺、權限）、降級（檔案監聽失效時仍能手動重載）。

## 3. 已有測試對照

| 規則 ID | 測試檔::函式 | 已涵蓋類別 | 缺口 |
|---|---|---|---|
| R-WORK-01 | `APP/ui/board-live-boot.test.cjs`、`tests/test_board_files.py` | 正常、無效輸入（壞 JSON） | 權限失敗的 UI 呈現未全測 |
| R-WORK-02 | `tests/test_board_orange_ui.py`、`test_board_orange.py` | 正常 | 各篩選的邊界（空集合）未全測 |
| R-WORK-03 | `tests/test_board_rules.py`、`test_board_owner_action.py` | 正常、無效輸入 | 上層匯總燈號的 UI 呈現 |
| R-WORK-04 | `APP/ui/board-live-boot.test.cjs` | 正常 | live 更新在實機 Tauri 的時序未測 |
| R-WORK-05 | `tests/test_dispatcher.py` | 正常 | 空狀態／無 Provider 的 UI 導引未測 |

## 4. 測試矩陣

以看板載入為代表：

| 規則 ID | 類別 | 輸入 | 預期 | 層 |
|---|---|---|---|---|
| R-WORK-01 | 正常 | 有效 `board.json`（多卡） | 顯示每張卡 id／title／燈號 | ui |
| R-WORK-01 | 邊界 | 空看板（items=[]）／單卡 | 顯示空狀態或單卡，不報錯 | ui |
| R-WORK-01 | 無效輸入 | JSON 語法錯誤 | 顯示解析錯誤原因，不顯示舊／假資料 | ui |
| R-WORK-01 | 失敗 | 檔案不存在／無讀取權限 | 顯示明確原因 | ui |
| R-WORK-02 | 邊界 | 切到某篩選但該色 0 張 | 顯示該色空狀態 | ui |
| R-WORK-05 | 失敗 | 無 Provider 時按派工 | 擋下並導引設定 Provider | ui |

## 5. 開發段（RED）

- UI：`node --test` 跑 `APP/ui/board-live-boot.test.cjs`；新行為先寫失敗斷言（空看板空狀態、壞 JSON 顯示原因）看到 RED。
- BDD：`S-BOARD-LIVE-JSON-0N.feature` 以對應測試先 RED。
- deploy／listen／report 的面板呈現多為待確認，需 Owner 或高階確認 BDD 後才轉可驗收斷言。

## 6. 驗證段

獨立驗證代理在實機看板操作：載入有效／壞／缺 `board.json`、切各色篩選、開 Agent 派工（含無 Provider）、看 deploy／listen／report 投影，逐一截圖。證據放 `reports/dispatch-pd/<卡ID>-evidence/`。

## 7. 已知衝突

- deploy／listen／report 與 Agent 派工空狀態沒有專屬 BDD，維持待確認。
- live 更新（檔案監聽）在實機 Tauri 的時序與降級（監聽失效→手動重載）尚無整合測試。
- 看板寫入動作若牽涉交易／Undo（G02）或檔案身分（G01），列待決策，不寫斷言。
