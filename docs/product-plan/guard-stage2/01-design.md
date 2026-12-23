# guard 階段 2 — 需求與設計

> 狀態：方向已由 Owner 核准（2026-12-23）；本文件與 BDD 待 Owner 以 `spec-change` 標籤核准。
> 本功能沒有畫面，不另寫 UI/UX。測試見 [06-tdd.md](06-tdd.md)，工單與上線見 [07-tasks.md](07-tasks.md)。

## 1. 問題

階段 1 已保護 `main`（規則：[main-ruleset.stage1.json](../../ci/main-ruleset.stage1.json)），但 `guard` 紅燈仍可合併。現在不能直接設為必要檢查：

- 最近 60 個已合併 PR，20 個最後一次 `guard` 是紅的，其中 13 個是沒有通道的規劃類 PR。
- 規劃 PR 進不去，卡片就不在看板上，對應的程式 PR 也跟著紅燈。
- 純護欄 PR（例如 PR #311）沒有卡片就過不了。
- 剛加上的標籤可能讀不到（`docs/LESSONS.md` 2026-11-25）。

撰寫測試時另證實兩個現有漏洞：保護檔被**搬走**，或使用**非 ASCII 檔名**時，guard 不會要求 `guard-change` 標籤。

## 2. 範圍

**要做：** 護欄通道、規劃通道、正確列出變更檔案、即時標籤、把 `guard` 設為必要檢查。

**不做：**
- CODEOWNERS、獨立代理帳號、防止 PR 改掉自己的 guard（階段 3）。
- 沒有 TDD 的決策卡結案（例如 PR #281）；這類結案在 guard 成為必要檢查後會被擋，需另定規則。
- 舊 PR 中「測試停用檢查讀不懂 JavaScript」的問題。
- 擴大保護檔清單。

**不變量：** 不放寬既有的結案、Story 驗收、一般 Task 檢查；資訊不足時一律失敗；`.feature` 仍要 `spec-change`，保護檔仍要 `guard-change`。

## 3. 設計

通道判斷順序：結案（`board-closeout`）→ 規劃 → 對應 Task → 對應 Story → 護欄 → 沒有對應卡片（失敗）。

### 3.1 變更檔案清單
- 搬移視為「刪除舊路徑＋新增新路徑」，兩個路徑都要檢查。
- 非 ASCII 路徑以原文比對，不使用 git 的跳脫格式。

### 3.2 護欄通道
條件：有 `guard-change` 標籤、沒有對應到 Task 或 Story，且至少改了一個保護檔。只可再改：
- `.github/CODEOWNERS`
- `scripts/check_added_test_disables.py`、`scripts/pd_ci_pr_gate.py`
- `tests/test_ai_dev_guard_*.py`、`tests/test_validate_board_copies.py`、`tests/test_added_test_disables.py`
- §3.3 允許的文件，但 `.feature` 和 `docs/board.json` 除外

有對應 Task 的護欄 PR 照原本的 Task 規則檢查。

### 3.3 規劃通道：何時適用
全部成立才適用：
1. 變更檔案都在 `docs/` 下，副檔名是 `md feature json html svg png jpg jpeg gif webp pdf docx txt csv yaml yml patch`。
2. 讀得到 base 看板。
3. 有實質變更：看板以外的文件，或看板上有卡片／最上層欄位變更（只改 `updatedAt` 不算）。
4. 沒有對應卡片；或對應的 Task 在 head 仍是 Backlog／Todo；或標題列出的 Story 都是本 PR 新增的。

不適用時維持原本的錯誤。適用但違反 §3.4 時，沒有對應 Task 的 PR 除了列出違規項目，也保留「PR 沒有對應的 Task 卡片」訊息。

原先核准的設計包含 `.agents/skills/`。這裡**收窄為只限 `docs/`**：skills 是流程規則，不該免卡修改；17 個可放行的真實 PR 也都不需要它。

### 3.4 規劃通道：看板規則

| 對象 | 規則 |
|---|---|
| 新卡、修訂後的卡 | 狀態為 Backlog／Todo，佈署卡為 Planned |
| 燈號 | Gray；或 Red 且 `lightReason` 以「待決策：」開頭 |
| `tdd`／`ci`／情境 | `tdd` 為 None／Red；`ci` 為 None；情境不可預先標 Green |
| 不可填 | `approvedBy`、`prUrl`、`startedAt`、`completedAt` |
| 修訂既有卡 | base 必須是 Backlog／Todo／Planned；`level`、`createdAt` 不可改；`notes`、`history` 只能追加 |
| 其他既有卡 | 完全不可改，也不可刪除；ID 區分大小寫 |
| 最上層 | 只可改 `updatedAt` |

修訂時，燈號、`tdd`、`ci`、情境和「不可填」欄位只檢查有變更的部分，避免被舊資料卡住。新增 Planned 佈署卡不要求 CHANGELOG。Prod 佈署卡依既有規則必須有 `approvedBy`，因此不能走規劃通道。

### 3.5 即時標籤
新增 `.github/ai-dev-guard/get-pr-labels.ps1`：輸入 `GITHUB_REPOSITORY`、`PR_NUMBER`、`GH_TOKEN`，輸出逗號分隔的標籤。API 失敗、編號不是純數字、標籤名稱含逗號時，以非零結束且不輸出標籤。workflow 只增加 `pull-requests: read`，`guard.ps1` 仍從 `PR_LABELS` 讀取。

### 3.6 必要檢查
`docs/ci/main-ruleset.stage2.json` 只比階段 1 多一項 `guard`（名稱另改）。更新現有規則，不另建第二條。

## 4. 已知限制
- CI 執行的是 PR 內的 guard，因此 PR 仍可能改掉檢查自己的程式；代理也能用 Owner 帳號加標籤。階段 3 才處理。
- 舊 PR 要有新事件（推送或標籤變更）才會用新規則重跑。

## 5. 真實資料重播
以試做版重播 20 個規劃類 PR（13 個已合併、7 個開著）的檔案與看板規則：**17 個符合**；3 個被擋，符合預期：

| PR | 原因 | 處理方式 |
|---|---|---|
| #228 | 刪除卡片 | 保留卡片，以備註註明取消 |
| #232 | 改了 skills、其他工具規則和測試 | 開 Task |
| #284 | 改了 In Progress 的卡 | 分開走該卡自己的 PR |

含新 `.feature` 的 PR 仍要 `spec-change` 標籤。
