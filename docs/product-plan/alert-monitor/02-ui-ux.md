# ALERT / Pipeline Monitor — UI/UX（預製期步驟 2）

> 層級標註：**[L2 介面]**。本文件只到「Owner 從哪裡看到 monitor 的輸出、各狀態長什麼樣」這一層。模組邊界／Port／資料流（L1 架構）與實作細節（L3）留給步驟 3 以後，本文件不展開。
>
> 依據：[01-requirements.md](01-requirements.md)（Owner 已於 2026-12-19 核准）。狀態：**草案，待 Owner 核准**。

## 1. 結論：幾乎不新增畫面，主要沿用既有看板卡片機制

monitor 是「觀測＋標記」角色（需求 §5），它的輸出不是一套新 GUI，而是**寫進既有看板卡片的既有欄位**，加上一條 Telegram 訊息。所以本步驟主要在定「各狀態下，Owner 在既有介面看到什麼文字／燈號」，而不是設計新面板。

monitor 寫回時用的，都是 `docs/board.json` 卡片**已經存在**的欄位（實測自 `docs/board.json`）：

| 欄位 | monitor 怎麼用 | 是否新增 |
|---|---|---|
| `light` | 設 `Red` / `Yellow`（**絕不設 `Blue`**，需求 §5） | 既有 |
| `lightReason` | 一句話說明為什麼被 monitor 標記（🔴/🟡 必填） | 既有 |
| `notes[]`（`{at, by, text}`） | 追加一則 `by` = monitor 身分（見 §6、Q4）的記事；只追加不改別人的 | 既有 |
| `history[]`（`{at, from, to, by, note}`） | 燈號變動追加一筆 | 既有 |
| `owner` / `role` | FIX 卡指回「擁有分支的人」時寫 `owner`；monitor 自己的 `role` 見 Q4 | 既有 |
| `status` | monitor **不改** `status`（不搬卡），只改燈與記事 | 既有，不動 |

唯一「可能」需要一點新呈現的，是「Owner 怎麼知道 monitor 本身還活著、上次 tick 是什麼時候」（§3 S6、§5 待決 D-1），這一項列為待決，不在本步驟拍板。

## 2. 參考產品

| 產品 | 參考的畫面／流程 | 沿用的慣例 |
|---|---|---|
| Datadog Monitors / PagerDuty | 監控狀態機 `OK → Warn → Alert`；日常狀態留在 dashboard，只有升級到 Alert 才主動 page 值班者 | **分級通知**：日常停滯只留看板燈（dashboard），只有 escalate 才推 Telegram（page）——正好對應前提 C |
| GitHub Checks / Dependabot alerts | CI 失敗、相依風險不是跳對話框，而是變成「一個掛在對應對象上、要人處理的項目」，並指到負責的 PR/commit | **失敗變成可處理項**：gate-red 不只閃一下，而是開一張指回擁有分支的人的 🔴 FIX 卡 |
| Linear / Sentry | 卡片／issue 的 activity feed 只追加的留言、assignee 指回負責人 | **只追加的記事**（`notes`）＋把問題指派回負責人（`owner`），不覆寫歷史 |

**偏離慣例（寫明理由）**：

- PagerDuty／Datadog 的 Alert 卡上有 `Acknowledge` / `Resolve` 互動按鈕。**本產品不做**這類互動 UI——monitor 只標記，燈號回綠是靠實際修復後走正常流程自然轉（例如卡片重新被動、CI 轉綠），不是 Owner 在看板上按鍵。理由：需求範圍外明列「不自動修復」「看板無線上編輯」（需求 §6、總流程「看板沒有線上編輯」）。
- Telegram 不做互動式 bot 指令（/ack、/mute 之類）。理由：告警通道只負責「推出 escalate 一則」，互動屬於未列入需求的範圍。

## 3. 狀態與呈現

monitor 一次 tick 判讀後，Owner 可能看到的狀態如下。所有文字都是**示意**，用字在 BDD 步定稿；此處只定「哪個狀態出現在哪個介面、長什麼樣」。

| # | 狀態 | 觸發 | Owner 看到的介面 | 呈現 |
|---|---|---|---|---|
| S1 | **安靜／正常** | 本 tick 沒有任何卡停滯、沒有 gate-red | 看板不變 | **什麼都不做**：不動燈、不灌記事、不推 Telegram（避免噪音） |
| S2 | **At Risk（停滯預警）** | In Progress / In Review 卡 `updatedAt` 超過「預警門檻」且 session 狀態可疑 | 該卡在看板轉 🟡 | `light=Yellow`；`lightReason` 一句（例：`monitor：此卡 <時間> 未更新，session 可能已停`）；追加一則 `notes`（`by`=monitor） |
| S3 | **Blocked（停滯/殭屍）** | 超過「嚴重門檻」，或 session 判定已死且無人接手 | 該卡轉 🔴 | `light=Red`；`lightReason` 一句；追加 `notes` 記錄判讀依據（三訊號：session 活性 / `updatedAt` / PR·CI） |
| S4 | **gate-red → FIX 卡** | GATE 後漏網（如 main CI 轉紅） | 看板出現／點亮一張 🔴 FIX 卡 | 一張 `level=Task` 的 🔴 卡，`owner` 指回擁有該分支的人，`lightReason` 寫 gate-red 原因，`notes` 連到 PR/CI | 
| S5 | **Escalated（推 Telegram）** | 某 🔴 被判「無可重試位置」（Q3） | 看板燈維持 🔴 **＋** 一則 Telegram 訊息 | Telegram 格式見 §4；看板端只在 `notes` 追加一則「已 escalate 到 Telegram，時間 X」 |
| S6 | **降級（外部訊號不可用）** | GitHub token 失效／離線／rate limit | 看板**不被誤改** | 本 tick 跳過需要 GitHub 的判讀，**不動任何燈**；在 monitor 自身狀態（D-1＝選項 (b)，top-level 欄位，見 §6）記 degraded＋原因；下個 tick 自動恢復 |

