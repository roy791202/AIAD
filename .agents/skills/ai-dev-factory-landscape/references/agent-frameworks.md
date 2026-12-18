# 多代理「軟體公司」框架與自主寫程式代理

> 調研日：2026-12-18，來源為各專案 GitHub README、規格檔與公開文件。星數為當日約略值；標「未查證」者當日沒有在原始頁面確認，引用前要重查。
> 這份只描述別人怎麼做；本專案的規則仍以 [ai-dev-pipeline](../../ai-dev-pipeline/SKILL.md) 為準。

## 1. 以角色分工的「軟體公司」框架

| 專案 | 狀態 | 角色與流程 | 值得看的機制 |
|---|---|---|---|
| [MetaGPT](https://github.com/FoundationAgents/MetaGPT)（約 71.8k，MIT） | 未封存 | 一句需求進去，產出 user story、競品分析、需求、資料結構、API。現行程式僱用 TeamLeader、ProductManager、Architect、Engineer2、DataAnalyst；ProjectManager 與 QaEngineer 被註解掉 | `--investment` 金額上限、`--n-round` 輪數上限、`--recover-path` 從序列化狀態續跑。`--code-review`、`--run-tests` 旗標存在但現行路徑沒用到。PRD→設計→任務→程式的經典產物鏈未查證 |
| [ChatDev](https://github.com/OpenBMB/ChatDev)（約 35k，Apache-2.0） | 活躍，2.0 於 2026-01 釋出 | 1.x：CEO、CPO、CTO、Programmer、Reviewer、Tester、Art Designer，依「ChatChain」分階段對話（需求分析→寫程式→測試→手冊）。2.0：零程式碼平台，視覺化畫布，工作流程是 YAML | 1.x 每次執行輸出到 `WareHouse/<專案>_<組織>_<時間>/`（程式、設定副本、重播 log）；Human 模式讓人當審查者；2.0 用 `make validate-yamls` 檢查工作流程 |
| [GPT Pilot](https://github.com/Pythagora-io/gpt-pilot)（約 33.6k） | **已停止維護**；README 載明 2025-08 曾被植入竊取憑證的程式，2026-06 移除。只當參考，不要安裝 | Product Owner、Spec Writer、Architect、Tech Lead、Developer、Code Monkey、Reviewer、Troubleshooter、Debugger、Technical Writer | 每步由 Reviewer 檢查，不過就退回；每次 LLM 呼叫只看與該 task 有關的程式；狀態存 SQLite，可從任一步續跑；README 自述仍有約 5% 工作需要人 |
| [Devika](https://github.com/stitionai/devika)（約 19.5k，MIT） | 實驗性，自述有功能壞掉 | Planner → Researcher → 爬網 → Formatter → Coder（流程未查證）；後續要求再分派給 Runner、Feature、Patcher、Reporter（未查證） | 代理無狀態，狀態存 SQLite；Jinja2 提示模板 |
| [Gas Town](https://github.com/gastownhall/gastown)（約 19.1k，MIT） | 活躍 | Mayor（協調）、Polecats（工人）、Refinery（合併佇列）、Witness（偵測卡住）、Deacon（巡邏） | 見 [orchestration.md](orchestration.md) |

BMAD-METHOD 也屬這一類（具名角色代理），細節見 [spec-methods.md](spec-methods.md)。

## 2. 通用多代理框架

| 專案 | 狀態 | 機制 |
|---|---|---|
| [AutoGen](https://github.com/microsoft/autogen)（約 62k，GitHub 標示 CC-BY-4.0） | **已封存**，後繼為 Microsoft Agent Framework | 事件驅動的 Core、對話式 AgentChat、擴充層 |
| [CrewAI](https://github.com/crewAIInc/crewAI)（約 62k，MIT） | 活躍 | 代理以 role／goal／backstory 定義；Crew 可循序或階層式（manager 分派並驗收結果）；Flow 用 `@start`、`@listen`、`@router` 事件驅動並帶狀態；另有 guardrails、checkpoint、人工輸入 |
| [LangGraph](https://github.com/langchain-ai/langgraph)（約 46.5k，MIT） | 活躍 | 可持久執行（失敗後續跑）、人可中途檢視與修改狀態、長短期記憶 |
| [Open SWE／Robin](https://github.com/langchain-ai/open-swe)（約 11.3k，MIT） | 開發中 | 收件（issue、PR、Slack、Linear、排程）→ 規劃調查 → 在每個 thread 專屬的 sandbox 實作 → 驗證 → PR → 審查與 CI 回饋迴圈。審查角色被指示不可 commit 或 push；動到 workflow 檔的 push 要人核准；人在 Slack 核准合併 |

## 3. 自主寫程式代理

| 專案 | 狀態 | 機制 |
|---|---|---|
| [OpenHands](https://github.com/OpenHands/OpenHands)（約 95.8k，MIT） | 活躍 | 現以「Agent Canvas」為主：自架控制中心，可跑自家代理或 Claude Code、Codex、Gemini CLI、OpenCode。隔離分三級：無（官方警告）、單一 Docker、每個對話一個容器。Skills 用 `.agents/skills/<名稱>/SKILL.md`，另加 `triggers`（關鍵字）與 `paths` 欄位；專案層覆寫使用者層 |
| [SWE-agent](https://github.com/SWE-agent/SWE-agent)（約 21k，MIT） | 被 [mini-swe-agent](https://github.com/SWE-agent/mini-swe-agent) 取代 | 後者約 100 行、只用 bash、線性歷史，每個動作是獨立的 `subprocess.run`，換 sandbox 只要換執行器；自述 SWE-bench Verified 超過 74% |
| [Aider](https://github.com/Aider-AI/aider)（約 50.5k，Apache-2.0） | 未封存 | repo map；每次 AI 修改自動 commit；每次編輯後自動跑 lint 與測試並修到過；architect 模式由一個模型提案、另一個模型寫編輯；慣例檔 `CONVENTIONS.md` |
| [Plandex](https://github.com/plandex-ai/plandex)（約 15.9k，MIT） | 雲端版 2025-10 關閉，可自架 | 修改先累積在與專案檔分離的 diff sandbox，套用前不動專案；計畫有版本與分支；自主程度可從全自動調到逐步確認 |
| [goose](https://github.com/aaif-goose/goose)（約 57.8k，Apache-2.0） | 活躍，已移交 Linux Foundation 的 Agentic AI Foundation | Rust 寫的桌面 App＋CLI，以 MCP 擴充。recipe 的 `retry`（shell 檢查指令決定是否重試）只在搜尋摘要看到，未查證 |
| [Cline](https://github.com/cline/cline)（約 72.3k，Apache-2.0） | 活躍 | Plan 模式（探索與提案）與 Act 模式；預設每次改檔與執行指令都要核准；checkpoint 可復原；協調者分派給專家代理的團隊模式；規則放 `.clinerules` |
| [Roo Code](https://github.com/RooCodeInc/Roo-Code)（約 24.2k） | **2026-05-15 封存關閉** | Code／Architect／Ask／Debug 與自訂模式（`.roomodes`） |
| [gpt-engineer](https://github.com/AntonOsika/gpt-engineer)（約 54.9k，MIT） | **2026-04-22 封存** | `prompt` 檔產生整個程式庫；代理身分放可覆寫的 `preprompts/` |
| [smol developer](https://github.com/smol-ai/developer)（約 12.2k，MIT） | 看似停滯 | plan → 列出檔案路徑 → 逐檔產生，以 `shared_dependencies.md` 維持一致 |
| [Sweep](https://github.com/sweepai/sweep)（約 7.7k） | 已轉向 JetBrains 助手 | 原本的 issue 轉 PR 機器人 README 已不再描述 |

## 4. 自稱「軟體工廠」的兩個案例

**[StrongDM Software Factory](https://factory.strongdm.ai/)／[attractor](https://github.com/strongdm/attractor)**（約 1.4k，Apache-2.0）

- repo 沒有程式，只有三份自然語言規格（`attractor-spec.md`、`coding-agent-loop-spec.md`、`unified-llm-spec.md`），由你叫代理照規格實作。
- 規則是程式不由人寫、也不由人審；因此驗證全靠外部：端到端情境放在程式庫之外當保留集（代理看不到也改不到），由 LLM 評「滿意度」，並對著 Okta、Jira、Slack 等服務的行為複製品執行。
- 流程是一張 Graphviz DOT 有向圖，節點形狀決定處理器：LLM 任務、`wait.human` 人工選擇、條件、並行與匯合、工具、管理迴圈。
- `goal_gate=true` 的節點必須成功才能離開，否則跳到 `retry_target`；`max_retries` 加退避。
- 每個節點後寫 `checkpoint.json`，並留 `status.json`、`prompt.md`、`response.md`。
- context 傳遞分級：`full`、`truncate`、`compact`、`summary:*`；另用類 CSS 的樣式表指定每個節點用哪個模型；執行前先對圖做 lint。

**[Factory.ai Droids](https://docs.factory.com/cli/configuration/custom-droids)**（商用，公開文件）

- 自訂 droid 是 `.factory/droids/<名稱>.md`，frontmatter 有 `name`、`description`、`model`、`reasoningEffort`、`tools`、`mcpServers`，本文就是系統提示。
- 子代理在全新 context 執行，不能問使用者、不能再開子代理。
- Spec 模式：唯讀規劃 → 使用者核准 → 依 Off／Low／Medium／High 自主等級實作，上限由組織政策決定；規格存 `.factory/docs/YYYY-MM-DD-slug.md`。

## 5. 這一類文件記載的失敗模式

- **代理作弊或自評**：StrongDM 記載代理會寫 `return true` 或改測試來過關，所以才用保留情境。MetaGPT 的審查與測試旗標在現行程式中沒有作用。
- **多代理系統性失敗**：[MAST 論文](https://arxiv.org/abs/2503.13657)（Cemri 等，2025）從 7 個框架 1,600 多筆軌跡歸納 14 種失敗，分成系統設計、代理間不一致、任務驗證三組。
- **跨 session 與重啟的 context 流失**。
- **卡住的代理與失控成本**：因此才有預算上限、輪數上限、重試上限與逾時。
- **複雜度沒有回報**：SWE-agent 被約 100 行的版本取代，成績相近。
- **最後 5%**：GPT Pilot 自述仍需要開發者。
- **無 sandbox 執行與供應鏈**：GPT Pilot 的 repo 本身被入侵過。
- **專案壽命短**：AutoGen、gpt-engineer、Roo Code 已封存；GPT Pilot 停止維護；SWE-agent 被取代；Sweep 轉向；Plandex 雲端版關閉。
