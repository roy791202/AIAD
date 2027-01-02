# 強制機制（四層）

| 層 | 機制 | 擋什麼 | 繞過時 |
|---|---|---|---|
| 1 規則 | 本 skill 組、`AGENTS.md`、`CLAUDE.md` 等 | 讓 AI 知道流程 | 只靠自律，所以需要下面三層 |
| 2 AI Hooks | `.ai-hooks/ai-hook.ps1`（Claude Code、Cursor 等） | 危險指令、讀機密檔；board.json 不合規則（`validate-board.ps1`）；開發代理設 Done／藍燈／Released／`approvedBy`；改 `.feature`、hook、CI 設定；`--no-verify`、改 `core.hooksPath`；改了檔案卻沒更新卡片 | board 檢查本身出錯一律阻擋（fail closed） |
| 3 Git Hooks + CI | `.githooks`（pre-commit、commit-msg）、`.github/workflows/*` | 看板規則、Conventional Commits、新增 skip/only/`#[ignore]`、版本不同步、PR 沒對應 In Review＋TDD Green 的 Task（對應到 Task 且**只改 `docs/board.json`** 的一般模式 PR 另以 `Test-BoardTaskUpdate` 對 base 比對：只可改對應的 Task、不可移到 Done、不可動其他卡；對應到 Task 且改到其他檔案的 PR 以 `Test-BoardTaskScope` 比對：只可改自己的卡與自己涵蓋的情境；`release`/`hotfix` 分支只可改 Deployment 卡；Story 驗收 PR 改對應標題裡的 Story；結案 PR 改走 `board-closeout` 檢查；都見 [roles-and-gates.md](roles-and-gates.md)）、未經 spec-change 標籤改 `.feature`、發版沒改 CHANGELOG；跑測試 | 本機 `--no-verify` 可跳過 Git Hooks，但 CI 一定跑 |
| 4 分支保護 | GitHub 分支保護＋CODEOWNERS | 直推 main、必要檢查沒過就合併、`.feature`／hook／CI 修改未經核准、force push | 管理員也不可略過 |

## AI Hooks 的時機
- **執行指令前**：先用整段文字的規則比對，再拆成個別指令判斷，取較嚴的結果。擋推送到 `main`、強制推送（含 `--force-with-lease`）、`rm -rf /`、`git reset --hard`、`format`、`del /s`、`curl … | sh`、讀 `.env`、改寫受保護檔；其他推送、遞迴刪除、發布套件要使用者確認。
- **避免誤擋**：整段比對也會看到引號與 heredoc 裡的文字。一次只下一個簡單指令，長文字先寫進檔案（`git commit -F <檔案>`、`gh pr create --body-file <檔案>`）。
- **檢查做不完**：Claude Code 的 `PreToolUse` 檢查若無法載入、發生例外或超過 10 秒，一律擋下並寫入 `.ai-hooks/logs/hooks.log`。
- **改 `board.json` 前**：只檢查改到的卡，加上全檔可解析、ID 不重複、不可刪除全部卡片；開發代理不可刪除已完成的卡。解合併衝突時，兩邊的版本都可以當比對基準；完整規則由 commit 檢查與 CI 執行。
- **讀檔前**：禁止讀機密檔（`.env`、`*.pem`、`id_rsa` 等）。
- **改檔後**：只對該檔跑 formatter／linter，並檢查產品程式的 `unwrap()`／`expect()`、`console.log`、寫死的機密。
- **結束前**：回報本輪尚未修正的發現，測試由 CI 執行（`stopTests` 預設關閉）；`role=dev-agent` 時要求更新自己的看板卡。

## 規則
- hook 擋下或回報問題時，**修正程式或改用安全做法**；不准停用、修改、略過 hook 或 `config.json`，也不准改寫指令繞過。確實需要危險操作就交給使用者手動執行。
- hook 通過只代表自動檢查通過，**不等於驗收**。
- 角色由啟動 AI 的人設定（`.ai-hooks/config.json` 的 `role` 或 `AI_AGENT_ROLE`），預設 `dev-agent`；AI 不可自己改。
- PR 不得修改或停用 `.ai-hooks/`、`.githooks/`、`.github/workflows/`、`.github/ai-dev-guard/`、`.claude/settings.json`、`scripts/`、`tools/skills/`、各層 `.gitattributes` 與 pytest 設定檔（`conftest.py`、`pytest.ini`、`tox.ini`、`setup.cfg`、`pyproject.toml`）（除非卡片本身就是改這些，且有 guard-change 標籤與核准）。審查時查 `.ai-hooks/logs/hooks.log`，被擋的指令與未修正的發現都要有交代。

## 看板伺服器（若有安裝）
- 只聽 localhost；帳號分 viewer／dev-agent／verifier／high-tier／admin，密碼雜湊存在不進 git 的使用者檔（雜湊規則見 [readiness.md](readiness.md) 的例外條款）。
- 每個帳號預設看不到任何專案（admin 除外），需授權。
- board.json 存檔後自動 commit；遠端同步只 `pull --ff-only` 與一般 push，衝突就停下顯示，絕不 force push。
- GitHub Token 只從環境變數 `GITHUB_TOKEN` 讀。
- 看板不提供線上編輯；代理照舊改 `docs/board.json`，由 git 記錄誰改了什麼。
