# 桌面 App 看板改讀 docs/board.json：看板（預製期步驟 8）

- 依據：[04-stories.md](04-stories.md)、[07-tasks.md](07-tasks.md)，Owner 於 2026-11-29 核准
- 狀態：**Owner 已核准（2026-11-29）**

## 1. 新增的卡（`docs/board.json`）

全部是 Backlog／Gray，`tdd` 和 `ci` 都是 None。

| ID | 層級 | parentId | 估算 | scenarioIds |
|---|---|---|---|---|
| S-BOARD-LIVE-JSON-01 | Story | PRODUCT-WIRE-20261024 | 3 SP | `bdd` 列出 01-1 到 01-12，每個附測試名稱，status 都是 None |
| S-BOARD-LIVE-JSON-02 | Story | PRODUCT-WIRE-20261024 | 2 SP | `bdd` 列出 02-1 到 02-9，status 都是 None |
| PD-BOARD-LIVE-JSON-HOST-01 | Task | S-BOARD-LIVE-JSON-01 | 4 h | 01-1 到 01-12 |
| PD-BOARD-LIVE-JSON-PATH-01 | Task | S-BOARD-LIVE-JSON-02 | 1.5 h | 02-1、02-2、02-4、02-7、02-8 |
| PD-BOARD-LIVE-JSON-IPC-01 | Task | S-BOARD-LIVE-JSON-02 | 3 h | 01-1、01-4、01-5、01-7、01-9、02-1 到 02-6、02-8 |
| PD-BOARD-LIVE-JSON-UI-01 | Task | S-BOARD-LIVE-JSON-02 | 1 h | 02-8 |
| PD-BOARD-LIVE-JSON-TOOLS-01 | Task | S-BOARD-LIVE-JSON-02 | 1.5 h | 02-9 |

每張 Task 的 notes 都寫了：
- 工單位置（07 §4）和 TDD 封包段落
- 允許修改與保護的檔案
- 相依的卡

開發代理只要讀自己這張卡和 prompt 摘錄，不需要讀整份看板。

## 2. 修改的既有卡

| ID | 改動 |
|---|---|
| PD-BOARD-GAPS-LIVE-DEC-01 | 燈號 Red → Gray，移除 `lightReason`，`updatedAt` 改成本次時間。 |
| PRODUCT-WIRE-20261024、PD-BOARD-LIVE-01 | 不改。依 04 §1，跟 PD-BOARD-LIVE-01 的關係寫在兩個 Story 的 notes 裡。 |

決策卡的其他改動：
- 追加一筆 notes，`by` 是 Owner 指示記錄，內容是 DEC-1 = A、DEC-2 = 同案，以及實作卡清單。
- 追加一筆 history：Todo → Todo，記錄燈號變更。
- status 維持 Todo。何時結案由 Owner 決定。

## 3. 驗證

- `validate-board.ps1 -Path docs/board.json -OldPath <origin/main 副本> -Role dev-agent`：通過，exit 0。
- 卡片數 382 → 389。
- 檔案仍是 LF 換行，用 Edit 工具局部插入，沒有整檔重寫。

## 4. 外部工單工具

使用者目前沒有連接 Linear、Jira 或 GitHub Issues，所以只寫 `docs/board.json`。它是唯一的權威來源。

## 5. 派工順序

依 07 §2：
1. PD-BOARD-LIVE-JSON-HOST-01 和 PD-BOARD-LIVE-JSON-PATH-01 可以同時派工。
2. 兩張都合併後，派 PD-BOARD-LIVE-JSON-IPC-01。
3. IPC-01 合併後，派 PD-BOARD-LIVE-JSON-UI-01。
4. PD-BOARD-LIVE-JSON-TOOLS-01 在 HOST-01 合併後，任何時候都可以派。

這份預製期 PR 合併之前，所有卡都留在 Backlog，不派工。
