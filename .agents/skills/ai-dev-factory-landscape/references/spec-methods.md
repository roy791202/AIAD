# 規格驅動方法與 skills／規則套件

> 調研日：2026-12-18，來源為各專案 GitHub README 與公開文件。星數為當日約略值；標「未查證」者當日沒有在原始頁面確認，引用前要重查。
> 這份只描述別人怎麼做；本專案的規則仍以 [ai-dev-pipeline](../../ai-dev-pipeline/SKILL.md) 為準。

## 1. 規格驅動方法

| 專案 | 階段模型 | 每階段產物 | 關卡與驗證 |
|---|---|---|---|
| [github/spec-kit](https://github.com/github/spec-kit)（約 156k，MIT） | constitution → specify → plan → tasks → implement → converge（後兩步重複到收斂） | `memory/constitution.md`；`specs/<NNN-分支>/` 下 `spec.md`、`plan.md`、`research.md`、`data-model.md`、`contracts/`、`quickstart.md`、`tasks.md` | `[NEEDS CLARIFICATION: …]` 必須全部解掉；`plan.md` 有 Simplicity／Anti-Abstraction／Integration-First 關卡，不過要在「Complexity Tracking」寫理由；憲章第三條要求測試先寫、使用者核准、先失敗；`[P]` 標可並行的 task |
| [BMAD-METHOD](https://github.com/bmad-code-org/BMAD-METHOD)（約 57k，MIT，v7） | 快速道（直接 build）或完整道：釐清（分析師）→ 規劃設計（PM、UX、架構師）→ 切片（PO）→ 建置驗證（開發）→ 回顧 | `_bmad-output/` 下的工單樹：initiative → epic → `story-<slug>.md` ＋ `story-<slug>-plan.md`；每層 `tickets.toml`；`.memlog.md`；epic 回顧檔。Story 用 EARS 句型與驗證矩陣 | 人先核准計畫才寫程式；建置者不能把自己的 story 設成 done、未經允許不 push；`bmad-code-review` 在新對話做獨立多角度審查；無人值守模式遇到不確定就標 blocked，不猜 |
| [Fission-AI/OpenSpec](https://github.com/Fission-AI/OpenSpec)（約 77k，MIT，v2） | explore → propose → apply-change → archive-change | `openspec/specs/`（現行事實）；`openspec/changes/<名稱>/` 下 `proposal.md`、`design.md`、`tasks.md`、`specs/`；完成後搬到 `changes/archive/YYYY-MM-DD-<名稱>/` | 人審提案後才寫程式；規格用差異寫法（`## ADDED Requirements`／`#### Scenario:` WHEN/THEN；MODIFIED、REMOVED 未查證） |
| [Kiro specs](https://kiro.dev/docs/specs/)（商用 IDE，公開文件） | requirements（或 bugfix）→ design → tasks；可需求先行或設計先行，「Quick Spec」跳過核准 | 每份 spec 三個檔；steering 檔 `.kiro/steering/{product,tech,structure}.md`，frontmatter `inclusion: always｜fileMatch｜manual｜auto` | task 依相依圖分波執行；開源移植 [gotalab/cc-sdd](https://github.com/gotalab/cc-sdd)（約 3.8k，MIT）每個 task 用全新的測試先行實作者加獨立審查者 |
| [buildermethods/agent-os](https://github.com/buildermethods/agent-os)（約 5.7k，MIT，v3） | discover-standards → index-standards → inject-standards → plan-product → shape-spec | `agent-os/standards/<領域>/*.md` ＋ `index.yml`；`agent-os/product/{mission,roadmap,tech-stack}.md`；`agent-os/specs/<時間-slug>/` | 只注入索引比對到的標準；沒有找到內建的 TDD 或審查強制 |
| [claude-task-master](https://github.com/eyaltoledano/claude-task-master)（約 28.6k，MIT＋Commons Clause） | PRD → parse-prd → analyze-complexity → expand → next | `.taskmaster/docs/prd.txt`、`tasks.json`（欄位含 `dependencies`、`testStrategy`、`subtasks`） | MCP 工具分三級載入：core 7 個約 5k tokens、standard 15 個、all 36 個約 21k tokens |
| [open-gsd/gsd-core](https://github.com/open-gsd/gsd-core)（約 12.4k，MIT；前身 get-shit-done 已封存） | 每個 phase：Discuss → Plan → Execute → Verify → Ship | `PROJECT.md`、`REQUIREMENTS.md`、`ROADMAP.md`、`STATE.md`，以及每個 phase 的 CONTEXT／RESEARCH／PLAN／SUMMARY／VERIFICATION／UAT 檔 | 每份計畫用全新 context 的子代理；計畫檢查迴圈；`checkpoint:human-verify`；驗證者可回 `human_needed` |
| [context-engineering-intro（PRP）](https://github.com/coleam00/context-engineering-intro)（約 13.9k，MIT） | `INITIAL.md` → generate-prp → execute-prp | `PRPs/<功能>.md`（含研究、藍圖、1–10 信心分數） | 執行時反覆跑 PRP 內列的驗證指令直到通過 |
| [HumanLayer](https://github.com/humanlayer/humanlayer)／[12-factor-agents](https://github.com/humanlayer/12-factor-agents)（約 27.7k） | Research → Plan → Implement | `thoughts/shared/research/`、`thoughts/shared/plans/` | 人審研究與計畫，不逐行審程式；刻意頻繁壓縮，context 用量維持 40–60% |
| [snarktank/ralph](https://github.com/snarktank/ralph)（約 22.5k，MIT；原始做法見 [ghuntley.com/ralph](https://ghuntley.com/ralph/)） | 迴圈：每輪開全新代理，挑 `prd.json` 裡優先度最高且 `passes:false` 的 story → 實作 → 型別檢查與測試 → commit → 設 `passes:true` | `prd.json`、`progress.txt`、`AGENTS.md` | 記憶只有 git 與這三個檔；每個 story 必須塞得進一個 context；作者不建議用在既有專案 |
| [compound-engineering-plugin](https://github.com/EveryInc/compound-engineering-plugin)（約 26.5k，MIT） | brainstorm → plan → work（含審查關卡）→ compound | `docs/plans/`、`docs/solutions/` | compound 步驟把學到的寫進 `docs/solutions/`，下次 plan 會讀 |
| [ruvnet/ruflo](https://github.com/ruvnet/ruflo)（約 84.6k，MIT；原 claude-flow） | 群集編排（階層、網狀、共識），另有 SPARC 外掛 | `.claude-flow/`、向量記憶 | 效能數字為作者自述，SPARC 階段名稱未查證 |

## 2. Skills／規則／指令套件

| 專案 | 格式與載入方式 | 分發方式 |
|---|---|---|
| [anthropics/skills](https://github.com/anthropics/skills) ＋ [Agent Skills 規格](https://agentskills.io/specification)（約 209k） | `skill-name/SKILL.md`，可選 `scripts/`、`references/`、`assets/`。frontmatter 必填 `name`（≤64 字元、小寫連字號、等於目錄名）與 `description`（≤1024 字元，寫「做什麼＋何時用」）。三層載入：描述常駐約 100 tokens → 本文啟用時載入（建議 <500 行）→ 資源需要才讀；references 只放一層 | 依描述比對觸發；`/plugin marketplace add` |
| [obra/superpowers](https://github.com/obra/superpowers)（約 340k，MIT） | 技能鏈：brainstorming → writing-plans → using-git-worktrees → subagent-driven-development → test-driven-development → requesting-code-review → finishing-a-development-branch。計畫寫到 `docs/superpowers/plans/`，每個 task 是「失敗測試 → 最小實作 → 通過 → commit」 | SessionStart hook 注入啟動 skill；先寫程式後補測試的程式要刪掉重來；每個 task 用全新實作者與全新審查者 |
| [wshobson/agents](https://github.com/wshobson/agents)（約 43.9k，MIT） | `plugins/<名稱>/` 下分 agents、skills、commands；模型別名由各工具的 adapter 對應 | 一份來源輸出到 Claude Code、Codex、Cursor、OpenCode、Copilot 等；Codex 輸出會切分以符合 8 KB 上限（未查證） |
| [SuperClaude_Framework](https://github.com/SuperClaude-Org/SuperClaude_Framework)（約 24k，MIT） | 30 個 `/sc:*` 指令、20 個代理、7 種行為模式（數量未查證）、`confidence-check` skill | 只支援 Claude Code |
| [AGENTS.md](https://agents.md/) | 純 Markdown、沒有必填欄位；目錄樹中最近的那份優先，使用者指示再優先 | Codex、Cursor、Copilot、Gemini CLI、Windsurf、Aider 等都會讀 |
| [vercel-labs/skills](https://github.com/vercel-labs/skills)（約 44k，MIT） | `npx skills add <repo> --skill X -a <agent>` | 安裝到 `.agents/skills/<名稱>`，支援約 78 種代理 |
| [awesome-claude-code-subagents](https://github.com/VoltAgent/awesome-claude-code-subagents)（約 27.4k，MIT） | 子代理 frontmatter：`name`、`description`、`tools`、`model`；每個角色只給最少工具 | `.claude/agents/` 覆寫 `~/.claude/agents/` |
| [awesome-claude-code](https://github.com/hesreallyhim/awesome-claude-code)（約 60k，授權未查證） | 清單，含 Ralph 類迴圈與 SDLC 編排分類 | — |

## 3. 這一類文件記載的失敗模式

- **退化成瀑布**：先把 spec、plan、tasks 全寫完才開始學到東西，規格越寫越肥（[Fowler 的比較](https://www.martinfowler.com/articles/exploring-gen-ai/sdd-3-tools.html)）。
- **代理無視自己的研究**：重複實作，或誤判程式不存在。
- **用空殼程式過關**：弱檢查擋不住 stub，壞掉的 build 在迴圈中越滾越大。
- **context 耗盡**：用量超過約 60% 品質下降，大段 log 最容易灌爆。
- **研究太淺**：錯誤在計畫與程式中被放大，需要熟悉程式庫的人審研究結果。
- **自己驗自己**：實作者自己宣告完成。
- **壓縮後啟動規則消失**：沒有 hook 的工具上，skills 在 context 壓縮後不再觸發。
- **工具定義太肥**：光載入全部工具定義就吃掉約 21k tokens。
- **社群套件未經審查**：Spec Kit 與 VoltAgent 都提醒安裝前要自己看過。
