# ALERT / Pipeline Monitor — 決議記錄（Decision Log）

> 預製期文件（01–09）的 Owner 拍板記錄。數值之權威來源：[06-tdd.md §1](06-tdd.md)（`THRESH` fixture）與 [01-requirements.md §8](01-requirements.md)。

## 2026-12-20 — Owner 拍板（全採建議案）

預製期（PR #279 已進 main）原留 4 個待 Owner 拍板的待決項，Owner 於本日逐項拍板。以下為決議與一句理由；已就地折入 01/02/03/06/07。

### Q2 — 停滯門檻的具體數值
- **In Progress**：🟡 2h、🔴 4h。
- **In Review / In QA**：🟡 4h、🔴 12h。
- **只盯 In Progress 與 In Review / In QA**；Todo／Backlog 不設門檻。
- **escalate 時間門檻**：🔴 持續 1h 才推 Telegram。
- **理由**：In Progress 是活躍開發，停滯要早一點察覺；Review/QA 本就較慢，門檻放寬避免誤報；只盯這兩段，避免 Backlog 噪音。
- **落位**：[06-tdd.md §1](06-tdd.md) `THRESH.in_progress{2h,4h}`／`THRESH.in_review_qa{4h,12h}`／`THRESH.escalate_hold=1h`；慣例不變（看板文字參數化，數字只進 fixture）。
- **殘留（非 Owner 決議，實作期採用的慣例）**：邊界含不含，Owner 未單獨表態；06 §2 01-6 依「滿門檻即算」採**含門檻**（`age ≥ warn`→Yellow）。

### Q3 — escalate「無可重試位置」判定準則
- **無可重試＝需人介入、要推 Telegram**（下列任一）：同一張卡退回 ≥2 次、`RESLICE_REQUIRED`、殭屍（超過 severe 門檻無進展且無 PR／CI 活動）。
- **還能自動重試＝不推**（下列任一）：CI 正在重跑、PR 可 rebase 重試、首次退回。
- **理由**：把「暫時性、程式還能自己收斂」與「走到失敗結束、要人接手」分開，只有後者才打擾 Owner。
- **落位**：[06-tdd.md §5](06-tdd.md) 04-3 最終條件集合（6 列具名，無 TBD）。

### D-1-form — monitor 自身狀態呈現
- **採選項 (b)**：在 `board.json` 加一個 **top-level monitor 狀態欄位**（記 last-success-tick 時間與 degraded 狀態／原因），Owner 一眼看得到 monitor 存活與降級。
- **理由**：Q1 已拍板 tick 與看板 UI 脫鉤（獨立排程），monitor 是否活著／降級的可見性因此更重要。
- **落位**：實作在 **Task T14（`PD-ALERT-LIVENESS-01`）**，連帶改 `board.schema.json` 與 `validate-board.ps1` 使相容。TDD 的 surface-agnostic 斷言（可被 `MonitorStatePort` 查到）**不變**；本決議只把 surface 定為 top-level 欄位。

### OQ-3 — guard 核對偏好（非數值）
- **偏好已確認：優先路 1（不動 guard）**。實作期由 **Task T04（`PD-ALERT-GUARD-CHECK-01`）** 先核對 guard 是否放行 `by:monitor` 設 🟡/🔴＋append notes；若核對發現不放行，才走路 2（保護檔變更，`guard-change`＋CODEOWNERS）。
- **理由**：能不動治理共用 guard 就不動；核對後再定是否需要保護檔變更。

---

## 先前拍板（背景，非本次）
- **2026-12-19**：技術棧＝Rust；Q1＝ScheduledTick（獨立排程、與看板 UI 脫鉤）；OQ-1＝只用 `updatedAt`＋PR/CI 推斷停滯（移除 `SessionLivenessPort`，三訊號→兩訊號）。D-1 升為正式 Story S-ALERT-05；OQ-3 圈進 S-ALERT-01。
- **2026-12-18**：OQ-Epic＝新開 `EPIC-ALERT-MONITOR`，Backlog 看板卡已建（PR #291 / #279 已進 main）。
