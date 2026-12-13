# PD-GIT-SET-REMOTE-URL-01 — 獨立高階審查（Section B）

**結論：`REVIEW_PASS`（無阻擋項）。合併條件：PR 的 `rust-windows` 檢查需轉為 pass。**
不合併、不設 Done／藍燈；交由 Owner／高階模型決定。

| 項目 | 值 |
|---|---|
| Task | `PD-GIT-SET-REMOTE-URL-01`（Story `S-GIT-WRITE-SET-REMOTE-URL-01`） |
| PR | [#76](https://github.com/roy791202/AIAD/pull/76)（draft，OPEN） |
| 審查 head | `feature/PD-GIT-SET-REMOTE-URL-01-set-url` @ `a7b2ab3fb0a22e5af43bcff86df8be9faf682af7` |
| base | `main` @ `962c0a6` |
| 開發代理 | `bc-d4c196cd-c5fb-5f6b-b4a9-f52b0ab2873e`（board owner `dev-agent-cursor-grok-4.6-PD-GIT-SET-REMOTE-URL-01`） |
| TDD_FAIL 驗證者 | `bc-a3223b73-323d-53a8-b61e-ab9efa6d09df`（`main` @ `962c0a6`） |
| TDD_PASS 驗證者 | `bc-bbb49091-28c0-529a-818c-65a5e4b1d9d8`（`a7b2ab3`） |
| 本審查代理 | `bc-435d87c8-e1aa-5807-b8d7-7df933bfde4b`（≠ 上列任何一位） |
| 環境 | Linux x86_64，rustc/cargo 1.83.0，git 2.43.0 |

## 為何需要高階審查
這張卡會用不受信任的 remote 名稱與 URL 執行 git 子程序（roles-and-gates：安全／外部命令）。兩位 TDD 驗證者都把它標為必要。

## 重跑（不採信開發者的「已測過」）
`cargo test --features std-adapters --manifest-path apps/sgenaxis-desktop/crates/sgenaxis-adapters/Cargo.toml set_remote_url`，在 `a7b2ab3` 的乾淨 worktree 執行：
**8 passed / 0 failed / 0 ignored**，包含 6 個封包測試（Fake ×3、Std ×3）與 2 個既有測試。完整輸出見 `PD-GIT-SET-REMOTE-URL-01-REVIEW-cargo-a7b2ab3.txt`。

### 突變探針（只在本機拋棄式 worktree，未提交，跑完已 `git checkout` 還原）
| # | 對產品程式的暫時改動 | 結果 |
|---|---|---|
| M1 | Std 改成 `remote set-url --push -- …` | 被抓到（Std 01-2 FAIL：舊 URL 仍列在 fetch） |
| M2 | Std 在 set-url 後加跑 `fetch --prune` | 被抓到（Std 01-2 FAIL：出現 FETCH_HEAD／stale ref 被刪） |
| M3 | Std 拿掉 `require_approval` | 被抓到（Std 01-1 FAIL） |
| M4 | Std 拒絕時回 `Other`，不回 `PermissionDenied` | 被抓到（Std 01-1 FAIL） |
| M5 | Fake 拿掉 `remote_name_out_of_scope` | 封包 01-3 **沒抓到**（`--push` 改被「No such remote」擋下）；同檔的 `fake_git_write_set_remote_url_records_when_approved` 有抓到：最先失敗的是第 1151 行（`-f` 要求 `PortError::Other`），這個 PR 新加的 `--push` 也要求 `PortError::Other`。合起來仍算鎖住。 |

## 檢查表
| 檢查 | 結果 | 依據／證據 |
|---|---|---|
| 只改允許範圍 | PASS | 改了 `tests_git.rs`、`tests_git02.rs`、`docs/board.json`、`reports/dispatch-pd/PD-GIT-SET-REMOTE-URL-01{.md,-red.txt,-green.txt}`。都在工單允許的清單內，或屬本卡的看板與證據。`sgenaxis-ports`、`std_git_write.rs`、`fake.rs`、`git_write.rs` 與 `main` 相同，沒有新增 Port 方法。 |
| 開發者 ≠ 驗證者 ≠ 審查者 | PASS | 見上方身分表 |
| `git remote set-url --`，從不 `--add/--delete/--push/--mirror`／fetch | PASS | `std_git_write.rs:844` 執行 `["remote","set-url","--",remote,remote_url]`：不經 shell，`--` 停止選項解析，之後沒有 fetch 或 push。M1、M2 證明測試能抓到這兩種退化。 |
| Fake 拒絕 `--push` | PASS | Fake 01-3 要求 `is_err()` 且不改變任何狀態；`fake_git_write_…_records_when_approved` 要求 `PortError::Other`（M5） |
| Std 拒絕時回 `PermissionDenied` | PASS | Std 01-1 與既有的 `std_write_set_remote_url_without_fetch_when_approved` 都用 `matches!(…, PermissionDenied(_))`（M4） |
| 授權後不 fetch、不 prune、不 push | PASS | Fake：`last_fetch`、`last_fetch_prune` 都是 none，`push_count==0`，stale 的 tracking ref 保留。Std：沒有 `FETCH_HEAD`，`refs/remotes/origin/stale` 保留，目的 bare repo 0 個 commit。 |
| 不受信任的名稱／URL | PASS | 名稱：開頭是 `-`、含空白、`\`、`:`、NUL 或換行，或是保留字（`push`、`--mirror`、`set-url`、`prune`…）都拒絕。URL：開頭是 `-`、含空白／控制字元、`; \| & $ \` < > ( ) ' " \ * ?` 都拒絕。錯誤訊息經 `git_error_redacted`。Gated adapter 一律 `PermissionDenied`。 |
| 對照 FAIL 報告，沒有削弱斷言 | PASS | FAIL 列的 5 項：① 封包測試名稱 → 6 個都在；② Fake `--push` → 已加；③ Std `PermissionDenied` → 已加；④ 不 prune（也不 fetch、不 push）→ 已加；⑤ RED 證據 → `-red.txt` 顯示 0 個測試符合 filter。Rust 差異裡唯一刪掉的一行，是把 Std 拒絕路徑的 `expect_err` 換成更嚴格的 `PermissionDenied` 斷言。沒有 `#[ignore]` 或 skip。`.feature` 與 `main` 相同。 |
| 架構與分層 | PASS | 沒有改 Port 或 adapter。測試透過既有的 `GitWritePort` 實作進行，Fake 與 Std 對等。 |
| 看板：只動這張卡 | PASS | 只改了 top-level `updatedAt`、這張 Task，以及父 Story 的 `updatedAt` 與 3 條 BDD 列。父 Story 唯一的子卡就是這張，3 條列都是本卡情境；guard（`guard.ps1:73`）要求 Task `tdd: Green` 時涵蓋的情境為 Green，近期已合併的開發 PR（#159、#161、#163、#165、#166、#168）也是同樣做法。Task 是 `In Review`／Green／`tdd: Green`／`ci: Pending`，填了 `prUrl`，沒有 Done、沒有 `completedAt`、沒有 `approvedBy`。Story 仍是 Todo。 |
| hook／CI 未被修改或繞過 | PASS | 沒有改 `.github/`、`tools/` 或 hooks。CI：`guard` pass、`tests` pass、`lint + test subset` pass，`rust-windows` **pending**。 |
| Conventional Commits | PASS | `test(git): …`、`docs(board): …` |
| 完整性（沒有 TODO 樁、沒有半成品） | PASS | — |

## 發現（都不阻擋 PR）
1. **合併條件：等 `rust-windows` 通過。** Std 測試新增了 Windows 用的 `local_bare_repo_file_url`（`file:///C:/…`），在 Linux 上驗不到。開發者與 TDD_PASS 都把 Windows 記為 NOT RUN。
2. **開發報告與實際看板不一致。** `PD-GIT-SET-REMOTE-URL-01.md` 寫「Story BDD rows remain `None`… Task `tdd` is therefore **not** set to Green」，但 `a7b2ab3` 的 board 是 3 條列 Green、Task `tdd: Green`。報告也引用了 `PD-GIT-SET-REMOTE-URL-01-green-set-remote-url.txt`，但這個檔不在 PR 裡。主要的 GREEN 證據（`-green.txt`）存在，我也獨立重現了，所以不阻擋；建議合併前把報告改成與看板一致，並刪掉或補上那個檔。
3. **分支被 force-push 過**（`fd009f9` → `a7b2ab3`），覆蓋了 11 月那一輪的提交（`067b6e7`…`fd009f9`）。TDD_PASS 與本審查驗的都是 `a7b2ab3`。合併時請確認 PR head 仍是 `a7b2ab3`；若又有變動，需要重新驗證。
4. **測試輔助函式會吞掉錯誤：** `dest_bare_commit_count` 遇到 `rev-list` 失敗或解析失敗都回 `unwrap_or(0)`，這時「沒有 push」的斷言會假性通過。建議先 assert 指令成功。
5. **Std 01-3 對 ghost remote 只檢查 `PortError::Git`**，沒檢查訊息；Fake 有檢查 `no such remote`。可再對齊。
6. **安全，留給後續卡：** URL 驗證沒有 scheme allow-list，`ext::…`、`fd::…` 這類沒有空白的 transport 能通過驗證（以閱讀程式碼判斷）。`set-url` 本身不連線，git 預設 `protocol.ext.allow=never`，所以這張卡不受影響；但未來的 fetch／push 卡應考慮 allow-list（https／ssh／file／scp 形式）。
7. **Fake 的小瑕疵（不在本 PR 差異內）：** `set_remote_url` 在 ghost 路徑用 `entry(key).or_default()`，會替沒有 remote 的 repo 插入空清單。外部看不到差別。

## NOT RUN
- Windows 主機上的 StdGitWrite：本機是 Linux，交給 CI 的 `rust-windows`（目前 pending）。
- GUI／Tauri IPC：BDD 只到 Port 層。
- 分層依賴、覆蓋率、安全掃描、效能套件：這張卡只改測試，沒有新的產品程式碼；`sgenaxis-ports` 的依賴與 `main` 相同。

## 下一步
- 交給 Owner／高階模型：`rust-windows` 通過後，把 draft 轉 ready 並合併；合併後再走結案 PR 設 Done。
- 第 2 點的報告修正可以由開發代理在合併前補上，或記成合併後的待辦。
