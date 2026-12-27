# 失敗經驗（LESSONS）

> 卡關、退回、流程失誤的根因與防範。新紀錄加在最上面。格式：日期、卡片／PR、發生什麼、根因、防範。

## 2026-12-27：`git remote prune` 在 hostile fetch mapping 下會刪本機分支（PR #447 審查 B-1）

- **卡片／PR**：PD-GIT-REMOTE-PRUNE-01，roy791202/AIAD#447（draft，未合併）。審查者 bc-f0e670e9-ff5b-57ac-8f1e-82dc4f4ceeee ≠ 實作者。
- **發生什麼**：`StdGitWrite.remote_prune` 只確認 remote 名稱存在就跑 `git remote prune -- <name>`。git 2.43.0 在 `remote.origin.fetch=+refs/heads/*:refs/heads/*` 時，prune 會刪本機分支（含從未存在於 remote 的 keep-local），違反 Port「只動 tracking refs；HEAD／worktree 不變」。
- **根因**：fetch／fetch_prune／pull 已用 `require_fetchable_remote` 擋 hostile fetch mapping、remote group、無 URL；remote prune 以為「不是 fetch」就只做 listed-remote 檢查。Git 的 prune 仍讀同一份 `remote.<name>.fetch`。
- **防範**：
  1. 凡會讓 git 依 `remote.<name>.fetch` 改 refs 的路徑（fetch、fetch --prune、remote prune、pull），empty→origin 之後、跑 git 之前都呼叫 `require_fetchable_remote`。
  2. Std 測試固定覆蓋：hostile `+refs/heads/*:refs/heads/*`、`remotes.<name>` group、unset URL；斷言失敗且 keep-local／HEAD 不變。
  3. 審查「只刪 tracking」時，不要只看指令名稱，要問 git 在使用者設定下實際會寫哪些 ref。

## 2026-12-05：「在根目錄底下」只看字串，專案底下寫法不同的自訂路徑被換掉（PR #156 審查 N-1）

