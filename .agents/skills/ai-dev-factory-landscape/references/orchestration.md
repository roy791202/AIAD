# 派工、看板、並行代理與驗證基礎設施

> 調研日：2026-12-18，來源為各專案 GitHub README 與公開文件。星數為當日約略值；標「未查證」者當日沒有在原始頁面確認，引用前要重查。
> 這份只描述別人怎麼做；本專案的規則仍以 [ai-dev-pipeline](../../ai-dev-pipeline/SKILL.md) 為準。

## 0. 改名與停止維護（引用前先看）

- gastown、beads 移到 `gastownhall` 組織；Auto-Claude 改名 **Aperant**；claudia 改名 **opcode**；claude-flow 改名 **ruflo**；`superset-sh/superset` 改名 `ParadevAI/Paradev`；`ComposioHQ/agent-orchestrator` 移到 `OrchestratorInc/agent-orchestrator`；`sst/opencode` 現在在 `anomalyco/opencode`。
- 已停止、封存或棄用：vibe-kanban（母公司 2026-04 關閉，轉社群維護的純本機版）、container-use、coder/agentapi、crystal（由 Nimbalyst 接手）、mcp_agent_mail 的 Python 版。
- `parruda/claude-swarm` 當日 404。

## 1. 看板與工作項目追蹤

