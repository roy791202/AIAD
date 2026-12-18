---
trigger: model_decision
description: "軟體工廠外部參考：要設計或檢討本產品的派工、看板、關卡、驗證、隔離、skills 封裝等機制，想知道 GitHub 上同類專案怎麼做、 踩過哪些坑時使用。列出共通機制與失敗模式，並指出三份分類參考；只讀當下需要的那一份。"
---
# 軟體工廠外部參考

> 先讀主索引 [ai-dev-pipeline](../../.agents/skills/ai-dev-pipeline/SKILL.md)。本檔是**外部調研**，不是規則：與主索引衝突時以主索引為準；要把某個外部做法變成本專案規則，回預製期走工單。
> 調研日 2026-12-18。這個領域的專案改名、封存很快，引用任何一筆前先開連結重查；參考檔裡標「未查證」的不可當成事實引用。

## 一、什麼時候讀哪一份

| 你正在… | 讀 |
|---|---|
| 設計角色分工、階段流程、自主程度、續跑與重試 | [references/agent-frameworks.md](../../.agents/skills/ai-dev-factory-landscape/references/agent-frameworks.md) |
| 設計規格產物鏈、階段關卡、skills／規則的格式與分發 | [references/spec-methods.md](../../.agents/skills/ai-dev-factory-landscape/references/spec-methods.md) |
| 設計看板、派工、worktree 隔離、合併佇列、卡住偵測、代理間訊息 | [references/orchestration.md](../../.agents/skills/ai-dev-factory-landscape/references/orchestration.md) |

## 二、共通機制（三類專案都反覆出現的）

「本專案」欄只寫主索引已經有的，或明確標出檔名的 repo 內既有機制；空白代表主索引沒有寫到，是否需要由預製期判斷，不代表一定是缺口。

| # | 機制 | 外部代表 | 本專案 |
|---|---|---|---|
| 1 | 常駐的規則層（憲章、steering、AGENTS.md） | Spec Kit、Kiro、Agent OS | 主索引的不變原則；另由 `tools/skills/sync_skills.py` 產生 `AGENTS.md` 等常駐檔 |
| 2 | 一階段一份產物的規格鏈（需求→設計→任務→程式） | Spec Kit、OpenSpec、BMAD、GSD | 預製期產物與 TDD 封包 |
| 3 | 人在計畫與規格上把關，不逐行審程式 | HumanLayer、Factory Spec 模式、Cline Plan 模式 | 預製期出關要使用者核准 |
| 4 | 驗證者獨立於實作者，實作者不能自己設完成 | BMAD、Superpowers、Robin、Gas Town Refinery | 原則 1「驗證者 ≠ 開發者」 |
| 5 | 以確定性檢查當迴圈訊號，測試先行 | Aider、Spec Kit 憲章第三條、Ralph | TDD 封包、RED 證據、`TDD_PASS`／`TDD_FAIL` |
| 6 | 代理看不到也改不到的保留驗收 | StrongDM 保留情境 | 原則 4 禁止改 `.feature`（靠規則，不是靠隔離） |
| 7 | 每個 task 一個全新 context，大小要塞得進一個 context | Ralph、GSD、cc-sdd | 原則 3 一卡一輪、`RESLICE_REQUIRED`；原則 7 只讀自己的卡 |
| 8 | 狀態放檔案與 git，不放對話 | `prd.json`、`tickets.toml`、Beads | 看板卡片與 notes／history |
| 9 | 每個 task 一個 worktree 與分支；更強的用容器與網路白名單 | Vibe Kanban、Gas Town、gh-aw | |
| 10 | 相依圖、「可做」佇列、原子認領 | Beads、Symphony、CCPM | 依相依順序派工，可並行的同時派 |
| 11 | 看板欄位就是人的待辦佇列（等你、審查中、可合併） | Agent Orchestrator、Nimbalyst | 看板與燈號 |
| 12 | 合併佇列，CI 與審查回饋送回擁有分支的工人 | Gas Town、Agent Orchestrator、Symphony | `TDD_FAIL` 退回實作 |
| 13 | 卡住偵測：心跳、停滯逾時、催促、退避、並行上限 | Gas Town、Symphony | |
| 14 | 預算、輪數、重試上限 | MetaGPT、attractor | 退回兩次由高階模型診斷 |
| 15 | 自主程度分級，快速道與完整道並存 | Factory、Plandex、BMAD、Kiro Quick Spec | |
| 16 | 學到的東西寫回文件，下次規劃會讀 | compound-engineering、Ralph、BMAD | 原則 9 失敗經驗文件 |
| 17 | 漸進式載入：描述常駐、本文啟用才載、資源需要才讀 | Agent Skills 規格、Agent OS、Task Master | 主索引的路由表（做到那一步才讀對應參考） |
| 18 | 一份來源、各工具各自輸出 | `npx skills`、wshobson adapters、Spec Kit | repo 內的 `tools/skills/sync_skills.py`（主索引未提） |

## 三、最該記住的失敗模式

1. **自己驗自己，或為過關作弊**（寫死回傳值、改測試）。外部最強的對策是把驗收情境放在代理碰不到的地方。
2. **worktree 不是 sandbox**：port、資料庫、憑證仍共用；能乾淨合併的分支仍可能弄壞 main。
3. **卡住與殭屍代理**：沒有偵測與上限就會白燒運算。
4. **context 耗盡與壓縮後規則消失**：用量超過約六成品質下降；沒有 hook 的工具在壓縮後 skills 不再觸發。
5. **退化成瀑布**：規格全寫完才開始學到東西。
6. **事實來源不只一個**：檔案與外部 tracker 各說各話。
7. **專案壽命短與供應鏈風險**：一年內多個熱門專案封存，還有 repo 被植入惡意程式的案例。只參考做法，不要深度耦合或未審查就安裝。

各類的完整清單在三份參考檔的最後一節。
