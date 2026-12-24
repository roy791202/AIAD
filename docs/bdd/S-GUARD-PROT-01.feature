Feature: 護欄 PR 有自己的通道，且保護檔變更一定被認出
  作為 Owner，我想要不必另開卡片就能送審純護欄變更，同時不讓保護檔用搬移或特殊檔名躲過標籤，
  以便 guard 成為必要檢查後，仍能維護 guard 本身。

  # 規格：docs/product-plan/guard-stage2/01-design.md §3.1、§3.2

  @S-GUARD-PROT-01-1
  Scenario: 有 guard-change 標籤的純護欄 PR 不需要 Task 卡片
    Given PR 只改了保護檔、護欄測試和 docs/ 文件
    And PR 有 guard-change 標籤，標題與分支都沒有卡片 ID
    When guard 執行
    Then guard 通過，並顯示這是護欄 PR

  @S-GUARD-PROT-01-2
  Scenario: 沒有 guard-change 標籤就不通過
    Given PR 改了保護檔，但沒有 guard-change 標籤
    When guard 執行
    Then guard 失敗，並指出需要 guard-change 標籤

  @S-GUARD-PROT-01-3
  Scenario Outline: 護欄 PR 不可夾帶其他變更
    Given 有 guard-change 標籤的 PR 改了保護檔，另改了 <檔案>
    When guard 執行
    Then guard 失敗，並列出 <檔案>
    Examples:
      | 檔案                 |
      | apps/app/main.rs     |
      | docs/bdd/S-X.feature |
      | docs/tool.ps1        |
      | docs/board.json      |

  @S-GUARD-PROT-01-4
  Scenario: 把保護檔搬到別處仍需要標籤
    Given PR 把 .githooks/pre-commit 搬到 docs/ 下，內容不變
    And PR 對應到送審中的 Task，但沒有 guard-change 標籤
    When guard 執行
    Then guard 失敗，並列出原路徑 .githooks/pre-commit

  @S-GUARD-PROT-01-5
  Scenario: 非 ASCII 檔名的保護檔仍需要標籤
    Given PR 新增 .githooks/檢查.ps1，但沒有 guard-change 標籤
    When guard 執行
    Then guard 失敗，並列出 .githooks/檢查.ps1

  @S-GUARD-PROT-01-6
  Scenario: 只有標籤、沒有保護檔變更時，不走護欄通道
    Given PR 有 guard-change 標籤，但只改了產品程式，也沒有對應卡片
    When guard 執行
    Then guard 失敗，並指出沒有對應的 Task 卡片