**收斂規則（避免噪音，對應需求 §5 冪等）**：

- 同一張卡維持同一個 monitor 判讀狀態時，**連續多個 tick 不重複灌 `notes`、不重複改燈**；只有狀態「跨級」時（🟡→🔴、🔴→escalate）才追加記事。
- 同一個 🔴 已 escalate 過，之後的 tick **不重複推 Telegram**（除非降級後重新判定為新事件，判定規則在 BDD/TDD 步定）。

## 4. Telegram escalate 訊息（唯一主動外推的呈現）

只有 S5 會推。訊息是純文字（示意，定稿在 BDD 步），一則包含：

- 卡片 ID ＋標題
- 目前燈號（🔴）與 `lightReason`
- 為什麼判「無可重試位置」（對到 Q3 的準則，例如「退回 ≥2 次」「殭屍 session 無人接手」）
- 指向對象：擁有分支的人（`owner`）／相關 PR 連結
- 時間戳

不含：互動按鈕、/指令、堆疊細節、token 或任何祕密（需求 §5 安全）。

## 5. 過度設計檢查

| 檢查項目 | 結果 |
|---|---|
| 新看板面板／畫面 | 無（沿用既有卡片欄位） |
| 卡片上的 Ack／Resolve／Mute 按鈕 | 無（偏離慣例，理由見 §2） |
| Telegram 互動 bot 指令 | 無 |
| 新 board.json 卡片欄位 | 卡片層級無新增；monitor 只寫既有卡片欄位。例外是 monitor 自身狀態（D-1＝選項 (b)，已決 2026-12-20）＝加一個 **top-level**（非卡片）欄位，實作在 T14 |
| 動畫、對話框、音效 | 無 |
| monitor 搬動卡片 `status` | 無（只改燈與記事，不搬欄） |
| S1 安靜狀態也發通知 | 無（正常就不出聲） |

## 6. 待 Owner 決定 / 待後續步驟確認

- **D-1（本步驟新增的待決）— monitor 自身狀態要不要有可見呈現？**
  - 問題：Owner 怎麼知道「monitor 還活著、上次成功 tick 是何時」（尤其 S6 降級時）。
  - 選項：(a) 完全不做可見呈現，只靠各卡 `notes` 的時間推；(b) 在看板放一個固定的 monitor 心跳／last-tick 呈現（可能需要 board.json 一個 top-level 欄位，屬§5「可能的例外」）；(c) 只寫 log，不上看板。
  - 此題與 **Q1（tick host 要不要與看板 UI 脫鉤）** 綁在一起：若 tick 改成獨立排程，「monitor 活著嗎」的可見性更重要。
  - **決議（已決，Owner 2026-12-20）＝選項 (b)**：Q1 已拍板為 ScheduledTick 脫鉤（03 §0.5），故在 `board.json` 加一個 **top-level monitor 狀態欄位**（記 last-success-tick 時間與 degraded 狀態／原因），Owner 一眼看得到 monitor 存活與降級。連帶需改 `board.schema.json` 與 `validate-board.ps1` 使其相容——這些實作落在 **Task T14（`PD-ALERT-LIVENESS-01`）** 範圍內，不在本預製期動 schema／程式。
- **沿用步驟 1 的待決（已決，Owner 2026-12-20）**：Q2 停滯門檻數值（決定 S2/S3 的文字與觸發，見 [01 §8 Q2](01-requirements.md)）、Q3 escalate「無可重試位置」準則（決定 S5 與 §4 訊息，見 [01 §8 Q3](01-requirements.md)）皆已拍板；Q4 monitor 的 `by`／`role` 身分＝`monitor`、優先路 1（見 [01 §8 Q4](01-requirements.md)）。
- **要在步驟 3（架構）確認的事**：
  1. **看板 viewer 到底是哪個**：repo 內目前是 `board_watch.py`（:28789，寫回舊 `PROJECT-BOARD.html`），而流程 skill 描述的是 `serve-board.ps1`（:8765）＋ `board.html` Inspector——後者在本 repo 尚未入庫。monitor 寫的是 `board.json`（與 viewer 無關），但「Owner 從哪個畫面看到燈與 notes」需在架構步對齊實際 viewer。
  2. **D-1 若採 (b)**，是否要在 board schema 加 top-level monitor 狀態欄位，與 `validate-board.ps1` 的相容性。
  3. **Q4 若最後需要動 guard 的角色設定**：那是**保護檔變更**（`.github/ai-dev-guard/` 等），需 `guard-change` 標籤 ＋ CODEOWNERS 審核。**本 UI/UX 步不碰**，請在架構步特別標注此敏感路徑。

## 7. 本步驟交付與下一步

- **交付**：本 UI/UX 文件（`docs/product-plan/alert-monitor/02-ui-ux.md`）。
- **未做（刻意留給後續步驟）**：架構骨架（步驟 3）、Stories/Epics（4）、BDD（5）、TDD 封包（6）、工單（7）、看板卡（8）、發布規劃（9）。
- **下一步需要 Owner**：核准本文件後才進步驟 3（架構）。D-1 與 Q1 可在進架構步時一起給方向，Q2–Q4 可留到對應步驟。
