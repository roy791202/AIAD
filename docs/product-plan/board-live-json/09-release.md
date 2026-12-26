# 桌面 App 看板改讀 docs/board.json：發布規劃（預製期步驟 9）

- 依據：[07-tasks.md](07-tasks.md)、[08-board.md](08-board.md)，Owner 於 2026-11-29 核准；規則見 `.agents/skills/ai-dev-pipeline/references/release.md`
- 狀態：**Owner 已核准（2026-11-29）**

## 1. 現況

- 已發布的版本只有 `0.1.0`，2026-10-24 發布，是安裝檔。版本記在 `src-tauri/Cargo.toml` 和 `tauri.conf.json`。
- repo 裡沒有任何 git tag。看板上也沒有 Deployment 卡。
- `CHANGELOG.md` 的 `[Unreleased]` 已經有一筆 BREAKING 變更（PD-BOARD-GAPS-RELEASE-01）。

## 2. 預計版本

本案預計隨下一個版本 **`0.2.0`（Minor）** 一起發布。

| 理由 | 說明 |
|---|---|
| 不再支援舊格式 | App 不再讀舊的 HTML／`#board-snapshot` 格式，改讀 `docs/board.json`。對自訂舊格式看板的使用者來說，這是不相容的改動。 |
| 0.x 的規則 | 版本還在 0.x，依 SemVer，不相容的改動升 Minor 就好，不需要升到 `1.0.0`。 |
| 原本就要升 Minor | `[Unreleased]` 已經有一筆 BREAKING，下一版本來就是 `0.2.0`。本案不會改變升版類型。 |

- 本案的 5 張 Task 都不改版本檔。
- 什麼時候打 `v0.2.0-rc.1`、什麼時候正式發布，另外由 Owner 決定，不在本案範圍。

## 3. 發布流程

1. 依 07 §2 的順序，每張 Task 一個 PR，各自 Squash 進 main。每個 PR 都要先通過獨立驗證代理的 TDD 驗收。
2. 5 張都合併後，由 PM 開一個只改文件的 PR，在 `CHANGELOG.md` 的 `[Unreleased]` 加上本案條目，內容見 §4。
   - 5 張 Task 的允許修改範圍都不含 `CHANGELOG.md`，所以統一在最後補，不擴大任何一張卡的範圍。
3. Owner 決定發 `0.2.0` 時：
   - 建 Deployment 卡（`releaseType = Minor`、`environment = Prod`、`strategy = Direct`），填 `rollbackPlan`、`rollbackRef = 0.1.0`，`approvedBy` 由 Owner 填寫。
   - RC 由獨立驗證代理跑 06 §6 的 U-1 到 U-5，加上全部自動測試。
   - 安裝檔簽章沿用 0.1.0 的做法；如果沒有簽章，記成 NOT RUN。

## 4. CHANGELOG 條目（草稿，5 張 Task 合併後才寫入）

```markdown
### Changed — BREAKING (S-BOARD-LIVE-JSON-01／-02)

- Desktop board now loads `docs/board.json` (`items[]`, `light`) instead of
  `docs/PROJECT-BOARD.html` `#board-snapshot`. The old HTML／snapshot format is
  reported as a format mismatch.
- Default board path is `docs/board.json`. A saved path equal to the old default
  (`docs/PROJECT-BOARD.html`, also under the project root) switches automatically;
  custom paths are kept.
- Board load messages are now in Traditional Chinese: not found, invalid JSON
  with line and column, and format mismatch.

### Fixed

- Desktop board no longer fails with "board file not found" on a fresh checkout,
  where `docs/PROJECT-BOARD.html` no longer exists.
```

## 5. 回滾

| 情況 | 做法 |
|---|---|
| 某張 Task 合併後出問題 | 對那張的 squash commit 執行 `git revert`，開新的 PR。不 force push，也不改 main 的歷史。依賴它的卡要先 revert：IPC-01 依賴 HOST-01 和 PATH-01，UI-01 依賴 IPC-01，TOOLS-01 依賴 HOST-01。 |
| 已發布 `0.2.0` 後要退回 | 重新安裝 `0.1.0`（`rollbackRef`），由 Owner 執行。 |

**設定資料**
- 載入成功時，`host-settings.json` 的 `board_path` 會被改寫成新路徑（02-5）。
- 退回 `0.1.0` 後，舊版會用舊的解析器讀 `docs/board.json`，結果是載入錯誤。不過 `0.1.0` 在現在的 repo 本來就讀不到看板，因為舊檔已經不存在，所以不會比回滾前更糟。
- 不需要反向 migration。要恢復，只要在設定裡清空 `board_path`，或改成想要的路徑。
- 本案不會寫入 `docs/board.json`（01-9），所以回滾不涉及看板資料。

**回滾後**
- 在 notes 補上原因。
- 事後檢討寫進失敗經驗文件。

## 6. 不採用的機制

| 機制 | 不採用的原因 |
|---|---|
| Feature Flag | 07 §5 每張都切得開，不需要旗標。 |
| Canary／漸進放量 | 桌面 App 沒有 updater 頻道，也沒有服務端，無法放量。 |
| Staging 環境 | 同上。RC 驗證就是在本機用安裝版跑 U-1 到 U-5。 |
| 健康指標 | 沒有遙測。驗收靠自動測試和 06 §6 的介面實測。 |