- **卡片／PR**：PD-BOARD-LIVE-JSON-FIX-02，roy791202/AIAD#156（已合併）；修正規格 PD-BOARD-LIVE-JSON-PREPROD-06，新 Story S-BOARD-LIVE-JSON-03，實作卡 FIX-04。
- **發生什麼**：規則 3 用字串前綴、ASCII 小寫判斷「在專案底下」。根目錄 `C:\w\Ä`、設定 `C:\w\ä\sub\docs\board.json`（NTFS 上是同一個資料夾），或只有一邊帶 `\\?\`，自訂路徑會被當成別的專案的預設，改讀根目錄的 `docs/board.json`，還顯示成功。TDD 驗證通過，獨立高階審查才指出。
- **根因**：
  1. PREPROD-05 的邊界清單是寫給「存回設定」（02-16）的，那邊錯判是安全的方向（存完整路徑，仍指向同一個檔案）。規則 3 的錯判會讀錯看板，風險方向相反，卻沿用了同一套字串比對，沒有分開檢查。
  2. 寫規則時沒有問「App 自己會存出哪些形狀」。App 只會存「資料夾選擇器的根目錄 + `docs/board.json`」，所以帶 `.`、`..`、空的片段的值一定是手動設的。
- **防範**：
  1. 寫路徑比對規則時，先寫出兩個錯判方向各自的後果。會讀錯資料的那一邊，邊界清單要包含非 ASCII 大小寫、`\\?\`／`\\?\UNC\`、`.`、兩個分隔符、`..`、`/` 根。
  2. 放寬正規化之前，先在預製期跑一次全部測試的 GREEN 可行性。這次第一版把 `saved` 的空的片段收掉，就推翻了已驗收的 02-17，靠這一步才抓到。
  3. Story 已經 Done 時，新的行為缺口開新的 Story，不在原 Story 加 Red 情境：`validate-board.ps1` 不允許 Done 的 Story 有非 Green 的情境，退回 Story 等於推翻 Owner 的驗收。

## 2026-12-03：用字串前綴判斷「在根目錄底下」，漏掉 `..` 片段（PR #152 審查 N-1）

- **卡片／PR**：PD-BOARD-LIVE-JSON-FIX-01，roy791202/AIAD#152（已合併）；修正規格 PD-BOARD-LIVE-JSON-PREPROD-05，實作卡 FIX-03。
- **發生什麼**：#152 依 03 §4 把根目錄底下的看板路徑存成相對路徑，判斷只看字串前綴。`<project_root>/../other/board.json` 被存成 `../other/board.json`，換專案後指向新專案旁邊的兄弟資料夾。TDD 驗證通過，獨立高階審查才指出（N-1）。
- **根因**：預製期寫「在底下」的規則時，只列了 `\`／`/`、大小寫、`/work/repo2` 這些字串層面的邊界，沒有問「字串在底下，檔案是不是真的在底下」。`resolve_board_path_under_root` 不整理 `..`，這個落差沒有寫進規格。
- **防範**：
  1. 規格用字串判斷路徑的包含關係時，邊界清單固定列出：結尾分隔符、共用前綴的兄弟資料夾、UNC、等於根目錄、`/` 根、`..` 片段、大小寫（N-4 的表，見 06 §4.3）。
  2. 用字串比對取代檔案系統語意時，寫明在哪些平台、哪些寫法下會不準，列成已知限制或規則（這次的 N-2）。

## 2026-12-03：存回設定的完整路徑不跟著專案走，換專案讀到上一個專案的看板（PR #144）

- **卡片／PR**：PD-BOARD-LIVE-JSON-BOOT-01，roy791202/AIAD#144（已合併）；修正規格 PD-BOARD-LIVE-JSON-PREPROD-04。
- **發生什麼**：#144 讓每次開機都把看板路徑存回 `host-settings.json`，存的是 `<project_root>/docs/board.json` 完整路徑。綁 A → 重開 App → OPEN 換到 B，App 讀了 A 的看板，訊息和 toast 都顯示成功。TDD 驗證（#146）和一份高階審查（#148）都通過，合併後另一份高階審查才發現（B-1）。
- **根因**：
  1. 規格 02-12 和 03 §4 明確要求存完整路徑，開發者是照規格做的。預製期沒有問「這個值在換專案之後還對不對」。
  2. 實機步驟 U-7 只在同一個專案裡重開 App，所有自動化測試也只有一個專案根目錄，所以沒有任何測試會換專案。
- **防範**：
  1. 規格要把路徑、ID 這類值存進設定時，寫明它是相對於什麼（專案根目錄、使用者目錄），並列出「換專案／換使用者之後」的預期。預設存相對值。
  2. 有存設定的情境，BDD 至少要有一個「存完 → 重開 → 換到另一個專案」的情境，IPC 測試和實機步驟都要用兩個真的有資料的專案。
  3. 審查存設定的改動時，追一次「這個值下次被誰讀、在什麼專案下讀」。

## 2026-11-25：推送後馬上加 `spec-change` 標籤，`guard` 仍判定缺標籤（PR #119）

- **卡片／PR**：PD-BOARD-GAPS-RELEASE-01，roy791202/AIAD#119。
- **發生什麼**：強制推送 rebase 後的 head `20358ca1`，接著馬上執行 `gh pr edit 119 --add-label spec-change`。
  這個 head 的 `guard` 結果是 FAILURE，錯誤是「修改了 BDD 情境…需要核准者加上 spec-change 標籤」，但 PR 上明明已經有這個標籤。
  有兩輪 `guard`：失敗的那一輪 log 裡 `PR_LABELS` 是空的；另一輪是 CANCELLED。重跑被取消的那一輪（run 45565769820）後，`PR_LABELS: spec-change`，結果通過。
- **根因**：
  1. `.github/workflows/ai-dev-guard.yml` 從事件內容取 `PR_LABELS`，也就是事件發生當下的標籤，不是 PR 現在的標籤。
     推送觸發的 `synchronize` 事件發生時還沒有標籤。
  2. 同一個 workflow 設了 `concurrency: cancel-in-progress: true`。PR 時間軸：強制推送 07:08:02Z，加標籤 07:08:04Z；
     但 run 45565769820（帶標籤）建立於 07:08:06Z，比 run 45565772015（無標籤）的 07:08:07Z 早。
     **推測**：帶標籤的 `labeled` 那一輪先建立，後被沒有標籤的 `synchronize` 那一輪取消，所以留下的是沒有標籤的失敗結果。
     兩輪在 API 上的事件都只顯示 `pull_request`，無法直接證明哪一輪是哪個事件。
  3. 依 GitHub 文件，重跑 run 會沿用原本的事件內容，所以重跑失敗的那一輪仍然讀不到標籤。
- **防範**：
  1. 需要 `spec-change`／`guard-change` 標籤的 PR，**先加標籤，再推送**。這樣之後每一輪都帶得到標籤。
  2. 標籤已在但 `guard` 說缺標籤時，先看失敗那一輪 log 的 `PR_LABELS`：
     - 是空的：重跑由 `labeled` 事件觸發、被取消的那一輪（`gh run rerun <id>`），不要重跑失敗的那一輪。
     - 找不到這一輪：移除標籤再加回去，觸發新的 `labeled` 事件。
  3. 合併前，以**最新一輪**有讀到標籤的 `guard` 為準；舊的 FAILURE 紀錄要確認唯一錯誤就是缺標籤。
  4. 建議（待 Owner 決定）：`guard` 改用 `gh pr view --json labels` 讀取 PR 現在的標籤，不從事件內容取。

## 2026-11-23：`gh pr merge --auto` 在必要檢查未設定時立即合併（PR #114）

- **卡片／PR**：PD-AIDEV-PRODUCT-TESTS-01，roy791202/AIAD#114。
- **發生什麼**：承諾「等 `guard` 轉綠再合併」，實際執行 `gh pr merge --squash --auto --match-head-commit <sha>`。
  四項檢查（`guard`、`rust-windows`、`tests`、`lint + test subset`）都還在跑，PR 就被立即合併（合併 commit `6a4af6e4`）。事後確認四項檢查最終都是 SUCCESS，沒有造成損害。
- **根因**：`--auto` 只會等「分支保護設為必要」的檢查；`main` 沒有任何分支保護（沒有必要檢查），
  GitHub 視為可立即合併。執行前沒有確認分支保護設定。
- **防範**：
  1. 合併前先確認該 head sha 的**所有**檢查都是 SUCCESS（`gh pr view <n> --json statusCheckRollup`），再用
     `gh pr merge --squash --match-head-commit <sha>` 合併，不用 `--auto` 代替等待。
  2. 只有確認分支保護已把要等的檢查設成必要時，才可以用 `--auto`。
  3. 建議 Owner 在 `main` 分支保護把 `guard`、`lint + test subset`、`tests`、`rust-windows` 設為必要檢查（待決定）。