| 專案 | 工作項目模型 | 值得看的機制 |
|---|---|---|
| [Vibe Kanban](https://github.com/BloopAI/vibe-kanban)（約 29k，Apache-2.0，Rust＋Node） | 看板 issue；每個 workspace 給代理一個分支、一個終端機、一個 dev server（git worktree） | 可派 Claude Code、Codex、Gemini CLI、Copilot、Cursor、OpenCode 等；diff 行內留言直接回傳給代理；內建瀏覽器預覽。欄位名稱、驗證與當機復原未查證 |
| [Beads](https://github.com/gastownhall/beads)（約 29.7k，MIT，Go） | 給代理用的圖狀 issue tracker，存在 Dolt；相依類型 `blocks`、`related`、`parent-child` | 雜湊 ID 避免多代理多分支合併時撞號；`bd ready` 只列未被擋住的工作；`bd update <id> --claim` 以原子操作同時設負責人與進行中；舊的已關閉工作會被摘要壓縮 |
| [Backlog.md](https://github.com/MrLesk/Backlog.md)（約 7.8k，MIT） | 每個 task 是 repo 裡一個帶 YAML frontmatter 的 `.md` | 終端機看板與本機 Web 看板；task 帶驗收條件、可重用的 Definition of Done、相依；可看到跨分支與 worktree 的 task 狀態；代理走 CLI（`--json`） |
| [CCPM](https://github.com/automazeio/ccpm)（約 8.5k，MIT） | PRD → epic → 編號 task 檔 → GitHub issue → 並行執行 | task frontmatter 有 `depends_on`、`parallel`、`conflicts_with`；每個 epic 一個 worktree；issue 留言當稽核軌跡。README 同時說「檔案是事實來源」與「issue 狀態就是專案狀態」，沒有交代誰優先；成效數字無方法說明 |

## 2. 並行 session 管理（TUI 與桌面 App）

| 專案 | 技術 | 機制 |
|---|---|---|
| [Claude Squad](https://github.com/smtg-ai/claude-squad)（約 9k，AGPL-3.0） | Go TUI | 每個代理一個 tmux session ＋一個 worktree 與分支；列表加預覽與 diff 分頁；沒有 tracker、測試或審查者 |
| [Conductor](https://www.conductor.build/docs/) | Mac App（是否開源未查證） | 每個 task 有自己的分支、檔案、終端機與 diff；審查 → PR → 合併 → 封存 |
| [Nimbalyst](https://github.com/nimbalyst/nimbalyst)（約 2.2k，MIT；前身 crystal） | Electron | session 看板；每個 session 一個 worktree；每筆編輯紅綠標示，可逐筆接受或退回；人與代理都能編輯的 task tracker；iOS 推播 |
| [Aperant](https://github.com/AndyMik90/Aperant)（約 14.6k，AGPL-3.0；原 Auto-Claude） | Electron | 看板；最多 12 個代理終端機；所有修改都在 worktree；內建 QA 迴圈；合併回 main 時由 AI 解衝突；可從 GitHub、GitLab、Linear 匯入 |
| [opcode](https://github.com/winfunc/opcode)（約 22.5k，AGPL-3.0；原 claudia） | Tauri 2＋Rust＋React＋SQLite | session 瀏覽、用量與成本儀表板、checkpoint 時間軸（分岔、還原、diff）。是 session GUI，不做派工 |
| [Emdash](https://github.com/generalaction/emdash)（約 6.4k，Apache-2.0） | TypeScript 桌面 App | 每個代理一個 worktree，本機或 SSH 遠端；從 Linear、GitHub、Jira、GitLab 收工單；diff、開 PR、CI 檢查、合併在同一處 |
| [Superset／Paradev](https://github.com/ParadevAI/Paradev)（約 17.5k，MIT；原 `superset-sh/superset`） | TypeScript／Bun | 每個代理一個 worktree 與啟動腳本；選取 diff 行回傳給代理；代理完成或等待時通知。文件明講 worktree 不隔離行程，也不分配 port |

## 3. 自主編排器

**[Gas Town](https://github.com/gastownhall/gastown)**（約 19.1k，MIT，Go）

- 角色：Mayor 協調、Polecats 做事（身分持久、session 用完即丟）、Witness 看健康並催促、Deacon 等維持心跳、Refinery 管合併佇列。
- 工作是 beads，成批為 convoy；用 `gt sling <bead> <rig>` 派工；每個工作掛在一個 worktree 上，當機後還在。
- 工人不直接 push main：`gt done` 推分支並建立合併請求，Refinery 成批跑關卡，失敗就二分找出壞的那筆。
- `gt feed` 把代理分類為違規、停滯、殭屍、工作中、閒置，可催促或交接（五類分法未查證）。
- 設計文件自述合併佇列第一階段還在進行中（未查證）。

**[OpenAI Symphony](https://github.com/openai/symphony)**（約 28.5k，Apache-2.0，Elixir，預覽）

- 輪詢 Linear，每張 issue 起一個 Codex，在固定規則決定的專屬工作目錄執行，設定寫在 repo 內的 `WORKFLOW.md`。
- 認領狀態：Unclaimed → Claimed → Running → RetryQueued → Released。
- 全域與各狀態的並行上限；退避 10 秒到 5 分鐘；停滯逾時就殺掉重排；每次 tick 與 tracker 對帳。
- 代理要交「工作證明」：CI 狀態、PR 審查回饋、複雜度分析、操作影片；人接受後才合併。

**[Agent Orchestrator](https://github.com/OrchestratorInc/agent-orchestrator)**（約 16k，Apache-2.0；原 `ComposioHQ/agent-orchestrator`）

- 每個 task 一個代理、分支、worktree。
- 檢查失敗、審查留言、合併衝突都送回擁有該分支的工人，直到 PR 核准；可先經過審查代理。
- 看板欄位就是人要處理的佇列：Working、Needs you、In review、Ready to merge。

其他：[Tmux-Orchestrator](https://github.com/Jedward23/Tmux-Orchestrator)（約 1.8k，看似停滯；協調者→PM→工程師分層，代理自己排下次回報，沒有隔離與驗證）；[ruflo](https://github.com/ruvnet/ruflo)（約 84.6k；群集與共識機制為作者自述，未查證）。

## 4. 隔離、訊息與控制

- **[container-use](https://github.com/dagger/container-use)**（已封存）：每個代理一個全新容器加一個 git 分支，保留完整指令歷史。
- **[MCP Agent Mail](https://github.com/Dicklesworthstone/mcp_agent_mail_rust)**：代理有名字、收件匣、討論串與需回條的訊息；檔案保留是「建議性租約」而非硬鎖，靠 pre-commit 檢查；build 用槽位排隊；人有監督用的 Web 介面可插入高優先訊息。Python 版因 git 鎖競爭與 SQLite 連線耗盡而改寫成 Rust。
- **[coder/agentapi](https://github.com/coder/agentapi)**（已封存）：把終端機代理包成 HTTP API，提供 `/message`、`/status`（stable／running）、`/events`。

## 5. CI 原生與廠商平台

- **[GitHub Agentic Workflows](https://github.com/github/gh-aw)**（約 5.9k，MIT）：Markdown 加 frontmatter 編譯成 workflow。代理 job 預設唯讀且在 sandbox；寫入先緩衝成「safe outputs」，由另一個權限受限的 job 套用；容器走網域白名單；另有一個獨立的 AI 威脅偵測 job（官方說是縱深防禦，不是證明）；編譯期檢查 action SHA 釘選等。曾有版本因漏洞下架。
- **[claude-code-action](https://github.com/anthropics/claude-code-action)**（約 10.4k，MIT）：由 @claude、指派 issue 或明確 prompt 觸發；只有具寫入權的人能觸發；代理推分支，但 PR 要人自己按連結建立；CI 結果不涵蓋代理之後才做的修改。
- **[OpenAI Codex](https://github.com/openai/codex)**（約 139k，Apache-2.0）：雲端 task 各自在依環境定義（repo、secrets、安裝腳本、網路白名單）建立的工作區執行；人看檔案與結果後才 commit 或開 PR。
- **[opencode](https://github.com/anomalyco/opencode)**（約 234k，MIT）：`build`（完整權限）與 `plan`（唯讀）兩種代理；多數管理工具派的就是這類 CLI。

## 6. 這一類文件記載的失敗模式

- **工具壽命短**：vibe-kanban 母公司關閉；container-use、agentapi、crystal 一年內封存或棄用。釘版本，不要深度耦合。
- **worktree 不是 sandbox**：port、資料庫、憑證仍共用。
- **語意衝突**：能乾淨合併的分支仍可能弄壞 main；並行工人還會搶同一組流水號（例如 migration 編號）。
- **協調儲存層競爭**：git 鎖競爭、SQLite 連線耗盡；依賴的資料庫服務掛了就全停。
- **建議性鎖擋不住**：過期的鎖或不理會鎖的代理會讓機制失效。
- **停滯與殭屍代理**：只靠 tmux 與代理自我排程的做法會漂移、白燒運算。
- **驗證缺口**：CI 結果沒涵蓋代理的新修改；偵測 job 不等於證明；Gas Town 的 Witness 只觀察、不擋完成。
- **提示注入與權限**：issue 裡的隱藏 Markdown、過寬的機器人白名單。
- **事實來源沒對齊**：檔案與外部 tracker 都自稱事實來源。
