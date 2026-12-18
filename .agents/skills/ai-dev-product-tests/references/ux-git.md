# UX 功能區：Git 工作台

> 產品主旨是「圖形化介面軟體工廠」，Git 是其中一個功能區。本檔放 **Git 工作台的行為／互動測試依據**（操作流程、狀態、鍵盤、四類測試）；Git 相關的數值參數若有，另見 `ui-parameters.md`。
> 路徑以 repo 根為基準；產品前綴 `apps/sgenaxis-desktop/`（下稱 `APP/`）。
> 狀態語意同 `SKILL.md`：**模組採納**＝有已核准 BDD（`.feature`）或既有測試背書，可寫斷言；**待確認**＝只在程式碼找到、沒有正式規格或 BDD，不得判 TDD_PASS；**待決策**＝依賴 G01–G04（檔案身分、交易／Undo、快照、模板矩陣），不寫可驗收斷言。

## 1. 範圍與來源

| 功能區 | 入口／元件 | BDD 場景 | 既有程式／測試 |
|---|---|---|---|
| Git 工作台 | `APP/ui/index.html` `#panel-git`（`data-cmd="nav.git"`、側欄 `#nav-git`） | `docs/bdd/PD-GIT-REPO-INIT-01.feature`、`PD-GIT-ADD-REMOTE-01`、`PD-GIT-REMOVE-REMOTE-01`、`PD-GIT-RENAME-REMOTE-01`、`PD-GIT-SET-REMOTE-URL-01`、`PD-GIT-SET-UPSTREAM-01`、`PD-GIT-UNSET-UPSTREAM-01`、`PD-GIT-CHERRY-PICK-01`、`PD-GIT-MERGE-FF-01`（情境 ID `@PD-GIT-<op>-01-N`） | `APP/ui/git-index-commit-ui.test.cjs`、`APP/ui/git-ux-mock.js`、`tests/test_pd_git_board_sync_01.py`、GitWritePort adapters（`APP/crates`）的審批閘門測試 |

Git 寫入操作一律經 `GitWritePort` 並**審批閘門（approval-gated）**：denied 不改任何狀態、回 permission denied；granted 才生效。這是 Git 區最重要的橫切行為。

## 2. 業務規則

| 規則 ID | 規則 | 類型 | 出處 |
|---|---|---|---|
| R-GIT-01 | 每個 Git 寫入操作（init_repo／add・remove・rename remote／set remote url／set・unset upstream／cherry_pick／merge-ff）在 `GitWriteApproval` denied 時，不建立 `.git`、不改 HEAD／worktree／remotes，並以 permission denied 失敗；granted 時才產生對應效果 | 模組採納 | `PD-GIT-*.feature` 各 `-1`（denied）／`-2`（granted）情境 |
| R-GIT-02 | Git 工作台開啟時顯示目前分支、remotes、index／staged 狀態；無 repo 時顯示空狀態與「初始化」入口；載入失敗顯示原因 | 待確認 | `APP/ui/git-ux-mock.js`、`#panel-git`（無正式 BDD） |
| R-GIT-03 | index／commit 的互動（勾選檔案、輸入訊息、送出）依 `git-index-commit-ui` 既有行為 | 模組採納（既有測試） | `APP/ui/git-index-commit-ui.test.cjs` |
| R-GIT-04 | Git 操作結果同步回看板（工項 Git 狀態投影） | 待確認 | `tests/test_pd_git_board_sync_01.py` |

**狀態（每個 Git 流程都要涵蓋）**：空（未綁定 repo）、載入中、正常、錯誤（approval denied、git 失敗如非 fast-forward／衝突）、降級（git CLI 不可用）。

## 3. 已有測試對照

| 規則 ID | 測試檔::函式 | 已涵蓋類別 | 缺口 |
|---|---|---|---|
| R-GIT-01 | `PD-GIT-*.feature` 對應的 GitWritePort adapter 測試（crates） | 正常（granted）、失敗（denied） | 邊界（remote 已存在／不存在、無效名稱／URL）多半只在 adapter 層，Git 工作台 **UI 端**沒有對應互動測試 |
| R-GIT-03 | `APP/ui/git-index-commit-ui.test.cjs` | 正常 | 空／錯誤狀態 UI 未測 |
| R-GIT-04 | `tests/test_pd_git_board_sync_01.py` | 正常 | — |
| R-GIT-02 | 無（只有 `git-ux-mock.js`） | — | 整個 Git 工作台面板的空／載入／錯誤狀態沒有 UI 測試 |

> 既有缺陷：`APP/ui/git-ux-mock.js:115` 有 `SyntaxError: Unexpected token '{'`（在 main 上既有，三個 UIPARAM 驗收代理各自獨立發現）。建議另開 FIX 卡，不混進其他批次。

## 4. 測試矩陣

以 approval-gated 寫入操作為代表（以 add-remote 為例，其餘同型）：

| 規則 ID | 類別 | 輸入 | 預期 | 層 |
|---|---|---|---|---|
| R-GIT-01 | 正常 | granted + 有效 name／URL | remote 建立成功 | adapter／ui |
| R-GIT-01 | 邊界 | granted + name 已存在 | 明確錯誤，不覆寫既有 remote | adapter |
| R-GIT-01 | 無效輸入 | granted + 空白或非法 name／URL | 拒絕，不改狀態 | adapter／ui |
| R-GIT-01 | 失敗 | denied | permission denied，`.git`／remotes 不變 | adapter |
| R-GIT-02 | 狀態 | 開啟面板時無 repo／載入失敗 | 顯示空狀態或錯誤原因，不假裝成功 | ui |

## 5. 開發段（RED）

- UI：`node --test` 跑 `APP/ui/git-index-commit-ui.test.cjs`（沿用 `node:test`＋`node:vm` 切片 `app.js` 的慣例）。
- BDD：`PD-GIT-*.feature` 以 cucumber／adapter 測試對應，先看到 denied／無效輸入情境 RED。
- 面板空／錯誤狀態：先寫斷言「無 repo 時顯示初始化入口、不顯示假資料」看到 RED 再實作（R-GIT-02 目前待確認，需 Owner 或高階確認 BDD 後才轉可驗收）。

## 6. 驗證段

獨立驗證代理（≠ 開發代理）在實機 Git 工作台操作：初始化、加／移除 remote、設定 upstream、cherry-pick、merge-ff，逐一截圖審批對話與結果，確認 denied 真的不改狀態。證據放 `reports/dispatch-pd/<卡ID>-evidence/`。

## 7. 已知衝突

- `git-ux-mock.js:115` 既有 `SyntaxError`（待開 FIX 卡）。
- R-GIT-02／R-GIT-04 的面板呈現沒有正式 BDD，維持待確認；實機 git 互動與審批流程的整合測試仍缺。
- 審批 UI 與 `GitWriteApproval` 的繫結若牽涉檔案身分契約（G01），列待決策，不寫斷言。
